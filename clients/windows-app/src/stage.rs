//! A stage for `--self-test` and the tests: a brain that answers from memory,
//! a screen that is a picture in the program, and hands that only take notes.
//! Nothing here can see or touch the real computer.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use freefall_client_core::driver::{Driver, Event, Hooks, OpenError};
use freefall_client_core::fakes::{self, FakeHandles};
use freefall_client_core::privacy::CaptureScope;
use freefall_client_core::protocol::{Mode, encode, ev};
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use freefall_windows::brain::Launch;
use serde_json::{Value, json};

use crate::consent::Consent;
use crate::session::{self, Connect, Job, Plan, Scope};
use crate::supervisor::Ready;

/// A request in `mode`.
pub fn job(run: u64, mode: Mode) -> Job {
    Job {
        run,
        text: format!("request {run}"),
        plan: Plan {
            mode,
            scope: Scope::Screen(1),
            hide_password_managers: true,
            confirm_risky: true,
            confirm_wait: freefall_client_core::confirm::WAIT,
        },
        names: Launch {
            planner: "fake:demo".into(),
            decider: None,
            stt: None,
            base_urls: Default::default(),
            keys: Default::default(),
            folder: PathBuf::new(),
        },
    }
}

struct Opened {
    brain: MemTransport,
    screen: FakeHandles,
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
    provider: RefCell<Option<String>>,
    refuse: RefCell<Option<String>>,
    /// Requests that are not answered yet.
    hold: Cell<bool>,
    open: Cell<u64>,
    done: Cell<u64>,
    when_opening: RefCell<Option<Box<dyn FnOnce()>>>,
}

#[derive(Clone, Default)]
pub struct Stage(Rc<Played>);

fn say(brain: &mut MemTransport, kind: &str, data: Value) {
    let _ = brain.send_text(encode(kind, Some("s_1"), 0.0, 1, &data));
}

impl Stage {
    pub fn opened(&self) -> usize {
        self.0.opened.borrow().len()
    }

    pub fn closed(&self) -> usize {
        self.read();
        self.0.opened.borrow().iter().filter(|o| o.closed).count()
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

    pub fn refuse(&self, why: &str) {
        *self.0.refuse.borrow_mut() = Some(why.into());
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
                    Incoming::Binary(_) => continue,
                    Incoming::Closed => {
                        o.closed = true;
                        break;
                    }
                };
                let v: Value = serde_json::from_str(&text).unwrap_or_default();
                match v["type"].as_str() {
                    Some(ev::INPUT_TEXT_APPEND) => {
                        let text = v["data"]["text"].as_str().unwrap_or_default();
                        self.0.requests.borrow_mut().push(text.into());
                        self.0.open.set(self.0.open.get() + 1);
                    }
                    Some(ev::CONFIRM_REPLY) => {
                        let id = v["data"]["confirm_id"].as_str().unwrap_or_default();
                        let yes = v["data"]["approved"] == json!(true);
                        self.0.replies.borrow_mut().push((id.into(), yes));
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
            for state in ["active", "done"] {
                if state == "done" {
                    say(&mut o.brain, ev::SAY, json!({"text": "done"}));
                }
                say(
                    &mut o.brain,
                    ev::TASK_UPDATED,
                    json!({"task_id": n, "state": state, "title": "a task"}),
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
        say(
            &mut brain,
            ev::SESSION_CREATED,
            json!({"session": "s_1", "brain": "stage", "provider": provider, "decider": "local", "stt": "off"}),
        );
        let (backends, screen) = fakes::backends(None);
        if let Some(act) = self.0.when_opening.borrow_mut().take() {
            act();
        }
        // The first yes was given, to no one outside this computer.
        let folder = std::env::temp_dir().join(format!(
            "parachute-stage-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let consent = folder.join("consent.json");
        Consent::new(consent.clone()).record(&[]).map_err(OpenError::Failed)?;
        let cfg = session::config(&job.plan, CaptureScope::FullScreen { display: 1 }, ready);
        let hooks = Hooks {
            consent: Consent::gate(consent),
            brain_url: ready.url.clone(),
            base_url: Box::new(|_| None),
            sharing: "the test screen".into(),
            user_events: Box::new(Vec::new),
        };
        let opened = Driver::open(cfg, ours, backends, None, hooks);
        let _ = std::fs::remove_dir_all(folder);
        if opened.is_ok() {
            self.0.opened.borrow_mut().push(Opened {
                brain,
                screen,
                closed: false,
            });
        }
        opened
    }
}
