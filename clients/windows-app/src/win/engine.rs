//! What runs behind the windows: the session thread and the brain. Every way
//! out of the program ends in [`Engine::leave`], also a panic on any thread.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use freefall_client_core::backend::Overlay;
use freefall_client_core::driver::{self, Driver, Hooks, OpenError};
use freefall_client_core::privacy::{CaptureScope, private_display};
use freefall_client_core::protocol::Mode;
use freefall_client_core::transport::WsTransport;
use freefall_windows::win::{Runtime, find_target, input, monitor};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::brain_log::Log;
use crate::consent::Consent;
use crate::session::{self, Connect, Job, Msg, Scope, Sessions, Told};
use crate::supervisor::{self, ASKED, Event, Ready, RealHost, Supervisor};
use crate::win::overlay::ScreenOverlay;

const NO_SCREEN: &str = "That screen is not connected any more. Ask again.";
const CONNECT_WAIT: Duration = Duration::from_secs(5);
/// The window side never waits longer for the session thread.
const SESSION_WAIT: Duration = Duration::from_millis(500);
/// How long a way out waits for the brain to be gone. It ends with this
/// process anyway; Windows gives a program five seconds when it closes.
const BRAIN_WAIT: Duration = Duration::from_secs(3);

/// Real sessions: this computer's screen, and the brain the app started.
pub struct Real {
    runtime: Runtime,
    consent_file: PathBuf,
    log: Write,
}

/// Writes a line to the log, from any thread.
pub type Write = Arc<dyn Fn(&str) + Send + Sync>;

impl Real {
    /// On the thread that runs the sessions.
    pub fn new(consent_file: PathBuf, log: Write) -> Result<Real, String> {
        Ok(Real {
            runtime: Runtime::new()?,
            consent_file,
            log,
        })
    }

    /// What draws for a session. Without one it goes on and shows nothing.
    fn overlay(&self) -> Option<Box<dyn Overlay>> {
        let log = self.log.clone();
        match ScreenOverlay::start(move |line| log(line)) {
            Ok(overlay) => Some(Box::new(overlay)),
            Err(why) => {
                (self.log)(&why);
                None
            }
        }
    }
}

impl Connect for Real {
    type Link = WsTransport;

    fn connect(&mut self, job: &Job, ready: &Ready) -> Result<(Driver<WsTransport>, Vec<driver::Event>), OpenError> {
        let plan = &job.plan;
        let (mut scope, target) = match &plan.scope {
            // Which number it has is known once the capture is there.
            Scope::Screen(_) => (CaptureScope::FullScreen { display: 1 }, None),
            Scope::App(name) => {
                let binding = find_target(name).map_err(|_| {
                    OpenError::Failed(format!("{name} has no window on the screen. Open it, then ask again."))
                })?;
                let scope = CaptureScope::Private {
                    display: 1,
                    binding,
                    name: name.clone(),
                };
                (scope, Some(binding))
            }
        };
        let background = plan.mode == Mode::Background;
        let (backends, user_events) = self.runtime.session(target, background).map_err(OpenError::Failed)?;
        match (&plan.scope, &mut scope) {
            (Scope::Screen(screen), CaptureScope::FullScreen { display }) => {
                let found = backends.capture.display_at(&screen.path);
                *display = found.ok_or_else(|| OpenError::Failed(NO_SCREEN.into()))?;
            }
            (_, CaptureScope::Private { display, binding, .. }) => {
                let capture = &backends.capture;
                if let Some(now) = private_display(*binding, &capture.displays(), &capture.windows()) {
                    *display = now;
                }
            }
            _ => {}
        }
        let transport = WsTransport::connect(&ready.url, CONNECT_WAIT).map_err(OpenError::Failed)?;
        let names = job.names.clone();
        let hooks = Hooks {
            consent: Consent::gate(self.consent_file.clone()),
            brain_url: ready.url.clone(),
            base_url: Box::new(move |vendor| names.base_url(vendor)),
            sharing: session::sharing(plan),
            user_events,
        };
        // The core uses it only with a brain that proves the app started it.
        let overlay = plan.draw.then(|| self.overlay()).flatten();
        Driver::open(session::config(plan, scope, ready), transport, backends, overlay, hooks)
    }
}

/// What the session thread said, until the window side reads it.
#[derive(Default)]
struct Mail {
    letters: Mutex<VecDeque<Told>>,
    /// One message to the window is on its way.
    rung: AtomicBool,
}

pub struct Engine {
    sessions: Sessions,
    mail: Arc<Mail>,
    /// None: none runs, and the next request makes one.
    brain: Mutex<Option<Supervisor>>,
    log: Arc<Mutex<Log>>,
}

impl Engine {
    /// `message` is posted to `window` when there is something to read:
    /// [`Engine::read`]. `folder` is `%LOCALAPPDATA%\Parachute`.
    pub fn start(window: HWND, message: u32, folder: &Path, consent_file: PathBuf) -> Engine {
        let mail = Arc::new(Mail::default());
        let to = mail.clone();
        // A window handle is a number; the window may be gone by then.
        let window = window.0 as isize;
        let tell = move |told: Told| {
            to.letters
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push_back(told);
            if !to.rung.swap(true, Ordering::SeqCst) {
                // SAFETY: a message with no pointers.
                let sent = unsafe { PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0)) }.is_ok();
                if !sent {
                    to.rung.store(false, Ordering::SeqCst);
                }
            }
        };
        let log = Arc::new(Mutex::new(Log::new(folder.join("logs"))));
        let lines = log.clone();
        let write: Write = Arc::new(move |line| {
            let mut log = lines.lock().unwrap_or_else(PoisonError::into_inner);
            log.line(&format!("app: {line}"));
        });
        let shown = write.clone();
        let sessions = Sessions::spawn(move || Real::new(consent_file, shown), tell, move |line| write(line));
        Engine {
            sessions,
            mail,
            brain: Mutex::new(None),
            log,
        }
    }

    pub fn read(&self) -> Vec<Told> {
        self.mail.rung.store(false, Ordering::SeqCst);
        let mut letters = self.mail.letters.lock().unwrap_or_else(PoisonError::into_inner);
        letters.drain(..).collect()
    }

    fn brain(&self) -> MutexGuard<'_, Option<Supervisor>> {
        self.brain.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tell the supervisor, if there is one.
    pub fn tell_brain(&self, event: Event) {
        if let Some(brain) = &*self.brain() {
            brain.send(event);
        }
    }

    /// `brain`: what to ask the supervisor for.
    pub fn run(&self, job: Job, brain: Event) {
        let run = job.run;
        // Before the supervisor hears of it: its answer must find the request.
        self.sessions.ask(job);
        self.supervise([Event::For(run), brain]);
    }

    /// A brain for a request that may come. No session is opened.
    pub fn warm(&self, brain: Event) {
        self.supervise([brain]);
    }

    fn supervise(&self, events: impl IntoIterator<Item = Event>) {
        let mut supervisor = self.brain();
        let supervisor = supervisor.get_or_insert_with(|| {
            let host = RealHost {
                python: std::env::current_exe().ok().and_then(|exe| supervisor::python(&exe)),
                asked: ASKED,
                log: self.log.clone(),
            };
            let inbox = self.sessions.inbox();
            Supervisor::spawn(host, move |status| {
                let _ = inbox.send(Msg::Brain(status));
            })
        });
        for event in events {
            supervisor.send(event);
        }
    }

    pub fn stop(&self, run: u64) {
        self.sessions.stops().stop(run);
        monitor::stop();
    }

    /// Something for the session thread.
    pub fn send(&self, msg: Msg) {
        let _ = self.sessions.inbox().send(msg);
    }

    pub fn end_session(&self) {
        self.sessions.end();
    }

    /// Let go of what the agent holds, whatever the session thread is doing.
    pub fn release(&self) {
        if let Err(why) = input::emergency_release() {
            // Never wait for the log here: the panic hook comes by.
            if let Ok(mut log) = self.log.try_lock() {
                log.line(&format!("app: {why}"));
            }
        }
    }

    /// Stop everything, let go of all input, close the session and stop the
    /// brain. The program can go on: the next request starts a brain again.
    pub fn leave(&self) {
        self.sessions.stops().stop_all();
        monitor::stop();
        self.release();
        self.sessions.end();
        // The thread that panics may hold it.
        let mut brain = match self.brain.try_lock() {
            Ok(brain) => brain,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if let Some(brain) = brain.take() {
            brain.quit(BRAIN_WAIT);
        }
    }

    /// The last call. The brain goes after its session, which tells it to stop.
    pub fn quit(&self) {
        self.sessions.stops().stop_all();
        monitor::stop();
        self.release();
        self.sessions.quit(SESSION_WAIT);
        self.leave();
    }
}

/// The engine of this program, for the panic hook.
static ENGINE: Mutex<Option<Arc<Engine>>> = Mutex::new(None);

/// While it lives, a panic on any thread stops and releases everything before
/// that thread ends.
pub struct Guard;

pub fn guard(engine: Arc<Engine>) -> Guard {
    *ENGINE.lock().unwrap_or_else(PoisonError::into_inner) = Some(engine);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let engine = ENGINE.try_lock().ok().and_then(|e| e.clone());
        if let Some(engine) = engine {
            engine.leave();
        }
        before(info);
    }));
    Guard
}

impl Drop for Guard {
    fn drop(&mut self) {
        *ENGINE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}
