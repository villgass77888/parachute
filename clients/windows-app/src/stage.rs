//! A stage for `--self-test` and the tests: a brain that answers from memory,
//! a screen that is a picture in the program, and hands that only take notes.
//! Nothing here can see or touch the real computer.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use freefall_client_core::driver::{Driver, Event, Hooks, OpenError};
use freefall_client_core::fakes::{self, FakeHandles, OverlayHandles, Shown};
use freefall_client_core::media::{self, MediaKind};
use freefall_client_core::owner;
use freefall_client_core::privacy::{CaptureScope, TargetBinding};
use freefall_client_core::protocol::{Mode, encode, ev};
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use freefall_windows::brain::Launch;
use serde_json::{Value, json};

use crate::consent::Consent;
use crate::screens::Shared;
use crate::session::{self, Connect, Job, Memo, Plan, Scope, What};
use crate::supervisor::Ready;

/// A request in `mode`.
pub fn job(run: u64, mode: Mode) -> Job {
    Job {
        run,
        what: What::Text(format!("request {run}")),
        plan: Plan {
            mode,
            scope: Scope::Screen(Shared::default()),
            drive_consent: false,
            hide_password_managers: true,
            confirm_risky: true,
            confirm_wait: freefall_client_core::confirm::WAIT,
            draw: true,
        },
        names: Launch {
            planner: "fake:demo".into(),
            decider: None,
            stt: None,
            base_urls: Default::default(),
            keys: Default::default(),
            folder: PathBuf::new(),
        },
        memory: Memo::default(),
    }
}

struct Opened {
    brain: MemTransport,
    screen: FakeHandles,
    overlay: OverlayHandles,
    /// The brain has seen the end of the connection.
    closed: bool,
}

#[derive(Default)]
struct Played {
    opened: RefCell<Vec<Opened>>,
    requests: RefCell<Vec<String>>,
    told_to_stop: Cell<bool>,
    /// The answers the brain got to its questions.
    replies: RefCell<Vec<(String, bool)>>,
    /// What it heard about its drawings: `paused`, `cleared` and so on.
    drawings: RefCell<Vec<String>>,
    provider: RefCell<Option<String>>,
    /// The brain's speech-to-text; None: off.
    stt: RefCell<Option<String>>,
    /// How much of the user's voice it got.
    sound: Cell<usize>,
    refuse: RefCell<Option<String>>,
    /// The `error` event that ends a task, in place of "done".
    fail: RefCell<Option<Value>>,
    /// Requests that are not answered yet.
    hold: Cell<bool>,
    open: Cell<u64>,
    done: Cell<u64>,
    when_opening: RefCell<Option<Box<dyn FnOnce()>>>,
    /// What each session said it may do: the data of `session.create`.
    created: RefCell<Vec<Value>>,
}

#[derive(Clone, Default)]
pub struct Stage(Rc<Played>);

fn say(brain: &mut MemTransport, kind: &str, data: Value) {
    let _ = brain.send_text(encode(kind, Some("s_1"), 0.0, 1, &data));
}

fn prove(mut brain: MemTransport, token: &str, mut created: Value) -> (MemTransport, Value) {
    let mut asked = Value::Null;
    if let Ok(Some(Incoming::Text(create))) = brain.recv(Duration::from_secs(5)) {
        let create: Value = serde_json::from_str(&create).unwrap_or_default();
        let nonce = create["data"]["owner_nonce"].as_str().unwrap_or_default();
        created["owner_proof"] = owner::proof(token, owner::Role::Brain, nonce).into();
        say(&mut brain, ev::SESSION_CREATED, created);
        asked = create["data"].clone();
    }
    (brain, asked)
}

impl Stage {
    pub fn opened(&self) -> usize {
        self.0.opened.borrow().len()
    }

    pub fn closed(&self) -> usize {
        self.read();
        self.0.opened.borrow().iter().filter(|o| o.closed).count()
    }

    pub fn created(&self) -> Vec<Value> {
        self.read();
        self.0.created.borrow().clone()
    }

    /// The keys and buttons the newest session holds down.
    pub fn held(&self) -> Vec<String> {
        let opened = self.0.opened.borrow();
        opened
            .last()
            .map(|o| o.screen.held.borrow().names())
            .unwrap_or_default()
    }

    /// The texts the brain got.
    pub fn requests(&self) -> Vec<String> {
        self.read();
        self.0.requests.borrow().clone()
    }

    pub fn told_to_stop(&self) -> bool {
        self.read();
        self.0.told_to_stop.get()
    }

    /// How often a picture of the made-up screen was taken.
    pub fn frames(&self) -> u32 {
        self.0.opened.borrow().iter().map(|o| *o.screen.grabs.borrow()).sum()
    }

    /// Input that would have gone to another program.
    pub fn posted(&self) -> usize {
        let opened = self.0.opened.borrow();
        let inputs = opened.iter().map(|o| o.screen.posted.borrow().len());
        inputs.sum::<usize>() + opened.iter().map(|o| o.screen.acted.borrow().len()).sum::<usize>()
    }

    /// Who the brain says its model is from.
    pub fn provider(&self, spec: &str) {
        *self.0.provider.borrow_mut() = Some(spec.into());
    }

    /// What the brain says turns speech into text.
    pub fn hears(&self, stt: &str) {
        *self.0.stt.borrow_mut() = Some(stt.into());
    }

    /// The bytes of the user's voice that reached the brain.
    pub fn sound(&self) -> usize {
        self.read();
        self.0.sound.get()
    }

    /// The brain begins with what it was asked.
    pub fn active(&self) {
        if let Some(o) = self.0.opened.borrow_mut().last_mut() {
            say(
                &mut o.brain,
                ev::TASK_UPDATED,
                json!({"task_id": 1, "state": "active", "title": "a task", "origin": "user"}),
            );
        }
    }

    pub fn refuse(&self, why: &str) {
        *self.0.refuse.borrow_mut() = Some(why.into());
    }

    /// Tasks begin and then fail, with this for the `error` event.
    pub fn fail(&self, error: Value) {
        *self.0.fail.borrow_mut() = Some(error);
    }

    /// Let requests wait for their answer.
    pub fn hold(&self, on: bool) {
        self.0.hold.set(on);
    }

    /// The brain asks before a risky step.
    pub fn question(&self, id: &str, summary: &str) {
        if let Some(o) = self.0.opened.borrow_mut().last_mut() {
            let asks = json!({"confirm_id": id, "cmd_id": "c1", "summary": summary, "countdown_s": 60});
            say(&mut o.brain, ev::CONFIRM_REQUEST, asks);
        }
    }

    pub fn replies(&self) -> Vec<(String, bool)> {
        self.read();
        self.0.replies.borrow().clone()
    }

    pub fn heard_of_drawings(&self) -> Vec<String> {
        self.read();
        self.0.drawings.borrow().clone()
    }

    /// What the newest session was told to show.
    pub fn shown(&self) -> Vec<Shown> {
        let opened = self.0.opened.borrow();
        opened
            .last()
            .map(|o| o.overlay.shown.borrow().clone())
            .unwrap_or_default()
    }

    /// The brain sends these command lines, about the newest picture.
    pub fn lines(&self, lines: &[&str]) {
        if let Some(o) = self.0.opened.borrow_mut().last_mut() {
            let frame = *o.screen.grabs.borrow();
            let commands: Vec<Value> = lines
                .iter()
                .map(|l| json!({"cmd_id": l, "line": l, "frame_seq": frame}))
                .collect();
            say(&mut o.brain, ev::COMMANDS, json!({ "cmds": commands }));
        }
    }

    /// Runs once, while the next session is being opened.
    pub fn when_opening(&self, act: impl FnOnce() + 'static) {
        *self.0.when_opening.borrow_mut() = Some(Box::new(act));
    }

    /// The newest connection breaks.
    pub fn hang_up(&self) {
        if let Some(last) = self.0.opened.borrow_mut().last_mut() {
            last.brain = mem_pair().0;
        }
    }

    fn read(&self) {
        for o in self.0.opened.borrow_mut().iter_mut().filter(|o| !o.closed) {
            while let Ok(Some(got)) = o.brain.recv(Duration::ZERO) {
                let text = match got {
                    Incoming::Text(text) => text,
                    Incoming::Binary(b) => {
                        if let Ok((MediaKind::AudioIn, _, _, sound)) = media::decode(&b) {
                            self.0.sound.set(self.0.sound.get() + sound.len());
                        }
                        continue;
                    }
                    Incoming::Closed => {
                        o.closed = true;
                        break;
                    }
                };
                let v: Value = serde_json::from_str(&text).unwrap_or_default();
                match v["type"].as_str() {
                    Some(ev::SESSION_CREATE) => self.0.created.borrow_mut().push(v["data"].clone()),
                    Some(ev::INPUT_TEXT_APPEND) => {
                        let text = v["data"]["text"].as_str().unwrap_or_default();
                        self.0.requests.borrow_mut().push(text.into());
                        self.0.open.set(self.0.open.get() + 1);
                    }
                    Some(ev::MEMORY_SET) => {
                        let text = v["data"]["text"].as_str().unwrap_or_default();
                        self.0.requests.borrow_mut().push(format!("(memory) {text}"));
                    }
                    Some(ev::INPUT_AUDIO_END) => {
                        self.0.requests.borrow_mut().push("(said)".into());
                        self.0.open.set(self.0.open.get() + 1);
                    }
                    Some(ev::CONFIRM_REPLY) => {
                        let id = v["data"]["confirm_id"].as_str().unwrap_or_default();
                        let yes = v["data"]["approved"] == json!(true);
                        self.0.replies.borrow_mut().push((id.into(), yes));
                    }
                    Some(ev::DRAW_EVENT) => {
                        let kind = v["data"]["kind"].as_str().unwrap_or_default();
                        self.0.drawings.borrow_mut().push(kind.into());
                    }
                    Some(ev::INPUT_NACK) => {
                        self.0.told_to_stop.set(true);
                        self.0.done.set(self.0.open.get());
                    }
                    _ => {}
                }
            }
        }
    }

    /// The brain answers every request it got.
    pub fn answer(&self) {
        self.read();
        if self.0.hold.get() {
            return;
        }
        let mut opened = self.0.opened.borrow_mut();
        let Some(o) = opened.last_mut() else { return };
        while self.0.done.get() < self.0.open.get() {
            let n = self.0.done.get() + 1;
            self.0.done.set(n);
            if let Some(why) = &*self.0.refuse.borrow() {
                say(&mut o.brain, ev::ERROR, json!({"code": "missing_key", "message": why}));
                continue;
            }
            let fail = self.0.fail.borrow().clone();
            for state in ["active", if fail.is_some() { "stopped" } else { "done" }] {
                match (&fail, state) {
                    (_, "active") => {}
                    // The brain's order: what failed, then the task, then its rest.
                    (Some(error), _) => say(&mut o.brain, ev::ERROR, error.clone()),
                    (None, _) => say(&mut o.brain, ev::SAY, json!({"text": "done"})),
                }
                say(
                    &mut o.brain,
                    ev::TASK_UPDATED,
                    json!({"task_id": n, "state": state, "title": "a task", "origin": "user"}),
                );
            }
            say(&mut o.brain, ev::LABEL_UPDATED, json!({"label": "Listening"}));
        }
    }
}

impl Connect for Stage {
    type Link = MemTransport;

    fn connect(&mut self, job: &Job, ready: &Ready) -> Result<(Driver<MemTransport>, Vec<Event>), OpenError> {
        let (ours, mut brain) = mem_pair();
        let provider = self.0.provider.borrow().clone().unwrap_or(job.names.planner.clone());
        let stt = self.0.stt.borrow().clone().unwrap_or("off".into());
        let created = json!({"session": "s_1", "brain": "stage", "provider": provider, "decider": "local", "stt": stt});
        // A brain with a token proves it, once it has the client's nonce.
        let token = ready.owner_token.as_ref().map(|t| t.expose().to_string());
        let proves = match token {
            Some(token) => Ok(std::thread::spawn(move || prove(brain, &token, created))),
            None => {
                say(&mut brain, ev::SESSION_CREATED, created);
                Err(brain)
            }
        };
        let (target, scope) = match &job.plan.scope {
            Scope::App(name) => {
                let binding = TargetBinding { pid: 41, start_time: 7 };
                let name = name.clone();
                let display = 1;
                (Some(binding), CaptureScope::Private { display, binding, name })
            }
            Scope::Screen(_) => (None, CaptureScope::FullScreen { display: 1 }),
        };
        let (backends, screen) = fakes::backends(target);
        let (overlay, shows) = fakes::overlay();
        if let Some(act) = self.0.when_opening.borrow_mut().take() {
            act();
        }
        // The first yes was given, to no one but who hears the user.
        let folder = std::env::temp_dir().join(format!(
            "parachute-stage-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let consent = folder.join("consent.json");
        Consent::new(consent.clone())
            .record(&["OpenAI".into(), "Google".into()])
            .map_err(OpenError::Failed)?;
        let cfg = session::config(&job.plan, scope, ready);
        let hooks = Hooks {
            consent: Consent::gate(consent),
            brain_url: ready.url.clone(),
            base_url: Box::new(|_| None),
            sharing: "the test screen".into(),
            user_events: Box::new(Vec::new),
        };
        let opened = Driver::open(cfg, ours, backends, job.plan.draw.then_some(overlay), hooks);
        let _ = std::fs::remove_dir_all(folder);
        let brain = match proves {
            Ok(thread) => {
                let (brain, asked) = thread
                    .join()
                    .map_err(|_| OpenError::Failed("the stage's brain fell over".into()))?;
                self.0.created.borrow_mut().push(asked);
                brain
            }
            Err(brain) => brain,
        };
        if opened.is_ok() {
            self.0.opened.borrow_mut().push(Opened {
                brain,
                screen,
                overlay: shows,
                closed: false,
            });
        }
        opened
    }
}
