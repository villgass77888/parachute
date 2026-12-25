//! The user-input monitor: WH_KEYBOARD_LL and WH_MOUSE_LL on a thread of its
//! own with a message loop. Every event is passed on (CallNextHookEx); a copy
//! goes to the session through a channel, via [`crate::hooks`]. Esc twice
//! stops everything; other user input while the agent works takes over.
//!
//! One monitor per session: the hooks go in when it opens and come off when it
//! closes, so nothing is read or queued in between. A monitor whose hooks are
//! gone stays that way: the session stops, and the next one starts its own.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use freefall_client_core::safety::UserEvent;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, GetSystemMetrics, HC_ACTION, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    PostThreadMessageW, SM_SWAPBUTTON, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_QUIT,
};

use crate::hooks::{self, Pumped};

/// What a hook thread shares with the session it watches for.
struct Shared {
    /// False once the hook thread's loop ended, for any reason, or the hooks
    /// did not report the agent's own move. Never set again.
    alive: AtomicBool,
    /// Key or button presses and scrolls by the user (not the agent's own
    /// tagged input). Drive mode reads it between typed characters to stop a
    /// long line at once (`keys::TypingWatch`); the events still go to the
    /// session, which decides Esc twice or a takeover.
    user_input: AtomicU64,
    /// The agent's own moves the hooks reported (`hooks::is_proof`).
    proofs: AtomicU64,
    /// The user's last click of their own hand, and where on the screen
    /// (`hooks::is_the_users_click`).
    click: Mutex<Option<(Instant, [i32; 2])>>,
}

impl Shared {
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

/// Clears `alive` when the hook thread ends, however it ends.
struct Ended(Arc<Shared>);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.alive.store(false, Ordering::SeqCst);
    }
}

thread_local! {
    /// On a hook thread, where its events go: Windows calls a low-level hook
    /// on the thread that installed it.
    static SINK: RefCell<Option<(Sender<UserEvent>, Arc<Shared>)>> = const { RefCell::new(None) };
}

/// The monitor of the open session, for the input backend.
static CURRENT: Mutex<Option<Arc<Shared>>> = Mutex::new(None);
static CLOCK: OnceLock<Instant> = OnceLock::new();
/// The open session was stopped ([`stop`]). A new monitor starts without it.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// End what drive mode is doing now, from any thread: a line that is being
/// typed stops within one pause, and nothing more goes out in this session.
/// For a stop that is no user input the hooks see. It does not tell the
/// session: set its stop flag first (`Client::set_stop_flag`). It takes no
/// lock, so a panic hook can call it.
pub fn stop() {
    STOPPED.store(true, Ordering::SeqCst);
}

/// `Err` once [`stop`] was called for the open session.
pub(super) fn go_on() -> Result<(), String> {
    match STOPPED.load(Ordering::SeqCst) {
        true => Err("interrupted: stopped by the user".into()),
        false => Ok(()),
    }
}

fn current() -> MutexGuard<'static, Option<Arc<Shared>>> {
    CURRENT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> f64 {
    CLOCK.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// The user-input count; `u64::MAX` when no live hooks watch (Esc twice cannot
/// be seen, so typing stops).
pub fn user_input_count() -> u64 {
    match current().as_ref() {
        Some(s) if s.alive() => s.user_input.load(Ordering::SeqCst),
        _ => u64::MAX,
    }
}

/// How long ago the user last pressed the left button themselves, and where on
/// the screen. None: not in this session, or no live hooks watch.
pub fn user_left_press() -> Option<(Duration, [i32; 2])> {
    let shared = current().clone().filter(|s| s.alive())?;
    let click = *shared.click.lock().unwrap_or_else(PoisonError::into_inner);
    click.map(|(when, at)| (when.elapsed(), at))
}

/// Drive mode, before its first input: `nudge` sends the agent's own move of
/// zero distance, and the hooks must report it. When they do not, the session
/// stops as when the hook thread dies.
pub(super) fn prove(nudge: &mut dyn FnMut()) -> Result<(), String> {
    let shared = current().clone();
    if let Some(s) = shared.filter(|s| s.alive()) {
        if hooks::prove(&|| s.proofs.load(Ordering::SeqCst), nudge, &mut std::thread::sleep) {
            return Ok(());
        }
        s.alive.store(false, Ordering::SeqCst);
    }
    Err("interrupted: the input hooks are lost".into())
}

fn forward(e: Option<UserEvent>) {
    let Some(e) = e else { return };
    SINK.with_borrow(|sink| {
        let Some((tx, shared)) = sink else { return };
        if hooks::counts_as_user_input(&e) {
            shared.user_input.fetch_add(1, Ordering::SeqCst);
        }
        if hooks::is_proof(&e) {
            shared.proofs.fetch_add(1, Ordering::SeqCst);
        }
        let _ = tx.send(e);
    });
}

fn clicked(at: [i32; 2]) {
    SINK.with_borrow(|sink| {
        if let Some((_, shared)) = sink {
            *shared.click.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), at));
        }
    });
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        forward(hooks::keyboard(wparam.0 as u32, k.vkCode, k.dwExtraInfo, now()));
    }
    // SAFETY: always pass the event on; the monitor never swallows input.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for HC_ACTION, lparam points to an MSLLHOOKSTRUCT.
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        // SAFETY: no pointers.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        if hooks::is_the_users_click(wparam.0 as u32, m.dwExtraInfo, m.flags, swapped) {
            clicked([m.pt.x, m.pt.y]);
        }
        forward(hooks::mouse(wparam.0 as u32, m.dwExtraInfo, now()));
    }
    // SAFETY: as above.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub struct Monitor {
    rx: Receiver<UserEvent>,
    shared: Arc<Shared>,
    thread: u32,
    handle: Option<JoinHandle<()>>,
}

impl Monitor {
    /// Install both hooks. One live monitor per process: a second session
    /// would leave it unclear whose input stops whom, so it is refused.
    pub fn start() -> Result<Monitor, String> {
        let mut current = current();
        if current.as_ref().is_some_and(|s| s.alive()) {
            return Err("monitor: another session is still open".into());
        }
        STOPPED.store(false, Ordering::SeqCst);
        let shared = Arc::new(Shared {
            alive: AtomicBool::new(true),
            user_input: AtomicU64::new(0),
            proofs: AtomicU64::new(0),
            click: Mutex::new(None),
        });
        let (tx, rx) = channel();
        now();
        let (ready_tx, ready_rx) = channel::<Result<u32, String>>();
        let on_thread = shared.clone();
        let handle = std::thread::Builder::new()
            .name("freefall-input-monitor".into())
            .spawn(move || {
                let ended = Ended(on_thread.clone());
                SINK.set(Some((tx, on_thread)));
                // SAFETY: hooks are installed and removed on this thread, which
                // runs the message loop they need.
                unsafe {
                    let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                    let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
                    let ms = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
                    let (kb, ms) = match (kb, ms) {
                        (Ok(kb), Ok(ms)) => (kb, ms),
                        (kb, ms) => {
                            if let Ok(h) = kb {
                                let _ = UnhookWindowsHookEx(h);
                            }
                            if let Ok(h) = ms {
                                let _ = UnhookWindowsHookEx(h);
                            }
                            let _ = ready_tx.send(Err("monitor: cannot install the low-level hooks".into()));
                            return;
                        }
                    };
                    // `start` gave up waiting: no session will read these hooks.
                    let wanted = ready_tx.send(Ok(GetCurrentThreadId())).is_ok();
                    let mut msg = MSG::default();
                    if wanted {
                        // WM_QUIT or an error ends it (never spin on -1): the
                        // session stops, unless it closed already.
                        while let Pumped::Message = hooks::pumped(GetMessageW(&mut msg, None, 0, 0).0) {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                    drop(ended);
                    let _ = UnhookWindowsHookEx(kb);
                    let _ = UnhookWindowsHookEx(ms);
                }
            })
            .map_err(|e| format!("monitor: {e}"))?;
        let thread = ready_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "monitor: hook thread did not start")??;
        *current = Some(shared.clone());
        Ok(Monitor {
            rx,
            shared,
            thread,
            handle: Some(handle),
        })
    }

    /// Everything the user did since the last call. If the hooks are gone,
    /// Esc twice can no longer be seen: report it as pressed (fail-safe).
    pub fn drain(&self) -> Vec<UserEvent> {
        let alive = self.shared.alive();
        let mut events: Vec<UserEvent> = self.rx.try_iter().collect();
        if !alive {
            events.extend(hooks::hooks_lost(now()));
        }
        events
    }

    /// The hook thread's id (a test ends its loop with it).
    pub fn thread(&self) -> u32 {
        self.thread
    }
}

impl Drop for Monitor {
    /// The hooks are off when this returns.
    fn drop(&mut self) {
        let mut current = current();
        if current.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self.shared)) {
            *current = None;
        }
        drop(current);
        let Some(handle) = self.handle.take() else { return };
        // A thread that ended by itself needs no message. While `handle` is
        // open its id is not given to another thread.
        // SAFETY: ends the hook thread's message loop; it unhooks itself.
        let asked =
            !handle.is_finished() && unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok();
        if asked || handle.is_finished() {
            let _ = handle.join();
        }
    }
}
