//! The mark on the screen that says Parachute listens. The microphone is open
//! only while it is there ([`crate::shell`] has the order), and it never takes
//! the keyboard: the user goes on in the window they are in.
//!
//! Its one button is painted, not a control, and only ever closes the
//! microphone. Nothing here answers a question.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{PtInRect, ScreenToClient, ValidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetWindowRect, IsWindowVisible, MA_NOACTIVATE, WM_CLOSE, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::parts::State;
use super::sheet::{self, Form, Sheet};
use super::window::{self, Spec};
use crate::aurora::Mode;
use crate::glass::Icon;
use crate::layout::{BAR_STEP, Flow, Font, Ink, Kind, Measure, PLAIN, Page};
use crate::shell::Event;
use crate::theme::scale;

pub const MARK_CLASS: PCWSTR = w!("ParachuteListens");

/// At 96 DPI.
const WIDTH: i32 = 400;
const HEIGHT: i32 = 56;
const EDGE: i32 = 12;
const ORB: i32 = 32;
/// From the bottom of the screen, above the taskbar.
const GAP: i32 = 24;
const FORM: Form = Form {
    radius: 28,
    header: 0,
    half: true,
    at_once: &[],
    with: &[],
};

/// The painted button.
const STOP: i32 = 1;

/// So many looks at the level are shown.
const BARS: usize = 28;
/// One bar is the loudest moment of so many looks, 30 ms apart.
const LOOKS: u8 = 2;

struct Open {
    sheet: Sheet,
    tell: Box<dyn Fn(Event)>,
    listens: Cell<bool>,
    /// How to finish.
    hint: Cell<&'static str>,
    levels: RefCell<Levels>,
    /// The left button went down on the button.
    down: Cell<bool>,
}

/// How loud it was, the last moment last.
pub(super) struct Levels {
    bars: Vec<f32>,
    looks: u8,
}

impl Levels {
    /// `n` bars.
    pub fn new(n: usize) -> Levels {
        Levels {
            bars: vec![0.0; n],
            looks: 0,
        }
    }

    pub fn add(&mut self, level: f32) {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        if self.looks == 0 {
            self.bars.rotate_left(1);
        }
        let new = self.looks == 0;
        if let Some(last) = self.bars.last_mut() {
            let before = if new { 0.0 } else { *last };
            *last = before.max(level);
        }
        self.looks = (self.looks + 1) % LOOKS;
    }

    /// Quiet speech is still to be seen.
    pub fn shown(&self) -> Vec<u8> {
        self.bars.iter().map(|l| (l.sqrt() * 255.0) as u8).collect()
    }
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
        ex_style: WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    OPEN.set(Some(Rc::new(Open {
        sheet: Sheet::new(window, 96, FORM)?,
        tell,
        listens: Cell::new(false),
        hint: Cell::new(""),
        levels: RefCell::new(Levels::new(BARS)),
        down: Cell::new(false),
    })));
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Show it. False when it is not on the screen: then the microphone stays closed.
pub fn show(capturing: bool, hint: &'static str) -> bool {
    let shown = current().is_some_and(|open| open.show(capturing, hint));
    // Nothing else moves while the microphone is open.
    sheet::look_again();
    shown
}

pub fn hide() {
    if let Some(open) = current() {
        open.sheet.window.hide();
        open.listens.set(false);
    }
    sheet::look_again();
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
        open.levels.borrow_mut().add(level);
        open.redraw();
    }
}

/// It is on the screen, whoever may have hidden it.
pub fn visible() -> bool {
    current().is_some_and(|open| open.visible())
}

/// Where "Stop listening" is on the screen; for the tests.
pub fn button() -> Option<RECT> {
    let open = current()?;
    let (mut r, b) = (RECT::default(), open.sheet.place_of(STOP)?);
    // SAFETY: our own window and a valid out pointer.
    unsafe { GetWindowRect(open.sheet.hwnd(), &mut r) }.ok()?;
    Some(RECT {
        left: r.left + b.left,
        top: r.top + b.top,
        right: r.left + b.right,
        bottom: r.top + b.bottom,
    })
}

/// `levels`: None while the microphone is not open yet.
fn page(levels: Option<Vec<u8>>, hint: &str, m: &dyn Measure) -> Page {
    let words = EDGE + ORB + 12;
    let mut f = Flow::new(m, false, (words, WIDTH - EDGE), 0);
    let middle = |high: i32| (HEIGHT - high) / 2;
    f.put(PLAIN, Kind::Orb(levels.is_some()), "", [EDGE, middle(ORB), ORB, ORB]);
    let stop = WIDTH - EDGE - 32;
    f.put(
        STOP,
        Kind::IconButton(Icon::Close),
        "Stop listening",
        [stop, middle(32), 32, 32],
    );
    let text = |font: Font, text: &str| m.size(font, text, stop - 12 - words);
    match levels {
        None => {
            let says = "Starting the microphone";
            let (w, h) = text(Font::Heading, says);
            let at = [words, middle(h), w, h];
            f.put(PLAIN, Kind::Text(Font::Heading, Ink::Text), says, at);
        }
        Some(levels) => {
            let says = "Listening";
            let ((w, h), (hint_w, hint_h)) = (text(Font::Heading, says), text(Font::Caption, hint));
            let top = middle(h + hint_h);
            f.put(PLAIN, Kind::Text(Font::Heading, Ink::Text), says, [words, top, w, h]);
            let at = [words, top + h, hint_w, hint_h];
            f.put(PLAIN, Kind::Text(Font::Caption, Ink::Muted), hint, at);
            // As many as fit, the last moment at the right.
            let room = stop - 12 - (words + w.max(hint_w) + 16);
            let n = usize::try_from(room / BAR_STEP).unwrap_or(0).min(levels.len());
            if n > 0 {
                let wide = n as i32 * BAR_STEP;
                let at = [stop - 12 - wide, middle(28), wide, 28];
                f.put(PLAIN, Kind::Bars(levels[levels.len() - n..].to_vec()), "", at);
            }
        }
    }
    f.y = HEIGHT;
    f.page(WIDTH, 0)
}

impl Open {
    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.sheet.hwnd()) }.as_bool()
    }

    /// Paint it as it is now. True when it can be seen.
    fn paint(&self) -> bool {
        let levels = self.listens.get().then(|| self.levels.borrow().shown());
        let page = page(levels, self.hint.get(), &self.sheet.sizes());
        let over = self.visible() && self.pointed();
        let state = |id: i32| State {
            over: id == STOP && over,
            down: id == STOP && over && self.down.get(),
            ..State::default()
        };
        let states = page.parts.iter().map(|p| state(p.id)).collect();
        self.sheet
            .set_painted(page, states, self.listens.get().then_some(Mode::Listening))
    }

    /// The same while it is on the screen: one that can no longer be seen goes,
    /// and with it the microphone.
    fn redraw(&self) {
        if !self.paint() && self.visible() {
            self.sheet.window.hide();
            (self.tell)(Event::TalkCancelled);
        }
    }

    fn show(&self, capturing: bool, hint: &'static str) -> bool {
        self.listens.set(false);
        self.down.set(false);
        self.levels.replace(Levels::new(BARS));
        self.hint.set(hint);
        let screen = window::pointer_monitor();
        let Some((_, work)) = screen.sides() else {
            return false;
        };
        if let Err(e) = self.sheet.restyle(screen.dpi) {
            eprintln!("mark: {e}");
            return false;
        }
        // The picture is there before the window is.
        let painted = self.paint();
        let (width, height) = self.sheet.size();
        let left = work[0] + (work[2] - work[0] - width) / 2;
        self.sheet.place((left, work[3] - height - scale(GAP, screen.dpi)));
        let shown = painted && self.sheet.window.show_as(capturing, true) && self.visible();
        if shown {
            self.sheet.appear();
        } else {
            self.sheet.window.hide();
        }
        shown
    }

    /// The pointer is on the button.
    fn pointed(&self) -> bool {
        let mut at = POINT::default();
        // SAFETY: a valid out pointer; our own window.
        let known = unsafe { GetCursorPos(&mut at).is_ok() && ScreenToClient(self.sheet.hwnd(), &mut at).as_bool() };
        known && self.on_stop(at)
    }

    fn on_stop(&self, at: POINT) -> bool {
        // SAFETY: plain values.
        self.sheet
            .place_of(STOP)
            .is_some_and(|r| unsafe { PtInRect(&r, at) }.as_bool())
    }
}

/// Where a mouse message says it happened.
fn told_at(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from(lparam.0 as u16 as i16),
        y: i32::from((lparam.0 >> 16) as u16 as i16),
    }
}

extern "system" fn mark_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.sheet.hwnd() == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            open.down.set(open.on_stop(told_at(lparam)));
            open.redraw();
        }
        // It goes when the microphone is closed, not before.
        WM_LBUTTONUP => {
            if open.down.take() && open.on_stop(told_at(lparam)) {
                (open.tell)(Event::TalkCancelled);
            }
        }
        WM_CLOSE => (open.tell)(Event::TalkCancelled),
        WM_PAINT => {
            // SAFETY: our own window.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            open.redraw();
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            if let Err(e) = open.sheet.restyle(open.sheet.dpi()) {
                eprintln!("mark: {e}");
            }
            open.redraw();
        }
        _ => {
            let answer = open.sheet.message(msg, wparam, lparam);
            // SAFETY: default handling for everything else.
            return answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::fake;

    #[test]
    fn it_says_what_it_does_and_has_no_yes() {
        let pages = [
            ("starts", page(None, "Let go to send", &fake::Letters)),
            (
                "listens",
                page(Some(vec![9; BARS]), "Press Done to send", &fake::Letters),
            ),
        ];
        for (name, page) in &pages {
            fake::check(page, name);
            assert_eq!(page.size, (WIDTH, HEIGHT), "{name}: it does not jump");
            let used: Vec<&str> = page
                .parts
                .iter()
                .filter(|p| p.kind.is_used())
                .map(|p| p.text.as_str())
                .collect();
            assert_eq!(used, ["Stop listening"], "{name}");
        }
        let open = |page: &Page| page.parts.iter().any(|p| p.kind == Kind::Orb(true));
        assert!(!open(&pages[0].1), "not before the microphone is open");
        assert!(open(&pages[1].1));
        let bars = pages[1].1.parts.iter().find_map(|p| match &p.kind {
            Kind::Bars(b) => Some(b.len()),
            _ => None,
        });
        assert!(bars.is_some_and(|n| n >= 12), "{bars:?}");
    }

    #[test]
    fn a_bar_is_the_loudest_of_its_moments() {
        let mut levels = Levels::new(BARS);
        for level in [0.04, 0.25, 1.0, f32::NAN, 7.0, -1.0] {
            levels.add(level);
        }
        let shown = levels.shown();
        assert_eq!(shown[BARS - 3..], [127, 255, 255]);
        assert!(shown[..BARS - 3].iter().all(|b| *b == 0));
    }
}
