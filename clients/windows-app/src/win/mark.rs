//! The mark on the screen that says Parachute listens. The microphone is open
//! only while it is there ([`crate::shell`] has the order), and it never takes
//! the keyboard: the user goes on in the window they are in.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, IsWindowVisible, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WM_CLOSE,
    WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::paint::{self, Canvas, Look};
use super::window::{self, Spec, Window};
use crate::shell::Event;

pub const MARK_CLASS: PCWSTR = w!("ParachuteListens");

/// At 96 DPI.
const WIDTH: i32 = 340;
const HEIGHT: i32 = 56;
const MARGIN: i32 = 18;
const DOT: i32 = 12;
/// From the bottom of the screen, above the taskbar.
const GAP: i32 = 32;
const BAR: i32 = 4;

struct Open {
    window: Window,
    look: RefCell<Look>,
    tell: Box<dyn Fn(Event)>,
    listens: Cell<bool>,
    /// How to finish.
    hint: Cell<&'static str>,
    level: Cell<f32>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(MARK_CLASS, Some(mark_proc))
}

/// Make the window, hidden. It stays until [`close`].
pub fn create(tell: Box<dyn Fn(Event)>) -> Result<(), String> {
    let window = window::create(&Spec {
        class: MARK_CLASS,
        title: w!("Parachute listens"),
        style: WS_POPUP,
        ex_style: WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        rect: [0; 4],
        owner: None,
    })?;
    OPEN.set(Some(Rc::new(Open {
        window,
        look: RefCell::new(Look::new(96)),
        tell,
        listens: Cell::new(false),
        hint: Cell::new(""),
        level: Cell::new(0.0),
    })));
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Show it. False when it is not on the screen: then the microphone stays closed.
pub fn show(capturing: bool, hint: &'static str) -> bool {
    current().is_some_and(|open| open.show(capturing, hint))
}

pub fn hide() {
    if let Some(open) = current() {
        open.window.hide();
    }
}

/// The microphone is open now.
pub fn listens() {
    if let Some(open) = current() {
        open.listens.set(true);
        open.redraw();
    }
}

/// How loud it is, 0 to 1.
pub fn level(level: f32) {
    if let Some(open) = current() {
        // Falls slowly, so that it reads as a voice and not as noise.
        open.level.set(level.max(open.level.get() * 0.8));
        open.redraw();
    }
}

/// It is on the screen, whoever may have hidden it.
pub fn visible() -> bool {
    current().is_some_and(|open| open.visible())
}

impl Open {
    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.window.hwnd) }.as_bool()
    }

    fn redraw(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(self.window.hwnd), None, false);
        }
    }

    fn show(&self, capturing: bool, hint: &'static str) -> bool {
        self.listens.set(false);
        self.level.set(0.0);
        self.hint.set(hint);
        let screen = window::pointer_monitor();
        let Some((_, work)) = screen.sides() else {
            return false;
        };
        self.look.replace(Look::new(screen.dpi));
        let (width, height, gap) = {
            let look = self.look.borrow();
            (look.px(WIDTH), look.px(HEIGHT), look.px(GAP))
        };
        // SAFETY: our own window.
        let placed = unsafe {
            let left = work[0] + (work[2] - work[0] - width) / 2;
            let top = work[3] - height - gap;
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(self.window.hwnd, None, left, top, width, height, flags)
        }
        .is_ok();
        let shown = placed && self.window.show_as(capturing, true) && self.visible();
        self.redraw();
        shown
    }

    fn draw(&self, c: &Canvas) {
        let look = c.look;
        let colors = &look.palette;
        let (width, height) = (look.px(WIDTH), look.px(HEIGHT));
        let at = |left: i32, top: i32, right: i32, bottom: i32| RECT {
            left,
            top,
            right,
            bottom,
        };
        c.fill(at(0, 0, width, height), colors.line_strong);
        let edge = look.px(1).max(1);
        c.fill(at(edge, edge, width - edge, height - edge), colors.canvas);
        let (margin, dot) = (look.px(MARGIN), look.px(DOT));
        let top = (height - dot) / 2;
        let live = if self.listens.get() {
            colors.live
        } else {
            colors.line_strong
        };
        c.rounded(at(margin, top, margin + dot, top + dot), DOT, live, live, 1);
        let words = at(margin + dot + look.px(12), 0, width - margin, height);
        let style = DT_SINGLELINE | DT_VCENTER;
        let text = match self.listens.get() {
            true => "Listening",
            false => "Starting the microphone",
        };
        c.text(text, &look.heading, colors.text, words, DT_LEFT | style);
        if self.listens.get() {
            c.text(
                self.hint.get(),
                &look.caption,
                colors.text_muted,
                words,
                DT_RIGHT | style,
            );
        }
        // Quiet speech is still to be seen.
        let part = self.level.get().clamp(0.0, 1.0).sqrt();
        let bar = at(edge, height - edge - look.px(BAR), width - edge, height - edge);
        let loud = RECT {
            right: bar.left + ((bar.right - bar.left) as f32 * part) as i32,
            ..bar
        };
        c.fill(loud, colors.live);
    }
}

extern "system" fn mark_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => paint::paint(hwnd, &open.look.borrow(), |c| open.draw(c)),
        WM_ERASEBKGND => return LRESULT(1),
        // It goes when the microphone is closed, not before.
        WM_CLOSE => (open.tell)(Event::TalkCancelled),
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let dpi = open.look.borrow().dpi;
            open.look.replace(Look::new(dpi));
            open.redraw();
        }
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
