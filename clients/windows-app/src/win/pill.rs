//! The window that asks before a risky step. It never takes the keyboard, and
//! its two buttons are painted, not controls: a posted click or a UI
//! Automation Invoke finds nothing to press. [`crate::pill`] has the rules.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use freefall_windows::win::{input, monitor};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DT_LEFT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, InvalidateRect, PtInRect, ScreenToClient,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetMessageExtraInfo, GetSystemMetrics, GetWindowRect, IsWindowVisible, KillTimer,
    MA_NOACTIVATE, SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_NOZORDER, SetTimer, SetWindowPos, WM_CAPTURECHANGED, WM_CLOSE,
    WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
    WM_TIMER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::paint::{self, Button, Canvas, Look, Pressed};
use super::window::{self, Spec, Window};
use crate::pill::{self, How, Pill, Press, Question, Spot};
use crate::shell::Event;

pub const PILL_CLASS: PCWSTR = w!("ParachuteQuestion");

/// At 96 DPI.
const WIDTH: i32 = 420;
const MARGIN: i32 = 16;
/// From the top of the screen.
const GAP: i32 = 24;
const BUTTON: i32 = 34;
const BAR: i32 = 4;
const TITLE: &str = "Parachute asks before it does this";

/// Moves the countdown and looks where the pointer is.
const TICK: usize = 1;
const TICK_MS: u32 = 50;

#[derive(Debug, Clone, Copy, Default)]
struct Places {
    title: RECT,
    summary: RECT,
    countdown: RECT,
    no: RECT,
    yes: RECT,
    bar: RECT,
    width: i32,
    height: i32,
}

struct Open {
    window: Window,
    look: RefCell<Look>,
    tell: Box<dyn Fn(Event)>,
    /// The question on screen.
    pill: RefCell<Option<Pill>>,
    places: Cell<Places>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(PILL_CLASS, Some(pill_proc))
}

/// Make the window, hidden. It stays until [`close`].
pub fn create(tell: Box<dyn Fn(Event)>) -> Result<(), String> {
    let window = window::create(&Spec {
        class: PILL_CLASS,
        title: w!("Parachute asks"),
        style: WS_POPUP,
        ex_style: WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        rect: [0; 4],
        owner: None,
    })?;
    OPEN.set(Some(Rc::new(Open {
        window,
        look: RefCell::new(Look::new(96)),
        tell,
        pill: RefCell::new(None),
        places: Cell::default(),
    })));
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Ask. False when it is not on screen, which is a no.
pub fn ask(question: Question, capturing: bool) -> bool {
    current().is_some_and(|open| open.ask(question, capturing))
}

pub fn hide() {
    if let Some(open) = current() {
        open.hide();
    }
}

/// The question on screen.
pub fn asked() -> Option<String> {
    let open = current()?;
    let pill = open.pill.borrow();
    pill.as_ref().map(|p| p.question.id.clone())
}

/// Where its two buttons are on the screen, "Do it now" first; for the tests.
pub fn buttons() -> Option<[RECT; 2]> {
    let open = current()?;
    let mut r = RECT::default();
    // SAFETY: our own window and a valid out pointer.
    unsafe { GetWindowRect(open.window.hwnd, &mut r) }.ok()?;
    let p = open.places.get();
    let at = |b: RECT| RECT {
        left: r.left + b.left,
        top: r.top + b.top,
        right: r.left + b.right,
        bottom: r.top + b.bottom,
    };
    Some([at(p.yes), at(p.no)])
}

fn extra() -> usize {
    // SAFETY: no arguments; of the message this thread is handling.
    unsafe { GetMessageExtraInfo() }.0 as usize
}

/// The left button is down, or the right one when the user swapped them.
fn button_down() -> bool {
    // SAFETY: no pointers.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        GetAsyncKeyState(i32::from(key.0)) < 0
    }
}

fn inside(r: RECT, at: POINT) -> bool {
    // SAFETY: plain values.
    unsafe { PtInRect(&r, at) }.as_bool()
}

impl Open {
    fn ask(&self, question: Question, capturing: bool) -> bool {
        self.hide();
        let screen = window::pointer_monitor();
        let Some((_, work)) = screen.sides() else {
            return false;
        };
        self.look.replace(Look::new(screen.dpi));
        self.pill.replace(Some(Pill::new(question, Instant::now())));
        self.lay_out();
        let p = self.places.get();
        // SAFETY: our own window.
        let placed = unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let left = work[0] + (work[2] - work[0] - p.width) / 2;
            let top = work[1] + self.look.borrow().px(GAP);
            SetWindowPos(self.window.hwnd, None, left, top, p.width, p.height, flags)
        }
        .is_ok();
        let shown = placed && self.window.show_as(capturing, true) && self.visible();
        // Its own clock starts when it is there to be read.
        let question = self.pill.borrow().as_ref().map(|p| p.question.clone());
        let pill = question.filter(|_| shown).map(|q| Pill::new(q, Instant::now()));
        self.pill.replace(pill);
        if !shown {
            self.window.hide();
            return false;
        }
        self.redraw();
        // SAFETY: our own window and timer.
        unsafe {
            SetTimer(Some(self.window.hwnd), TICK, TICK_MS, None);
        }
        true
    }

    fn hide(&self) {
        self.pill.take();
        // SAFETY: our own window and timer.
        unsafe {
            let _ = KillTimer(Some(self.window.hwnd), TICK);
        }
        self.window.hide();
    }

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

    fn lay_out(&self) {
        let look = self.look.borrow();
        let summary = self.pill.borrow().as_ref().map(|p| pill::readable(&p.question.summary));
        let (left, right) = (look.px(MARGIN), look.px(WIDTH - MARGIN));
        let at = |left: i32, top: i32, right: i32, height: i32| RECT {
            left,
            top,
            right,
            bottom: top + height,
        };
        let high = |text: &str, font: &paint::Font| paint::text_height(self.window.hwnd, text, font, right - left);
        let mut y = look.px(14);
        let title = at(left, y, right, high(TITLE, &look.heading));
        y = title.bottom + look.px(8);
        let summary = at(left, y, right, high(&summary.unwrap_or_default(), &look.body));
        y = summary.bottom + look.px(14);
        let yes = at(right - look.px(108), y, right, look.px(BUTTON));
        let no = at(yes.left - look.px(8 + 84), y, yes.left - look.px(8), look.px(BUTTON));
        let countdown = at(left, y, no.left - look.px(8), look.px(BUTTON));
        y = yes.bottom + look.px(14);
        self.places.set(Places {
            title,
            summary,
            countdown,
            no,
            yes,
            bar: at(0, y, look.px(WIDTH), look.px(BAR)),
            width: look.px(WIDTH),
            height: y + look.px(BAR),
        });
    }

    /// `at` is on the screen.
    fn spot(&self, mut at: POINT) -> Spot {
        // SAFETY: our own window and a valid pointer.
        if !unsafe { ScreenToClient(self.window.hwnd, &mut at) }.as_bool() {
            return Spot::Elsewhere;
        }
        let p = self.places.get();
        if inside(p.yes, at) {
            Spot::Yes
        } else if inside(p.no, at) {
            Spot::No
        } else {
            Spot::Elsewhere
        }
    }

    /// Where a mouse message says it happened.
    fn told_at(&self, lparam: LPARAM) -> Spot {
        let at = POINT {
            x: i32::from(lparam.0 as u16 as i16),
            y: i32::from((lparam.0 >> 16) as u16 as i16),
        };
        let p = self.places.get();
        match (inside(p.yes, at), inside(p.no, at)) {
            (true, _) => Spot::Yes,
            (_, true) => Spot::No,
            _ => Spot::Elsewhere,
        }
    }

    fn down(&self, lparam: LPARAM) {
        let seen = monitor::user_left_press().filter(|(_, [x, y])| self.spot(POINT { x: *x, y: *y }) == Spot::Yes);
        let press = Press {
            extra: extra(),
            agent: input::since_input(),
            held: button_down(),
            seen: seen.map(|(ago, _)| ago),
        };
        if let Some(pill) = &mut *self.pill.borrow_mut() {
            let _ = pill.down(self.told_at(lparam), press, Instant::now());
        }
        // The release comes here too, wherever the pointer is by then.
        // SAFETY: our own window.
        unsafe {
            SetCapture(self.window.hwnd);
        }
        self.redraw();
    }

    fn up(&self, lparam: LPARAM) {
        let spot = self.told_at(lparam);
        let answer = self.pill.borrow_mut().as_mut().and_then(|pill| {
            let id = pill.question.id.clone();
            pill.up(spot, extra(), input::since_input())
                .map(|approve| (id, approve))
        });
        // SAFETY: no arguments.
        unsafe {
            let _ = ReleaseCapture();
        }
        self.redraw();
        if let Some((id, approve)) = answer {
            let how = if approve { How::Click } else { How::Cancel };
            (self.tell)(Event::Answer { id, approve, how });
        }
    }

    fn tick(&self) {
        let mut at = POINT::default();
        let mut r = RECT::default();
        // SAFETY: valid out pointers; our own window.
        let over = unsafe {
            GetCursorPos(&mut at).is_ok() && GetWindowRect(self.window.hwnd, &mut r).is_ok() && inside(r, at)
        };
        let held = match &mut *self.pill.borrow_mut() {
            Some(pill) => pill.hold(over, Instant::now()).then(|| pill.question.id.clone()),
            None => return,
        };
        self.redraw();
        if let Some(id) = held {
            (self.tell)(Event::Hold { id, on: over });
        }
    }

    fn draw(&self, c: &Canvas) {
        let pill = self.pill.borrow();
        let Some(pill) = &*pill else { return };
        let (p, look, now) = (self.places.get(), c.look, Instant::now());
        let colors = &look.palette;
        let all = RECT {
            right: p.width,
            bottom: p.height,
            ..Default::default()
        };
        c.fill(all, colors.line_strong);
        let edge = look.px(1).max(1);
        let within = RECT {
            left: edge,
            top: edge,
            right: p.width - edge,
            bottom: p.height - edge,
        };
        c.fill(within, colors.canvas);
        c.text(TITLE, &look.heading, colors.text, p.title, DT_LEFT | DT_SINGLELINE);
        let summary = pill::readable(&pill.question.summary);
        c.text(&summary, &look.body, colors.text, p.summary, DT_LEFT | DT_WORDBREAK);
        let left = pill.left(now);
        let countdown = match pill.paused() {
            true => "Waiting while you point here".to_string(),
            false => format!("Cancels in {} s", left.as_secs_f64().ceil()),
        };
        let style = DT_LEFT | DT_SINGLELINE | DT_VCENTER;
        c.text(&countdown, &look.caption, colors.text_muted, p.countdown, style);
        let part = left.as_secs_f64() / pill.question.wait.as_secs_f64().max(0.001);
        let bar = RECT {
            right: (f64::from(p.bar.right) * part.min(1.0)) as i32,
            ..p.bar
        };
        c.fill(bar, colors.live);
        for (spot, r, label, kind) in [
            (Spot::No, p.no, "Cancel", Button::Plain),
            (Spot::Yes, p.yes, "Do it now", Button::Main),
        ] {
            let state = Pressed {
                focus: false,
                down: pill.armed() == spot,
                disabled: false,
            };
            paint::button(c.dc, look, r, label, kind, state);
        }
    }
}

extern "system" fn pill_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        // The keyboard stays where it is, also for the agent.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => open.down(lparam),
        WM_LBUTTONUP => open.up(lparam),
        WM_CAPTURECHANGED => {
            if let Some(pill) = &mut *open.pill.borrow_mut() {
                pill.disarm();
            }
        }
        WM_TIMER if wparam.0 == TICK => open.tick(),
        WM_PAINT => paint::paint(hwnd, &open.look.borrow(), |c| open.draw(c)),
        WM_ERASEBKGND => return LRESULT(1),
        WM_CLOSE => {
            let id = open.pill.borrow().as_ref().map(|p| p.question.id.clone());
            if let Some(id) = id {
                let how = How::Closed;
                (open.tell)(Event::Answer {
                    id,
                    approve: false,
                    how,
                });
            }
        }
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
