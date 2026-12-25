//! The ask box: where the user types a request, sees who receives what, and
//! reads the answer. [`crate::shell`] decides what it says and when it shows.
//!
//! Nothing the agent does here counts. The message loop drops its input, and
//! the command that arrives anyway says that it came from the agent.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freefall_client_core::protocol::Mode;
use freefall_windows::win::{input, probe};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CBN_SELENDOK, DefWindowProcW, EN_KILLFOCUS, EN_SETFOCUS, GetForegroundWindow, GetMessageExtraInfo, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, MSG, PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_DRAWITEM, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_PAINT, WM_SETFOCUS, WM_SETTINGCHANGE,
    WM_SYSCOLORCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use super::app::window_icons;
use super::controls::{Controls, Told, told};
use super::paint::{self, Button, Canvas, Look};
use super::tray::Icon;
use super::window::{self, Monitor, Spec, Window};
use crate::ask_box::{self, View};
use crate::filter;
use crate::shell::{Command, Event, MODES, mode_name};
use crate::theme::Style;

pub const WINDOW_CLASS: PCWSTR = w!("ParachuteWindow");

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
/// The inside at 96 DPI, and the space around what is in it.
const WIDTH: i32 = 400;
const MARGIN: i32 = 16;
/// From the edges of the screen.
const GAP: i32 = 12;
/// The answer scrolls when it is higher.
const ANSWER_HEIGHT: i32 = 220;
const DOT: i32 = 8;

const TITLE: i32 = 200;
pub const FIELD: i32 = 201;
pub const SEND: i32 = 202;
pub const MODE: i32 = 203;
const SETTINGS: i32 = 204;
const MEANING: i32 = 205;
pub const WHO: i32 = 206;
pub const STATE: i32 = 207;
pub const STOP: i32 = 208;
pub const ANSWER: i32 = 209;
pub const COPY: i32 = 210;
const PROBLEM: i32 = 211;
pub const RETRY: i32 = 212;
const SHORTCUT: i32 = 213;
pub const TALK: i32 = 214;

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

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Text(Style),
    Button(Button),
    Field,
    /// Modes, and which one is chosen.
    Modes(Option<usize>),
    /// True: it scrolls.
    Area(bool),
}

/// One control and its place.
#[derive(Debug, Clone, PartialEq)]
struct Part {
    id: i32,
    kind: Kind,
    text: String,
    rect: RECT,
}

impl Part {
    /// The same control, whatever it says.
    fn fits(&self, other: &Part) -> bool {
        let same = match (&self.kind, &other.kind) {
            (Kind::Modes(_), Kind::Modes(_)) => true,
            (a, b) => a == b,
        };
        same && self.id == other.id && self.rect == other.rect
    }
}

struct Open {
    window: Window,
    controls: Controls,
    look: RefCell<Look>,
    icons: RefCell<Option<[Icon; 2]>>,
    host: Host,
    parts: RefCell<Vec<Part>>,
    /// Before the state, while a task runs.
    dot: Cell<Option<RECT>>,
    /// The inside, in pixels.
    height: Cell<i32>,
    /// The user put it somewhere else.
    moved: Cell<bool>,
    /// The window to give the front back to.
    before: Cell<Option<isize>>,
    /// The answer that was copied.
    copied: RefCell<Option<String>>,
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
        title: w!("Parachute"),
        style: STYLE,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        rect: [0; 4],
        owner: None,
    })?;
    // SAFETY: our own window.
    let dpi = unsafe { GetDpiForWindow(window.hwnd) };
    let open = Rc::new(Open {
        controls: Controls::new(window.hwnd),
        look: RefCell::new(Look::new(dpi)),
        icons: RefCell::new(window_icons(window.hwnd)),
        host,
        parts: RefCell::default(),
        dot: Cell::new(None),
        height: Cell::new(0),
        moved: Cell::new(false),
        before: Cell::new(None),
        copied: RefCell::new(None),
        window,
    });
    OPEN.set(Some(open.clone()));
    open.refresh();
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Tab, Enter and Esc in the box. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.controls.takes(msg))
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
            let _ = SetForegroundWindow(open.window.hwnd);
        }
        open.controls.focus(FIELD);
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
    if open.controls.typed(FIELD).trim() == sent {
        open.controls.set(FIELD, "");
    }
    open.give_back();
    if hide {
        open.window.hide();
    }
}

pub fn hide() {
    if let Some(open) = current() {
        open.window.hide();
    }
}

/// Say what is true now.
pub fn refresh() {
    if let Some(open) = current() {
        open.refresh();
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
        front() == self.window.hwnd
    }

    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.window.hwnd) }.as_bool()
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

    fn appear(&self, capturing: bool, quietly: bool) -> bool {
        if !self.visible() {
            self.moved.set(false);
            self.refresh();
            self.place();
        }
        self.window.show_as(capturing, quietly)
    }

    /// The user is done with it.
    fn dismiss(&self) {
        self.give_back();
        self.window.hide();
    }

    /// Next to the tray, or where the user put it.
    fn place(&self) {
        let look = self.look.borrow();
        let size = window::outer(STYLE, look.px(WIDTH), self.height.get(), look.dpi);
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe {
            let _ = GetWindowRect(self.window.hwnd, &mut r);
        }
        let at = if self.moved.get() {
            Monitor::of(self.window.hwnd)
                .sides()
                .map_or((r.left, r.top), |(_, work)| {
                    ask_box::keep_inside((r.left, r.top), work, size)
                })
        } else {
            Monitor::main().sides().map_or((r.left, r.top), |(screen, work)| {
                ask_box::corner(screen, work, size, look.px(GAP))
            })
        };
        if (at.0, at.1, size.0, size.1) == (r.left, r.top, r.right - r.left, r.bottom - r.top) {
            return;
        }
        // SAFETY: our own window.
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.window.hwnd, None, at.0, at.1, size.0, size.1, flags);
        }
    }

    /// Everything in the box, from the top. Also sets the dot and the height.
    fn plan(&self, view: &View) -> Vec<Part> {
        let look = self.look.borrow();
        let (left, right) = (look.px(MARGIN), look.px(WIDTH - MARGIN));
        let mut y = look.px(12);
        let mut parts = Vec::new();
        let mut add = |id: i32, kind: Kind, text: &str, rect: RECT| {
            parts.push(Part {
                id,
                kind,
                text: text.into(),
                rect,
            });
        };
        let at = |left: i32, top: i32, right: i32, height: i32| RECT {
            left,
            top,
            right,
            bottom: top + height,
        };
        let high =
            |style: Style, text: &str, width: i32| paint::text_height(self.window.hwnd, text, look.font(style), width);

        let title = "What should Parachute do?";
        let height = high(Style::Heading, title, right - left);
        add(TITLE, Kind::Text(Style::Heading), title, at(left, y, right, height));
        y += height + look.px(8);
        let field_end = if view.busy { right } else { right - look.px(76 + 8) };
        add(FIELD, Kind::Field, "", at(left, y, field_end, look.px(34)));
        if !view.busy {
            let r = at(right - look.px(76), y, right, look.px(34));
            add(SEND, Kind::Button(Button::Main), "Send", r);
        }
        y += look.px(34 + 10);

        if view.busy {
            let r = at(left, y + look.px(7), left + look.px(160), look.px(20));
            add(MODE, Kind::Text(Style::Body), mode_name(view.mode), r);
        } else {
            let chosen = MODES.iter().position(|m| *m == view.mode);
            add(
                MODE,
                Kind::Modes(chosen),
                "",
                at(left, y, left + look.px(160), look.px(32)),
            );
        }
        let r = at(right - look.px(84), y, right, look.px(32));
        add(SETTINGS, Kind::Button(Button::Plain), "Settings", r);
        let r = at(right - look.px(84 + 8 + 64), y, right - look.px(84 + 8), look.px(32));
        add(TALK, Kind::Button(Button::Plain), view.talk, r);
        y += look.px(32 + 6);
        for (id, text) in [(MEANING, view.meaning), (WHO, &view.who)] {
            let height = high(Style::Muted, text, right - left);
            add(id, Kind::Text(Style::Muted), text, at(left, y, right, height));
            y += height + look.px(6);
        }
        y += look.px(6);

        let mut state_left = left;
        let mut state_top = y;
        self.dot.set(None);
        if view.busy {
            let (size, line) = (look.px(DOT), look.px(30));
            self.dot.set(Some(at(left, y + (line - size) / 2, left + size, size)));
            state_left += size + look.px(8);
            state_top += look.px(6);
            let r = at(right - look.px(76), y, right, line);
            add(STOP, Kind::Button(Button::Plain), "Stop", r);
        }
        let width = if view.busy { right - look.px(84) } else { right } - state_left;
        let height = high(Style::Body, &view.state, width);
        let r = at(state_left, state_top, state_left + width, height);
        add(STATE, Kind::Text(Style::Body), &view.state, r);
        y += if view.busy { look.px(30).max(height) } else { height };

        if !view.answer.is_empty() {
            y += look.px(10);
            // Inside its frame, and beside its scroll bar.
            let width = right - left - look.px(14 + 18);
            let full = high(Style::Body, &view.answer, width) + look.px(16);
            let height = full.min(look.px(ANSWER_HEIGHT));
            // Windows breaks lines in a field as it does in `\r\n` text.
            let text = view.answer.replace("\r\n", "\n").replace('\n', "\r\n");
            add(ANSWER, Kind::Area(full > height), &text, at(left, y, right, height));
            y += height + look.px(8);
            let copied = self.copied.borrow().as_ref() == Some(&view.answer);
            let label = if copied { "Copied" } else { "Copy" };
            let r = at(right - look.px(76), y, right, look.px(30));
            add(COPY, Kind::Button(Button::Plain), label, r);
            y += look.px(30);
        }
        if let Some(problem) = &view.problem {
            y += look.px(10);
            let width = right - left - if view.retry { look.px(84) } else { 0 };
            let height = high(Style::Problem, problem, width);
            let r = at(left, y, left + width, height);
            add(PROBLEM, Kind::Text(Style::Problem), problem, r);
            if view.retry {
                let r = at(right - look.px(76), y, right, look.px(30));
                add(RETRY, Kind::Button(Button::Plain), "Retry", r);
                y += look.px(30).max(height);
            } else {
                y += height;
            }
        }
        y += look.px(10);
        let height = high(Style::Muted, &view.shortcut, right - left);
        let r = at(left, y, right, height);
        add(SHORTCUT, Kind::Text(Style::Muted), &view.shortcut, r);
        self.height.set(y + height + look.px(14));
        parts
    }

    fn refresh(&self) {
        let new = self.plan(&(self.host.view)());
        let old = self.parts.replace(new.clone());
        if old == new {
            return;
        }
        if old.len() == new.len() && old.iter().zip(&new).all(|(a, b)| a.fits(b)) {
            for (_, part) in old.iter().zip(&new).filter(|(a, b)| a != b) {
                match part.kind {
                    Kind::Modes(chosen) => self.controls.choose(MODE, chosen),
                    _ => self.controls.set(part.id, &part.text),
                }
                if part.id == ANSWER {
                    self.controls.to_the_end(ANSWER);
                }
            }
            return;
        }
        self.make(&new);
        self.place();
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(self.window.hwnd), None, true);
        }
    }

    /// Make the controls. The field stays: the user may be typing in it.
    fn make(&self, parts: &[Part]) {
        let look = self.look.borrow();
        let focused = self.controls.focused();
        self.controls.clear_but(&[TITLE, FIELD]);
        for part in parts {
            let (id, r) = (part.id, part.rect);
            match part.kind {
                Kind::Text(style) if id == TITLE => {
                    if self.controls.get(TITLE).is_none() {
                        self.controls.text_with_id(&look, style, &part.text, r, id);
                    }
                }
                Kind::Text(style) => {
                    self.controls.text_with_id(&look, style, &part.text, r, id);
                }
                Kind::Button(kind) => self.controls.button(&look, kind, &part.text, id, r),
                Kind::Field if self.controls.get(id).is_some() => self.controls.move_field(&look, id, r),
                Kind::Field => self.controls.field(&look, "", id, r, false),
                Kind::Modes(chosen) => {
                    // Drive cannot be chosen yet (`Shell::allows`).
                    let names = MODES.iter().filter(|m| **m != Mode::Drive);
                    let names: Vec<String> = names.map(|m| mode_name(*m).into()).collect();
                    self.controls.list(&look, &names, chosen, id, r);
                }
                Kind::Area(scrolls) => {
                    self.controls.area(&look, &part.text, id, r, scrolls);
                    self.controls.to_the_end(id);
                }
            }
        }
        // What had the keyboard may be gone.
        if self.in_front() && focused != FIELD {
            let there = self.controls.get(focused).is_some();
            self.controls.focus(if there { focused } else { FIELD });
        }
    }

    fn pressed(&self, id: i32, by_agent: bool) {
        let tell = &self.host.tell;
        match id {
            SEND => tell(Event::Ask {
                text: self.controls.typed(FIELD),
                by_agent,
            }),
            STOP => tell(Event::StopPressed),
            // The rest is for the user alone.
            _ if by_agent => {}
            MODE => {
                if let Some(mode) = self.controls.chosen(MODE).and_then(|n| MODES.get(n)) {
                    tell(Event::Menu(Command::Mode(*mode)));
                }
            }
            SETTINGS => tell(Event::Menu(Command::Settings)),
            TALK => tell(Event::TalkClicked),
            COPY => {
                self.controls.copy_all(ANSWER);
                self.copied.replace(Some((self.host.view)().answer));
                self.refresh();
            }
            RETRY => tell(Event::Retry),
            _ => {}
        }
    }

    fn post(&self, msg: u32, id: i32) {
        // SAFETY: our own window; no pointers.
        unsafe {
            let (id, agent) = (WPARAM(id as usize), LPARAM(by_agent().into()));
            let _ = PostMessageW(Some(self.window.hwnd), msg, id, agent);
        }
    }

    fn other(&self, id: i32, code: u32) {
        match (id, code) {
            // Enter in the field.
            (FIELD, 0) => self.post(PRESSED, SEND),
            (MODE, CBN_SELENDOK) => self.post(PRESSED, MODE),
            // The frame around it changes.
            (FIELD | ANSWER, EN_SETFOCUS | EN_KILLFOCUS) => {
                // SAFETY: our own window.
                unsafe {
                    let _ = InvalidateRect(Some(self.window.hwnd), None, false);
                }
            }
            _ => {}
        }
    }

    /// New fonts or colours: everything again, with what was typed.
    fn restyle(&self, dpi: u32) {
        let typed = self.controls.typed(FIELD);
        let old = self.look.replace(Look::new(dpi));
        self.controls.clear();
        self.parts.take();
        self.refresh();
        self.controls.set(FIELD, &typed);
        drop(old);
    }

    fn draw(&self, c: &Canvas) {
        self.controls.frames(c);
        if let Some(dot) = self.dot.get() {
            let live = c.look.palette.live;
            c.rounded(dot, DOT, live, live, 1);
        }
    }
}

extern "system" fn ask_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_PAINT => paint::paint(hwnd, &open.look.borrow(), |c| open.draw(c)),
        // WM_PAINT covers all of it.
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => return open.controls.colors(&open.look.borrow(), wparam, lparam),
        WM_DRAWITEM => open.controls.draw(&open.look.borrow(), lparam),
        WM_COMMAND => match told(wparam, &open.controls) {
            Told::Pressed(id) => open.post(PRESSED, id),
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
        WM_SETFOCUS => open.controls.focus(FIELD),
        WM_EXITSIZEMOVE => open.moved.set(true),
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests; our own window.
            unsafe {
                let r = *(lparam.0 as *const RECT);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            }
            open.icons.replace(window_icons(hwnd));
            open.restyle((wparam.0 & 0xFFFF) as u32);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let dpi = open.look.borrow().dpi;
            open.restyle(dpi);
        }
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
