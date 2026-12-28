//! Input. Background mode: window messages posted to the bound target only
//! (the window under the point, or the target's focused window), checked
//! against the target's pid and start time; the pointer never moves.
//! Drive mode: SendInput records tagged with EVENT_TAG in dwExtraInfo,
//! refused while the user holds a modifier (keys the agent holds aside), kept
//! on the target's window in Private mode; what the agent holds is tracked
//! and released (`keys::drive`, `Input::release_all`). The hooks prove they
//! are alive before the first of them ([`monitor::prove`]).
//!
//! Neither mode ever reaches a window of this process: Casper does not
//! click, scroll or type into itself.

use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use freefall_client_core::backend::Input;
use freefall_client_core::plan::{Held, PlannedEvent};
use freefall_client_core::privacy::TargetBinding;
use freefall_client_core::protocol::{Mode, Point};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS,
    KEYBDINPUT, MAPVK_VK_TO_VSC, MOUSE_EVENT_FLAGS, MOUSEINPUT, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VkKeyScanExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GUITHREADINFO, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetSystemMetrics, GetWindowThreadProcessId,
    PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WindowFromPoint,
};

use super::{capability, monitor, probe};
use crate::background::{self, Msg};
use crate::keys::{self, Down, EXTRA_INFO, Record};
use crate::winlist;

/// Holds what the agent holds down in drive mode, so the modifier guard
/// skips it and `release_all` lets go of it.
#[derive(Default)]
pub struct WinInput {
    held: Held,
    /// The layout the keys in `held` went down with (public #1561).
    held_layout: keys::HeldLayout<HKL>,
    /// The hooks reported this session's first move.
    hooks_proved: bool,
}

/// What this process holds down, whichever thread or session pressed it.
static DOWN: Mutex<Down> = Mutex::new(Down::new());
/// How long [`emergency_release`] waits for a SendInput call to return.
const RELEASE_WAIT: Duration = Duration::from_millis(500);

/// Let go of everything the agent holds, from any thread: for a stop that
/// cannot wait for the session thread. Returns how many records went out.
/// It does not stop the session, which could press again: set its stop flag
/// first (`Client::set_stop_flag`).
pub fn emergency_release() -> Result<usize, String> {
    let step = Duration::from_millis(5);
    let mut waited = Duration::ZERO;
    loop {
        match DOWN.try_lock() {
            Ok(down) => return release(down),
            Err(TryLockError::Poisoned(p)) => return release(p.into_inner()),
            Err(TryLockError::WouldBlock) if waited < RELEASE_WAIT => {
                std::thread::sleep(step);
                waited += step;
            }
            Err(TryLockError::WouldBlock) => return Err("input: a SendInput call does not return".into()),
        }
    }
}

fn release(mut down: MutexGuard<'_, Down>) -> Result<usize, String> {
    let records = down.let_go();
    let sent = send_with(&mut down, &records);
    if sent < records.len() {
        return Err("input: Windows blocked the emergency release".into());
    }
    Ok(sent)
}

fn err(what: &'static str) -> impl Fn(windows::core::Error) -> String {
    move |e| format!("input: {what}: {e}")
}

/// The window is the bound instance's (same pid, same start time).
fn owned_by(h: HWND, target: TargetBinding) -> bool {
    !h.0.is_null() && probe::pid_of(h) == target.pid && probe::start_time(target.pid) == Some(target.start_time)
}

/// The window belongs to this process.
fn is_own(h: HWND) -> bool {
    probe::pid_of(h) == std::process::id()
}

fn refuse_own(h: HWND) -> Result<(), String> {
    if is_own(h) {
        return Err(keys::OWN_WINDOW.into());
    }
    Ok(())
}

fn window_at(x: f64, y: f64) -> HWND {
    // SAFETY: a plain query; callers check the window before use.
    unsafe {
        WindowFromPoint(POINT {
            x: x.floor() as i32,
            y: y.floor() as i32,
        })
    }
}

/// Where the pointer is, in physical pixels. None on a secure desktop.
fn pointer() -> Option<(f64, f64)> {
    let mut at = POINT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetCursorPos(&mut at) }.ok()?;
    Some((at.x as f64, at.y as f64))
}

fn front_window() -> HWND {
    // SAFETY: a plain read; callers check the window before use.
    unsafe { GetForegroundWindow() }
}

/// [`front_window`]; while one app gives way to another there is none for a
/// moment, and then this waits for the next.
fn front_window_soon() -> HWND {
    for _ in 0..10 {
        let front = front_window();
        if !front.is_invalid() {
            return front;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    front_window()
}

/// The target's control that takes keys: the thread's focus window; when
/// that is null (the app is in the background, so Windows reports no
/// focus), the caret's window, then the thread's active window, then the
/// topmost window. Each candidate must belong to the target.
pub(super) fn focus_window(target: TargetBinding) -> Result<HWND, String> {
    let windows = probe::windows();
    let top = winlist::paint_order(&windows, target)
        .last()
        .map(|(h, _)| probe::hwnd(*h))
        .ok_or("off_target_window")?;
    // A Store app's input thread is its CoreWindow's, not the frame host's.
    let top = probe::hwnd(probe::owner_of(top).1);
    // SAFETY: plain queries on a window of the target.
    unsafe {
        let thread = GetWindowThreadProcessId(top, None);
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let candidates = if GetGUIThreadInfo(thread, &mut gui).is_ok() {
            [gui.hwndFocus, gui.hwndCaret, gui.hwndActive].map(|h| h.0 as isize)
        } else {
            [0; 3]
        };
        let h = probe::hwnd(winlist::first_window(&candidates, top.0 as isize));
        if !owned_by(h, target) {
            return Err("off_target_window".into());
        }
        Ok(h)
    }
}

/// When this process last posted a window message as input.
static POSTED: Mutex<Option<Instant>> = Mutex::new(None);

/// How long ago background mode last posted input: its messages carry no tag,
/// so a window of this process cannot tell them from the user's. None: never.
pub fn since_posted() -> Option<Duration> {
    let posted = *POSTED.lock().unwrap_or_else(PoisonError::into_inner);
    posted.map(|at| at.elapsed())
}

/// When this process last called SendInput.
static SENT: Mutex<Option<Instant>> = Mutex::new(None);

/// How long ago the agent last sent or posted input of any kind. None: never.
pub fn since_input() -> Option<Duration> {
    let sent = *SENT.lock().unwrap_or_else(PoisonError::into_inner);
    let sent = sent.map(|at| at.elapsed());
    match (sent, since_posted()) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

fn post(h: HWND, msg: u32, wparam: usize, lparam: isize) -> Result<(), String> {
    *POSTED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    // SAFETY: PostMessageW copies the values; the window was checked to be the target's.
    unsafe { PostMessageW(Some(h), msg, WPARAM(wparam), LPARAM(lparam)) }.map_err(err("post"))
}

fn background(events: &[PlannedEvent], target: TargetBinding) -> Result<&'static str, String> {
    let msgs = background::messages(events)?;
    let mut focus: Option<HWND> = None;
    for m in msgs {
        match m {
            Msg::Mouse { msg, x, y, wparam } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                let h = window_at(x, y);
                refuse_own(h)?;
                if !owned_by(h, target) {
                    return Err("off_target_window".into());
                }
                let mut client = screen;
                // SAFETY: valid window and out pointer.
                unsafe {
                    let _ = ScreenToClient(h, &mut client);
                }
                post(h, msg, wparam, background::point_lparam(client.x, client.y))?;
            }
            Msg::Wheel { msg, x, y, delta } => {
                let screen = POINT {
                    x: x.floor() as i32,
                    y: y.floor() as i32,
                };
                let h = window_at(x, y);
                refuse_own(h)?;
                if !owned_by(h, target) {
                    return Err("off_target_window".into());
                }
                post(
                    h,
                    msg,
                    ((delta as u16) as usize) << 16,
                    background::point_lparam(screen.x, screen.y),
                )?;
            }
            Msg::Key { msg, vk } => {
                refuse_own(front_window())?;
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                // SAFETY: a pure mapping call.
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
                let extended = keys::EXTENDED_VKS.contains(&vk);
                post(h, msg, vk as usize, background::key_lparam(msg, scan, extended))?;
            }
            Msg::Char { unit } => {
                refuse_own(front_window())?;
                let h = match focus {
                    Some(h) => h,
                    None => *focus.insert(focus_window(target)?),
                };
                post(h, background::WM_CHAR, unit as usize, 1)?;
            }
            Msg::Sleep { ms } => std::thread::sleep(Duration::from_millis(ms)),
        }
    }
    Ok("pid-events")
}

fn input(r: &Record) -> Option<INPUT> {
    Some(match *r {
        Record::Mouse { dx, dy, data, flags } => INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: MOUSE_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Key { vk, scan, flags } => INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: EXTRA_INFO,
                },
            },
        },
        Record::Sleep { .. } => return None,
    })
}

/// One SendInput call; returns how many records Windows accepted.
fn send(records: &[Record]) -> usize {
    send_with(&mut DOWN.lock().unwrap_or_else(PoisonError::into_inner), records)
}

/// [`send`], noting in `down` what went down and up.
fn send_with(down: &mut Down, records: &[Record]) -> usize {
    let inputs: Vec<INPUT> = records.iter().filter_map(input).collect();
    if inputs.is_empty() {
        return records.len();
    }
    *SENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    // SAFETY: a slice of fully initialized INPUT records.
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize };
    // Batches are split at sleeps, so there is one input for each record.
    down.apply(&records[..sent.min(records.len())]);
    sent
}

/// The virtual screen and the foreground thread's keyboard layout.
fn screen_and_layout() -> (keys::VirtualScreen, HKL) {
    // SAFETY: system metrics and the foreground thread's layout are plain reads.
    unsafe {
        let screen = [
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        ];
        let thread = GetWindowThreadProcessId(front_window(), None);
        (screen, GetKeyboardLayout(thread))
    }
}

fn layout_fn(layout: HKL) -> impl Fn(char) -> Option<i16> {
    move |c| {
        let mut units = [0u16; 2];
        // SAFETY: VkKeyScanExW is a pure lookup in the layout.
        (c.encode_utf16(&mut units).len() == 1).then(|| unsafe { VkKeyScanExW(units[0], layout) })
    }
}

impl WinInput {
    fn drive(&mut self, events: &[PlannedEvent], target: Option<TargetBinding>) -> Result<&'static str, String> {
        monitor::go_on()?;
        // SAFETY: GetAsyncKeyState only reads key state.
        keys::modifier_guard(
            &|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0,
            &keys::held_vks(&self.held),
        )?;
        // Checked before anything is sent.
        let (cursor, front) = (pointer().unwrap_or_default(), front_window_soon());
        keys::refuse_own_windows(events, cursor, &|x, y| is_own(window_at(x, y)), is_own(front))?;
        let administrator = capability::administrator();
        let barred = |h: HWND| probe::barred(h, administrator);
        keys::refuse_barred(events, cursor, &|x, y| barred(window_at(x, y)), barred(front))?;
        if let Some(target) = target {
            // Private mode: the pointer and the keys stay on the bound app,
            // as in background mode.
            keys::require_on_target(
                events,
                cursor,
                &|x, y| owned_by(window_at(x, y), target),
                owned_by(front, target),
            )?;
        }
        let (screen, front_layout) = screen_and_layout();
        if !self.hooks_proved {
            monitor::prove(&mut || {
                // Not known where the pointer is: send nothing, prove nothing.
                if let Some(Ok(there)) = pointer().map(|at| keys::move_to_itself(at, screen)) {
                    send(&[there]);
                }
            })?;
            self.hooks_proved = true;
        }
        let layout = self.held_layout.for_batch(front_layout);
        // Checked again before each typed character after the first (#939
        // review): Esc, a takeover, a held modifier or another window in
        // front stops the line within one pause.
        let user_input = monitor::user_input_count;
        // SAFETY: GetAsyncKeyState only reads key state.
        let modifiers =
            |held: &Held| keys::modifier_guard(&|vk| unsafe { GetAsyncKeyState(vk as i32) } < 0, &keys::held_vks(held));
        let front = || front_window().0 as isize;
        let on_target = |w: isize| {
            let w = probe::hwnd(w);
            !is_own(w) && barred(w).is_none() && target.is_none_or(|t| owned_by(w, t))
        };
        let mut watch = keys::TypingWatch::new(&user_input, &modifiers, &front, &on_target);
        let driven = keys::drive(
            events,
            screen,
            &layout_fn(layout),
            &mut self.held,
            &mut send,
            &mut |ms| std::thread::sleep(Duration::from_millis(ms)),
            &mut |ms, held| {
                std::thread::sleep(Duration::from_millis(ms));
                monitor::go_on()?;
                watch.check(held)
            },
        );
        self.held_layout.after_batch(&self.held, layout);
        driven?;
        Ok("hid-events")
    }
}

impl Input for WinInput {
    fn name(&self) -> &'static str {
        "win32"
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        match mode {
            Mode::Background => background(events, target.ok_or("no_target_app")?),
            Mode::Drive => self.drive(events, target),
            Mode::DryRun | Mode::Guide => Err("bad_command: nothing is posted in this mode".into()),
        }
    }

    fn held(&self) -> Vec<String> {
        self.held.names()
    }

    fn pointer(&self) -> Option<Point> {
        pointer().map(|(x, y)| Point { x, y })
    }

    fn frontmost(&self) -> Option<TargetBinding> {
        let pid = probe::pid_of(front_window());
        let start_time = probe::start_time(pid)?;
        Some(TargetBinding { pid, start_time })
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::release_records)
    }

    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_with(keys::let_go_records)
    }
}

type Records = fn(&Held, keys::VirtualScreen, &dyn Fn(char) -> Option<i16>) -> Vec<keys::Record>;

impl WinInput {
    fn release_with(&mut self, records_for: Records) -> Result<Vec<String>, String> {
        if self.held.is_empty() {
            return Ok(Vec::new());
        }
        let names = self.held.names();
        let (screen, front_layout) = screen_and_layout();
        let layout = self.held_layout.for_release(front_layout);
        let records = records_for(&self.held, screen, &layout_fn(layout));
        // Forget them either way: retrying a blocked release would only repeat.
        self.held.clear();
        if send(&records) < records.len() {
            return Err(format!("input: Windows blocked releasing {}", names.join(", ")));
        }
        Ok(names)
    }
}
