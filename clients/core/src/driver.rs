//! A session that stays open: many requests, one after another, with events
//! as things happen. The desktop app runs one of these on its session thread;
//! the headless clients keep [`crate::runner`], which does one request.
//!
//! The order is the runner's: owner proof, who receives what, consent, and
//! only then a frame. It never waits for a person: when a yes is missing,
//! [`Driver::open`] closes the connection and says what to ask.
//!
//! | State | Commands | `step` |
//! |---|---|---|
//! | idle | `Ask`, `Speech`, `Memory`, `AnswerConfirm`, `HoldConfirm`, `ClearDrawings`, `PauseDrawing`, `Close` | reads the brain, sends no frame |
//! | pending (a task runs) | all but `Ask` | a frame every second |
//! | stopped (Esc twice, the stop flag, the frame guard) | `Close` | reads the brain only |
//! | closed | none | an error |
//!
//! An answer to a question that is over does nothing.
//! Stopped is final, as in [`Client`]: the next request needs a new session.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use crate::backend::{Backends, Overlay};
use crate::confirm;
use crate::consent::{Gate, Request};
use crate::disclosure::{self, Goes, Speech};
use crate::memory::learn::Step;
use crate::protocol::{BrainEvent, CommandResult, SessionCreated};
use crate::runner::{NOT_VERIFIED, log_lines};
use crate::session::{Client, ClientConfig, REFUSED_REQUEST, UserMonitor};
use crate::transport::Transport;
use crate::typed::without_typed_text;
use crate::voice::Recording;

/// The brain pings every 20 s and drops a client that has not read for 20 s
/// more; the client answers only while it reads. Call [`Driver::step`] at
/// least this often, also when idle.
pub const MAX_STEP_GAP: Duration = Duration::from_secs(5);
const CREATE_WAIT: Duration = Duration::from_secs(5);
/// What the brain takes, in characters (`MemorySet` in the schema).
const LONGEST_MEMORY: usize = 2_000;
const FRAME_EVERY: Duration = Duration::from_secs(1);
/// How long the brain may take to make something of what was said. Its slowest
/// speech engine has 60 s.
const SPEECH_LIMIT: Duration = Duration::from_secs(90);
/// Errors about what was said: nothing comes of it.
const NOT_HEARD: [&str; 4] = ["audio", "audio_empty", "audio_busy", "missing_key"];
/// How many old messages are read before a recording goes out.
const STALE: usize = 256;
/// Said when nothing at all came of it.
pub const NO_ANSWER: &str = "No answer about what you said.";

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A request, as the user typed it.
    Ask(String),
    /// A request, as the user said it. While a task runs the brain only looks
    /// for a word that stops it.
    Speech {
        what: Arc<Recording>,
        /// Where the user agreed that their voice goes.
        to: Speech,
    },
    /// What the user wants remembered, for the requests that follow; empty: the
    /// brain forgets it. It is no request, and nothing is answered to it.
    Memory {
        text: String,
        /// Where the user agreed that it goes.
        to: Goes,
    },
    /// The user's answer to an open [`Event::Confirm`].
    AnswerConfirm {
        id: String,
        approve: bool,
    },
    /// The pointer is over the question: pause its countdown.
    HoldConfirm(bool),
    /// Take every drawing off the screen.
    ClearDrawings,
    /// Draw nothing until it is off again.
    PauseDrawing(bool),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Created(SessionCreated),
    /// Everyone who receives the screen, text or audio; empty: no one outside
    /// this computer. All of them were accepted before.
    Recipients(Vec<String>),
    /// What is shared and how to stop.
    Sharing(String),
    /// What the brain is doing (`Thinking`, `Working`, `Listening`).
    Label(String),
    Said(String),
    /// Words that belong to a drawing but are read in the app's own window: a
    /// written answer, and what the pointer points at when its label can not
    /// be on the screen.
    Pointed(String),
    Result(CommandResult),
    /// What was done, without any text of it, for the user's memory.
    Did(Step),
    /// For a log, never for the brain. Typed text shows as its length.
    Log(String),
    Task {
        id: String,
        state: String,
        title: String,
        /// The title is the user's own words, not a model's.
        by_user: bool,
    },
    /// Something went wrong in a task, or with the request.
    BrainError {
        code: String,
        message: String,
        /// What failed, in the brain's one word for it; an older brain has none.
        failure: Option<String>,
    },
    /// The brain will not start this request ([`REFUSED_REQUEST`]).
    Refused {
        code: String,
        message: String,
    },
    /// The brain asks before it acts. No answer is a no.
    Confirm(confirm::Event),
    /// Keys and buttons the agent held and let go of.
    Released(Vec<String>),
    /// The request is over: the next `Ask` may come.
    Idle,
    /// This session takes no more requests. Close it and open another.
    Stopped,
    /// The last event. `Err`: the connection or the capture failed.
    Closed(Result<(), String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum OpenError {
    /// Ask the user, store the yes, then open again. Nothing was sent and the
    /// connection is closed.
    NeedsConsent(Request),
    Failed(String),
}

/// The base URL the brain uses for a vendor, if one is set.
pub type BaseUrl = Box<dyn Fn(&str) -> Option<String>>;

/// What the embedding program brings to a session.
pub struct Hooks {
    /// Where accepted recipients are kept. Only its stored answers are read.
    pub consent: Gate,
    /// The brain's address: one on another machine receives the screen itself.
    pub brain_url: String,
    /// To name a self-hosted server that is not on this computer.
    pub base_url: BaseUrl,
    /// What is shared and how to stop, passed on once consent is clear.
    pub sharing: String,
    /// User input from the OS monitor (Esc twice, takeover).
    pub user_events: UserMonitor,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    Pending {
        /// A task of this request was reported.
        task: bool,
        /// The brain rests, by its last label. It does when a request starts,
        /// and it sends a label only when it changes.
        resting: bool,
        frame_at: Instant,
        /// Since when the brain works on what was said, when the request was.
        said: Option<Instant>,
    },
    Stopped,
    Closed,
}

pub struct Driver<T: Transport> {
    /// None once closed: dropping it closes the connection and lets go of input.
    client: Option<Client<T>>,
    state: State,
    stop: Arc<AtomicBool>,
    frame_every: Duration,
    speech_limit: Duration,
    /// Where this brain sends a voice. `Off` too when it did not prove that
    /// the app started it.
    speech: Speech,
    /// The same for what the user wants remembered.
    planner: Goes,
    /// Tasks that already ended: the brain may report one again later.
    ended: HashSet<String>,
}

impl<T: Transport> Driver<T> {
    /// Connect to a session: owner proof, who receives what, then the stored
    /// consent. No frame and no text goes out here. `overlay` draws on the
    /// user's screen; without an owner token it is not used.
    pub fn open(
        cfg: ClientConfig,
        transport: T,
        backends: Backends,
        overlay: Option<Box<dyn Overlay>>,
        hooks: Hooks,
    ) -> Result<(Self, Vec<Event>), OpenError> {
        let verified = cfg.owner_token.is_some();
        let mut client = Client::new(cfg, transport, backends);
        let stop = Arc::new(AtomicBool::new(false));
        client.set_user_monitor(hooks.user_events);
        client.set_stop_flag(stop.clone());
        if let Some(overlay) = overlay {
            client.set_overlay(overlay);
        }
        let created = client.start(CREATE_WAIT).map_err(OpenError::Failed)?;
        let mut recipients = disclosure::recipients(&created, &hooks.base_url);
        recipients.extend(disclosure::brain_recipient(&hooks.brain_url));
        if let Some(request) = hooks.consent.pending(&recipients) {
            // `client` drops here: the connection closes with nothing sent.
            return Err(OpenError::NeedsConsent(request));
        }
        let (speech, planner) = match verified {
            true => (
                disclosure::speech(&created, &hooks.base_url),
                disclosure::planner(&created, &hooks.base_url),
            ),
            false => (Speech::Off, Goes::Off),
        };
        let mut events = Vec::new();
        if !verified {
            events.push(Event::Log(format!("{NOT_VERIFIED} at {}", hooks.brain_url)));
        }
        events.push(Event::Log(disclosure::line(&created, &hooks.base_url)));
        events.push(Event::Created(created));
        events.push(Event::Recipients(recipients));
        events.push(Event::Sharing(hooks.sharing));
        let mut driver = Driver {
            client: Some(client),
            state: State::Idle,
            stop,
            frame_every: FRAME_EVERY,
            speech_limit: SPEECH_LIMIT,
            speech,
            planner,
            ended: HashSet::new(),
        };
        driver.drain(&mut events);
        Ok((driver, events))
    }

    /// Set it from any thread to stop this session as Esc twice does: before
    /// the next command, not at the next `step`.
    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// Where this brain would send what the user says.
    pub fn speech(&self) -> &Speech {
        &self.speech
    }

    /// One turn: the user first, then at most one message from the brain, then
    /// a frame when a task needs one. Waits up to `wait` for the brain. When
    /// the connection or the capture fails, the last event is `Closed`.
    pub fn step(&mut self, wait: Duration) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        if self.client.is_none() {
            return Err("session closed".into());
        }
        if let Err(e) = self.turn(wait, &mut events) {
            self.close(Err(e), &mut events);
        }
        Ok(events)
    }

    /// Run `command`. An error means it was not accepted and nothing was sent.
    pub fn send(&mut self, command: Command) -> Result<Vec<Event>, String> {
        let mut events = Vec::new();
        match command {
            Command::Close if self.client.is_some() => self.close(Ok(()), &mut events),
            Command::Ask(text) => {
                self.may_ask(&text)?;
                if let Err(e) = self.ask(&text, &mut events) {
                    self.close(Err(e), &mut events);
                }
            }
            Command::Speech { what, to } => {
                self.may_speak(&to)?;
                if let Err(e) = self.speak(&what, &mut events) {
                    self.close(Err(e), &mut events);
                }
            }
            Command::Memory { text, to } => {
                self.may_remember(&text, &to)?;
                self.on_client(&mut events, |c| c.send_memory(&text))?;
            }
            Command::AnswerConfirm { id, approve } => {
                self.on_client(&mut events, |c| c.answer_confirm(&id, approve))?;
            }
            Command::HoldConfirm(on) => self.on_client(&mut events, |c| c.hold_confirm(on))?,
            Command::ClearDrawings => self.on_client(&mut events, Client::clear_by_user)?,
            Command::PauseDrawing(on) => self.on_client(&mut events, |c| c.pause_drawing(on))?,
            Command::Close => {}
        }
        Ok(events)
    }

    fn on_client(
        &mut self,
        events: &mut Vec<Event>,
        act: impl FnOnce(&mut Client<T>) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some(client) = &mut self.client else {
            return Err("session closed".into());
        };
        if self.state == State::Stopped {
            return Err("session stopped: open a new one".into());
        }
        let done = act(client);
        self.settle(events);
        if let Err(e) = done {
            self.close(Err(e), events);
        }
        Ok(())
    }

    fn may_ask(&self, text: &str) -> Result<(), String> {
        match self.state {
            State::Idle if text.trim().is_empty() => Err("the request is empty".into()),
            State::Idle => Ok(()),
            State::Pending { .. } => Err("a request is still running".into()),
            State::Stopped => Err("session stopped: open a new one".into()),
            State::Closed => Err("session closed".into()),
        }
    }

    /// The last look before it leaves this program. Forgetting is always fine.
    fn may_remember(&self, text: &str, to: &Goes) -> Result<(), String> {
        match text {
            "" => Ok(()),
            _ if self.planner == Goes::Off => Err("the brain does not say where it goes".into()),
            _ if self.planner != *to => Err("it would go somewhere else than was agreed".into()),
            _ if text.chars().count() > LONGEST_MEMORY => Err("it is too long".into()),
            _ => Ok(()),
        }
    }

    fn may_speak(&self, to: &Speech) -> Result<(), String> {
        match self.state {
            State::Stopped => Err("session stopped: open a new one".into()),
            State::Closed => Err("session closed".into()),
            // The last look before a voice leaves this program.
            _ if self.speech == Speech::Off => Err("the brain has no speech-to-text".into()),
            _ if self.speech != *to => Err("the brain sends speech somewhere else than was agreed".into()),
            State::Pending {
                task: false,
                said: Some(_),
                ..
            } => Err("still working on what was said before".into()),
            State::Idle | State::Pending { .. } => Ok(()),
        }
    }

    fn speak(&mut self, what: &Recording, events: &mut Vec<Event>) -> Result<(), String> {
        if self.state != State::Idle {
            if let Some(client) = &mut self.client {
                client.poll_user()?;
                if !client.stopped() {
                    client.send_speech(what)?;
                }
            }
            self.settle(events);
            return Ok(());
        }
        // What is older than the recording is read first: a `Paused` that
        // still waits there would look like the answer to it.
        for _ in 0..STALE {
            let Some(client) = &mut self.client else { return Ok(()) };
            let Some(event) = client.pump(Duration::ZERO)? else {
                break;
            };
            self.observe(event, events);
        }
        self.begin(events, |client| client.send_speech(what), true)
    }

    fn ask(&mut self, text: &str, events: &mut Vec<Event>) -> Result<(), String> {
        self.begin(events, |client| client.send_text(text).map(|()| true), false)
    }

    /// A new request. `send` says false when a stop kept it from going out.
    fn begin(
        &mut self,
        events: &mut Vec<Event>,
        send: impl FnOnce(&mut Client<T>) -> Result<bool, String>,
        said: bool,
    ) -> Result<(), String> {
        let Some(client) = &mut self.client else {
            return Ok(());
        };
        // A stop since the last step comes first: then nothing goes out.
        client.poll_user()?;
        // A frame of now, on every request: the brain plans its first turn on
        // the newest frame it has, which would be the last task's.
        let sent = !client.stopped() && client.capture_once()?;
        if !self.settle(events) {
            if !sent {
                events.push(Event::Log("no frame went out with this request".into()));
            }
            if let Some(client) = &mut self.client
                && !send(client)?
            {
                self.settle(events);
                return Ok(());
            }
            self.state = State::Pending {
                task: false,
                resting: true,
                frame_at: Instant::now(),
                said: said.then(Instant::now),
            };
        }
        Ok(())
    }

    fn turn(&mut self, wait: Duration, events: &mut Vec<Event>) -> Result<(), String> {
        let every = self.frame_every;
        let Some(client) = &mut self.client else {
            return Ok(());
        };
        if self.state != State::Stopped {
            client.poll_user()?;
            if self.settle(events) {
                return Ok(());
            }
        }
        let Some(client) = &mut self.client else {
            return Ok(());
        };
        let wait = match self.state {
            State::Pending { frame_at, .. } => wait.min(every.saturating_sub(frame_at.elapsed())),
            _ => wait,
        };
        let event = client.pump(wait)?;
        let over = event.is_some_and(|e| self.observe(e, events));
        if self.settle(events) {
            return Ok(());
        }
        if over {
            self.rest(events);
        } else if let State::Pending {
            task: false,
            said: Some(since),
            ..
        } = self.state
            && since.elapsed() >= self.speech_limit
        {
            // A task that still came would run with no picture: no more of it.
            events.push(Event::Refused {
                code: "speech_no_answer".into(),
                message: NO_ANSWER.into(),
            });
            self.close(Err(NO_ANSWER.into()), events);
        } else if let State::Pending { frame_at, .. } = &mut self.state
            && frame_at.elapsed() >= every
            && let Some(client) = &mut self.client
        {
            client.capture_once()?;
            *frame_at = Instant::now();
            self.settle(events);
        }
        Ok(())
    }

    /// Pass on what `event` means; true when it ends the pending request.
    ///
    /// The first finished task is not the end: the brain also publishes tasks
    /// the model opens and closes on the way. The end is the brain resting
    /// (`Listening`, `Paused`) after a task update. A task cancelled before it
    /// began sends the two the other way round, and an instant command that
    /// fails early sends no label at all: there the end is a task of this
    /// request ending while the brain rests. A resting label on its own may be
    /// older than the request, so it never ends it. After something was said it
    /// is not older ([`Driver::speak`]), and `Paused` is a spoken stop.
    fn observe(&mut self, event: BrainEvent, events: &mut Vec<Event>) -> bool {
        match event {
            BrainEvent::TaskUpdated(t) => {
                let id = match t.task_id.as_str() {
                    Some(s) => s.to_string(),
                    None => t.task_id.to_string(),
                };
                let of_this_request = !self.ended.contains(&id);
                let ended = matches!(t.state.as_str(), "done" | "stopped");
                if ended {
                    self.ended.insert(id.clone());
                }
                events.push(Event::Task {
                    id,
                    state: t.state,
                    title: without_typed_text(&t.title),
                    by_user: t.origin.as_deref() == Some("user"),
                });
                if let State::Pending { task, resting, .. } = &mut self.state
                    && of_this_request
                {
                    *task = true;
                    return ended && *resting;
                }
            }
            BrainEvent::Label(l) => {
                let rests = matches!(l.label.as_str(), "Listening" | "Paused");
                if let State::Pending {
                    task, resting, said, ..
                } = &mut self.state
                {
                    *resting = rests;
                    return rests && (*task || said.is_some() && l.label == "Paused");
                }
            }
            BrainEvent::Error(e) => {
                let message = without_typed_text(&e.message);
                let not_heard = matches!(
                    self.state,
                    State::Pending {
                        task: false,
                        said: Some(_),
                        ..
                    }
                ) && NOT_HEARD.contains(&e.code.as_str());
                let refused = REFUSED_REQUEST.contains(&e.code.as_str()) || not_heard;
                // `bad_event` before any task: the brain did not take the request.
                let not_taken = e.code == "bad_event" && matches!(self.state, State::Pending { task: false, .. });
                events.push(if refused {
                    Event::Refused { code: e.code, message }
                } else {
                    Event::BrainError {
                        code: e.code,
                        message,
                        failure: e.failure,
                    }
                });
                return matches!(self.state, State::Pending { .. }) && (refused || not_taken);
            }
            _ => {}
        }
        false
    }

    /// Hand over what the client gathered and notice a stop. True when the
    /// session takes no more requests.
    fn settle(&mut self, events: &mut Vec<Event>) -> bool {
        self.drain(events);
        let Some(client) = &mut self.client else {
            return true;
        };
        let guard = client.capture_ended().map(str::to_string);
        if self.state == State::Stopped || !(client.stopped() || guard.is_some()) {
            return self.state == State::Stopped;
        }
        if let Some(why) = guard {
            events.push(Event::Log(format!("capture stopped: {why}")));
            // The brain must not go on with a task it can no longer see.
            if let Err(e) = client.stop() {
                events.push(Event::Log(format!("stop not sent: {e}")));
            }
            self.drain(events);
        }
        if let Some(client) = &mut self.client {
            client.idle_capture();
        }
        self.state = State::Stopped;
        events.push(Event::Stopped);
        true
    }

    /// The request is over: no frame until the next one.
    fn rest(&mut self, events: &mut Vec<Event>) {
        if let Some(client) = &mut self.client {
            client.idle_capture();
        }
        self.state = State::Idle;
        events.push(Event::Idle);
    }

    fn close(&mut self, why: Result<(), String>, events: &mut Vec<Event>) {
        if let Some(client) = &mut self.client {
            client.release_input();
            client.end_confirm();
        }
        self.drain(events);
        self.client = None;
        self.state = State::Closed;
        events.push(Event::Closed(why));
    }

    /// Take, not copy: a session that lives for days must not grow.
    fn drain(&mut self, events: &mut Vec<Event>) {
        let Some(c) = &mut self.client else { return };
        events.extend(std::mem::take(&mut c.results).into_iter().map(Event::Result));
        events.extend(std::mem::take(&mut c.steps).into_iter().map(Event::Did));
        events.extend(std::mem::take(&mut c.said).into_iter().map(Event::Said));
        events.extend(std::mem::take(&mut c.pointed).into_iter().map(Event::Pointed));
        events.extend(std::mem::take(&mut c.confirms).into_iter().map(Event::Confirm));
        events.extend(std::mem::take(&mut c.labels).into_iter().map(Event::Label));
        let released = std::mem::take(&mut c.released);
        if !released.is_empty() {
            events.push(Event::Released(released));
        }
        let mut log = std::mem::take(&mut c.log);
        log.extend(c.take_refusal_hints());
        events.extend(log_lines("session", log).into_iter().map(Event::Log));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::atomic::Ordering;

    use serde_json::{Value, json};

    use super::*;
    use crate::fakes::{self, FakeHandles};
    use crate::memory::learn::End;
    use crate::privacy::{CaptureScope, TargetBinding};
    use crate::protocol::{Mode, encode, ev};
    use crate::safety::{UserEvent, UserEventKind};
    use crate::transport::{Incoming, MemTransport, mem_pair};

    const APP: TargetBinding = TargetBinding {
        pid: 4242,
        start_time: 1,
    };
    const NOW: Duration = Duration::from_millis(1);

    struct Brain(MemTransport);

    impl Brain {
        fn say(&mut self, kind: &str, data: Value) {
            self.0.send_text(encode(kind, Some("s_1"), 0.0, 1, &data)).unwrap();
        }
        fn label(&mut self, label: &str) {
            self.say(ev::LABEL_UPDATED, json!({"label": label}));
        }
        fn task(&mut self, id: u32, state: &str) {
            self.say(ev::TASK_UPDATED, json!({"task_id": id, "state": state, "title": "t"}));
        }
        /// Everything the client sent since the last call: the kind of each
        /// text message, `frame` for a frame, `closed` at the end.
        fn got(&mut self) -> Vec<String> {
            let mut got = Vec::new();
            loop {
                match self.0.recv(Duration::ZERO).unwrap() {
                    Some(Incoming::Text(t)) => {
                        let v: Value = serde_json::from_str(&t).unwrap();
                        got.push(v["type"].as_str().unwrap().to_string());
                    }
                    Some(Incoming::Binary(_)) => got.push("frame".into()),
                    Some(Incoming::Closed) => {
                        got.push("closed".into());
                        return got;
                    }
                    None => return got,
                }
            }
        }
    }

    /// A consent file that holds `accepted`; None: there is no file.
    fn consent_file(name: &str, accepted: Option<&[&str]>) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("freefall-driver-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::consent::FILE);
        if let Some(names) = accepted {
            std::fs::write(&path, json!({"accepted": names}).to_string()).unwrap();
        }
        path
    }

    /// Hooks whose consent dialog would hang the session: it is never opened.
    fn hooks(path: PathBuf, user_events: UserMonitor) -> Hooks {
        Hooks {
            consent: Gate::new(Some(path), false, Box::new(|_| panic!("the driver asked a person"))),
            brain_url: "ws://127.0.0.1:8765/v1/session".into(),
            base_url: Box::new(|_| None),
            sharing: "Sharing the test screen".into(),
            user_events,
        }
    }

    fn quiet() -> UserMonitor {
        Box::new(Vec::new)
    }

    type Opened = Result<(Driver<MemTransport>, Vec<Event>), OpenError>;

    fn open_with(
        path: PathBuf,
        cfg: ClientConfig,
        user_events: UserMonitor,
        provider: &str,
    ) -> (Opened, Brain, FakeHandles) {
        let (client_end, brain_end) = mem_pair();
        let mut brain = Brain(brain_end);
        brain.say(
            ev::SESSION_CREATED,
            json!({"session": "s_1", "brain": "test", "provider": provider, "decider": "local", "stt": "off"}),
        );
        let (backends, h) = fakes::backends(cfg.scope.binding());
        let opened = Driver::open(cfg, client_end, backends, None, hooks(path, user_events));
        (opened, brain, h)
    }

    /// An open session that needs no more consent.
    fn open_cfg(cfg: ClientConfig, user_events: UserMonitor) -> (Driver<MemTransport>, Brain, FakeHandles) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let name = format!("ok{}", N.fetch_add(1, Ordering::SeqCst));
        let path = consent_file(&name, Some(&[]));
        let (opened, mut brain, h) = open_with(path, cfg, user_events, "fake:demo");
        let (driver, _) = opened.expect("open");
        assert_eq!(brain.got(), [ev::SESSION_CREATE]);
        (driver, brain, h)
    }

    fn open() -> (Driver<MemTransport>, Brain, FakeHandles) {
        open_cfg(ClientConfig::new("test"), quiet())
    }

    fn background() -> ClientConfig {
        let mut cfg = ClientConfig::new("test");
        cfg.mode = Mode::Background;
        cfg.scope = CaptureScope::Private {
            display: 1,
            binding: APP,
            name: "Fixture".into(),
        };
        cfg
    }

    /// Step until the brain has nothing more to say.
    fn steps(d: &mut Driver<MemTransport>) -> Vec<Event> {
        (0..12).flat_map(|_| d.step(NOW).unwrap_or_default()).collect()
    }

    fn ask(d: &mut Driver<MemTransport>, text: &str) -> Vec<Event> {
        d.send(Command::Ask(text.into())).unwrap()
    }

    fn count(got: &[String], what: &str) -> usize {
        got.iter().filter(|k| *k == what).count()
    }

    #[test]
    fn a_missing_yes_closes_the_session_with_nothing_sent_and_nobody_asked() {
        for (accepted, first_time) in [(None, true), (Some(&["OpenAI"][..]), false)] {
            let path = consent_file(&format!("missing-{first_time}"), accepted);
            let (opened, mut brain, h) = open_with(path, ClientConfig::new("test"), quiet(), "anthropic:claude");
            let Err(OpenError::NeedsConsent(request)) = opened else {
                panic!("opened without a yes");
            };
            assert_eq!(request.recipients, ["Anthropic"]);
            assert_eq!(request.new, ["Anthropic"]);
            assert_eq!(request.first_time, first_time);
            assert_eq!(brain.got(), [ev::SESSION_CREATE, "closed"]);
            assert_eq!(*h.grabs.borrow(), 0);
        }
        // Everything local still needs the first yes; an unreadable file is none.
        let path = consent_file("local", None);
        std::fs::write(&path, "{not json").unwrap();
        let (opened, _, _) = open_with(path, ClientConfig::new("test"), quiet(), "fake:demo");
        assert!(matches!(opened, Err(OpenError::NeedsConsent(r)) if r.first_time && r.recipients.is_empty()));
    }

    #[test]
    fn opening_says_who_receives_what_before_any_frame() {
        let path = consent_file("order", Some(&["Anthropic"]));
        let (opened, mut brain, h) = open_with(path, ClientConfig::new("test"), quiet(), "anthropic:claude");
        let (_driver, events) = opened.unwrap();
        assert!(
            matches!(&events[0], Event::Log(l) if l.starts_with(NOT_VERIFIED)),
            "{events:?}"
        );
        assert!(events.contains(&Event::Recipients(vec!["Anthropic".into()])));
        assert!(events.contains(&Event::Sharing("Sharing the test screen".into())));
        assert_eq!(brain.got(), [ev::SESSION_CREATE], "no frame, no text");
        assert_eq!(*h.grabs.borrow(), 0);
    }

    #[test]
    fn what_is_remembered_goes_only_where_the_user_agreed() {
        let (mut d, mut brain, _) = open();
        brain.got();
        let say = |d: &mut Driver<MemTransport>, text: &str, to: &Goes| {
            d.send(Command::Memory {
                text: text.into(),
                to: to.clone(),
            })
        };
        let here = Goes::To("Anthropic".into());
        // `open` has no owner token, so the brain did not prove itself.
        assert_eq!(d.planner, Goes::Off);
        for to in [&Goes::Off, &Goes::Here, &here] {
            assert!(say(&mut d, "call me boss", to).is_err(), "{to:?}");
        }
        d.planner = here.clone();
        for to in [Goes::Off, Goes::Here, Goes::To("OpenAI".into())] {
            assert!(say(&mut d, "call me boss", &to).is_err(), "{to:?}");
        }
        assert!(say(&mut d, &"a".repeat(LONGEST_MEMORY + 1), &here).is_err());
        assert!(brain.got().is_empty(), "nothing went out");
        assert_eq!(say(&mut d, "call me boss", &here), Ok(Vec::new()));
        // Forgetting asks nothing, and neither is a request.
        assert_eq!(say(&mut d, "", &Goes::Off), Ok(Vec::new()));
        assert_eq!(brain.got(), [ev::MEMORY_SET, ev::MEMORY_SET]);
        assert_eq!(d.state, State::Idle);
        d.send(Command::Close).unwrap();
        assert!(say(&mut d, "call me boss", &here).is_err());
    }

    #[test]
    fn a_brain_that_does_not_prove_the_token_gets_nothing() {
        let mut cfg = ClientConfig::new("test");
        cfg.owner_token = Some("k".repeat(64));
        let path = consent_file("unproven", Some(&[]));
        let (opened, mut brain, h) = open_with(path, cfg, quiet(), "fake:demo");
        assert!(matches!(opened, Err(OpenError::Failed(e)) if e == crate::session::NOT_OURS));
        assert_eq!(brain.got(), [ev::SESSION_CREATE, "closed"]);
        assert_eq!(*h.grabs.borrow(), 0);
    }

    #[test]
    fn two_requests_in_one_session_each_with_a_frame_of_its_own() {
        let (mut d, mut brain, h) = open();
        for n in 1..=2 {
            ask(&mut d, "hello");
            let got = brain.got();
            assert_eq!(got[0], "frame", "the frame goes out before the request");
            assert_eq!(got.last().unwrap(), ev::INPUT_TEXT_APPEND);
            assert_eq!(*h.grabs.borrow(), n);
            assert_eq!(
                d.send(Command::Ask("more".into())),
                Err("a request is still running".into())
            );
            brain.task(n, "active");
            brain.label("Thinking");
            brain.say(ev::SAY, json!({"text": "hi"}));
            // A task the model opened and closed on the way is not the end.
            brain.task(90 + n, "done");
            let events = steps(&mut d);
            assert!(events.contains(&Event::Said("hi".into())), "{events:?}");
            assert!(!events.contains(&Event::Idle), "{events:?}");
            assert_eq!(*h.idles.borrow(), n - 1);
            brain.task(n, "done");
            brain.label("Listening");
            let events = steps(&mut d);
            assert_eq!(events.last(), Some(&Event::Idle), "{events:?}");
            assert_eq!(*h.idles.borrow(), n, "capture let go once per request");
            assert!(brain.got().is_empty(), "no request, no frame");
        }
    }

    #[test]
    fn a_resting_label_older_than_the_request_does_not_end_it() {
        let (mut d, mut brain, _h) = open();
        brain.label("Listening"); // sent right after session.created
        ask(&mut d, "hello");
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.task(1, "active");
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.label("Working");
        brain.task(1, "done");
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.label("Listening");
        assert!(steps(&mut d).contains(&Event::Idle));
    }

    #[test]
    fn a_task_that_ends_without_a_label_after_it_ends_the_request_too() {
        // Cancelled before it began: the label comes first.
        let (mut d, mut brain, _h) = open();
        ask(&mut d, "hello");
        brain.label("Listening");
        brain.task(1, "stopped");
        assert!(steps(&mut d).contains(&Event::Idle));
        // An instant command that fails early: no label at all.
        ask(&mut d, "scroll down");
        brain.say(ev::ERROR, json!({"code": "instant", "message": "no frame"}));
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.task(2, "stopped");
        assert!(steps(&mut d).contains(&Event::Idle));
        // An older task reported again (a new note) is not this request's end.
        ask(&mut d, "hello");
        brain.task(1, "stopped");
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.task(3, "active");
        brain.label("Thinking");
        brain.task(3, "done");
        assert!(!steps(&mut d).contains(&Event::Idle));
        brain.label("Listening");
        assert!(steps(&mut d).contains(&Event::Idle));
    }

    #[test]
    fn a_request_the_brain_does_not_take_ends_at_once() {
        for code in REFUSED_REQUEST {
            let (mut d, mut brain, _h) = open();
            ask(&mut d, "hello");
            brain.say(ev::ERROR, json!({"code": code, "message": "type \"hunter2\" m"}));
            let events = steps(&mut d);
            let refused = events.iter().find_map(|e| match e {
                Event::Refused { code, message } => Some((code.as_str(), message.as_str())),
                _ => None,
            });
            assert_eq!(refused, Some((code, "type [typed 7 chars] m")), "{events:?}");
            assert_eq!(events.last(), Some(&Event::Idle));
        }
        // `bad_event`: the end only while no task has started.
        let (mut d, mut brain, _h) = open();
        ask(&mut d, "hello");
        brain.task(1, "active");
        let busy = json!({"code": "bad_event", "message": "busy"});
        brain.say(ev::ERROR, busy.clone());
        let events = steps(&mut d);
        assert!(events.iter().any(|e| matches!(e, Event::BrainError { .. })) && !events.contains(&Event::Idle));
        let (mut d, mut brain, _h) = open();
        ask(&mut d, "hello");
        brain.say(ev::ERROR, busy);
        assert_eq!(steps(&mut d).last(), Some(&Event::Idle));
    }

    #[test]
    fn frames_go_out_only_while_a_request_runs() {
        let (mut d, mut brain, _h) = open();
        d.frame_every = Duration::ZERO;
        steps(&mut d);
        assert_eq!(brain.got().len(), 0, "idle: no frame");
        ask(&mut d, "hello");
        assert_eq!(count(&brain.got(), "frame"), 1);
        d.step(NOW).unwrap();
        d.step(NOW).unwrap();
        assert_eq!(count(&brain.got(), "frame"), 2, "one a turn when they are due");
        // Not due yet: none.
        d.frame_every = Duration::from_secs(600);
        d.step(NOW).unwrap();
        assert_eq!(count(&brain.got(), "frame"), 0);
        brain.task(1, "done");
        brain.label("Listening");
        d.frame_every = Duration::ZERO;
        steps(&mut d);
        brain.got();
        steps(&mut d);
        assert_eq!(brain.got().len(), 0, "idle again");
    }

    /// A session with a brain the app started, which sends a voice to OpenAI.
    fn open_voice(user_events: UserMonitor) -> (Driver<MemTransport>, Brain, FakeHandles) {
        let (mut d, brain, h) = open_cfg(ClientConfig::new("test"), user_events);
        d.speech = Speech::To("OpenAI".into());
        (d, brain, h)
    }

    fn said(ms: usize) -> Command {
        let mut what = Recording::default();
        what.push(&[7, 1].repeat(ms * 24));
        Command::Speech {
            what: Arc::new(what),
            to: Speech::To("OpenAI".into()),
        }
    }

    #[test]
    fn what_was_said_goes_out_whole_and_after_a_picture_of_now() {
        let (mut d, mut brain, _h) = open_voice(quiet());
        d.send(said(110_000)).unwrap();
        let (mut pictures, mut sound, mut number, mut ended) = (0, 0, 0, false);
        while let Some(message) = brain.0.recv(Duration::ZERO).unwrap() {
            match message {
                Incoming::Binary(b) => {
                    let (kind, _, seq, payload) = crate::media::decode(&b).unwrap();
                    assert!(!ended, "nothing after the end");
                    if kind == crate::media::MediaKind::ScreenFrame {
                        assert_eq!(sound, 0, "the picture comes first");
                        pictures += 1;
                        continue;
                    }
                    assert_eq!((kind, seq), (crate::media::MediaKind::AudioIn, number + 1));
                    assert_eq!(payload.len(), crate::voice::CHUNK);
                    number = seq;
                    sound += payload.len();
                }
                Incoming::Text(t) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    ended |= v["type"] == ev::INPUT_AUDIO_END;
                }
                Incoming::Closed => panic!("closed"),
            }
        }
        assert_eq!((pictures, number, sound, ended), (1, 2750, 110 * 48_000, true));
        // From here it is a request like a typed one.
        assert!(d.send(Command::Ask("more".into())).is_err());
        brain.task(1, "active");
        brain.label("Working");
        brain.task(1, "done");
        brain.label("Listening");
        assert_eq!(steps(&mut d).last(), Some(&Event::Idle));
    }

    #[test]
    fn a_voice_goes_only_where_the_user_agreed() {
        // This brain proved nothing: whatever it reports, it hears nothing.
        let (d, _brain, _h) = open();
        assert_eq!(d.speech(), &Speech::Off);
        for speech in [Speech::Off, Speech::Here, Speech::To("Google".into())] {
            let (mut d, mut brain, h) = open_voice(quiet());
            d.speech = speech;
            assert!(d.send(said(500)).is_err());
            assert!(brain.got().is_empty() && *h.grabs.borrow() == 0);
            ask(&mut d, "typed goes on");
            assert_eq!(brain.got().last().unwrap(), ev::INPUT_TEXT_APPEND);
        }
        // Not even while something runs.
        let (mut d, mut brain, _h) = open_voice(quiet());
        ask(&mut d, "hello");
        brain.got();
        d.speech = Speech::Here;
        assert!(d.send(said(500)).is_err());
        assert!(brain.got().is_empty());
    }

    #[test]
    fn a_stop_comes_before_what_was_said() {
        let (mut d, mut brain, h) = open_voice(quiet());
        d.stop_flag().store(true, Ordering::SeqCst);
        assert_eq!(d.send(said(500)).unwrap().last(), Some(&Event::Stopped));
        assert_eq!(brain.got(), [ev::INPUT_NACK]);
        assert_eq!(*h.grabs.borrow(), 0);
        assert!(d.send(said(500)).is_err());
        // In the middle: the brain is told to drop it, and hears no end of it.
        let polls = Rc::new(RefCell::new(0));
        let flag: Rc<RefCell<Option<Arc<AtomicBool>>>> = Rc::default();
        let (p, f) = (polls.clone(), flag.clone());
        let (mut d, mut brain, _h) = open_voice(Box::new(move || {
            *p.borrow_mut() += 1;
            if *p.borrow() == 6
                && let Some(flag) = &*f.borrow()
            {
                flag.store(true, Ordering::SeqCst);
            }
            Vec::new()
        }));
        *flag.borrow_mut() = Some(d.stop_flag());
        assert_eq!(d.send(said(2000)).unwrap().last(), Some(&Event::Stopped));
        let got = brain.got();
        assert!((2..20).contains(&count(&got, "frame")), "{got:?}");
        assert_eq!(count(&got, ev::INPUT_AUDIO_END), 0);
        assert_eq!(got.last().unwrap(), ev::INPUT_NACK);
    }

    #[test]
    fn what_was_said_always_comes_to_an_end() {
        for code in ["audio", "audio_empty", "audio_busy", "missing_key"] {
            let error = json!({"code": code, "message": "No speech heard"});
            let refused = |events: &[Event]| events.iter().any(|e| matches!(e, Event::Refused { .. }));
            let (mut d, mut brain, _h) = open_voice(quiet());
            d.send(said(500)).unwrap();
            brain.say(ev::ERROR, error.clone());
            let events = steps(&mut d);
            assert!(
                refused(&events) && events.last() == Some(&Event::Idle),
                "{code}: {events:?}"
            );
            // With a task it is about something said meanwhile.
            d.send(said(500)).unwrap();
            brain.task(1, "active");
            brain.label("Working");
            steps(&mut d);
            d.send(said(500)).unwrap();
            if code == "missing_key" {
                continue;
            }
            brain.say(ev::ERROR, error.clone());
            let events = steps(&mut d);
            assert!(
                !refused(&events) && !events.contains(&Event::Idle),
                "{code}: {events:?}"
            );
            // And it never ends a request that was typed.
            let (mut d, mut brain, _h) = open_voice(quiet());
            ask(&mut d, "hello");
            d.send(said(500)).unwrap();
            brain.say(ev::ERROR, error);
            assert!(!steps(&mut d).contains(&Event::Idle), "{code}");
        }
        // A spoken stop word with nothing running.
        let (mut d, mut brain, _h) = open_voice(quiet());
        brain.label("Paused"); // older than what was said
        let events = d.send(said(500)).unwrap();
        assert!(events.contains(&Event::Label("Paused".into())));
        assert!(!steps(&mut d).contains(&Event::Idle));
        assert_eq!(d.send(said(500)), Err("still working on what was said before".into()));
        brain.label("Paused");
        assert_eq!(steps(&mut d).last(), Some(&Event::Idle));
        ask(&mut d, "typed");
        brain.label("Paused");
        assert!(!steps(&mut d).contains(&Event::Idle), "not for a typed one");
    }

    #[test]
    fn no_answer_to_what_was_said_closes_the_session() {
        let (mut d, mut brain, _h) = open_voice(quiet());
        d.speech_limit = Duration::ZERO;
        d.send(said(500)).unwrap();
        let events = d.step(NOW).unwrap();
        assert!(
            matches!(&events[..], [.., Event::Refused { message, .. }, Event::Closed(Err(_))] if message == NO_ANSWER),
            "{events:?}"
        );
        assert_eq!(brain.got().last().unwrap(), "closed");
        // A task came, or it was typed: no limit.
        for speak in [true, false] {
            let (mut d, mut brain, _h) = open_voice(quiet());
            if speak {
                d.send(said(500)).unwrap();
                brain.task(1, "active");
                steps(&mut d);
            } else {
                ask(&mut d, "hello");
            }
            d.speech_limit = Duration::ZERO;
            assert!(!steps(&mut d).iter().any(|e| matches!(e, Event::Closed(_))));
        }
    }

    #[test]
    fn a_stopped_session_takes_no_request_and_sends_nothing() {
        let (mut d, mut brain, h) = open();
        let flag = d.stop_flag();
        std::thread::spawn(move || flag.store(true, Ordering::SeqCst))
            .join()
            .unwrap();
        // Set while idle and seen first by the request itself.
        assert_eq!(ask(&mut d, "hello").last(), Some(&Event::Stopped));
        assert_eq!(brain.got(), [ev::INPUT_NACK], "told, but no frame and no text");
        assert_eq!(*h.grabs.borrow(), 0);
        for _ in 0..3 {
            let events = steps(&mut d);
            assert!(events.is_empty(), "said once: {events:?}");
            assert_eq!(
                d.send(Command::Ask("again".into())),
                Err("session stopped: open a new one".into())
            );
        }
        assert!(brain.got().is_empty());
        assert_eq!(d.send(Command::Close).unwrap().last(), Some(&Event::Closed(Ok(()))));
        assert_eq!(brain.got(), ["closed"]);
        assert!(d.step(NOW).is_err());
        assert_eq!(d.send(Command::Ask("x".into())), Err("session closed".into()));
        assert_eq!(d.send(Command::Close), Ok(Vec::new()), "closing twice is fine");
    }

    #[test]
    fn the_stop_flag_lands_between_two_commands_of_a_batch() {
        // The monitor is polled before every command: here it stands in for
        // the UI thread that sets the flag while the first command runs.
        let flag: Rc<RefCell<Option<Arc<AtomicBool>>>> = Rc::default();
        let polls = Rc::new(RefCell::new(0));
        let (f, p) = (flag.clone(), polls.clone());
        let monitor = Box::new(move || {
            *p.borrow_mut() += 1;
            // Request: 1. Turn: 2. Before the first command: 3, then set.
            if *p.borrow() == 3
                && let Some(flag) = &*f.borrow()
            {
                flag.store(true, Ordering::SeqCst);
            }
            Vec::new()
        });
        let (mut d, mut brain, h) = open_cfg(background(), monitor);
        *flag.borrow_mut() = Some(d.stop_flag());
        ask(&mut d, "click twice");
        brain.got();
        let cmd = |id: &str| json!({"cmd_id": id, "line": "click 10 10", "frame_seq": 1, "mode": "background"});
        brain.say(ev::COMMANDS, json!({"cmds": [cmd("c1"), cmd("c2")]}));
        let events = steps(&mut d);
        let results: Vec<(&str, bool)> = events
            .iter()
            .filter_map(|e| match e {
                Event::Result(r) => Some((r.cmd_id.as_str(), r.ok)),
                _ => None,
            })
            .collect();
        assert_eq!(results, [("c1", true), ("c2", false)], "{events:?}");
        // For the memory: only what was done, in fixed words.
        let did = events.iter().filter_map(|e| match e {
            Event::Did(step) => Some(step.clone()),
            _ => None,
        });
        let click = Step {
            kind: "click",
            mode: "background",
            end: End::Done(None),
        };
        assert_eq!(did.collect::<Vec<_>>(), [click]);
        assert!(events.contains(&Event::Stopped));
        assert_eq!(count(&brain.got(), ev::INPUT_NACK), 1);
        // One click went out: a move, a press and a release.
        let downs = h
            .posted
            .borrow()
            .iter()
            .filter(|(_, e)| format!("{e:?}").contains("MouseDown"))
            .count();
        assert_eq!(downs, 1);
    }

    #[test]
    fn escape_twice_stops_the_session_and_lets_go_of_what_is_held() {
        let esc = |t| UserEvent {
            kind: UserEventKind::KeyDown { escape: true },
            tag: 0,
            t,
        };
        let queue = Rc::new(RefCell::new(Vec::new()));
        let q = queue.clone();
        let mut cfg = background();
        cfg.mode = Mode::Drive;
        cfg.drive_consent = true;
        let (mut d, mut brain, h) = open_cfg(cfg, Box::new(move || std::mem::take(&mut *q.borrow_mut())));
        ask(&mut d, "hold it");
        let hold = json!({"cmd_id": "c1", "line": "hold shift", "frame_seq": 1, "mode": "drive"});
        brain.say(ev::COMMANDS, json!({"cmds": [hold]}));
        steps(&mut d);
        assert_eq!(h.held.borrow().names(), ["shift"]);
        queue.borrow_mut().extend([esc(1.0), esc(1.2)]);
        let events = steps(&mut d);
        assert!(events.contains(&Event::Released(vec!["shift".into()])), "{events:?}");
        assert_eq!(events.iter().filter(|e| **e == Event::Stopped).count(), 1);
        assert!(h.held.borrow().names().is_empty());
        assert!(d.send(Command::Ask("again".into())).is_err());
    }

    #[test]
    fn a_target_that_exited_stops_the_session() {
        let (mut d, mut brain, h) = open_cfg(background(), quiet());
        d.frame_every = Duration::ZERO;
        ask(&mut d, "hello");
        brain.got();
        h.alive.borrow_mut().clear();
        let events = steps(&mut d);
        assert!(events.contains(&Event::Stopped), "{events:?}");
        let got = brain.got();
        assert_eq!(count(&got, "frame"), 0, "{got:?}");
        assert_eq!(count(&got, ev::INPUT_NACK), 1, "the brain stops the task");
    }

    #[test]
    fn a_brain_that_goes_away_closes_the_session_once() {
        let (mut d, brain, _h) = open();
        drop(brain);
        let events = d.step(NOW).unwrap();
        assert!(matches!(events.last(), Some(Event::Closed(Err(_)))), "{events:?}");
        assert!(d.step(NOW).is_err());
    }

    #[test]
    fn a_question_reaches_the_user_and_the_answer_reaches_the_brain() {
        let mut cfg = ClientConfig::new("test");
        cfg.confirm = crate::safety::ConfirmPolicy::Ask;
        cfg.confirm_wait = Duration::from_secs(1);
        let (mut d, mut brain, _h) = open_cfg(cfg, quiet());
        ask(&mut d, "send it");
        brain.got();
        let question = |d: &mut Driver<MemTransport>, brain: &mut Brain, id: &str| {
            let r = json!({"confirm_id": id, "cmd_id": "c1", "summary": "press return (send)", "countdown_s": 60});
            brain.say(ev::CONFIRM_REQUEST, r);
            let events = d.step(NOW).unwrap();
            assert!(
                matches!(&events[..], [Event::Confirm(confirm::Event::Asked { id: i, .. })] if i == id),
                "{events:?}"
            );
        };
        let end = |events: &[Event]| {
            events.iter().find_map(|e| match e {
                Event::Confirm(confirm::Event::Closed { approved, end, .. }) => Some((*approved, *end)),
                _ => None,
            })
        };
        let answer = |approve| Command::AnswerConfirm {
            id: "k1".into(),
            approve,
        };
        question(&mut d, &mut brain, "k1");
        assert_eq!(end(&d.send(answer(true)).unwrap()), None, "too soon");
        d.send(Command::HoldConfirm(true)).unwrap();
        // The drawing commands do not end the question.
        for command in [
            Command::ClearDrawings,
            Command::PauseDrawing(true),
            Command::PauseDrawing(false),
        ] {
            assert_eq!(d.send(command), Ok(vec![]));
        }
        std::thread::sleep(confirm::SETTLE);
        assert_eq!(
            end(&d.send(answer(true)).unwrap()),
            Some((true, confirm::End::Answered))
        );
        assert_eq!(d.send(answer(false)), Ok(Vec::new()), "it is over");
        // Nobody answers: no, while the driver just steps.
        question(&mut d, &mut brain, "k2");
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut events = Vec::new();
        while end(&events).is_none() {
            assert!(Instant::now() < deadline, "still open: {events:?}");
            events = d.step(Duration::from_secs(20)).unwrap();
        }
        assert_eq!(end(&events), Some((false, confirm::End::TimedOut)));
        // Closing the session, and a stop, are a no too.
        question(&mut d, &mut brain, "k3");
        let events = d.send(Command::Close).unwrap();
        assert_eq!(end(&events), Some((false, confirm::End::SessionEnded)));
        assert_eq!(events.last(), Some(&Event::Closed(Ok(()))));
        assert_eq!(count(&brain.got(), ev::CONFIRM_REPLY), 3);
        assert!(d.send(answer(true)).is_err());
        let (mut d, _brain, _h) = open();
        d.stop_flag().store(true, Ordering::SeqCst);
        steps(&mut d);
        assert_eq!(d.send(answer(true)), Err("session stopped: open a new one".into()));
        assert!(d.send(Command::ClearDrawings).is_err());
    }

    /// Drive, with a hand that does what the test says.
    #[test]
    fn in_drive_a_yes_waits_for_the_hand_and_everything_else_still_wins() {
        use crate::safety::{UserEvent, UserEventKind as K};
        let ended = |events: &[Event]| {
            events.iter().find_map(|e| match e {
                Event::Confirm(confirm::Event::Closed { approved, end, .. }) => Some((*approved, *end)),
                _ => None,
            })
        };
        let esc = K::KeyDown { escape: true };
        // What the hand does in the first turns after the yes, if anything.
        for (hand, for_ms, want, least, most) in [
            (None, 0, (true, confirm::End::Answered), 300, 700),
            (Some(K::MouseMove), 500, (true, confirm::End::Answered), 750, 1300),
            (Some(K::MouseMove), 9000, (true, confirm::End::Answered), 1500, 1900),
            (Some(esc), 60, (false, confirm::End::Escape), 0, 250),
        ] {
            let now: std::rc::Rc<std::cell::Cell<Option<K>>> = std::rc::Rc::default();
            let seen = now.clone();
            let mut cfg = ClientConfig::new("test");
            cfg.mode = Mode::Drive;
            cfg.drive_consent = true;
            cfg.confirm = crate::safety::ConfirmPolicy::Ask;
            let monitor = Box::new(move || {
                let event = |kind| UserEvent { kind, tag: 0, t: 1.0 };
                seen.get().map(event).into_iter().collect::<Vec<_>>()
            });
            let (mut d, mut brain, _h) = open_cfg(cfg, monitor);
            ask(&mut d, "send it");
            brain.got();
            let r = json!({"confirm_id": "k", "cmd_id": "c1", "summary": "press return", "countdown_s": 60});
            brain.say(ev::CONFIRM_REQUEST, r);
            d.step(NOW).unwrap();
            std::thread::sleep(confirm::SETTLE);
            let yes = Command::AnswerConfirm {
                id: "k".into(),
                approve: true,
            };
            let (said, mut end) = (Instant::now(), ended(&d.send(yes.clone()).unwrap()));
            assert_eq!(end, None, "{hand:?}: not at once");
            while end.is_none() {
                assert!(said.elapsed() < Duration::from_secs(5), "{hand:?}: still open");
                now.set(hand.filter(|_| said.elapsed() < Duration::from_millis(for_ms)));
                end = ended(&d.step(Duration::from_millis(20)).unwrap());
            }
            let took = said.elapsed().as_millis();
            assert_eq!(end, Some(want), "{hand:?}");
            assert!((least..=most).contains(&took), "{hand:?} for {for_ms} ms: {took} ms");
            assert_eq!(count(&brain.got(), ev::CONFIRM_REPLY), 1, "one answer");
        }
    }

    #[test]
    fn nothing_piles_up_in_a_long_session() {
        let (mut d, mut brain, _h) = open();
        for _ in 0..50 {
            brain.say(ev::SAY, json!({"text": "again"}));
            brain.label("Working");
            d.step(NOW).unwrap();
            d.step(NOW).unwrap();
        }
        let c = d.client.as_ref().unwrap();
        assert!(c.said.is_empty() && c.labels.is_empty() && c.results.is_empty() && c.log.is_empty());
        assert!(
            d.send(Command::Ask("  ".into())).is_err(),
            "an empty request is not sent"
        );
    }
}
