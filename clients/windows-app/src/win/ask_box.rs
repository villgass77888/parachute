//! The ask box: where the user types a request, sees who receives what, and
//! reads the answer. [`crate::shell`] decides what it says and when it shows.
//!
//! Nothing the agent does here counts. The message loop drops its input, and
//! the command that arrives anyway says that it came from the agent.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use freefall_windows::win::{input, probe};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetForegroundWindow, GetMessageExtraInfo, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible,
    MSG, PostMessageW, SPI_SETCLIENTAREAANIMATION, SetForegroundWindow, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DPICHANGED, WM_EXITSIZEMOVE, WM_SETFOCUS, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::{PCWSTR, w};

use super::app::window_icons;
use super::controls::{Told, told};
use super::ghost;
use super::mark::Levels;
use super::sheet::{Form, STYLE, Sheet};
use super::tray::Icon;
use super::window::{self, Monitor, Spec};
use crate::ask_box::{self, BARS, CHIP, HEADER, MEANING, Now, View};
pub use crate::ask_box::{
    ANSWER, CANCEL, CLOSE, COPY, FIELD, KEY, MODE_FIRST, MODELS, PICK, RETRY, SEND, SETTINGS, STATE, STOP, TALK, WHO,
};
use crate::aurora::Mode;
use crate::filter;
use crate::shell::{Command, Event, MODES};
use crate::theme::scale;
use crate::wave::{self, Kind};

pub const WINDOW_CLASS: PCWSTR = w!("ParachuteWindow");

const FORM: Form = Form {
    radius: 28,
    header: HEADER,
    half: false,
    at_once: &[STOP, CLOSE, CANCEL],
    // Who receives what has to be seen before anything is sent.
    with: &[(SEND, &[WHO, MEANING]), (FIELD, &[SEND, WHO, MEANING])],
};
/// From the edges of the screen, at 96 DPI.
const GAP: i32 = 12;

/// A control was used: its id, and whether the agent did it. Posted, because
/// the answer may destroy the very control that sent it.
const PRESSED: u32 = WM_APP + 1;
/// Another window came to the front.
const AWAY: u32 = WM_APP + 2;

/// What the box needs of the app.
pub struct Host {
    pub view: Box<dyn Fn() -> View>,
    pub tell: Box<dyn Fn(Event)>,
}

struct Open {
    sheet: Sheet,
    icons: RefCell<Option<[Icon; 2]>>,
    host: Host,
    /// What it shows.
    last: RefCell<Option<View>>,
    /// The user put it somewhere else.
    moved: Cell<bool>,
    /// The window to give the front back to.
    before: Cell<Option<isize>>,
    /// The answer that was copied.
    copied: RefCell<Option<String>>,
    /// How loud it was, and since when the microphone is open.
    levels: RefCell<Levels>,
    since: Cell<Option<Instant>>,
    shown_seconds: Cell<u64>,
    /// What was typed before the user began to speak. It comes back.
    typed: RefCell<String>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(WINDOW_CLASS, Some(ask_proc))
}

/// Make the box, hidden. It stays until [`close`].
pub fn create(host: Host) -> Result<(), String> {
    let window = window::create(&Spec {
        class: WINDOW_CLASS,
        title: w!("Casper"),
        style: STYLE,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    // SAFETY: our own window.
    let dpi = unsafe { GetDpiForWindow(window.hwnd) };
    let open = Rc::new(Open {
        icons: RefCell::new(window_icons(window.hwnd)),
        sheet: Sheet::new(window, dpi, FORM)?,
        host,
        last: RefCell::default(),
        moved: Cell::new(false),
        before: Cell::new(None),
        copied: RefCell::new(None),
        levels: RefCell::new(Levels::new(BARS)),
        since: Cell::new(None),
        shown_seconds: Cell::new(0),
        typed: RefCell::default(),
    });
    OPEN.set(Some(open.clone()));
    open.refresh(false);
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Tab, Enter and Esc in the box. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.sheet.takes(msg))
}

/// For the tests.
pub fn waving() -> bool {
    current().is_some_and(|open| open.sheet.waving())
}

/// Where the window is that the user was in: left, top, right, bottom.
pub fn came_from() -> Option<[i32; 4]> {
    let before = current()?.before.get()?;
    let mut r = RECT::default();
    // SAFETY: a valid out pointer; it fails for a window that is gone.
    unsafe { GetWindowRect(HWND(before as *mut _), &mut r) }.ok()?;
    Some([r.left, r.top, r.right, r.bottom])
}

/// For the user to type in. `capturing`: a task runs.
pub fn open(capturing: bool) {
    let Some(open) = current() else { return };
    if !open.in_front() {
        open.remember();
    }
    if open.appear(capturing, false) {
        // SAFETY: our own window.
        unsafe {
            let _ = SetForegroundWindow(open.sheet.hwnd());
        }
        open.home();
    }
}

/// How loud it is, 0 to 1, while the microphone is open.
pub fn level(level: f32) {
    if let Some(open) = current() {
        open.level(level);
    }
}

/// Show it as it is; the keyboard stays where it is.
pub fn show_quietly(capturing: bool) {
    if let Some(open) = current() {
        open.appear(capturing, true);
    }
}

/// Request `sent` is on its way: the front goes back to the window that had it.
pub fn leave(sent: &str, hide: bool) {
    let Some(open) = current() else { return };
    if open.sheet.controls.typed(FIELD).trim() == sent {
        open.sheet.controls.set(FIELD, "");
    }
    open.give_back();
    if hide {
        open.shrink();
    }
}

pub fn hide() {
    if let Some(open) = current() {
        open.shrink();
    }
}

pub fn visible() -> bool {
    current().is_some_and(|open| open.visible())
}

/// The ghost has turned into it: now it is seen.
pub fn uncover() {
    if let Some(open) = current() {
        open.sheet.cover(false);
        if open.visible() {
            open.sheet.appear();
        }
    }
}

/// Say what is true now.
pub fn refresh() {
    if let Some(open) = current() {
        open.refresh(false);
    }
}

fn by_agent() -> bool {
    // SAFETY: no arguments; of the message this thread is handling.
    let extra = unsafe { GetMessageExtraInfo() };
    filter::from_agent(extra.0 as usize, input::since_posted())
}

/// The window in front, whoever's it is.
fn front() -> HWND {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() }
}

impl Open {
    fn in_front(&self) -> bool {
        front() == self.sheet.hwnd()
    }

    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.sheet.hwnd()) }.as_bool()
    }

    /// Remember the window the user was in.
    fn remember(&self) {
        let own = std::process::id();
        let before = ask_box::in_use(front().0 as isize, &probe::raw_windows(), own);
        if before.is_some() {
            self.before.set(before);
        }
    }

    /// Only when the front is ours to give: never away from another app.
    fn give_back(&self) {
        let mut owner = 0;
        // SAFETY: a valid out pointer; a window that is gone takes no front.
        unsafe {
            GetWindowThreadProcessId(front(), Some(&mut owner));
            if owner == std::process::id()
                && let Some(before) = self.before.get()
            {
                let _ = SetForegroundWindow(HWND(before as *mut _));
            }
        }
    }

    /// The keyboard goes where the user goes on. With the keys for speaking held
    /// down that is nowhere: a Space that is let go must press nothing.
    fn home(&self) {
        let controls = &self.sheet.controls;
        match [FIELD, TALK].into_iter().find(|id| controls.get(*id).is_some()) {
            Some(id) => controls.focus(id),
            // SAFETY: our own window.
            None => unsafe {
                let _ = SetFocus(Some(self.sheet.hwnd()));
            },
        }
    }

    fn seconds(&self) -> u64 {
        self.since.get().map_or(0, |since| since.elapsed().as_secs())
    }

    fn level(&self, level: f32) {
        let before = self.levels.borrow().shown();
        self.levels.borrow_mut().add(level);
        if self.since.get().is_none() || !self.visible() {
            return;
        }
        if self.shown_seconds.replace(self.seconds()) != self.seconds() {
            return self.refresh(false);
        }
        let levels = self.levels.borrow().shown();
        if levels != before {
            self.sheet.hear(&levels);
        }
    }

    fn appear(&self, capturing: bool, quietly: bool) -> bool {
        let was_there = self.visible();
        if !was_there {
            self.moved.set(false);
            self.refresh(false);
            self.place();
        }
        // The ghost turns into it. Until then it is there, takes the keyboard
        // and all, and is only not seen.
        let covered = !was_there && self.sides().is_some_and(ghost::vanish);
        self.sheet.cover(covered);
        let there = self.sheet.window.show_as(capturing, quietly);
        if there && !was_there && !covered {
            self.sheet.appear();
        }
        if !there {
            self.sheet.cover(false);
        }
        there
    }

    fn sides(&self) -> Option<[i32; 4]> {
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe { GetWindowRect(self.sheet.hwnd(), &mut r) }.ok()?;
        Some([r.left, r.top, r.right, r.bottom])
    }

    /// It goes, and the ghost comes out of it.
    fn shrink(&self) {
        if self.visible() {
            ghost::appear(self.sides());
        }
        self.sheet.window.hide();
        self.sheet.cover(false);
    }

    /// The user is done with it.
    fn dismiss(&self) {
        self.give_back();
        self.shrink();
    }

    /// The screen it is on, or will be on.
    fn monitor(&self) -> Monitor {
        match self.moved.get() {
            true => Monitor::of(self.sheet.hwnd()),
            false => Monitor::main(),
        }
    }

    /// Next to the tray, or where the user put it.
    fn place(&self) {
        let size = self.sheet.size();
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe {
            let _ = GetWindowRect(self.sheet.hwnd(), &mut r);
        }
        let there = (r.left, r.top);
        let at = self.monitor().sides().map_or(there, |(screen, work)| {
            if self.moved.get() {
                ask_box::keep_inside(there, work, size)
            } else {
                ask_box::corner(screen, work, size, scale(GAP, self.sheet.dpi()))
            }
        });
        if (at, size) != (there, (r.right - r.left, r.bottom - r.top)) {
            self.sheet.place(at);
        }
    }

    /// `again`: also when it shows all that already, because a control may
    /// show something else by now.
    fn refresh(&self, again: bool) {
        let view = (self.host.view)();
        let open = view.hears.is_some_and(|h| h.open);
        if !open {
            self.since.set(None);
            self.levels.replace(Levels::new(BARS));
        } else if self.since.get().is_none() {
            self.since.set(Some(Instant::now()));
        }
        let seconds = self.seconds();
        self.shown_seconds.set(seconds);
        let now = Now {
            copied: self.copied.borrow().as_ref() == Some(&view.answer),
            levels: self.levels.borrow().shown(),
            seconds,
        };
        let live = match open {
            true => Some(Mode::Listening),
            false => view.busy.then_some(Mode::Working),
        };
        let work = self.monitor().sides().map_or(i32::MAX, |(_, work)| {
            let high = i64::from(work[3] - work[1]) * 96 / i64::from(self.sheet.dpi().max(1));
            high as i32
        });
        let page = ask_box::page(&view, &now, &self.sheet.sizes(), work);
        let last = self.last.replace(Some(view.clone()));
        if !again && self.sheet.shows(&page, live) {
            return;
        }
        let controls = &self.sheet.controls;
        let focused = controls.focused();
        let had_field = controls.get(FIELD).is_some();
        if had_field && view.hears.is_some() {
            self.typed.replace(controls.typed(FIELD));
        }
        let kind = last.as_ref().and_then(|last| wave::ask_box(last, &view));
        if kind == Some(Kind::Done) {
            self.sheet.is_done();
        }
        let step = |last: &View| (&last.state, &last.answer) != (&view.state, &view.answer);
        if view.busy && view.chip != "Stopping" && last.as_ref().is_some_and(step) {
            self.sheet.spur();
        }
        // From the button that was pressed, or from the word that says how it
        // is now.
        let from = match kind {
            Some(Kind::Send) => self.sheet.middle_of(SEND).or_else(|| page.middle_of(FIELD)),
            _ => page.middle_of(CHIP),
        };
        match kind.zip(from) {
            Some((kind, from)) => self.sheet.set_waving(page, live, kind, from),
            None => self.sheet.set(page, live),
        }
        if last.is_none_or(|last| last.answer != view.answer) {
            controls.to_the_end(ANSWER);
        }
        let has_field = controls.get(FIELD).is_some();
        if has_field && !had_field {
            controls.set(FIELD, &self.typed.take());
        }
        if self.in_front() {
            if has_field != had_field {
                self.home();
            } else if controls.focused() != focused {
                // What had the keyboard may be gone.
                match controls.get(focused) {
                    Some(_) => controls.focus(focused),
                    None => self.home(),
                }
            }
        }
        self.place();
    }

    fn pressed(&self, id: i32, by_agent: bool) {
        let tell = &self.host.tell;
        match id {
            SEND => {
                // The app empties the field before it says that it works.
                self.sheet.keep();
                tell(Event::Ask {
                    text: self.sheet.controls.typed(FIELD),
                    by_agent,
                });
            }
            STOP => tell(Event::StopPressed),
            // The rest is for the user alone.
            _ if by_agent => self.refresh(true),
            CLOSE => self.dismiss(),
            _ if (MODE_FIRST..MODE_FIRST + MODES.len() as i32).contains(&id) => {
                let mode = MODES[(id - MODE_FIRST) as usize];
                if self.sheet.controls.checked(id) && (self.host.view)().mode != mode {
                    tell(Event::Menu(Command::Mode(mode)));
                }
                // It may still be the old one.
                self.refresh(true);
            }
            SETTINGS => tell(Event::Menu(Command::Settings)),
            PICK | MODELS => tell(Event::PickModel),
            KEY => tell(Event::ChangeKey),
            TALK => tell(Event::TalkClicked),
            CANCEL => tell(Event::TalkCancelled),
            COPY => {
                self.sheet.controls.copy_all(ANSWER);
                self.copied.replace(Some((self.host.view)().answer));
                self.refresh(false);
            }
            RETRY => tell(Event::Retry),
            _ => {}
        }
    }

    fn post(&self, msg: u32, id: i32) {
        // SAFETY: our own window; no pointers.
        unsafe {
            let (id, agent) = (WPARAM(id as usize), LPARAM(by_agent().into()));
            let _ = PostMessageW(Some(self.sheet.hwnd()), msg, id, agent);
        }
    }

    fn other(&self, id: i32, code: u32) {
        match (id, code) {
            // Enter in the field.
            (FIELD, 0) => self.post(PRESSED, SEND),
            // A choice, with a click or an arrow key.
            (_, 0) if (MODE_FIRST..MODE_FIRST + MODES.len() as i32).contains(&id) => self.post(PRESSED, id),
            _ => {}
        }
    }

    /// Other sizes or colours. What was typed stays.
    fn restyle(&self, dpi: u32) {
        if let Err(e) = self.sheet.restyle(dpi) {
            eprintln!("ask box: {e}");
        }
        self.refresh(true);
    }
}

extern "system" fn ask_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.sheet.hwnd() == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_COMMAND => match told(wparam, &open.sheet.controls) {
            Told::Pressed(id) => open.post(PRESSED, id),
            // Out of the listening first.
            Told::Escape if (open.host.view)().hears.is_some() => (open.host.tell)(Event::TalkCancelled),
            Told::Escape => open.dismiss(),
            Told::Other(id, code) => open.other(id, code),
        },
        // Closing the box leaves the app in the tray.
        WM_CLOSE => open.dismiss(),
        PRESSED => open.pressed(wparam.0 as i32, lparam.0 != 0),
        WM_ACTIVATE => {
            if wparam.0 & 0xFFFF == 0 {
                open.post(AWAY, 0);
            } else if lparam.0 == 0 {
                // From another app; it may be the user's first click here.
                open.remember();
            }
            // SAFETY: default handling, which gives the box the keyboard.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        // They may be back already.
        AWAY if !open.in_front() => (open.host.tell)(Event::TurnedAway),
        AWAY => {}
        WM_SETFOCUS
            if open
                .sheet
                .controls
                .get(FIELD)
                .or(open.sheet.controls.get(TALK))
                .is_some() =>
        {
            open.home()
        }
        WM_SETFOCUS => {}
        WM_EXITSIZEMOVE => open.moved.set(true),
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests.
            let r = unsafe { *(lparam.0 as *const RECT) };
            open.icons.replace(window_icons(hwnd));
            open.restyle((wparam.0 & 0xFFFF) as u32);
            open.sheet.place((r.left, r.top));
        }
        WM_SETTINGCHANGE if wparam.0 as u32 == SPI_SETCLIENTAREAANIMATION.0 => open.sheet.ask_calm(),
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            open.restyle(open.sheet.dpi());
        }
        _ => {
            let answer = open.sheet.message(msg, wparam, lparam);
            // SAFETY: default handling for everything else.
            return answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
        }
    }
    LRESULT(0)
}
