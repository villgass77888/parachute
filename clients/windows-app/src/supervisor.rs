//! Starts the brain, watches it and stops it. [`Machine`] decides, on any OS;
//! the thread behind [`Supervisor`] only does what it says, because a start can
//! take a minute.
//!
//! The app talks to the brain it started itself, which proves a token made for
//! that start. A brain someone else runs is used only when the user turned
//! `auto_start_brain` off: it gets no key and can never drive.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freefall_client_core::owner::{self, Place};
use freefall_client_core::protocol::Mode;
use freefall_windows::brain::{self, Launch, StartedBrain};

use crate::brain_log::{Log, scrub};
use crate::consent::Cleared;
use crate::secrets::{Secret, SecretStore};
use crate::settings::{Capture, Display, Settings};

/// Where a brain is asked for first.
pub const ASKED: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 8765);
const PROBE_WAIT: Duration = Duration::from_secs(1);
/// How often a running brain is looked at.
const WATCH: Duration = Duration::from_millis(250);

/// What the brain is started with, still without its keys: enough to name who
/// receives data.
pub fn named(settings: &Settings, folder: PathBuf) -> Result<Launch, String> {
    let planner = settings.provider.clone().ok_or("Pick a model in Settings first.")?;
    let vendor = |spec: &str| spec.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
    Ok(Launch {
        planner,
        // "none" and "fake" would be no check at all: those are the one here too.
        decider: Some(settings.decider.clone())
            .filter(|d| !["", "local", "heuristic", "none", "fake"].contains(&vendor(d).as_str())),
        // Only one the user agreed may hear them.
        stt: settings.voice.engine(&|vendor| settings.base_urls.get(vendor).cloned()),
        base_urls: settings.base_urls.clone(),
        keys: Default::default(),
        folder,
    })
}

/// [`named`] with its keys. Only those in use are read.
pub fn launch(settings: &Settings, store: &dyn SecretStore, folder: PathBuf) -> Result<Launch, String> {
    let mut l = named(settings, folder)?;
    for spec in [Some(&l.planner), l.decider.as_ref(), l.stt.as_ref()]
        .into_iter()
        .flatten()
    {
        for name in brain::key_names(spec) {
            if let Some(key) = store.read(name)? {
                l.keys.insert(name.to_string(), key);
                break;
            }
        }
    }
    Ok(l)
}

/// What a session runs with: the brain, and what the session itself is told.
#[derive(Debug, Clone, PartialEq)]
pub struct Setup {
    pub launch: Launch,
    /// The app starts the brain itself.
    pub own_brain: bool,
    pub mode: Mode,
    pub capture: Capture,
    pub private_app: Option<String>,
    pub display: Display,
    /// Ask before risky steps, and how long.
    pub confirm: (bool, u64),
    pub hide_password_managers: bool,
    pub draw: bool,
    /// The consent to drive, when these settings choose Drive.
    pub drive: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// The same brain, a new session.
    Reconnect,
    /// Another brain, so a new session too.
    Restart,
    /// Stop what runs, the brain too. Someone new would receive data, which is
    /// asked first, or the brain would be somebody else's.
    Ask,
}

/// What `new` leads to. `accepted`: the user said yes to everyone in it.
pub fn change(old: &Setup, new: &Setup, accepted: bool) -> Change {
    let app = |s: &Setup| s.private_app.clone().filter(|_| s.capture == Capture::App);
    if !accepted || old.own_brain != new.own_brain {
        // Another brain altogether: the one that ran stops now.
        Change::Ask
    } else if !old.launch.same_brain(&new.launch) {
        Change::Restart
    } else if (old.mode, old.capture, &old.display, old.confirm) != (new.mode, new.capture, &new.display, new.confirm)
        || (old.hide_password_managers, old.draw, old.drive) != (new.hide_password_managers, new.draw, new.drive)
        || app(old) != app(new)
    {
        Change::Reconnect
    } else {
        Change::Nothing
    }
}

/// A brain to connect to.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub url: String,
    /// What the brain must prove. None: the app did not start it.
    pub owner_token: Option<Secret>,
    /// What the user should know about it, in the brain's words.
    pub notes: Vec<String>,
}

impl Ready {
    fn theirs() -> Ready {
        Ready {
            url: owner::url(ASKED),
            owner_token: None,
            notes: vec![format!(
                "Using a brain Parachute did not start, on port {}. It gets none of your saved keys and cannot drive.",
                ASKED.port()
            )],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Off,
    Starting,
    Ready(Ready),
    /// What comes after this answers request `n` ([`Event::For`]).
    For(u64),
    /// With Retry.
    Problem(String),
}

/// A brain is only ever asked for with a [`Cleared`] launch: the user has
/// accepted everyone it can send to.
#[derive(Debug, Clone)]
pub enum Event {
    /// Request `n` comes next. It is passed on as it is, in its place: so
    /// nobody takes a report about an older request for one about this.
    For(u64),
    /// A session is wanted.
    Want(Cleared),
    /// A session is wanted with the brain the user runs.
    WantTheirs,
    /// The settings changed; nothing is wanted for that alone.
    Changed(Cleared),
    /// What runs is no longer what the user accepted: stop, and wait to be asked.
    Revoked,
    Retry,
    Started(Result<Ready, String>),
    /// The brain ended by itself: why.
    Exited(String),
    Quit,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    /// Returns when the brain is gone.
    Stop,
    Start(Launch),
    Report,
}

/// The rules, without a process or a clock.
#[derive(Default)]
pub struct Machine {
    /// What our brain runs, or last ran, with.
    launch: Option<Launch>,
    status: Option<Status>,
    /// It ended by itself and was started again.
    restarted: bool,
}

impl Machine {
    pub fn status(&self) -> Status {
        self.status.clone().unwrap_or(Status::Off)
    }

    /// Ours is running.
    fn runs(&self) -> bool {
        matches!(&self.status, Some(Status::Ready(r)) if r.owner_token.is_some())
    }

    fn start(&mut self, launch: Launch) -> Vec<Effect> {
        let mut effects = if self.runs() { vec![Effect::Stop] } else { Vec::new() };
        self.launch = Some(launch.clone());
        self.status = Some(Status::Starting);
        effects.extend([Effect::Report, Effect::Start(launch)]);
        effects
    }

    pub fn on(&mut self, event: Event) -> Vec<Effect> {
        let same = |m: &Machine, l: &Launch| m.launch.as_ref().is_some_and(|old| old.same_brain(l));
        match event {
            Event::For(_) => Vec::new(),
            Event::Want(cleared) => {
                let l = cleared.launch();
                // Neither a brain that runs nor a problem goes away by asking again.
                if same(self, &l) && (self.runs() || matches!(self.status, Some(Status::Problem(_)))) {
                    return vec![Effect::Report];
                }
                self.restarted = false;
                self.start(l)
            }
            Event::WantTheirs => {
                let effects = if self.runs() { vec![Effect::Stop] } else { Vec::new() };
                self.launch = None;
                self.status = Some(Status::Ready(Ready::theirs()));
                [effects, vec![Effect::Report]].concat()
            }
            Event::Changed(cleared) => {
                let l = cleared.launch();
                if self.launch.is_none() || same(self, &l) {
                    return Vec::new();
                }
                self.restarted = false;
                if self.runs() {
                    return self.start(l);
                }
                self.launch = None;
                self.status = None;
                vec![Effect::Report]
            }
            Event::Revoked => {
                let mut effects = if self.runs() { vec![Effect::Stop] } else { Vec::new() };
                *self = Machine::default();
                effects.push(Effect::Report);
                effects
            }
            Event::Retry => match (&self.status, self.launch.clone()) {
                (Some(Status::Problem(_)), Some(l)) => {
                    self.restarted = false;
                    self.start(l)
                }
                _ => Vec::new(),
            },
            Event::Started(result) => {
                self.status = Some(match result {
                    Ok(ready) => Status::Ready(ready),
                    Err(why) => Status::Problem(why),
                });
                vec![Effect::Report]
            }
            Event::Exited(why) if self.runs() => {
                self.status = Some(Status::Problem(why));
                match self.launch.clone() {
                    Some(l) if !self.restarted => {
                        self.restarted = true;
                        self.start(l)
                    }
                    _ => vec![Effect::Report],
                }
            }
            Event::Exited(_) => Vec::new(),
            Event::Quit => {
                let effects = if self.runs() { vec![Effect::Stop] } else { Vec::new() };
                *self = Machine::default();
                effects
            }
        }
    }
}

/// A started brain. Dropping it stops it and waits until it is gone.
pub trait Running {
    /// Why it ended by itself, once.
    fn exited(&mut self) -> Option<String>;
}

pub trait Host {
    type Brain: Running;
    /// Start a brain with a fresh token, or give up when `cancel` is set.
    fn start(&mut self, launch: &Launch, cancel: &AtomicBool) -> Result<(Self::Brain, Ready), String>;
}

impl Running for StartedBrain {
    fn exited(&mut self) -> Option<String> {
        StartedBrain::exited(self)
    }
}

/// The brain that came with the app, or in a development build the one
/// `FREEFALL_DEV_PYTHON` names when there is none.
pub fn python(exe: &Path) -> Option<PathBuf> {
    let bundled = brain::bundled_python(exe);
    #[cfg(debug_assertions)]
    if bundled.is_none() {
        return std::env::var_os("FREEFALL_DEV_PYTHON").map(PathBuf::from);
    }
    bundled
}

pub struct RealHost {
    /// None: nothing to start.
    pub python: Option<PathBuf>,
    pub asked: SocketAddr,
    pub log: Arc<Mutex<Log>>,
}

/// The brain's words for the Mac app, in this app's.
fn in_our_words(note: &str) -> String {
    note.trim_start_matches("note:")
        .trim()
        .replace("Freefall.app (Keychain)", "Parachute (Credential Manager)")
        .replace("Freefall.app", "Parachute")
}

impl Host for RealHost {
    type Brain = StartedBrain;

    fn start(&mut self, launch: &Launch, cancel: &AtomicBool) -> Result<(StartedBrain, Ready), String> {
        let python = self
            .python
            .as_deref()
            .ok_or("Parachute's brain is missing. Install Parachute again.")?;
        launch.prepare()?;
        let place = owner::place_own(self.asked, &|a| owner::listener(a, PROBE_WAIT))?;
        let Place::Start { addr, moved } = place else {
            return Err("another brain is in the way".into());
        };
        let token = owner::random_hex()?;
        let mut secrets: Vec<Secret> = launch.keys.values().cloned().collect();
        let owner_token = Secret::new(token.clone())?;
        secrets.push(owner_token.clone());
        let log = self.log.clone();
        let on_line = Arc::new(move |line: String| {
            let line = scrub(line, &secrets.iter().map(Secret::expose).collect::<Vec<_>>());
            log.lock().unwrap_or_else(|e| e.into_inner()).line(&line);
            line
        });
        let command = brain::command_with(python, addr, &token, launch);
        let started = StartedBrain::start_watched(command, addr, brain::START_WAIT, on_line, cancel)?;
        let notes = moved
            .into_iter()
            .chain(started.notes().iter().map(|n| in_our_words(n)))
            .collect();
        let ready = Ready {
            url: owner::url(addr),
            owner_token: Some(owner_token),
            notes,
        };
        Ok((started, ready))
    }
}

/// The thread that owns the brain. Dropping this ends it, and the brain.
pub struct Supervisor {
    events: Sender<Event>,
    cancel: Arc<AtomicBool>,
    done: Receiver<()>,
}

impl Supervisor {
    /// `report` hears every change, on the supervisor's thread.
    pub fn spawn<H: Host + Send + 'static>(host: H, report: impl Fn(Status) + Send + 'static) -> Supervisor {
        let (events, inbox) = channel();
        let (finished, done) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            watch(host, &inbox, &stop, &report);
            let _ = finished.send(());
        });
        Supervisor { events, cancel, done }
    }

    pub fn send(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Stop the brain, and a start that is under way. False when it takes
    /// longer than `wait`; it then ends with this process, whose end closes the
    /// brain's input.
    pub fn quit(self, wait: Duration) -> bool {
        self.end();
        self.done.recv_timeout(wait).is_ok()
    }

    fn end(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.send(Event::Quit);
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.end();
    }
}

fn watch<H: Host>(mut host: H, inbox: &Receiver<Event>, cancel: &AtomicBool, report: &dyn Fn(Status)) {
    let mut machine = Machine::default();
    let mut brain: Option<H::Brain> = None;
    loop {
        let event = match inbox.recv_timeout(WATCH) {
            Ok(event) => event,
            Err(RecvTimeoutError::Disconnected) => Event::Quit,
            Err(RecvTimeoutError::Timeout) => match brain.as_mut().and_then(Running::exited) {
                Some(why) => {
                    brain = None;
                    Event::Exited(why)
                }
                None => continue,
            },
        };
        if let Event::For(n) = event {
            report(Status::For(n));
        }
        let quit = matches!(event, Event::Quit);
        let mut effects = std::collections::VecDeque::from(machine.on(event));
        while let Some(effect) = effects.pop_front() {
            match effect {
                Effect::Stop => brain = None,
                Effect::Report => report(machine.status()),
                Effect::Start(launch) => {
                    let result = host.start(&launch, cancel).map(|(started, ready)| {
                        brain = Some(started);
                        ready
                    });
                    effects.extend(machine.on(Event::Started(result)));
                }
            }
        }
        if quit {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;
    use crate::voice::Voice;
    use freefall_client_core::disclosure::Speech;
    use std::sync::mpsc;

    fn made_up(word: &str) -> Secret {
        Secret::new([word, "made", "up"].join("-")).unwrap()
    }

    fn with(planner: &str) -> Launch {
        let s = Settings {
            provider: Some(planner.into()),
            ..Settings::default()
        };
        launch(&s, &Fake::default(), PathBuf::from("folder")).unwrap()
    }

    fn cleared(planner: &str) -> Cleared {
        Cleared::for_tests(with(planner))
    }

    fn ready(port: u16) -> Ready {
        Ready {
            url: format!("ws://127.0.0.1:{port}"),
            owner_token: Some(made_up("token")),
            notes: vec![],
        }
    }

    /// A machine whose brain runs `planner`.
    fn running(planner: &str) -> Machine {
        let mut m = Machine::default();
        m.on(Event::Want(cleared(planner)));
        m.on(Event::Started(Ok(ready(8765))));
        m
    }

    fn started(planner: &str) -> [Effect; 2] {
        [Effect::Report, Effect::Start(with(planner))]
    }

    #[test]
    fn the_launch_holds_what_was_named_and_the_keys_for_it() {
        let store = Fake::default();
        for name in ["CLAUDE_API_KEY", "GOOGLE_API_KEY", "GEMINI_API_KEY", "OPENAI_API_KEY"] {
            store.save(name, &made_up(name)).unwrap();
        }
        let mut s = Settings::default();
        assert!(launch(&s, &store, "f".into()).unwrap_err().contains("Pick a model"));
        s.provider = Some("anthropic:a-model".into());
        let l = launch(&s, &store, "f".into()).unwrap();
        assert_eq!(
            (l.decider.clone(), l.stt.clone()),
            (None, None),
            "the defaults are not named"
        );
        assert_eq!(l.keys.keys().collect::<Vec<_>>(), ["CLAUDE_API_KEY"]);
        assert_eq!(l.recipients(), ["Anthropic"]);
        // Anthropic checks as well: one key, and nobody new.
        s.decider = "structured:anthropic:claude-haiku-5-5".into();
        let l = launch(&s, &store, "f".into()).unwrap();
        assert_eq!(l.decider.as_deref(), Some("structured:anthropic:claude-haiku-5-5"));
        assert_eq!(l.keys.keys().collect::<Vec<_>>(), ["CLAUDE_API_KEY"]);
        assert_eq!(l.recipients(), ["Anthropic"]);
        s.decider = "gemini-decision:a-check".into();
        s.voice = Voice {
            on: true,
            stt: "openai:a-voice".into(),
            agreed: None,
        };
        assert_eq!(
            launch(&s, &store, "f".into()).unwrap().stt,
            None,
            "no yes to the microphone"
        );
        s.voice.agreed = Some(Speech::To("OpenAI".into()));
        let l = launch(&s, &store, "f".into()).unwrap();
        assert_eq!(
            l.keys.keys().collect::<Vec<_>>(),
            ["CLAUDE_API_KEY", "GEMINI_API_KEY", "OPENAI_API_KEY"],
            "the first saved name of each"
        );
        for none in ["none", "fake:yes", "local", " Heuristic"] {
            s.decider = none.into();
            assert_eq!(
                launch(&s, &store, "f".into()).unwrap().decider,
                None,
                "{none}: the check here"
            );
        }
    }

    #[test]
    fn a_changed_brain_restarts_and_a_changed_session_reconnects() {
        let old = Setup {
            launch: with("ollama:a"),
            own_brain: true,
            mode: Mode::DryRun,
            capture: Capture::Screen,
            private_app: None,
            display: Display::Auto,
            confirm: (true, 3),
            hide_password_managers: false,
            draw: true,
            drive: true,
        };
        let after = |f: &dyn Fn(&mut Setup)| {
            let mut new = old.clone();
            f(&mut new);
            change(&old, &new, true)
        };
        assert_eq!(after(&|_| ()), Change::Nothing);
        assert_eq!(
            after(&|s| s.private_app = Some("calc".into())),
            Change::Nothing,
            "not shared"
        );
        assert_eq!(after(&|s| s.mode = Mode::Guide), Change::Reconnect);
        assert_eq!(after(&|s| s.capture = Capture::App), Change::Reconnect);
        assert_eq!(after(&|s| s.display = Display::Path("other".into())), Change::Reconnect);
        assert_eq!(after(&|s| s.confirm = (false, 3)), Change::Reconnect);
        assert_eq!(after(&|s| s.confirm = (true, 4)), Change::Reconnect);
        assert_eq!(after(&|s| s.draw = false), Change::Reconnect);
        assert_eq!(
            after(&|s| s.drive = false),
            Change::Reconnect,
            "the consent is taken back"
        );
        assert_eq!(after(&|s| s.hide_password_managers = true), Change::Reconnect);
        assert_eq!(after(&|s| s.own_brain = false), Change::Ask, "never the one that runs");
        let restart = |s: &mut Setup| {
            s.mode = Mode::Guide;
            s.launch = with("ollama:b");
        };
        assert_eq!(after(&restart), Change::Restart);
        let key = |s: &mut Setup| {
            s.launch = with("openai:a");
            s.launch.keys.insert("OPENAI_API_KEY".into(), made_up("new"));
        };
        assert_eq!(after(&key), Change::Restart);
        let mut other_key = old.clone();
        other_key.launch.keys.insert("OPENAI_API_KEY".into(), made_up("unused"));
        assert_eq!(
            change(&old, &other_key, true),
            Change::Nothing,
            "a key this model does not use"
        );
        let mut address = old.clone();
        address
            .launch
            .base_urls
            .insert("ollama".into(), "https://box.example/v1".into());
        assert_eq!(change(&old, &address, true), Change::Restart);
        assert_eq!(change(&old, &address, false), Change::Ask);
        assert_eq!(change(&old, &old, false), Change::Ask, "a yes taken back");
    }

    #[test]
    fn it_starts_when_a_session_is_wanted_and_only_then() {
        let mut m = Machine::default();
        assert_eq!(m.on(Event::Changed(cleared("ollama:a"))), []);
        assert_eq!(m.on(Event::Retry), []);
        assert_eq!(m.status(), Status::Off);
        assert_eq!(m.on(Event::Want(cleared("ollama:a"))), started("ollama:a"));
        assert_eq!(m.status(), Status::Starting);
        assert_eq!(m.on(Event::Started(Ok(ready(8765)))), [Effect::Report]);
        assert_eq!(
            m.on(Event::Want(cleared("ollama:a"))),
            [Effect::Report],
            "it runs already"
        );
        assert_eq!(m.status(), Status::Ready(ready(8765)));
        assert_eq!(m.on(Event::Quit), [Effect::Stop]);
        assert_eq!(m.on(Event::Quit), []);
    }

    #[test]
    fn a_new_model_stops_the_old_brain_before_the_new_one_starts() {
        for event in [Event::Changed(cleared("ollama:b")), Event::Want(cleared("ollama:b"))] {
            let mut m = running("ollama:a");
            let effects = m.on(event);
            assert_eq!(effects[0], Effect::Stop);
            assert_eq!(effects[1..], started("ollama:b"));
        }
        assert_eq!(running("ollama:a").on(Event::Changed(cleared("ollama:a"))), []);
    }

    #[test]
    fn a_yes_that_no_longer_covers_the_brain_stops_it_for_good() {
        let mut m = running("ollama:a");
        assert_eq!(m.on(Event::Revoked), [Effect::Stop, Effect::Report]);
        assert_eq!(m.status(), Status::Off);
        assert_eq!(m.on(Event::Retry), []);
        assert_eq!(m.on(Event::Exited("late".into())), []);
    }

    #[test]
    fn one_crash_is_repaired_and_the_next_is_shown_with_retry() {
        let mut m = running("ollama:a");
        assert_eq!(m.on(Event::Exited("boom".into())), started("ollama:a"));
        m.on(Event::Started(Ok(ready(8765))));
        assert_eq!(m.on(Event::Exited("boom again".into())), [Effect::Report]);
        assert_eq!(m.status(), Status::Problem("boom again".into()));
        assert_eq!(
            m.on(Event::Want(cleared("ollama:a"))),
            [Effect::Report],
            "Retry is the way"
        );
        assert_eq!(m.on(Event::Retry), started("ollama:a"));
        m.on(Event::Started(Ok(ready(8765))));
        assert_eq!(
            m.on(Event::Exited("boom".into())),
            started("ollama:a"),
            "counted afresh"
        );
    }

    #[test]
    fn a_brain_that_does_not_start_is_not_tried_again_by_itself() {
        let mut m = Machine::default();
        m.on(Event::Want(cleared("ollama:a")));
        assert_eq!(m.on(Event::Started(Err("no python".into()))), [Effect::Report]);
        assert_eq!(m.status(), Status::Problem("no python".into()));
        assert_eq!(m.on(Event::Exited("late".into())), []);
        // Other settings may be the cure.
        assert_eq!(m.on(Event::Changed(cleared("ollama:b"))), [Effect::Report]);
        assert_eq!(m.status(), Status::Off);
        assert_eq!(m.on(Event::Want(cleared("ollama:b"))), started("ollama:b"));
    }

    #[test]
    fn someone_elses_brain_has_no_token_and_ours_goes_away_for_it() {
        let mut m = running("ollama:a");
        assert_eq!(m.on(Event::WantTheirs), [Effect::Stop, Effect::Report]);
        let Status::Ready(r) = m.status() else { panic!() };
        assert_eq!((r.owner_token, r.url), (None, "ws://127.0.0.1:8765/v1/session".into()));
        assert!(r.notes[0].contains("did not start"), "{:?}", r.notes);
        assert_eq!(m.on(Event::Exited("not ours".into())), []);
        assert_eq!(m.on(Event::Want(cleared("ollama:a"))), started("ollama:a"));
    }

    #[test]
    fn the_brains_notes_are_in_this_apps_words() {
        assert_eq!(
            in_our_words("note: model x uses A_KEY, from Freefall.app (Keychain)"),
            "model x uses A_KEY, from Parachute (Credential Manager)"
        );
    }

    /// A host whose brains end when told to; it says what happened, in order.
    struct Script {
        said: mpsc::Sender<String>,
        ends: Arc<Mutex<Vec<&'static str>>>,
        waits: bool,
    }
    struct Actor(mpsc::Sender<String>, Arc<Mutex<Vec<&'static str>>>);

    impl Running for Actor {
        fn exited(&mut self) -> Option<String> {
            self.1.lock().unwrap().pop().map(str::to_string)
        }
    }
    impl Drop for Actor {
        fn drop(&mut self) {
            let _ = self.0.send("gone".into());
        }
    }
    impl Host for Script {
        type Brain = Actor;
        fn start(&mut self, l: &Launch, cancel: &AtomicBool) -> Result<(Actor, Ready), String> {
            self.said.send(format!("start {}", l.planner)).unwrap();
            while self.waits && !cancel.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.waits {
                return Err("cancelled".into());
            }
            Ok((Actor(self.said.clone(), self.ends.clone()), ready(8765)))
        }
    }

    #[test]
    fn the_thread_does_it_in_order_and_quits_during_a_start() {
        let (said, heard) = mpsc::channel();
        let ends = Arc::new(Mutex::new(Vec::new()));
        let next = |want: &str| {
            assert_eq!(heard.recv_timeout(Duration::from_secs(5)).unwrap(), want);
        };
        let script = |waits| Script {
            said: said.clone(),
            ends: ends.clone(),
            waits,
        };
        let (tell, reports) = mpsc::channel();
        let s = Supervisor::spawn(script(false), move |status| tell.send(status).unwrap());
        s.send(Event::For(7));
        s.send(Event::Want(cleared("ollama:a")));
        next("start ollama:a");
        for want in [Status::For(7), Status::Starting, Status::Ready(ready(8765))] {
            assert_eq!(reports.recv_timeout(Duration::from_secs(5)).unwrap(), want);
        }
        s.send(Event::Changed(cleared("ollama:b")));
        next("gone");
        next("start ollama:b");
        ends.lock().unwrap().push("boom");
        next("gone");
        next("start ollama:b");
        assert!(s.quit(Duration::from_secs(5)));
        next("gone");

        let s = Supervisor::spawn(script(true), |_| ());
        s.send(Event::Want(cleared("ollama:c")));
        next("start ollama:c");
        assert!(s.quit(Duration::from_secs(5)), "a start under way is given up");
    }
}
