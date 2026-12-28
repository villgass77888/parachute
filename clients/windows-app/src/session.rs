//! The session thread: it opens a session for the first request, keeps it for
//! the next ones, and closes it after a stop, a change or two quiet minutes
//! (plan, "A session's life"). It only tells the window side what happened
//! and never waits for it.
//!
//! The thread is made once. What it connects to is a [`Connect`], so the rules
//! here run on any OS; the real one is `win::engine::Real`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use freefall_client_core::ClientConfig;
use freefall_client_core::confirm::{self, End};
use freefall_client_core::consent::Request;
use freefall_client_core::disclosure::{Goes, Speech};
use freefall_client_core::driver::{self, Command, Driver, OpenError};
use freefall_client_core::memory::learn::Step;
use freefall_client_core::privacy::CaptureScope;
use freefall_client_core::protocol::Mode;
use freefall_client_core::safety::ConfirmPolicy;
use freefall_client_core::transport::Transport;
use freefall_client_core::voice::Recording;
use freefall_windows::CLIENT_NAME;
use freefall_windows::brain::Launch;

use crate::pill::{How, Question};
use crate::screens::Shared;
use crate::settings::{Capture, Settings};
use crate::shell::mode_name;
use crate::supervisor::{Ready, Status};

/// A session with no task closes after this long.
pub const IDLE: Duration = Duration::from_secs(120);
/// How long one look at the brain waits, and so how late a message from the
/// window side is seen. Far below `driver::MAX_STEP_GAP`.
const TURN: Duration = Duration::from_millis(50);

/// Said when the session thread is gone.
pub const DIED: &str = "Casper had an internal error and cannot run requests any more. \
     Everything was stopped. Quit Casper and start it again.";
/// Said when a request runs with the demo model in a mode that would act.
pub const DEMO: &str = "The demo model only shows what it would do. Pick a real model in Settings to let it act.";
const NO_DRIVE_CONSENT: &str = "Drive needs your consent first. Choose Settings, then Safety.";
const NO_DRIVE_BRAIN: &str =
    "Drive works only with the brain that Casper starts itself. Choose Settings, then General.";
/// Said when the brain does not report the company the user agreed to.
const ELSEWHERE: &str = "Casper's brain would not send your voice where you agreed, so nothing you said was sent. \
     Choose Settings, then Voice.";
const BRAIN_ENDED: &str = "Casper's brain stopped while it worked on this. Ask again.";

/// What a session may see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// One whole screen.
    Screen(Shared),
    /// Only the windows of this app.
    App(String),
}

/// What a session is opened with. Another plan needs another session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub mode: Mode,
    pub scope: Scope,
    /// The user lets Casper use the mouse and keyboard ([`Mode::Drive`]).
    pub drive_consent: bool,
    pub hide_password_managers: bool,
    /// Off: the brain asks less. What it still asks is shown.
    pub confirm_risky: bool,
    /// How long a question waits for its answer.
    pub confirm_wait: Duration,
    /// Off: nothing is shown on the screen, and the brain is not told it could.
    pub draw: bool,
}

/// The whole screen is shared, and Drive is allowed for one app.
const NO_DRIVE_SCREEN: &str = "Drive works in one app only. Choose Settings, then Sharing, and pick the app. Or allow \
                               the whole screen under Safety.";

/// Why Drive is not offered with these settings. None: it is.
pub fn no_drive(s: &Settings) -> Option<&'static str> {
    if !s.drive_consent {
        Some(NO_DRIVE_CONSENT)
    } else if !s.auto_start_brain {
        Some(NO_DRIVE_BRAIN)
    } else {
        None
    }
}

/// Said when Drive was chosen and is not offered: nothing acts instead.
pub fn dry_run_instead(why: &str) -> String {
    format!("{why} Dry-run is used instead.")
}

/// The last look before a session opens: consent, and a brain that has to
/// prove it is the one this app started.
fn may_drive(plan: &Plan, ready: &Ready) -> bool {
    plan.mode == Mode::Drive && plan.drive_consent && ready.owner_token.is_some()
}

/// The plan of these settings, and what the user should know about it. An
/// error is a sentence for the user: nothing is opened then. `screen` is the
/// one to share when a full screen is.
pub fn plan(s: &Settings, screen: &Shared) -> Result<(Plan, Option<&'static str>), String> {
    if s.mode == Mode::Drive
        && let Some(why) = no_drive(s)
    {
        return Err(why.into());
    }
    let vendor = s.provider.as_deref().and_then(|p| p.split(':').next());
    let demo = vendor.is_some_and(|v| v.trim().eq_ignore_ascii_case("fake"));
    let app = s.private_app.clone().filter(|_| s.capture == Capture::App);
    // The whole screen has a consent of its own.
    let on_screen = s.capture == Capture::Screen && s.drive_consent && s.drive_screen_consent;
    let mode = match s.mode {
        // A model that reads its answers from a list must never act.
        Mode::Background | Mode::Drive if demo => Mode::DryRun,
        Mode::Drive if app.is_none() && on_screen => Mode::Drive,
        Mode::Drive if app.is_none() && s.capture == Capture::Screen => return Err(NO_DRIVE_SCREEN.into()),
        Mode::Background | Mode::Drive if app.is_none() => {
            return Err(format!(
                "{} works in one app only. Choose Settings, then Sharing, and pick the app.",
                mode_name(s.mode)
            ));
        }
        mode => mode,
    };
    let scope = match (s.capture, app) {
        (Capture::App, Some(app)) => Scope::App(app),
        // Never the whole screen instead.
        (Capture::App, None) => {
            return Err("Only one app is to be shared, but none is picked. Choose Settings, then Sharing.".into());
        }
        (Capture::Screen, _) => Scope::Screen(screen.clone()),
    };
    let plan = Plan {
        mode,
        scope,
        drive_consent: s.drive_consent && (on_screen || matches!(s.capture, Capture::App)),
        hide_password_managers: s.hide_password_managers,
        confirm_risky: s.confirm_risky,
        confirm_wait: Duration::from_secs(s.confirm_wait_s),
        draw: s.draw,
    };
    Ok((plan, (mode != s.mode).then_some(DEMO)))
}

/// What is shared and how to stop, for the user.
pub fn sharing(plan: &Plan) -> String {
    let what = match &plan.scope {
        Scope::Screen(screen) => format!("Casper sees {} while a task runs.", screen.name),
        Scope::App(name) => format!("Casper sees only the windows of {name} while a task runs."),
    };
    format!("{what} Windows draws a colored border around it. Press Esc twice to stop.")
}

/// The core's settings for a session. `scope` is `plan.scope`, found on screen.
pub fn config(plan: &Plan, scope: CaptureScope, ready: &Ready) -> ClientConfig {
    ClientConfig {
        mode: plan.mode,
        scope,
        drive_consent: may_drive(plan, ready),
        // Always: no setting turns a question into an answer.
        confirm: ConfirmPolicy::Ask,
        confirm_wait: plan.confirm_wait,
        confirmations: plan.confirm_risky,
        owner_token: ready.owner_token.as_ref().map(|t| t.expose().to_string()),
        hide_password_managers: plan.hide_password_managers,
        follow_target_display: true,
        ..ClientConfig::new(CLIENT_NAME)
    }
}

/// What the user asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Text(String),
    /// As they said it, and where they agreed that their voice goes.
    Speech(Arc<Recording>, Speech),
}

/// One request.
#[derive(Debug, Clone)]
pub struct Job {
    /// Higher than every one before.
    pub run: u64,
    pub what: What,
    pub plan: Plan,
    /// What the brain runs with, without its keys: to name who receives data.
    pub names: Launch,
    pub memory: Memo,
}

/// The part of the user's memory that goes with a request, and where they
/// agreed that it goes. Empty: none, and the brain forgets what it had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memo {
    pub text: String,
    pub to: Goes,
}

impl Default for Memo {
    fn default() -> Self {
        Memo {
            text: String::new(),
            to: Goes::Off,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Ask(Box<Job>),
    /// Said while request `run` runs: only a word that stops it counts.
    Speak {
        run: u64,
        what: Arc<Recording>,
        to: Speech,
    },
    /// From the supervisor.
    Brain(Status),
    /// The answer to question `id`, and where it came from.
    Answer {
        id: String,
        approve: bool,
        how: How,
    },
    /// The pointer is over the question, or no longer: the countdown waits.
    Hold(bool),
    /// Take every drawing off the screen.
    ClearDrawings,
    /// Draw nothing until it is off again, in the next sessions too.
    PauseDrawing(bool),
    /// Close the session, if one is open.
    End,
    Quit,
}

/// What happened to a request. The last four are its end.
#[derive(Debug, Clone, PartialEq)]
pub enum Report {
    /// The brain is starting.
    Starting,
    /// The user should know this.
    Note(String),
    /// Everyone who receives data; empty: no one outside this computer.
    Recipients(Vec<String>),
    /// What is shared and how to stop.
    Sharing(String),
    /// What the brain is doing, in a word.
    Status(String),
    Said(String),
    /// What the brain made of the user's words.
    Heard(String),
    /// Show this and send back [`Msg::Answer`]. Silence is a no.
    Question(Question),
    /// The question is over.
    Answered {
        id: String,
        approved: bool,
        end: confirm::End,
    },
    /// A step was done, or was not: why.
    Step(Result<(), String>),
    /// What that step was, without any text of it, for the user's memory.
    Did(Step),
    /// Someone is still to be accepted. Nothing was sent.
    NeedsConsent(Request),
    Done,
    Stopped,
    Failed(Failure),
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub why: String,
    pub what: Broke,
}

/// What has to be mended. Whatever this app does not know is [`Broke::Other`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Broke {
    /// The company did not accept the key.
    Key,
    /// It has no such model.
    Model,
    #[default]
    Other,
}

impl Failure {
    /// `word`: the brain's for what failed (`failure_kind` in `providers/base.py`).
    fn told(why: String, word: Option<&str>) -> Failure {
        let what = match word {
            Some("key_refused") => Broke::Key,
            Some("model_unknown") => Broke::Model,
            _ => Broke::Other,
        };
        Failure { why, what }
    }
}

impl<T: Into<String>> From<T> for Failure {
    fn from(why: T) -> Failure {
        Failure {
            why: why.into(),
            what: Broke::Other,
        }
    }
}

/// The brain's `error` events that end no task: about something said while one
/// runs, and the second word about one that has its own.
const BESIDE: [&str; 5] = ["audio", "audio_empty", "audio_busy", "missing_key", "insert"];

impl Report {
    pub fn is_the_end(&self) -> bool {
        matches!(
            self,
            Report::NeedsConsent(_) | Report::Done | Report::Stopped | Report::Failed(_)
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    Run(u64, Report),
    /// The thread is gone: why.
    Died(String),
}

#[derive(Default)]
struct Stops {
    /// The newest request.
    newest: u64,
    /// Every request up to this one is stopped.
    upto: u64,
    /// The open session's stop flag.
    flag: Option<Arc<AtomicBool>>,
}

/// Stops requests from any thread: at once, without waiting for the session
/// thread, and also one whose session is still being opened.
#[derive(Default)]
pub struct Stopper(Mutex<Stops>);

impl Stopper {
    fn lock(&self) -> MutexGuard<'_, Stops> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn stop(&self, run: u64) {
        let mut s = self.lock();
        s.upto = s.upto.max(run);
        if let Some(flag) = &s.flag {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Everything asked for so far.
    pub fn stop_all(&self) {
        let newest = self.lock().newest;
        self.stop(newest);
    }

    fn asked(&self, run: u64) {
        let mut s = self.lock();
        s.newest = s.newest.max(run);
    }

    fn stopped(&self, run: u64) -> bool {
        self.lock().upto >= run
    }

    fn watch(&self, flag: Option<Arc<AtomicBool>>) {
        self.lock().flag = flag;
    }
}

/// Opens sessions.
pub trait Connect {
    type Link: Transport;
    /// A session with this brain, or why not. It sends no frame and no text,
    /// and asks no one.
    fn connect(&mut self, job: &Job, ready: &Ready) -> Result<(Driver<Self::Link>, Vec<driver::Event>), OpenError>;
}

struct Live<T: Transport> {
    driver: Driver<T>,
    flag: Arc<AtomicBool>,
    plan: Plan,
    ready: Ready,
    /// Who and what, said again for each request.
    intro: Vec<Report>,
    /// The request that runs.
    run: Option<u64>,
    /// It was spoken, and the user has not read yet what was heard.
    unread: bool,
    /// Why the brain did not take it.
    refused: Option<String>,
    /// What went wrong last; its task may still be done.
    broke: Option<Failure>,
    /// Why a task of the running request ended without being done.
    failed: Option<Failure>,
    /// The user said no, or nothing, to the last question.
    declined: bool,
    /// That is what ended a task.
    ended_by_no: bool,
    /// What this session's brain has of the user's memory.
    memory: String,
    quiet_since: Instant,
}

/// The rules, without a thread.
pub struct Worker<C: Connect> {
    connect: C,
    stops: Arc<Stopper>,
    tell: Box<dyn Fn(Told)>,
    /// Never holds typed text: the core writes its length instead.
    log: Box<dyn Fn(&str)>,
    idle: Duration,
    /// The request the supervisor's words are about, and its brain.
    brain: (u64, Option<Ready>),
    /// The brain whose notes the user has read. One brain says them once.
    noted: Option<Ready>,
    waiting: Option<Job>,
    live: Option<Live<C::Link>>,
    /// The user turned drawing off for now.
    paused: bool,
}

impl<C: Connect> Worker<C> {
    pub fn new(connect: C, stops: Arc<Stopper>, tell: Box<dyn Fn(Told)>, log: Box<dyn Fn(&str)>) -> Self {
        Worker {
            connect,
            stops,
            tell,
            log,
            idle: IDLE,
            brain: (0, None),
            noted: None,
            waiting: None,
            live: None,
            paused: false,
        }
    }

    fn say(&self, run: u64, report: Report) {
        (self.tell)(Told::Run(run, report));
    }

    /// The request that waits for its brain, when `self.brain` is about it.
    fn waits_for_brain(&self) -> Option<u64> {
        self.waiting.as_ref().map(|j| j.run).filter(|run| *run == self.brain.0)
    }

    pub fn on(&mut self, msg: Msg) {
        match msg {
            Msg::Ask(job) => {
                if let Some(old) = self.waiting.replace(*job) {
                    self.say(old.run, Report::Stopped);
                }
            }
            Msg::Speak { run, what, to } => self.speak(run, what, to),
            Msg::End => self.end("The session was closed."),
            Msg::Answer { id, approve, how } => {
                let word = if approve { "yes" } else { "no" };
                (self.log)(&format!("answered {word}: {}", how.words()));
                self.command(Command::AnswerConfirm { id, approve });
            }
            Msg::Hold(on) => self.command(Command::HoldConfirm(on)),
            Msg::ClearDrawings => self.command(Command::ClearDrawings),
            Msg::PauseDrawing(on) => {
                self.paused = on;
                self.command(Command::PauseDrawing(on));
            }
            Msg::Quit => {
                self.waiting = None;
                self.end("Casper is closing.");
            }
            Msg::Brain(Status::For(run)) => self.brain = (run, None),
            Msg::Brain(Status::Starting) => {
                self.brain.1 = None;
                self.end(BRAIN_ENDED);
                if let Some(run) = self.waits_for_brain() {
                    self.say(run, Report::Starting);
                }
            }
            Msg::Brain(Status::Ready(ready)) => {
                if self.live.as_ref().is_some_and(|l| l.ready != ready) {
                    self.end(BRAIN_ENDED);
                }
                if let Some(run) = self.waits_for_brain()
                    && self.noted.as_ref() != Some(&ready)
                {
                    for note in &ready.notes {
                        self.say(run, Report::Note(note.clone()));
                    }
                    self.noted = Some(ready.clone());
                }
                self.brain.1 = Some(ready);
            }
            Msg::Brain(Status::Problem(why)) => self.no_brain(why),
            Msg::Brain(Status::Off) => self.no_brain("Casper's brain was stopped. Ask again.".into()),
        }
    }

    /// One that a session which is over does not need: its question is a no.
    fn command(&mut self, command: Command) {
        if let Some(live) = &mut self.live
            && let Ok(events) = live.driver.send(command)
        {
            self.hear(events);
        }
    }

    fn speak(&mut self, run: u64, what: Arc<Recording>, to: Speech) {
        let not_heard = |why: &str| Report::Note(format!("What you said was not heard: {why}."));
        let Some(live) = self.live.as_mut().filter(|l| l.run == Some(run)) else {
            return self.say(run, not_heard("the task was not running yet"));
        };
        match live.driver.send(Command::Speech { what, to }) {
            Ok(events) => self.hear(events),
            Err(why) => self.say(run, not_heard(&why)),
        }
    }

    fn no_brain(&mut self, why: String) {
        self.brain.1 = None;
        self.end(&why);
        if let Some(run) = self.waits_for_brain() {
            self.waiting = None;
            self.say(run, Report::Failed(why.into()));
        }
    }

    /// One turn: the open session first, then a request that waits.
    pub fn turn(&mut self, wait: Duration) {
        if let Some(live) = &mut self.live {
            match live.driver.step(wait) {
                Ok(events) => self.hear(events),
                Err(why) => self.lost(why),
            }
        }
        if self
            .live
            .as_ref()
            .is_some_and(|l| l.run.is_none() && l.quiet_since.elapsed() >= self.idle)
        {
            self.end("");
        }
        if let Some(run) = self.waiting.as_ref().map(|j| j.run).filter(|r| self.stops.stopped(*r)) {
            self.waiting = None;
            self.say(run, Report::Stopped);
        }
        // A request that was stopped may still be on its way out.
        if self.live.as_ref().is_some_and(|l| l.run.is_some()) || self.waits_for_brain().is_none() {
            return;
        }
        if let Some(ready) = self.brain.1.clone()
            && let Some(job) = self.waiting.take()
        {
            self.begin(job, ready);
        }
    }

    fn begin(&mut self, job: Job, ready: Ready) {
        if job.plan.mode == Mode::Drive && !may_drive(&job.plan, &ready) {
            self.end("");
            let why = if job.plan.drive_consent {
                NO_DRIVE_BRAIN
            } else {
                NO_DRIVE_CONSENT
            };
            return self.say(job.run, Report::Failed(why.into()));
        }
        if self
            .live
            .as_ref()
            .is_some_and(|l| l.plan != job.plan || l.ready != ready || l.flag.load(Ordering::SeqCst))
        {
            self.end("");
        }
        let mut intro = Vec::new();
        match &mut self.live {
            Some(live) => {
                live.run = Some(job.run);
                // What failed while nothing was asked for is not about this one.
                (live.broke, live.failed) = (None, None);
                (live.declined, live.ended_by_no) = (false, false);
                intro = live.intro.clone();
            }
            None => match self.connect.connect(&job, &ready) {
                Ok((driver, events)) => {
                    let flag = driver.stop_flag();
                    self.stops.watch(Some(flag.clone()));
                    self.live = Some(Live {
                        driver,
                        flag,
                        plan: job.plan,
                        ready,
                        intro,
                        run: Some(job.run),
                        unread: false,
                        refused: None,
                        broke: None,
                        failed: None,
                        declined: false,
                        ended_by_no: false,
                        memory: String::new(),
                        quiet_since: Instant::now(),
                    });
                    intro = Vec::new();
                    self.hear(events);
                    if self.paused {
                        self.command(Command::PauseDrawing(true));
                    }
                }
                Err(OpenError::NeedsConsent(request)) => return self.say(job.run, Report::NeedsConsent(request)),
                Err(OpenError::Failed(why)) => return self.say(job.run, Report::Failed(why.into())),
            },
        }
        for report in intro {
            self.say(job.run, report);
        }
        // Stopped while the session was being opened: nothing goes out.
        if self.stops.stopped(job.run) {
            self.end("");
            return;
        }
        self.remember(job.run, job.memory);
        let Some(live) = &mut self.live else { return };
        let command = match job.what {
            What::Text(text) => Command::Ask(text),
            // The brain's own word, before anything goes out.
            What::Speech(_, to) if *live.driver.speech() != to => {
                return self.over(Report::Failed(ELSEWHERE.into()));
            }
            What::Speech(what, to) => Command::Speech { what, to },
        };
        live.unread = matches!(command, Command::Speech { .. });
        match live.driver.send(command) {
            Ok(events) => self.hear(events),
            Err(why) => self.over(Report::Failed(why.into())),
        }
    }

    /// The brain gets it once in a session, and again when it is another.
    fn remember(&mut self, run: u64, memo: Memo) {
        let Some(live) = self.live.as_mut().filter(|l| l.memory != memo.text) else {
            return;
        };
        // Whatever comes of this: the old one does not count for this request.
        let mut send = |text: String, to| live.driver.send(Command::Memory { text, to });
        let sent = match send(memo.text.clone(), memo.to) {
            Ok(events) => {
                live.memory = memo.text;
                Ok(events)
            }
            Err(why) if live.memory.is_empty() => Err(why),
            Err(why) => {
                let forgot = send(String::new(), Goes::Off);
                live.memory.clear();
                forgot.and(Err(why))
            }
        };
        match sent {
            Ok(events) => self.hear(events),
            Err(why) => self.say(run, Report::Note(format!("Nothing from your memory was sent: {why}."))),
        }
    }

    /// The running request ends with `report`; the session stays.
    fn over(&mut self, report: Report) {
        if let Some(live) = &mut self.live {
            live.quiet_since = Instant::now();
            let refused = live.refused.take();
            (live.broke, live.failed) = (None, None);
            (live.declined, live.ended_by_no) = (false, false);
            if let Some(run) = live.run.take() {
                self.say(run, refused.map_or(report, |why| Report::Failed(why.into())));
            }
        }
    }

    /// The connection is gone.
    fn lost(&mut self, why: String) {
        (self.log)(&format!("session: {why}"));
        let why = format!("The connection to Casper's brain ended: {why}");
        self.over(Report::Failed(why.into()));
        self.live = None;
        self.stops.watch(None);
    }

    /// A task is over. What went wrong before that was its end, or, when it is
    /// done all the same, only something to know.
    fn task_over(&mut self, stopped: bool) {
        let Some(live) = &mut self.live else { return };
        let Some(broke) = live.broke.take() else { return };
        if stopped && live.failed.is_none() {
            live.failed = Some(broke);
        } else if let Some(run) = live.run {
            self.say(run, Report::Note(broke.why));
        }
    }

    fn hear(&mut self, events: Vec<driver::Event>) {
        use driver::Event as E;
        for event in events {
            if let E::Task { state, .. } = &event
                && matches!(state.as_str(), "done" | "stopped")
            {
                self.task_over(state == "stopped");
            }
            let report = match event {
                E::Log(line) => {
                    (self.log)(&line);
                    continue;
                }
                E::Released(what) => {
                    (self.log)(&format!("released: {}", what.join(", ")));
                    continue;
                }
                E::Refused { message, .. } => {
                    if let Some(live) = &mut self.live {
                        live.refused = Some(message);
                    }
                    continue;
                }
                // A request with a failed task in it never counts as done.
                E::Idle => {
                    self.task_over(true);
                    let failed = self.live.as_mut().and_then(|live| live.failed.take());
                    let by_no = self.live.as_ref().is_some_and(|live| live.ended_by_no);
                    self.over(match failed {
                        Some(failed) => Report::Failed(failed),
                        None if by_no => Report::Stopped,
                        None => Report::Done,
                    });
                    continue;
                }
                E::Stopped => {
                    self.over(Report::Stopped);
                    self.end("");
                    return;
                }
                E::Closed(Err(why)) => {
                    self.lost(why);
                    return;
                }
                // Tasks come and go inside one request; `Idle` is its end.
                E::Task { title, by_user, .. } => match &mut self.live {
                    // Words of a model are not what the user said.
                    Some(live) if live.unread && by_user && !title.trim().is_empty() => {
                        live.unread = false;
                        Report::Heard(title)
                    }
                    _ => continue,
                },
                E::Closed(Ok(())) | E::Created(_) => continue,
                E::Confirm(confirm::Event::Asked { id, summary, wait }) => {
                    Report::Question(Question { id, summary, wait })
                }
                E::Confirm(confirm::Event::Closed { id, approved, end }) => {
                    if let Some(live) = &mut self.live {
                        let by_user = matches!(end, End::Answered | End::TimedOut | End::Escape);
                        live.declined = !approved && by_user;
                    }
                    Report::Answered { id, approved, end }
                }
                E::Recipients(names) => Report::Recipients(names),
                E::Sharing(what) => Report::Sharing(what),
                E::Label(label) => Report::Status(label),
                // What a drawing says beside the screen is read here too.
                E::Said(text) | E::Pointed(text) => Report::Said(text),
                E::Result(r) => Report::Step(match r.ok {
                    true => Ok(()),
                    false => Err(r.error.unwrap_or_default()),
                }),
                E::Did(step) => Report::Did(step),
                E::BrainError { code, message, .. } if BESIDE.contains(&code.as_str()) => Report::Note(message),
                E::BrainError { code, message, failure } => {
                    let Some(live) = &mut self.live else { return };
                    // The brain stops a task whose step was refused. A no is
                    // not a failure, and trying again would only ask again.
                    if code == "stopped" && live.declined {
                        live.ended_by_no = true;
                        continue;
                    }
                    match live.broke.replace(Failure::told(message, failure.as_deref())) {
                        Some(earlier) => Report::Note(earlier.why),
                        None => continue,
                    }
                }
            };
            let Some(live) = &mut self.live else { return };
            if matches!(report, Report::Recipients(_) | Report::Sharing(_)) {
                live.intro.push(report.clone());
            }
            if let Some(run) = live.run {
                self.say(run, report);
            }
        }
    }

    /// Close the session. A request that still runs is stopped first, so that
    /// the brain hears it; it fails with `why`, or counts as stopped.
    fn end(&mut self, why: &str) {
        let Some(live) = &mut self.live else { return };
        if live.run.is_some() {
            live.flag.store(true, Ordering::SeqCst);
            if let Ok(events) = live.driver.step(Duration::ZERO) {
                self.log_only(events);
            }
        }
        if let Some(live) = &mut self.live
            && let Ok(events) = live.driver.send(Command::Close)
        {
            self.log_only(events);
        }
        let run = self.live.take().and_then(|l| l.run);
        self.stops.watch(None);
        if let Some(run) = run {
            let by_the_user = why.is_empty() || self.stops.stopped(run);
            self.say(
                run,
                if by_the_user {
                    Report::Stopped
                } else {
                    Report::Failed(why.into())
                },
            );
        }
    }

    fn log_only(&self, events: Vec<driver::Event>) {
        for event in events {
            match event {
                driver::Event::Log(line) => (self.log)(&line),
                driver::Event::Released(what) => (self.log)(&format!("released: {}", what.join(", "))),
                _ => {}
            }
        }
    }

    /// Until [`Msg::Quit`], or until no one can send any more.
    fn serve(&mut self, inbox: &Receiver<Msg>) {
        loop {
            let msg = if self.live.is_some() {
                match inbox.try_recv() {
                    Ok(msg) => Some(msg),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Msg::Quit),
                }
            } else if self.waiting.is_some() {
                match inbox.recv_timeout(TURN) {
                    Ok(msg) => Some(msg),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => Some(Msg::Quit),
                }
            } else {
                Some(inbox.recv().unwrap_or(Msg::Quit))
            };
            // More may be waiting: then one look at the brain is enough.
            let wait = if msg.is_some() { Duration::ZERO } else { TURN };
            let quit = matches!(msg, Some(Msg::Quit));
            if let Some(msg) = msg {
                self.on(msg);
            }
            if quit {
                return;
            }
            self.turn(wait);
        }
    }
}

/// The session thread, from the window side.
pub struct Sessions {
    inbox: Sender<Msg>,
    done: Mutex<Receiver<()>>,
    stops: Arc<Stopper>,
}

impl Sessions {
    /// `make` runs on the new thread. `tell` hears everything, on that thread.
    pub fn spawn<C: Connect>(
        make: impl FnOnce() -> Result<C, String> + Send + 'static,
        tell: impl Fn(Told) + Send + Sync + 'static,
        log: impl Fn(&str) + Send + 'static,
    ) -> Sessions {
        let (inbox, messages) = channel();
        let (finished, done) = channel();
        let stops = Arc::new(Stopper::default());
        let (tell, shared) = (Arc::new(tell), stops.clone());
        std::thread::spawn(move || {
            let last = tell.clone();
            let ended = catch_unwind(AssertUnwindSafe(move || {
                let connect = make()?;
                Worker::new(connect, shared, Box::new(move |t| tell(t)), Box::new(log)).serve(&messages);
                Ok::<_, String>(())
            }));
            match ended {
                Ok(Ok(())) => {}
                Ok(Err(why)) => last(Told::Died(format!("Casper cannot run requests here: {why}"))),
                Err(_) => last(Told::Died(DIED.into())),
            }
            let _ = finished.send(());
        });
        Sessions {
            inbox,
            done: Mutex::new(done),
            stops,
        }
    }

    /// Where the supervisor's reports go.
    pub fn inbox(&self) -> Sender<Msg> {
        self.inbox.clone()
    }

    pub fn ask(&self, job: Job) {
        self.stops.asked(job.run);
        let _ = self.inbox.send(Msg::Ask(Box::new(job)));
    }

    pub fn end(&self) {
        let _ = self.inbox.send(Msg::End);
    }

    pub fn stops(&self) -> &Stopper {
        &self.stops
    }

    /// Stop everything and end the thread. False when it takes longer than `wait`.
    pub fn quit(&self, wait: Duration) -> bool {
        self.stops.stop_all();
        let _ = self.inbox.send(Msg::Quit);
        let done = self.done.lock().unwrap_or_else(PoisonError::into_inner);
        !matches!(done.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::{Stage, job};
    use freefall_client_core::fakes::Shown;
    use freefall_windows::secret::Secret;
    use serde_json::json;
    use std::cell::RefCell;
    use std::rc::Rc;

    type Heard = Rc<RefCell<Vec<(u64, Report)>>>;

    fn worker(stage: &Stage) -> (Worker<Stage>, Heard) {
        let heard = Heard::default();
        let to = heard.clone();
        let tell = Box::new(move |t: Told| match t {
            Told::Run(run, report) => to.borrow_mut().push((run, report)),
            Told::Died(why) => panic!("{why}"),
        });
        let w = Worker::new(stage.clone(), Arc::default(), tell, Box::new(|_| ()));
        (w, heard)
    }

    fn ready(port: u16) -> Ready {
        Ready {
            url: format!("ws://127.0.0.1:{port}/v1/session"),
            owner_token: None,
            notes: Vec::new(),
        }
    }

    fn ask(w: &mut Worker<Stage>, run: u64, mode: Mode) {
        w.stops.asked(run);
        w.on(Msg::Ask(Box::new(job(run, mode))));
        w.on(Msg::Brain(Status::For(run)));
    }

    /// Turn until nothing more happens.
    fn turns(w: &mut Worker<Stage>, stage: &Stage) {
        for _ in 0..12 {
            w.turn(Duration::from_millis(1));
            stage.answer();
        }
    }

    fn ends(heard: &Heard) -> Vec<(u64, Report)> {
        heard.borrow().iter().filter(|(_, r)| r.is_the_end()).cloned().collect()
    }

    /// A session about one app, with a brain that proves the app started it.
    fn drawing(w: &mut Worker<Stage>, run: u64, draw: bool) {
        let mut job = job(run, Mode::Guide);
        job.plan.scope = Scope::App("notepad".into());
        job.plan.draw = draw;
        w.stops.asked(run);
        w.on(Msg::Ask(Box::new(job)));
        w.on(Msg::Brain(Status::For(run)));
        w.on(Msg::Brain(Status::Ready(Ready {
            owner_token: Some(Secret::new("k".repeat(64)).unwrap()),
            ..ready(1)
        })));
    }

    /// One with a part of the user's memory.
    fn with_memory(w: &mut Worker<Stage>, run: u64, text: &str, to: Goes) {
        w.stops.asked(run);
        w.on(Msg::Ask(Box::new(Job {
            memory: Memo { text: text.into(), to },
            ..job(run, Mode::DryRun)
        })));
        w.on(Msg::Brain(Status::For(run)));
        w.on(Msg::Brain(Status::Ready(Ready {
            owner_token: Some(Secret::new("k".repeat(64)).unwrap()),
            ..ready(1)
        })));
    }

    #[test]
    fn the_memory_goes_before_the_request_and_only_when_it_is_another() {
        let stage = Stage::default();
        stage.provider("ollama:a-model");
        let (mut w, heard) = worker(&stage);
        let boss = "About the user:\ncall me boss";
        // Off: nothing at all, not even an empty one.
        for (run, text) in [(1, ""), (2, boss), (3, boss), (4, ""), (5, "")] {
            with_memory(&mut w, run, text, if text.is_empty() { Goes::Off } else { Goes::Here });
            turns(&mut w, &stage);
        }
        assert_eq!(ends(&heard).len(), 5, "{heard:?}");
        assert_eq!(stage.opened(), 1);
        let request = |n| format!("request {n}");
        assert_eq!(
            stage.requests(),
            [
                request(1),
                format!("(memory) {boss}"),
                request(2),
                request(3),
                "(memory) ".into(),
                request(4),
                request(5),
            ]
        );
        // A new session knows nothing.
        w.on(Msg::End);
        with_memory(&mut w, 6, boss, Goes::Here);
        turns(&mut w, &stage);
        assert_eq!(stage.requests()[7..], [format!("(memory) {boss}"), request(6)]);
    }

    #[test]
    fn a_memory_never_reaches_a_brain_that_sends_it_elsewhere() {
        for provider in ["openai:a-model", "ollama:a-model"] {
            let stage = Stage::default();
            stage.provider(provider);
            let (mut w, heard) = worker(&stage);
            with_memory(&mut w, 1, "call me boss", Goes::To("Anthropic".into()));
            turns(&mut w, &stage);
            assert_eq!(stage.requests(), ["request 1"], "{provider}");
            let note = |r: &Report| matches!(r, Report::Note(n) if n.contains("Nothing from your memory"));
            assert!(heard.borrow().iter().any(|(_, r)| note(r)), "{heard:?}");
            assert_eq!(ends(&heard), [(1, Report::Done)], "the request itself runs");
        }
    }

    fn voice() -> Speech {
        Speech::To("OpenAI".into())
    }

    /// Half a second.
    fn recording() -> Arc<Recording> {
        let mut said = Recording::default();
        said.push(&[7, 1].repeat(12_000));
        Arc::new(said)
    }

    /// A spoken request, with a brain that proves the app started it.
    fn spoken(w: &mut Worker<Stage>, run: u64, proves: bool) {
        w.stops.asked(run);
        w.on(Msg::Ask(Box::new(Job {
            what: What::Speech(recording(), voice()),
            ..job(run, Mode::DryRun)
        })));
        w.on(Msg::Brain(Status::For(run)));
        w.on(Msg::Brain(Status::Ready(Ready {
            owner_token: proves.then(|| Secret::new("k".repeat(64)).unwrap()),
            ..ready(1)
        })));
    }

    #[test]
    fn what_was_said_is_sent_read_back_and_done() {
        let stage = Stage::default();
        stage.hears("openai:a-voice");
        let (mut w, heard) = worker(&stage);
        spoken(&mut w, 1, true);
        turns(&mut w, &stage);
        assert_eq!((stage.sound(), stage.requests()), (24_000, vec!["(said)".to_string()]));
        let read = |heard: &Heard| {
            let is = |(_, r): &&(u64, Report)| *r == Report::Heard("a task".into());
            heard.borrow().iter().filter(is).count()
        };
        assert_eq!(read(&heard), 1, "once: {heard:?}");
        assert_eq!(ends(&heard), [(1, Report::Done)]);
        // Typed next, in the same session: there is nothing to read back.
        w.on(Msg::Ask(Box::new(Job {
            what: What::Text("more".into()),
            ..job(2, Mode::DryRun)
        })));
        w.on(Msg::Brain(Status::For(2)));
        w.on(Msg::Brain(Status::Ready(Ready {
            owner_token: Some(Secret::new("k".repeat(64)).unwrap()),
            ..ready(1)
        })));
        turns(&mut w, &stage);
        assert_eq!((read(&heard), stage.opened()), (1, 1));
        assert_eq!(ends(&heard).last(), Some(&(2, Report::Done)));
    }

    #[test]
    fn a_voice_never_reaches_a_brain_that_sends_it_elsewhere() {
        for (stt, proves) in [
            ("gemini:a-voice", true),
            ("off", true),
            ("whisper-local", true),
            ("openai:a-voice", false),
        ] {
            let stage = Stage::default();
            stage.hears(stt);
            let (mut w, heard) = worker(&stage);
            spoken(&mut w, 1, proves);
            turns(&mut w, &stage);
            assert_eq!((stage.sound(), stage.requests().len()), (0, 0), "{stt}");
            assert_eq!(ends(&heard), [(1, Report::Failed(ELSEWHERE.into()))], "{stt}");
            assert_eq!(stage.frames(), 0, "{stt}: not even a picture");
        }
    }

    #[test]
    fn what_is_said_during_a_task_goes_to_that_task_or_nowhere() {
        let stage = Stage::default();
        stage.hears("openai:a-voice");
        stage.hold(true);
        let (mut w, heard) = worker(&stage);
        let say = |w: &mut Worker<Stage>, run: u64| {
            w.on(Msg::Speak {
                run,
                what: recording(),
                to: voice(),
            })
        };
        let notes = |heard: &Heard| {
            let is = |(_, r): &&(u64, Report)| matches!(r, Report::Note(n) if n.contains("not heard"));
            heard.borrow().iter().filter(is).count()
        };
        w.on(Msg::Ask(Box::new(job(1, Mode::DryRun))));
        say(&mut w, 1);
        assert_eq!((notes(&heard), stage.sound()), (1, 0), "its brain is not there yet");
        spoken(&mut w, 2, true);
        turns(&mut w, &stage);
        assert_eq!(stage.sound(), 24_000);
        say(&mut w, 1);
        assert_eq!((notes(&heard), stage.sound()), (2, 24_000), "that one is over");
        stage.active();
        turns(&mut w, &stage);
        say(&mut w, 2);
        assert_eq!((notes(&heard), stage.sound()), (2, 48_000));
        assert_eq!(ends(&heard), [(1, Report::Stopped)], "it goes on");
    }

    #[test]
    fn a_stop_before_the_session_sends_no_word() {
        let stage = Stage::default();
        stage.hears("openai:a-voice");
        let (mut w, heard) = worker(&stage);
        let stops = w.stops.clone();
        stage.when_opening(move || stops.stop(1));
        spoken(&mut w, 1, true);
        turns(&mut w, &stage);
        assert_eq!((stage.sound(), ends(&heard)), (0, vec![(1, Report::Stopped)]));
    }

    #[test]
    fn a_drawing_is_shown_and_an_answer_is_said() {
        let stage = Stage::default();
        stage.hold(true);
        let (mut w, heard) = worker(&stage);
        drawing(&mut w, 1, true);
        turns(&mut w, &stage);
        stage.lines(&["box 300 200 90 40 keep", "answer \"## Do this\\n- Press **Send**\""]);
        turns(&mut w, &stage);
        let shown = stage.shown();
        assert!(matches!(&shown[..], [Shown::Item(_), Shown::Item(_)]), "{shown:?}");
        let said = Report::Said("Do this\n\u{2022} Press Send".into());
        assert!(heard.borrow().contains(&(1, said)), "{heard:?}");
        assert_eq!(stage.posted(), 0);
        // The user clears the screen: the brain hears it and the task goes on.
        w.on(Msg::ClearDrawings);
        assert_eq!(stage.shown().last(), Some(&Shown::Clear));
        assert_eq!(stage.heard_of_drawings(), ["cleared"]);
        assert!(ends(&heard).is_empty());
    }

    #[test]
    fn a_pause_holds_for_the_next_sessions_too() {
        let stage = Stage::default();
        stage.hold(true);
        let (mut w, heard) = worker(&stage);
        w.on(Msg::PauseDrawing(true));
        let refused = |heard: &Heard, run: u64| {
            let of =
                |(n, r): &(u64, Report)| *n == run && matches!(r, Report::Step(Err(e)) if e.contains("draw_paused"));
            heard.borrow().iter().any(of)
        };
        for run in [1, 2] {
            drawing(&mut w, run, true);
            turns(&mut w, &stage);
            assert_eq!(stage.opened() as u64, run);
            stage.lines(&["box 300 200 90 40 keep"]);
            turns(&mut w, &stage);
            assert!(refused(&heard, run), "{heard:?}");
            assert!(!stage.shown().iter().any(|s| matches!(s, Shown::Item(_))));
            w.on(Msg::End);
        }
        assert_eq!(stage.heard_of_drawings(), ["paused", "paused"], "each session's brain");
        drawing(&mut w, 3, true);
        turns(&mut w, &stage);
        w.on(Msg::PauseDrawing(false));
        stage.lines(&["box 300 200 90 40 keep"]);
        turns(&mut w, &stage);
        assert!(matches!(stage.shown().last(), Some(Shown::Item(_))));
        assert_eq!(stage.heard_of_drawings()[2..], ["paused", "resumed"]);
    }

    #[test]
    fn with_drawing_switched_off_nothing_is_shown_or_offered() {
        let stage = Stage::default();
        stage.hold(true);
        let (mut w, _heard) = worker(&stage);
        drawing(&mut w, 1, false);
        turns(&mut w, &stage);
        stage.lines(&["box 300 200 90 40 keep", "point 300 200 \"here\""]);
        turns(&mut w, &stage);
        w.on(Msg::ClearDrawings);
        assert!(stage.shown().is_empty() && stage.heard_of_drawings().is_empty());
        // Switched on, the next request gets a session that draws.
        w.stops.stop(1);
        turns(&mut w, &stage);
        drawing(&mut w, 2, true);
        turns(&mut w, &stage);
        assert_eq!(stage.opened(), 2);
        stage.lines(&["box 300 200 90 40 keep"]);
        turns(&mut w, &stage);
        assert_eq!(stage.shown().len(), 1);
    }

    #[test]
    fn a_question_reaches_the_user_and_only_their_yes_the_brain() {
        for (answer, sent, end) in [
            (Some(true), true, confirm::End::Answered),
            (Some(false), false, confirm::End::Answered),
            (None, false, confirm::End::Stopped),
        ] {
            let stage = Stage::default();
            stage.hold(true);
            let (mut w, heard) = worker(&stage);
            ask(&mut w, 1, Mode::DryRun);
            w.on(Msg::Brain(Status::Ready(ready(1))));
            turns(&mut w, &stage);
            stage.question("k", "press return (send)");
            turns(&mut w, &stage);
            let question = Question {
                id: "k".into(),
                summary: "press return (send)".into(),
                wait: Duration::from_secs(3),
            };
            assert!(heard.borrow().contains(&(1, Report::Question(question))));
            std::thread::sleep(confirm::SETTLE);
            w.on(Msg::Hold(true));
            let reply = |id: &str, approve| Msg::Answer {
                id: id.into(),
                approve,
                how: How::Click,
            };
            w.on(reply("another", true));
            assert!(stage.replies().is_empty(), "an old question");
            match answer {
                Some(approve) => w.on(reply("k", approve)),
                None => w.stops.stop(1),
            }
            turns(&mut w, &stage);
            assert_eq!(stage.replies(), [("k".to_string(), sent)]);
            let over = Report::Answered {
                id: "k".into(),
                approved: sent,
                end,
            };
            assert!(answer.is_none() || heard.borrow().contains(&(1, over)), "{heard:?}");
            w.on(reply("k", true));
            turns(&mut w, &stage);
            assert_eq!(stage.replies().len(), 1, "one answer, once");
        }
    }

    #[test]
    fn a_brain_says_its_notes_once() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        let noting = |port| Ready {
            notes: vec!["a key is missing".into()],
            ..ready(port)
        };
        for (run, port, times) in [(1, 1, 1), (2, 1, 1), (3, 2, 2)] {
            ask(&mut w, run, Mode::DryRun);
            w.on(Msg::Brain(Status::Ready(noting(port))));
            turns(&mut w, &stage);
            let notes = |r: &&(u64, Report)| r.1 == Report::Note("a key is missing".into());
            assert_eq!(heard.borrow().iter().filter(notes).count(), times, "{run}");
        }
    }

    #[test]
    fn a_session_opens_with_the_first_request_and_serves_the_next() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(stage.opened(), 0, "no request, no session");
        for run in 1..=2 {
            ask(&mut w, run, Mode::DryRun);
            turns(&mut w, &stage);
            assert_eq!(ends(&heard).len() as u64, run - 1, "it waits for its own brain");
            w.on(Msg::Brain(Status::Ready(ready(1))));
            turns(&mut w, &stage);
            assert_eq!(ends(&heard).last(), Some(&(run, Report::Done)));
            let heard = heard.borrow();
            for said in [
                Report::Recipients(vec![]),
                Report::Sharing("the test screen".into()),
                Report::Said("done".into()),
            ] {
                assert!(heard.contains(&(run, said.clone())), "{run}: {said:?}");
            }
        }
        assert_eq!(stage.opened(), 1);
        assert_eq!(stage.requests(), ["request 1", "request 2"]);
        assert!(stage.frames() > 0 && stage.posted() == 0);
    }

    #[test]
    fn a_quiet_session_closes_and_a_busy_one_does_not() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        stage.hold(true);
        turns(&mut w, &stage);
        w.idle = Duration::ZERO;
        turns(&mut w, &stage);
        assert!(w.live.is_some() && ends(&heard).is_empty(), "its task runs");
        stage.hold(false);
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Done)]);
        assert!(w.live.is_none());
        assert_eq!(stage.closed(), 1);
        assert!(w.stops.lock().flag.is_none());
    }

    #[test]
    fn a_stop_ends_the_session_and_the_next_request_opens_another() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        stage.hold(true);
        turns(&mut w, &stage);
        w.stops.stop(1);
        // Asked before the thread saw the stop.
        ask(&mut w, 2, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        stage.hold(false);
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Stopped), (2, Report::Done)]);
        assert_eq!((stage.opened(), stage.closed()), (2, 1));
        assert_eq!(stage.requests(), ["request 1", "request 2"]);
        assert!(stage.told_to_stop(), "the brain hears of the stop");
    }

    #[test]
    fn a_stop_that_comes_when_the_request_is_already_over_costs_only_the_session() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        w.stops.stop(1);
        ask(&mut w, 2, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Done), (2, Report::Done)]);
        assert_eq!(stage.opened(), 2);
    }

    #[test]
    fn a_request_stopped_before_its_session_is_open_sends_nothing() {
        // While the brain starts.
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Starting));
        w.stops.stop_all();
        turns(&mut w, &stage);
        assert_eq!(*heard.borrow(), [(1, Report::Starting), (1, Report::Stopped)]);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(stage.opened(), 0);
        // While it connects.
        let stops = w.stops.clone();
        stage.when_opening(move || stops.stop(2));
        ask(&mut w, 2, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(ends(&heard).last(), Some(&(2, Report::Stopped)));
        assert_eq!((stage.opened(), stage.closed()), (1, 1));
        assert!(stage.requests().is_empty());
        assert_eq!(stage.frames(), 0);
    }

    #[test]
    fn another_plan_or_another_brain_gets_another_session() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        for (run, mode, port) in [(1, Mode::DryRun, 1), (2, Mode::Guide, 1), (3, Mode::Guide, 2)] {
            ask(&mut w, run, mode);
            w.on(Msg::Brain(Status::Ready(ready(port))));
            turns(&mut w, &stage);
            assert_eq!((stage.opened() as u64, stage.closed() as u64), (run, run - 1));
        }
        assert_eq!(ends(&heard).len(), 3);
        w.on(Msg::End);
        assert_eq!(stage.closed(), 3);
        assert_eq!(ends(&heard).len(), 3, "no request ran");
    }

    #[test]
    fn a_brain_that_goes_away_fails_the_request_it_worked_on() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        stage.hold(true);
        turns(&mut w, &stage);
        w.on(Msg::Brain(Status::Starting));
        assert_eq!(ends(&heard), [(1, Report::Failed(BRAIN_ENDED.into()))]);
        assert!(w.live.is_none());
        // The connection itself breaks.
        ask(&mut w, 2, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        stage.hang_up();
        turns(&mut w, &stage);
        assert!(matches!(ends(&heard).last(), Some((2, Report::Failed(f))) if f.why.contains("connection")));
        // One that cannot start.
        ask(&mut w, 3, Mode::DryRun);
        w.on(Msg::Brain(Status::Problem("no Python".into())));
        assert_eq!(ends(&heard).last(), Some(&(3, Report::Failed("no Python".into()))));
    }

    #[test]
    fn a_missing_yes_ends_the_request_with_the_question() {
        let stage = Stage::default();
        stage.provider("anthropic:a-model");
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert!(
            matches!(&ends(&heard)[..], [(1, Report::NeedsConsent(r))] if r.new == ["Anthropic"]),
            "{:?}",
            heard.borrow()
        );
        assert!(w.live.is_none() && stage.requests().is_empty() && stage.frames() == 0);
    }

    #[test]
    fn a_request_the_brain_refuses_fails_with_its_words() {
        let stage = Stage::default();
        stage.refuse("no key for this model");
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Failed("no key for this model".into()))]);
    }

    #[test]
    fn a_failed_task_never_counts_as_done() {
        for (word, what) in [
            (Some("key_refused"), Broke::Key),
            (Some("model_unknown"), Broke::Model),
            (Some("busy"), Broke::Other),
            (Some("failed"), Broke::Other),
            (Some("a word of a later brain"), Broke::Other),
            (None, Broke::Other),
        ] {
            let stage = Stage::default();
            let mut error = json!({"code": "error", "message": "Model call failed"});
            if let Some(word) = word {
                error["failure"] = word.into();
            }
            stage.fail(error);
            let (mut w, heard) = worker(&stage);
            ask(&mut w, 1, Mode::DryRun);
            w.on(Msg::Brain(Status::Ready(ready(1))));
            turns(&mut w, &stage);
            let why = "Model call failed".to_string();
            assert_eq!(ends(&heard), [(1, Report::Failed(Failure { why, what }))], "{word:?}");
            let noted = |(_, r): &(u64, Report)| matches!(r, Report::Note(_));
            assert!(!heard.borrow().iter().any(noted), "said once: {heard:?}");
        }
        // Every other way for a task to end badly, by the brain's codes.
        for code in ["timeout", "task", "stuck", "max_turns", "instant", "agent_acting"] {
            let stage = Stage::default();
            stage.fail(json!({"code": code, "message": "no"}));
            let (mut w, heard) = worker(&stage);
            ask(&mut w, 1, Mode::DryRun);
            w.on(Msg::Brain(Status::Ready(ready(1))));
            turns(&mut w, &stage);
            assert_eq!(ends(&heard), [(1, Report::Failed("no".into()))], "{code}");
        }
    }

    #[test]
    fn a_no_ends_a_request_as_stopped_and_not_as_failed() {
        use driver::Event as E;
        let stopped = || {
            let error = E::BrainError {
                code: "stopped".into(),
                message: "Task stopped: command failed or denied".into(),
                failure: None,
            };
            let task = E::Task {
                id: "1".into(),
                state: "stopped".into(),
                title: "a task".into(),
                by_user: true,
            };
            vec![error, task, E::Idle]
        };
        let closed = |approved: bool, end: End| {
            E::Confirm(confirm::Event::Closed {
                id: "q".into(),
                approved,
                end,
            })
        };
        let last = |first: Vec<E>| after([first, stopped()].concat()).pop().unwrap();
        for end in [End::Answered, End::TimedOut, End::Escape] {
            assert_eq!(last(vec![closed(false, end)]), Report::Stopped, "{end:?}");
        }
        // Nobody said no: it failed.
        let failed = Report::Failed("Task stopped: command failed or denied".into());
        assert_eq!(last(Vec::new()), failed);
        assert_eq!(last(vec![closed(true, End::Answered)]), failed);
        assert_eq!(last(vec![closed(false, End::Replaced)]), failed);
        // A yes after a no is what counts.
        let both = vec![closed(false, End::Answered), closed(true, End::Answered)];
        assert_eq!(last(both), failed);
    }

    #[test]
    fn what_failed_between_two_requests_is_not_told_of_the_next() {
        use driver::Event as E;
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Done)]);
        // Something said late began a task of its own, and that failed.
        w.hear(vec![
            E::BrainError {
                code: "task".into(),
                message: "too many requests".into(),
                failure: Some("key_refused".into()),
            },
            E::Task {
                id: "9".into(),
                state: "stopped".into(),
                title: "said late".into(),
                by_user: true,
            },
        ]);
        ask(&mut w, 2, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        assert_eq!(ends(&heard), [(1, Report::Done), (2, Report::Done)]);
    }

    /// The events of one request, by hand.
    fn after(events: Vec<driver::Event>) -> Vec<Report> {
        let stage = Stage::default();
        stage.hold(true);
        let (mut w, heard) = worker(&stage);
        ask(&mut w, 1, Mode::DryRun);
        w.on(Msg::Brain(Status::Ready(ready(1))));
        turns(&mut w, &stage);
        let before = heard.borrow().len();
        w.hear(events);
        heard.borrow()[before..].iter().map(|(_, r)| r.clone()).collect()
    }

    #[test]
    fn what_went_wrong_beside_a_task_is_a_note_and_the_first_failure_counts() {
        use driver::Event as E;
        let error = |code: &str, message: &str| E::BrainError {
            code: code.into(),
            message: message.into(),
            failure: None,
        };
        let task = |state: &str| E::Task {
            id: "1".into(),
            state: state.into(),
            title: "a task".into(),
            by_user: false,
        };
        let note = |text: &str| Report::Note(text.into());
        for code in BESIDE {
            let heard = after(vec![error(code, "not heard"), task("done"), E::Idle]);
            assert_eq!(heard, [note("not heard"), Report::Done], "{code}");
            let heard = after(vec![error(code, "not heard"), E::Idle]);
            assert_eq!(heard, [note("not heard"), Report::Done], "{code}");
        }
        let heard = after(vec![error("bad_event", "what?"), task("done"), E::Idle]);
        assert_eq!(heard, [note("what?"), Report::Done], "it was done all the same");
        let all = [
            error("error", "first"),
            task("stopped"),
            error("error", "second"),
            task("stopped"),
        ];
        let heard = after(all.into_iter().chain([task("done"), E::Idle]).collect());
        assert_eq!(heard, [note("second"), Report::Failed("first".into())]);
        let heard = after(vec![error("bad_event", "busy"), E::Idle]);
        assert_eq!(heard, [Report::Failed("busy".into())], "it was not even taken");
    }

    #[test]
    fn the_plan_follows_the_settings_and_never_shares_or_does_more() {
        let mut s = Settings {
            provider: Some("openai:a-model".into()),
            ..Settings::default()
        };
        let screen = Shared {
            path: "right".into(),
            name: "screen 2 (on the right)".into(),
        };
        let of = |s: &Settings| plan(s, &screen).map(|(p, note)| (p.mode, p.scope, note));
        assert_eq!(of(&s), Ok((Mode::DryRun, Scope::Screen(screen.clone()), None)));
        let said = sharing(&plan(&s, &screen).unwrap().0);
        assert!(said.contains("Casper sees screen 2 (on the right) while"), "{said}");
        s.mode = Mode::Guide;
        assert_eq!(of(&s), Ok((Mode::Guide, Scope::Screen(screen.clone()), None)));
        s.mode = Mode::Background;
        assert!(of(&s).unwrap_err().contains("one app"));
        s.private_app = Some("notepad".into());
        assert!(of(&s).is_err(), "picked once, but the screen is shared now");
        s.capture = Capture::App;
        let app = Scope::App("notepad".into());
        assert_eq!(of(&s), Ok((Mode::Background, app.clone(), None)));
        s.private_app = None;
        for mode in [Mode::DryRun, Mode::Guide, Mode::Background] {
            s.mode = mode;
            assert!(of(&s).is_err(), "{mode:?}: never the whole screen instead");
        }
        s.private_app = Some("notepad".into());
        s.mode = Mode::Drive;
        assert!(of(&s).is_err(), "not without the consent");
        s.drive_consent = true;
        assert_eq!(of(&s), Ok((Mode::Drive, app.clone(), None)));
        // The demo model never acts, whatever is chosen, and says so.
        for demo in ["fake:demo", " FAKE :demo", "fake"] {
            s.provider = Some(demo.into());
            s.mode = Mode::Background;
            assert_eq!(of(&s), Ok((Mode::DryRun, app.clone(), Some(DEMO))), "{demo}");
            s.mode = Mode::Guide;
            assert_eq!(of(&s), Ok((Mode::Guide, app.clone(), None)));
        }
    }

    fn owned(port: u16) -> Ready {
        Ready {
            owner_token: Some(Secret::new("k".repeat(64)).unwrap()),
            ..ready(port)
        }
    }

    #[test]
    fn drive_is_offered_only_with_the_consent_and_our_own_brain() {
        let screen = Shared::default();
        let mut s = Settings {
            mode: Mode::Drive,
            drive_consent: true,
            provider: Some("ollama:a-model".into()),
            capture: Capture::App,
            private_app: Some("notepad".into()),
            ..Settings::default()
        };
        assert_eq!(no_drive(&s), None);
        let of = |s: &Settings| plan(s, &screen);
        let (drive, note) = of(&s).unwrap();
        assert_eq!((drive.mode, drive.drive_consent, note), (Mode::Drive, true, None));
        assert!(config(&drive, CaptureScope::FullScreen { display: 1 }, &owned(1)).drive_consent);
        // The consent alone is none to a brain that proves nothing, or in another mode.
        assert!(!config(&drive, CaptureScope::FullScreen { display: 1 }, &ready(1)).drive_consent);
        let other = Plan {
            mode: Mode::Background,
            ..drive
        };
        assert!(!config(&other, CaptureScope::FullScreen { display: 1 }, &owned(1)).drive_consent);

        s.provider = Some("fake:demo".into());
        assert_eq!(of(&s).unwrap().0.mode, Mode::DryRun, "the demo model never acts");
        s.provider = Some("ollama:a-model".into());
        s.capture = Capture::Screen;
        assert!(of(&s).unwrap_err().starts_with("Drive works in one app only"));
        // The whole screen needs a yes of its own, on top of the first one.
        s.drive_screen_consent = true;
        let (whole, _) = of(&s).unwrap();
        assert_eq!((whole.mode, whole.drive_consent), (Mode::Drive, true));
        assert_eq!(whole.scope, Scope::Screen(screen.clone()));
        s.drive_consent = false;
        assert_eq!(of(&s), Err(NO_DRIVE_CONSENT.into()), "it is none without the first");
        s.drive_consent = true;
        s.mode = Mode::Background;
        assert!(
            of(&s).unwrap_err().contains("one app only"),
            "Ghost mode stays in one app"
        );
        s.mode = Mode::Drive;
        s.capture = Capture::App;
        s.private_app = None;
        assert!(
            of(&s).is_err(),
            "one app is shared, but none is picked: never the screen instead"
        );
        s.private_app = Some("notepad".into());
        s.drive_screen_consent = false;
        s.auto_start_brain = false;
        assert_eq!(of(&s), Err(NO_DRIVE_BRAIN.into()));
        s.auto_start_brain = true;
        s.drive_consent = false;
        assert_eq!(of(&s), Err(NO_DRIVE_CONSENT.into()), "and nothing else that acts");
    }

    #[test]
    fn a_drive_session_opens_only_with_the_consent_and_a_proof() {
        let stage = Stage::default();
        let (mut w, heard) = worker(&stage);
        let mut drive = |run: u64, consent: bool, ready: Ready| {
            let mut job = job(run, Mode::Drive);
            job.plan.drive_consent = consent;
            w.stops.asked(run);
            w.on(Msg::Ask(Box::new(job)));
            w.on(Msg::Brain(Status::For(run)));
            w.on(Msg::Brain(Status::Ready(ready)));
            turns(&mut w, &stage);
        };
        drive(1, false, owned(1));
        drive(2, true, ready(1));
        assert_eq!(stage.opened(), 0);
        let failed = |why: &str| Report::Failed(why.into());
        assert_eq!(
            ends(&heard),
            [(1, failed(NO_DRIVE_CONSENT)), (2, failed(NO_DRIVE_BRAIN))]
        );
        drive(3, true, owned(1));
        assert_eq!(ends(&heard).last(), Some(&(3, Report::Done)));
        let created = stage.created();
        assert_eq!(created.len(), 1);
        assert_eq!(
            (&created[0]["mode"], &created[0]["drive_consent"]),
            (&"drive".into(), &true.into())
        );
    }

    /// The window side answers a consent that is taken back like any change
    /// under a running task: a stop, then the end of the session.
    #[test]
    fn a_consent_taken_back_ends_a_running_drive_session() {
        let stage = Stage::default();
        stage.hold(true);
        let (mut w, heard) = worker(&stage);
        let mut job = job(1, Mode::Drive);
        job.plan.drive_consent = true;
        w.stops.asked(1);
        w.on(Msg::Ask(Box::new(job)));
        w.on(Msg::Brain(Status::For(1)));
        w.on(Msg::Brain(Status::Ready(owned(1))));
        turns(&mut w, &stage);
        stage.lines(&["hold shift"]);
        turns(&mut w, &stage);
        assert_eq!(stage.held(), ["shift"]);
        w.stops.stop(1);
        w.on(Msg::End);
        turns(&mut w, &stage);
        assert_eq!(ends(&heard).last(), Some(&(1, Report::Stopped)));
        assert!(stage.held().is_empty() && stage.told_to_stop());
        assert_eq!((stage.opened(), stage.closed()), (1, 1));
        let posted = stage.posted();
        stage.lines(&["press a"]);
        turns(&mut w, &stage);
        assert_eq!(stage.posted(), posted, "nothing after it");
    }

    #[test]
    fn a_session_is_told_what_the_plan_says() {
        let (plan, _) = plan(&Settings::default(), &Shared::default()).unwrap();
        let cfg = config(&plan, CaptureScope::FullScreen { display: 1 }, &ready(1));
        assert_eq!((cfg.mode, cfg.confirm), (Mode::DryRun, ConfirmPolicy::Ask));
        assert!(cfg.follow_target_display);
        assert_eq!((cfg.confirm_wait, cfg.confirmations), (Duration::from_secs(3), true));
        let quiet = Plan {
            confirm_risky: false,
            confirm_wait: Duration::from_secs(9),
            ..plan.clone()
        };
        let quiet = config(&quiet, CaptureScope::FullScreen { display: 1 }, &ready(1));
        assert_eq!(
            quiet.confirm,
            ConfirmPolicy::Ask,
            "it asks less, and never answers itself"
        );
        assert_eq!(
            (quiet.confirm_wait, quiet.confirmations),
            (Duration::from_secs(9), false)
        );
        assert!(cfg.hide_password_managers && !cfg.drive_consent);
        assert_eq!(cfg.owner_token, None);
        assert_eq!(cfg.platform.as_deref(), Some("windows"));
        assert!(sharing(&plan).contains("sees your screen while"));
        let app = Plan {
            scope: Scope::App("notepad".into()),
            ..plan
        };
        assert!(sharing(&app).contains("only the windows of notepad"));
        assert!(sharing(&app).contains("Esc twice"));
    }

    #[test]
    fn a_thread_that_cannot_go_on_says_so_and_quit_never_hangs() {
        let hear = |make: fn() -> Result<Stage, String>| {
            let (tell, heard) = channel();
            let s = Sessions::spawn(make, move |t| tell.send(t).unwrap(), |_| ());
            (s, heard)
        };
        let long = Duration::from_secs(5);
        let (s, heard) = hear(|| Err("no capture".into()));
        assert!(matches!(heard.recv_timeout(long), Ok(Told::Died(why)) if why.contains("no capture")));
        assert!(s.quit(long));
        let (s, heard) = hear(|| {
            // Not `panic!`: the default hook would print a scary trace.
            std::panic::resume_unwind(Box::new("boom"))
        });
        assert_eq!(heard.recv_timeout(long), Ok(Told::Died(DIED.into())));
        assert!(s.quit(long) && s.quit(long), "asking twice is fine");
        let (s, heard) = hear(|| Ok(Stage::default()));
        assert!(s.quit(long));
        assert!(heard.try_recv().is_err());
    }
}
