//! The window that asks before a risky step. It never takes the keyboard, and
//! its two buttons are painted, not controls: a posted click or a UI
//! Automation Invoke finds nothing to press. [`crate::pill`] has the rules.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_windows::win::{input, monitor};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{PtInRect, ScreenToClient, ValidateRect};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, GetMessageExtraInfo, GetSystemMetrics, GetWindowRect, IsWindowVisible, KillTimer,
    MA_NOACTIVATE, SM_SWAPBUTTON, SetTimer, SetWindowTextW, WM_CAPTURECHANGED, WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMER, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, Param, w};

use super::parts::State;
use super::sheet::{self, Form, Sheet};
use super::window::{self, Spec};
use crate::glass::Icon;
use crate::layout::{Flow, Font, Ink, Kind, Measure, PLAIN, Page, Tone};
use crate::pill::{self, How, Pill, Press, Question, Spot};
use crate::shell::Event;
use crate::theme::scale;

pub const PILL_CLASS: PCWSTR = w!("ParachuteQuestion");

/// At 96 DPI.
const WIDTH: i32 = 460;
const MARGIN: i32 = 24;
/// From the top of the screen.
const GAP: i32 = 24;
const FORM: Form = Form {
    radius: 24,
    header: 0,
    half: true,
    at_once: &[],
    with: &[],
};
const TITLE: &str = "Parachute asks before it does this";
/// The window's name while it asks nothing.
const NAME: PCWSTR = w!("Parachute asks");

/// The two painted buttons, on the page.
const YES: i32 = 1;
const NO: i32 = 2;

/// Moves the countdown and looks where the pointer is.
const TICK: usize = 1;
const TICK_MS: u32 = 50;

struct Open {
    sheet: Sheet,
    tell: Box<dyn Fn(Event)>,
    /// The question on screen.
    pill: RefCell<Option<Pill>>,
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
        title: NAME,
        style: WS_POPUP,
        ex_style: WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    OPEN.set(Some(Rc::new(Open {
        sheet: Sheet::new(window, 96, FORM)?,
        tell,
        pill: RefCell::new(None),
    })));
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// Ask. False when it is not on screen, which is a no.
pub fn ask(question: Question, capturing: bool) -> bool {
    let shown = current().is_some_and(|open| open.ask(question, capturing));
    // Nothing else moves while it is there.
    sheet::look_again();
    shown
}

pub fn hide() {
    if let Some(open) = current() {
        open.hide();
    }
    sheet::look_again();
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
    unsafe { GetWindowRect(open.sheet.hwnd(), &mut r) }.ok()?;
    let at = |b: RECT| RECT {
        left: r.left + b.left,
        top: r.top + b.top,
        right: r.left + b.right,
        bottom: r.top + b.bottom,
    };
    Some([at(open.sheet.place_of(YES)?), at(open.sheet.place_of(NO)?)])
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

/// The question for the screen. The two buttons have places here, but they are
/// not controls.
fn page(question: &Question, left: Duration, paused: bool, m: &dyn Measure) -> Page {
    const TILE: i32 = 40;
    let mut f = Flow::new(m, false, (MARGIN + TILE + 16, WIDTH - MARGIN), 20);
    f.put(
        PLAIN,
        Kind::Tile(Icon::Warning, Tone::Waiting),
        "",
        [MARGIN, 20, TILE, TILE],
    );
    f.text(PLAIN, Font::Heading, Ink::Text, TITLE);
    f.gap(4);
    f.text(PLAIN, Font::Body, Ink::Text, &pill::readable(&question.summary));
    f.y = f.y.max(20 + TILE + 4) + 20;
    let row = (f.y, 40);
    let yes = f.button(YES, Kind::Main(None), "Do it now", WIDTH - MARGIN, row);
    let no = f.button(NO, Kind::Quiet(None), "Cancel", yes - 8, row);
    let countdown = match paused {
        true => "Waiting while you point here".to_string(),
        false => format!("Cancels in {} s", left.as_secs_f64().ceil()),
    };
    let high = f.height(Font::Sub, &countdown, no - 8 - MARGIN);
    let at = [MARGIN, f.y + (40 - high) / 2, no - 8 - MARGIN, high];
    f.put(PLAIN, Kind::Text(Font::Sub, Ink::Muted), &countdown, at);
    f.y += 40 + 24;
    let part = left.as_secs_f64() / question.wait.as_secs_f64().max(0.001);
    let part = (part.min(1.0) * 1000.0) as u16;
    let at = [0, f.y - 4, WIDTH, 4];
    f.put(PLAIN, Kind::Time(part), "", at);
    f.page(WIDTH, 0)
}

impl Open {
    fn ask(&self, question: Question, capturing: bool) -> bool {
        self.hide();
        let screen = window::pointer_monitor();
        let Some((_, work)) = screen.sides() else {
            return false;
        };
        if let Err(e) = self.sheet.restyle(screen.dpi) {
            eprintln!("question: {e}");
            return false;
        }
        // For screen readers: there is no control to read it from.
        self.name(&HSTRING::from(format!(
            "{TITLE}: {}",
            pill::readable(&question.summary)
        )));
        self.pill.replace(Some(Pill::new(question.clone(), Instant::now())));
        // The picture is there before the window is: what cannot be read
        // cannot be agreed to.
        let painted = self.paint();
        let (width, _) = self.sheet.size();
        let left = work[0] + (work[2] - work[0] - width) / 2;
        self.sheet.place((left, work[1] + scale(GAP, screen.dpi)));
        let shown = painted && self.sheet.window.show_as(capturing, true) && self.visible();
        // Its own clock starts when it is there to be read.
        self.pill.replace(shown.then(|| Pill::new(question, Instant::now())));
        if !shown {
            self.hide();
            return false;
        }
        self.sheet.appear();
        // SAFETY: our own window and timer.
        unsafe {
            SetTimer(Some(self.sheet.hwnd()), TICK, TICK_MS, None);
        }
        true
    }

    fn hide(&self) {
        self.pill.take();
        // SAFETY: our own window and timer.
        unsafe {
            let _ = KillTimer(Some(self.sheet.hwnd()), TICK);
        }
        self.sheet.window.hide();
        self.name(NAME);
    }

    fn name(&self, name: impl Param<PCWSTR>) {
        // SAFETY: our own window and a string that outlives the call.
        unsafe {
            let _ = SetWindowTextW(self.sheet.hwnd(), name);
        }
    }

    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.sheet.hwnd()) }.as_bool()
    }

    /// Paint the question as it is now. True when it can be read.
    fn paint(&self) -> bool {
        let (page, armed) = {
            let pill = self.pill.borrow();
            let Some(pill) = &*pill else { return true };
            let left = pill.left(Instant::now());
            let page = page(&pill.question, left, pill.paused(), &self.sheet.sizes());
            (page, pill.armed())
        };
        let mut at = POINT::default();
        // SAFETY: a valid out pointer.
        let over = match unsafe { GetCursorPos(&mut at) } {
            Ok(()) if self.visible() => self.spot(at),
            _ => Spot::Elsewhere,
        };
        let state = |id: i32| {
            let spot = match id {
                YES => Spot::Yes,
                NO => Spot::No,
                _ => return State::default(),
            };
            State {
                down: armed == spot,
                over: over == spot,
                ..State::default()
            }
        };
        let states = page.parts.iter().map(|p| state(p.id)).collect();
        self.sheet.set_painted(page, states, false)
    }

    /// The same while it is on screen: a question that can no longer be read
    /// is a no.
    fn redraw(&self) {
        if self.paint() {
            return;
        }
        let id = self.pill.borrow().as_ref().map(|p| p.question.id.clone());
        self.hide();
        if let Some(id) = id {
            (self.tell)(Event::Answer {
                id,
                approve: false,
                how: How::NotShown,
            });
        }
    }

    /// `at` is on the screen.
    fn spot(&self, mut at: POINT) -> Spot {
        // SAFETY: our own window and a valid pointer.
        if !unsafe { ScreenToClient(self.sheet.hwnd(), &mut at) }.as_bool() {
            return Spot::Elsewhere;
        }
        self.spot_inside(at)
    }

    /// `at` is in the window.
    fn spot_inside(&self, at: POINT) -> Spot {
        let on = |id: i32| self.sheet.place_of(id).is_some_and(|r| inside(r, at));
        match (on(YES), on(NO)) {
            (true, _) => Spot::Yes,
            (_, true) => Spot::No,
            _ => Spot::Elsewhere,
        }
    }

    /// Where a mouse message says it happened.
    fn told_at(&self, lparam: LPARAM) -> Spot {
        self.spot_inside(POINT {
            x: i32::from(lparam.0 as u16 as i16),
            y: i32::from((lparam.0 >> 16) as u16 as i16),
        })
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
            SetCapture(self.sheet.hwnd());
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
            GetCursorPos(&mut at).is_ok() && GetWindowRect(self.sheet.hwnd(), &mut r).is_ok() && inside(r, at)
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
}

extern "system" fn pill_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.sheet.hwnd() == hwnd) else {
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
        WM_PAINT => {
            // SAFETY: our own window.
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            open.redraw();
        }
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
            if let Err(e) = open.sheet.restyle(open.sheet.dpi()) {
                eprintln!("question: {e}");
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

    fn question(summary: &str) -> Question {
        Question {
            id: "k".into(),
            summary: summary.into(),
            wait: Duration::from_secs(4),
        }
    }

    #[test]
    fn all_of_the_question_is_on_the_card_and_its_buttons_have_a_place() {
        let long = "type into the message box: ".to_string() + &"a few words more ".repeat(60);
        for (name, summary) in [("short", "press return (send)"), ("long", &long)] {
            let q = question(summary);
            for paused in [false, true] {
                let page = page(&q, Duration::from_secs(3), paused, &fake::Letters);
                fake::check(&page, name);
                assert!(page.size.0 == WIDTH && page.size.1 < 440, "{name}: {:?}", page.size);
                let texts: Vec<&str> = page.parts.iter().map(|p| p.text.as_str()).collect();
                let countdown = if paused {
                    "Waiting while you point here"
                } else {
                    "Cancels in 3 s"
                };
                for text in [TITLE, &pill::readable(summary), countdown, "Do it now", "Cancel"] {
                    assert!(texts.contains(&text), "{name}: {text}");
                }
            }
        }
        let page = page(&question("press return"), Duration::from_secs(3), false, &fake::Letters);
        assert_eq!(page.size.1, 150);
        let time = page.parts.iter().find_map(|p| match p.kind {
            Kind::Time(left) => Some(left),
            _ => None,
        });
        assert_eq!(time, Some(750), "three seconds of four");
        // The one that says yes is the main one, and never warm.
        let yes = page.parts.iter().find(|p| p.id == YES).unwrap();
        assert!(yes.kind == Kind::Main(None) && yes.text == "Do it now");
    }
}
