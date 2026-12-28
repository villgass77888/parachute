//! The ghost on the screen, and the ask box on its way to it and back. What
//! it looks like is decided in [`crate::ghost`].
//!
//! What is seen is in windows that clicks pass through. One small window over
//! its body, with nothing in it, takes the clicks: they open the box, move the
//! ghost, or show the menu. Nothing here answers a question, what the agent
//! clicks is dropped by the message loop, and none of it is in a capture.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND, D2D1_STROKE_STYLE_PROPERTIES1, ID2D1Brush,
    ID2D1DeviceContext, ID2D1PathGeometry1,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetCursorPos, HWND_TOPMOST, IDC_HAND, KillTimer, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SetCursor, SetLayeredWindowAttributes, SetTimer, SetWindowPos, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DISPLAYCHANGE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::glass::{self, Brush, Devices, Surface};
use super::window::{self, Monitor, Spec, Window};
use super::{ask_box, controls};
use crate::ghost::{self, Act, At, Ghost};
use crate::theme::{Paint, Rgb, scale};

pub const GHOST_CLASS: PCWSTR = w!("ParachuteGhost");
const LIGHT_CLASS: PCWSTR = w!("ParachuteGhostLight");

/// The picture at the side of the screen; at 96 DPI. It ends where the screen
/// does, so nothing of it is on the next one.
const WIDE: i32 = 176;
const HIGH: i32 = 196;
/// How far down in it the ghost is when it is out.
const LEVEL: i32 = 118;
/// Then it is so far from the side, and so much smaller than it is drawn.
const FROM_SIDE: f32 = 42.0;
const SMALLER: f32 = 0.8;
/// At rest it holds on to the side so much higher up.
const HIGHER: f32 = 34.0;
/// From its level to the lower edge of the screen.
const FROM_FOOT: i32 = 40;
/// So far beyond box and ghost the light on the way reaches.
const ROUND: i32 = 60;
/// The box can be seen after this much of the way to it, in seconds.
const SEEN: f32 = 0.36;
const TICK: usize = 1;
const MOVING_MS: u32 = 10;
const RESTING_MS: u32 = 30;
const STILL_MS: u32 = 250;

pub struct Host {
    /// The user clicked on it.
    pub open: Box<dyn Fn()>,
    /// The right button: the tray's menu, there.
    pub menu: Box<dyn Fn(POINT)>,
}

/// A window that clicks pass through, and its picture.
struct Stage {
    surface: Surface,
    window: Window,
}

impl Stage {
    fn new(devices: &Devices, at: [i32; 4], dpi: u32) -> Result<Stage, String> {
        let window = window::create(&Spec {
            class: LIGHT_CLASS,
            title: w!("Casper"),
            style: WS_POPUP,
            ex_style: WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP,
            rect: at,
            owner: None,
        })?;
        if !window.excluded() {
            return Err("Windows would show the ghost in captures, so there is none".into());
        }
        let said = |e: windows::core::Error| format!("ghost: {e}");
        // SAFETY: a window of this thread.
        unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA) }.map_err(said)?;
        let surface = Surface::new(devices, window.hwnd, (at[2], at[3]), dpi).map_err(said)?;
        Ok(Stage { surface, window })
    }

    fn show(&self, at: [i32; 4]) {
        put(self.window.hwnd, at);
    }
}

/// On the screen, above all others, without the keyboard.
fn put(hwnd: HWND, [x, y, w, h]: [i32; 4]) {
    // SAFETY: a window of this thread.
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

/// Box and ghost turn into each other.
struct Turning {
    stage: Stage,
    to_box: bool,
    /// Both outlines, at 96 DPI in the stage.
    from: Vec<At>,
    to: Vec<At>,
    /// Where its eyes are when it is the ghost, and their size.
    eyes: ([At; 2], At),
    since: Instant,
    /// The box is on the screen again.
    seen: bool,
    /// The ghost is, and this has to go with the next picture.
    over: bool,
}

struct Open {
    turning: RefCell<Option<Turning>>,
    stage: RefCell<Option<Stage>>,
    ghost: RefCell<Ghost>,
    host: Host,
    dpi: Cell<u32>,
    /// Where the user put it; None: at the right, near the lower corner.
    home: Cell<Option<Spot>>,
    /// The user clicked: the box opens when it has been silly.
    opens: Cell<Option<Instant>>,
    /// It was out at the last look, so the place for clicks is there.
    out: Cell<bool>,
    there: Cell<bool>,
    last: Cell<Option<Instant>>,
    every: Cell<Option<u32>>,
    /// Where the button went down, where the ghost was, and whether it moved.
    held: Cell<Option<Held>>,
    /// Takes the clicks. Last, so that it goes last.
    window: Window,
}

type Held = (POINT, i32, bool);

/// The side of a screen it holds on to, in pixels.
#[derive(Debug, Clone, Copy)]
struct Spot {
    side: i32,
    /// Its level.
    y: i32,
    right: bool,
}

impl Spot {
    /// A direction to the right is so much to the right here.
    fn way(self) -> f32 {
        if self.right { 1.0 } else { -1.0 }
    }
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(GHOST_CLASS, Some(ghost_proc))?;
    window::register(LIGHT_CLASS, Some(window::quiet))
}

/// Make it, hidden. Without it the box is only hidden, as before.
pub fn create(host: Host) -> Result<(), String> {
    let window = window::create(&Spec {
        class: GHOST_CLASS,
        title: w!("Casper: click to open"),
        style: WS_POPUP,
        ex_style: WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    if !window.excluded() {
        return Err("Windows would show the ghost in captures, so there is none".into());
    }
    OPEN.set(Some(Rc::new(Open {
        turning: RefCell::new(None),
        stage: RefCell::new(None),
        ghost: RefCell::default(),
        host,
        dpi: Cell::new(96),
        home: Cell::new(None),
        opens: Cell::new(None),
        out: Cell::new(false),
        there: Cell::new(false),
        last: Cell::new(None),
        every: Cell::new(None),
        held: Cell::new(None),
        window,
    })));
    Ok(())
}

pub fn close() {
    OPEN.take();
}

/// What goes on now.
pub fn mood(mood: Act) {
    if let Some(open) = current() {
        open.ghost.borrow_mut().mood(mood);
        open.pace();
    }
}

/// Something happened.
pub fn act(act: Act) {
    if let Some(open) = current() {
        open.ghost.borrow_mut().act(act);
        open.pace();
    }
}

pub fn level(level: f32) {
    if let Some(open) = current() {
        open.ghost.borrow_mut().hear(level);
    }
}

pub fn visible() -> bool {
    current().is_some_and(|open| open.there.get())
}

/// The box at this place (left, top, right, bottom) is about to be hidden, and
/// becomes the ghost. None: there was no box.
pub fn appear(from: Option<[i32; 4]>) {
    let Some(open) = current() else { return };
    if !open.there.get()
        && let Err(e) = open.appear(from)
    {
        eprintln!("{e}");
    }
}

/// The ghost becomes the box at this place. True when the box has to stay
/// covered until [`ask_box::uncover`] is called.
pub fn vanish(to: [i32; 4]) -> bool {
    current().is_some_and(|open| open.there.get() && open.vanish(to))
}

/// What Windows and this computer allow.
fn lively() -> Option<(Devices, bool)> {
    let devices = Devices::shared().ok()?;
    let facts = glass::facts(devices.kind);
    if facts.high_contrast {
        return None;
    }
    let lively = crate::glass::lively(&facts) && glass::wave_wanted();
    Some((devices, lively))
}

impl Open {
    fn spot(&self) -> Option<Spot> {
        if self.home.get().is_some() {
            return self.home.get();
        }
        let screen = Monitor::main();
        let (_, work) = screen.sides()?;
        self.dpi.set(screen.dpi);
        Some(Spot {
            side: work[2],
            y: work[3] - scale(FROM_FOOT, screen.dpi),
            right: true,
        })
    }

    /// Where the picture and the place for clicks are, in pixels.
    fn places(&self, spot: Spot) -> ([i32; 4], [i32; 4]) {
        let part = |v: f32| (v * self.dpi.get() as f32 / 96.0).round() as i32;
        let left = |far: i32, wide: i32| {
            if spot.right {
                spot.side - far
            } else {
                spot.side + far - wide
            }
        };
        let picture = [
            left(part(WIDE as f32), part(WIDE as f32)),
            spot.y - part(LEVEL as f32),
            part(WIDE as f32),
            part(HIGH as f32),
        ];
        let clicks = if self.ghost.borrow().comes() {
            let (w, h) = (part(ghost::HALF.0 * SMALLER), part(ghost::HALF.1 * SMALLER));
            [left(part(FROM_SIDE) + w, 2 * w), spot.y - h, 2 * w, 2 * h]
        } else {
            let (w, h) = (part(48.0), part(33.0));
            [left(w, w), spot.y - part(HIGHER) - h, w, 2 * h]
        };
        (picture, clicks)
    }

    fn appear(&self, from: Option<[i32; 4]>) -> Result<(), String> {
        let (Some((devices, lively)), Some(spot)) = (lively(), self.spot()) else {
            return Ok(());
        };
        self.ghost.borrow_mut().arrive();
        self.out.set(self.ghost.borrow().comes());
        self.opens.set(None);
        let (picture, clicks) = self.places(spot);
        self.stage.replace(Some(Stage::new(&devices, picture, self.dpi.get())?));
        self.there.set(true);
        self.last.set(None);
        self.turning.replace(None);
        match from.filter(|_| lively) {
            Some(from) => {
                let turning = self.turn(&devices, from, spot, false)?;
                self.turning.replace(Some(turning));
                self.draw_turning().map_err(|e| format!("ghost: {e}"))?;
            }
            None => self.arrive(),
        }
        // Early clicks count too.
        put(self.window.hwnd, clicks);
        self.pace();
        Ok(())
    }

    /// The ghost itself is on the screen.
    fn arrive(&self) {
        let Some(spot) = self.spot() else { return };
        let (picture, _) = self.places(spot);
        if let Some(stage) = self.stage.borrow().as_ref() {
            if let Err(e) = self.paint(stage) {
                eprintln!("ghost: {e}");
            }
            stage.show(picture);
        }
    }

    fn turn(&self, devices: &Devices, the_box: [i32; 4], spot: Spot, to_box: bool) -> Result<Turning, String> {
        let dpi = self.dpi.get();
        let round = scale(ROUND, dpi);
        let (_, clicks) = self.places(spot);
        let [mut left, top, mut right, bottom] = [
            the_box[0].min(clicks[0]) - round,
            the_box[1].min(clicks[1]) - round,
            the_box[2].max(clicks[0] + clicks[2]) + round,
            the_box[3].max(clicks[1] + clicks[3]) + round,
        ];
        // Nothing of it is on the next screen, if the box is not there.
        if spot.right && the_box[2] <= spot.side {
            right = spot.side;
        } else if !spot.right && the_box[0] >= spot.side {
            left = spot.side;
        }
        let at = [left, top, right - left, bottom - top];
        let part = |v: i32| v as f32 * 96.0 / dpi as f32;
        let card = ghost::card(
            [
                part(the_box[0] - left),
                part(the_box[1] - top),
                part(the_box[2] - the_box[0]),
                part(the_box[3] - the_box[1]),
            ],
            28.0,
        );
        let (side, level) = (part(spot.side - left), part(spot.y - top));
        let g = *self.ghost.borrow();
        let way = spot.way();
        let (ghost, eyes): (Vec<At>, _) = if g.front() > 0.5 {
            let put = |(x, y): At| (side - way * FROM_SIDE + SMALLER * x, level + SMALLER * y);
            let eyes = [-1.0, 1.0].map(|n: f32| put((n * EYES.0, FACE)));
            (ghost::outline(g.t).into_iter().map(put).collect(), (eyes, (5.3, 7.0)))
        } else {
            // It lies on its side, the same way round as the box.
            let put = |(x, y): At| (side + way * y, level - HIGHER - way * x);
            let eyes = [-1.0, 1.0].map(|n: f32| put((n * EYES.0, PEEKS)));
            let mut shape: Vec<At> = ghost::peeking().into_iter().map(put).collect();
            // Both begin at the lower left, so nothing is twisted on the way.
            let low = |p: &At| p.1 - p.0;
            let first = (0..shape.len()).max_by(|a, b| low(&shape[*a]).total_cmp(&low(&shape[*b])));
            shape.rotate_left(first.unwrap_or(0));
            (shape, (eyes, (8.6, 6.6)))
        };
        let (from, to) = if to_box { (ghost, card) } else { (card, ghost) };
        let stage = Stage::new(devices, at, dpi)?;
        stage.show(at);
        Ok(Turning {
            stage,
            to_box,
            from,
            to,
            eyes,
            since: Instant::now(),
            seen: false,
            over: false,
        })
    }

    fn vanish(&self, to: [i32; 4]) -> bool {
        self.there.set(false);
        self.window.hide();
        self.held.set(None);
        self.opens.set(None);
        let turning = lively()
            .filter(|(_, lively)| *lively)
            .zip(self.spot())
            .and_then(|((devices, _), spot)| self.turn(&devices, to, spot, true).map_err(|e| eprintln!("{e}")).ok());
        self.turning.replace(turning);
        let turns = self.turning.borrow().is_some() && self.draw_turning().is_ok();
        // Its place is taken by the shape that it turns into.
        self.stage.replace(None);
        if !turns {
            self.turning.replace(None);
        }
        self.pace();
        turns && self.every.get().is_some()
    }

    /// How often it is painted now.
    fn pace(&self) {
        let every = if self.turning.borrow().is_some() {
            Some(MOVING_MS)
        } else if !self.there.get() {
            None
        } else {
            match lively() {
                Some((_, true)) if self.ghost.borrow().brisk() => Some(MOVING_MS),
                Some((_, true)) => Some(RESTING_MS),
                _ => Some(STILL_MS),
            }
        };
        if self.every.replace(every) == every {
            return;
        }
        // SAFETY: our own window and timer.
        unsafe {
            match every {
                Some(every) if SetTimer(Some(self.window.hwnd), TICK, every, None) != 0 => {}
                Some(_) => self.every.set(None),
                None => {
                    let _ = KillTimer(Some(self.window.hwnd), TICK);
                }
            }
        }
    }

    fn tick(&self) {
        let turns = self.turning.borrow().is_some();
        let failed = match turns {
            true => self.draw_turning(),
            false => self.draw_ghost(),
        };
        if let Err(e) = failed {
            // The graphics card may have gone: the box and the tray are there.
            eprintln!("ghost: {e}");
            self.turning.replace(None);
            self.stage.replace(None);
            self.there.set(false);
            self.window.hide();
            ask_box::uncover();
        }
        // It comes out, or goes back to the side: so does the place for clicks.
        let out = self.ghost.borrow().comes();
        if self.out.replace(out) != out {
            self.settle();
        }
        let opens = self
            .opens
            .get()
            .is_some_and(|at| at.elapsed().as_secs_f32() >= ghost::SILLY || out);
        self.pace();
        if opens {
            self.opens.set(None);
            (self.host.open)();
        }
    }

    /// The user clicked on it: at rest it is silly first, else the box opens
    /// at once.
    fn clicked(&self) {
        let lively = lively().is_some_and(|(_, lively)| lively) && self.turning.borrow().is_none();
        if lively && self.every.get().is_some() && self.ghost.borrow_mut().tap() {
            self.opens.set(Some(Instant::now()));
            self.pace();
        } else {
            self.opens.set(None);
            (self.host.open)();
        }
    }

    /// Its eyes follow the pointer.
    fn look(&self) {
        let (Some(spot), mut at) = (self.spot(), POINT::default()) else {
            return;
        };
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut at) }.is_err() {
            return;
        }
        let by = (
            (at.x - spot.side) as f32 * spot.way(),
            (at.y - spot.y + scale(HIGHER as i32, self.dpi.get())) as f32,
        );
        let far = by.0.hypot(by.1).max(300.0);
        self.ghost.borrow_mut().sees((by.0 / far, by.1 / far));
    }

    fn draw_ghost(&self) -> windows::core::Result<()> {
        let stage = self.stage.borrow();
        let Some(stage) = stage.as_ref().filter(|s| s.surface.free()) else {
            return Ok(());
        };
        let now = Instant::now();
        let since = self.last.replace(Some(now)).map_or(0.0, |l| (now - l).as_secs_f32());
        self.look();
        self.ghost.borrow_mut().step(since);
        self.paint(stage)
    }

    fn paint(&self, stage: &Stage) -> windows::core::Result<()> {
        let ghost = *self.ghost.borrow();
        let right = self.spot().is_none_or(|spot| spot.right);
        stage.surface.frame(|dc| paint(dc, &ghost, right))
    }

    fn draw_turning(&self) -> windows::core::Result<()> {
        let mut over = None;
        {
            let mut turning = self.turning.borrow_mut();
            let Some(turning) = turning.as_mut() else { return Ok(()) };
            if turning.over {
                over = Some(turning.to_box);
            } else if turning.stage.surface.free() {
                let t = turning.since.elapsed().as_secs_f32();
                // How much of it is the ghost by now, and how much is there.
                let part = ghost::ease(t / ghost::TURNS * 1.25);
                let ghostly = if turning.to_box { 1.0 - part } else { part };
                let there = match turning.to_box {
                    true => 1.0 - ghost::ease((t - SEEN) / (ghost::TURNS - SEEN)),
                    false => 1.0,
                };
                let shape = ghost::between(&turning.from, &turning.to, t);
                turning
                    .stage
                    .surface
                    .frame(|dc| paint_between(dc, &shape, turning.eyes, ghostly, there, t))?;
                if turning.to_box && t >= SEEN && !turning.seen {
                    turning.seen = true;
                    ask_box::uncover();
                }
                if t >= ghost::TURNS {
                    turning.over = true;
                    if !turning.to_box {
                        self.last.set(None);
                        self.ghost.borrow_mut().step(0.0);
                        self.arrive();
                    }
                }
            }
        }
        if over.is_some() {
            self.turning.replace(None);
        }
        Ok(())
    }

    fn drag(&self) {
        let Some((from, home, moved)) = self.held.get() else {
            return;
        };
        let mut at = POINT::default();
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut at) }.is_err() {
            return;
        }
        let by = (at.x - from.x, at.y - from.y);
        if !moved && by.0.abs().max(by.1.abs()) < scale(5, self.dpi.get()) {
            return;
        }
        self.held.set(Some((from, home, true)));
        // It slides along the nearer side of the screen the pointer is on.
        if let Some((_, work)) = window::pointer_monitor().sides() {
            let part = |v| scale(v, self.dpi.get());
            let right = at.x >= (work[0] + work[2]) / 2;
            let (high, low) = (work[1] + part(LEVEL), work[3] - part(FROM_FOOT));
            self.home.set(Some(Spot {
                side: if right { work[2] } else { work[0] },
                y: (home + by.1).clamp(high, low.max(high)),
                right,
            }));
        }
        self.settle();
    }

    /// Where it belongs.
    fn settle(&self) {
        let Some(spot) = self.spot().filter(|_| self.there.get()) else {
            return;
        };
        let (picture, clicks) = self.places(spot);
        if let Some(stage) = self.stage.borrow().as_ref().filter(|_| self.turning.borrow().is_none()) {
            stage.show(picture);
        }
        put(self.window.hwnd, clicks);
    }
}

extern "system" fn ghost_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER if wparam.0 == TICK => open.tick(),
        WM_SETCURSOR => {
            // SAFETY: a cursor of Windows' own.
            unsafe {
                if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(Some(hand));
                }
            }
            return LRESULT(1);
        }
        WM_MOUSEMOVE => {
            open.ghost.borrow_mut().hover(true);
            open.pace();
            controls::tell_leaving(hwnd, false);
            open.drag();
        }
        WM_MOUSELEAVE => open.ghost.borrow_mut().hover(false),
        WM_LBUTTONDOWN => {
            let mut at = POINT::default();
            // SAFETY: a valid out pointer; our own window.
            unsafe {
                let _ = GetCursorPos(&mut at);
                SetCapture(hwnd);
            }
            open.held.set(open.spot().map(|spot| (at, spot.y, false)));
        }
        WM_LBUTTONUP => {
            let held = open.held.take();
            // SAFETY: no pointers.
            unsafe {
                let _ = ReleaseCapture();
            }
            if held.is_some_and(|(_, _, moved)| !moved) {
                open.clicked();
            }
        }
        WM_CAPTURECHANGED => open.held.set(None),
        WM_RBUTTONUP => {
            let mut at = POINT::default();
            // SAFETY: a valid out pointer.
            unsafe {
                let _ = GetCursorPos(&mut at);
            }
            (open.host.menu)(at);
        }
        WM_DISPLAYCHANGE => {
            open.home.set(None);
            open.settle();
        }
        // Only this program takes it away.
        WM_CLOSE => {}
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

fn paint_of([r, g, b]: [f32; 3], alpha: f32) -> Paint {
    Paint {
        rgb: Rgb(r as u8, g as u8, b as u8),
        alpha: (alpha.clamp(0.0, 1.0) * 1000.0) as u16,
    }
}

fn white(alpha: f32) -> Paint {
    paint_of([255.0; 3], alpha)
}

/// A closed shape, or a line, through these points.
pub fn path(dc: &ID2D1DeviceContext, points: &[At], closed: bool) -> windows::core::Result<ID2D1PathGeometry1> {
    let at = |p: &At| {
        let mut e = D2D1_ELLIPSE::default();
        (e.point.X, e.point.Y) = *p;
        e.point
    };
    // SAFETY: objects of one factory, used on this thread.
    unsafe {
        let factory: windows::Win32::Graphics::Direct2D::ID2D1Factory1 =
            windows::core::Interface::cast(&dc.GetFactory()?)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        if let Some((first, rest)) = points.split_first() {
            sink.BeginFigure(at(first), D2D1_FIGURE_BEGIN_FILLED);
            for p in rest {
                sink.AddLine(at(p));
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
        }
        sink.Close()?;
        Ok(path)
    }
}

fn fill(dc: &ID2D1DeviceContext, points: &[At], brush: &ID2D1Brush) -> windows::core::Result<()> {
    let path = path(dc, points, true)?;
    // SAFETY: objects of one factory.
    unsafe { dc.FillGeometry(&path, brush, None) };
    Ok(())
}

fn stroke(
    dc: &ID2D1DeviceContext,
    points: &[At],
    closed: bool,
    width: f32,
    brush: &ID2D1Brush,
) -> windows::core::Result<()> {
    let path = path(dc, points, closed)?;
    // Round corners: a wide line would grow spikes at the foot of the ghost.
    let round = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        ..Default::default()
    };
    // SAFETY: objects of one factory.
    unsafe {
        let factory: windows::Win32::Graphics::Direct2D::ID2D1Factory1 =
            windows::core::Interface::cast(&dc.GetFactory()?)?;
        let round = factory.CreateStrokeStyle(&round, None)?;
        dc.DrawGeometry(&path, brush, width, &round);
    }
    Ok(())
}

/// A soft spot of light.
fn glow(dc: &ID2D1DeviceContext, middle: At, radius: f32, color: [f32; 3], alpha: f32) -> windows::core::Result<()> {
    let stops = crate::glass::FALL.map(|(at, strong)| (at, paint_of(color, alpha * strong)));
    let brush = Brush(dc).round(middle, (radius, radius), &stops)?;
    fill(dc, &ghost::oval(middle, (radius, radius)), &brush)
}

/// The skin: white where the light is, pearl and lilac away from it.
fn skin(dc: &ID2D1DeviceContext, from: At, to: At, alpha: f32) -> windows::core::Result<ID2D1Brush> {
    let stops = [
        (0.0, paint_of([255.0, 255.0, 255.0], alpha)),
        (0.45, paint_of([246.0, 242.0, 255.0], alpha)),
        (0.78, paint_of([221.0, 220.0, 255.0], alpha)),
        (1.0, paint_of([186.0, 199.0, 255.0], alpha)),
    ];
    Brush(dc).linear(from, to, &stops)
}

/// The light round it, as round a planet: strong at its edge, and soon gone.
/// Rose on one side and blue on the other, with some of `tint` in it.
fn aura(dc: &ID2D1DeviceContext, shape: &[At], [from, to]: [At; 2], tint: [f32; 3], strong: f32) -> Done {
    let own = [[255.0, 128.0, 168.0], [214.0, 150.0, 255.0], [122.0, 158.0, 255.0]];
    let stops = |alpha: f32| -> [(f32, Paint); 3] {
        std::array::from_fn(|n| {
            let mixed = std::array::from_fn(|c| own[n][c] + (tint[c] - own[n][c]) * 0.35);
            (n as f32 / 2.0, paint_of(mixed, alpha))
        })
    };
    for n in 1..=15 {
        let width = 2.0 + 0.90 * (n as f32).powf(1.55);
        stroke(
            dc,
            shape,
            true,
            width,
            &Brush(dc).linear(from, to, &stops(0.044 * strong))?,
        )?;
    }
    Ok(())
}

type Done = windows::core::Result<()>;

/// What follows is drawn turned and moved: x goes to `x`, y to `y`, and (0, 0)
/// to `to`, each from the side of the screen.
struct Side<'a> {
    dc: &'a ID2D1DeviceContext,
    right: bool,
}

impl Side<'_> {
    fn turned(&self, x: At, y: At, to: At, draw: impl FnOnce() -> Done) -> Done {
        let (side, way) = if self.right { (WIDE as f32, 1.0) } else { (0.0, -1.0) };
        let mut before = Default::default();
        // SAFETY: a valid out pointer, and the context of this thread.
        unsafe {
            self.dc.GetTransform(&mut before);
            let mut now = before;
            (now.M11, now.M12) = (way * x.0 * before.M11, x.1 * before.M22);
            (now.M21, now.M22) = (way * y.0 * before.M11, y.1 * before.M22);
            now.M31 = (side + way * to.0) * before.M11 + before.M31;
            now.M32 = (LEVEL as f32 + to.1) * before.M22 + before.M32;
            self.dc.SetTransform(&now);
            let drawn = draw();
            self.dc.SetTransform(&before);
            drawn
        }
    }
}

/// The ghost at the side of its picture.
pub fn paint(dc: &ID2D1DeviceContext, g: &Ghost, right: bool) -> Done {
    let side = Side { dc, right };
    // First it ducks behind the side, then it comes out in full.
    let hides = ghost::ease(g.front() * 2.0);
    let comes = ghost::ease(g.front() * 2.0 - 1.0);
    if hides < 1.0 {
        side.turned((0.0, -1.0), (1.0, 0.0), (0.0, -HIGHER), || paint_peeking(dc, g, hides))?;
    }
    if comes > 0.0 {
        let x = -FROM_SIDE + 84.0 * (1.0 - comes);
        side.turned((SMALLER, 0.0), (0.0, SMALLER), (x, 0.0), || {
            paint_out(dc, g, (0.0, 0.0))
        })?;
    }
    Ok(())
}

/// Between the middle of its face and an eye; how high its eyes are when it is
/// out, and when it peeks.
const EYES: At = (9.4, 0.0);
const FACE: f32 = -11.0;
const PEEKS: f32 = -26.0;

/// Its eyes and mouth, `high` up.
fn face(dc: &ID2D1DeviceContext, g: &Ghost, high: f32, put: &dyn Fn(At) -> At) -> Done {
    let (b, p) = (Brush(dc), g.pose());
    let all = |points: Vec<At>| points.into_iter().map(put).collect::<Vec<At>>();
    let ink = b.solid(paint_of([34.0, 26.0, 66.0], 1.0))?;
    let rose = |strong| {
        [
            (0.0, paint_of([255.0, 130.0, 175.0], strong)),
            (1.0, paint_of([255.0, 130.0, 175.0], 0.0)),
        ]
    };
    for side in [-1.0f32, 1.0] {
        let cheek = put((side * 15.5, high + 11.0));
        let blush = b.round(cheek, (6.5, 4.5), &rose(0.42 + 0.35 * p.joy))?;
        fill(dc, &ghost::oval(cheek, (6.5, 4.5)), &blush)?;
        let eye = (side * EYES.0, high);
        if p.joy > 0.5 {
            // Shut with joy: an arch.
            let arch = (0..=12).map(|k| {
                let u = k as f32 / 6.0 - 1.0;
                (eye.0 + 5.6 * u, eye.1 - 3.6 * (1.0 - u * u) + 1.6)
            });
            stroke(dc, &all(arch.collect()), false, 2.2, &ink)?;
            continue;
        }
        let open = (1.0 - p.lids).max(0.08);
        fill(dc, &all(ghost::oval(eye, (6.6, 8.6 * open))), &b.solid(white(1.0))?)?;
        let look = (
            (p.look.0 * (1.0 - p.squint) - side * 3.0 * p.squint).clamp(-2.6, 2.6),
            p.look.1.clamp(-3.4, 3.4),
        );
        let pupil = (eye.0 + look.0, eye.1 + look.1 * open);
        fill(dc, &all(ghost::oval(pupil, (3.7, 4.9 * open))), &ink)?;
        if open > 0.5 {
            fill(
                dc,
                &all(ghost::oval((pupil.0 - 1.2, pupil.1 - 1.9), (1.4, 1.7))),
                &b.solid(white(1.0))?,
            )?;
            fill(
                dc,
                &all(ghost::oval((pupil.0 + 1.3, pupil.1 + 2.0), (0.7, 0.8))),
                &b.solid(white(0.8))?,
            )?;
        }
        stroke(dc, &all(ghost::oval(eye, (6.6, 8.6 * open))), true, 1.3, &ink)?;
    }
    let mouth = (0.4 * p.look.0, high + 12.0);
    if g.does() == Act::Ask {
        return fill(dc, &all(ghost::oval(mouth, (2.4, 3.0))), &ink);
    }
    let bow = |wide: f32, deep: f32| -> Vec<At> {
        (0..=12)
            .map(|k| {
                let u = k as f32 / 6.0 - 1.0;
                (mouth.0 + wide * u, mouth.1 + deep * (1.0 - u * u))
            })
            .collect()
    };
    let tongue = b.solid(paint_of([255.0, 112.0, 150.0], 1.0))?;
    if p.laugh > 0.15 {
        // Open: straight above and round below, with a tongue in it.
        fill(dc, &all(bow(5.2, 2.0 + 6.0 * p.laugh)), &ink)?;
        fill(
            dc,
            &all(ghost::oval((mouth.0, mouth.1 + 4.0 * p.laugh), (2.6, 1.7 * p.laugh))),
            &tongue,
        )?;
        return Ok(());
    }
    if p.tongue > 0.1 {
        let out = ghost::limb(
            (mouth.0 + 1.5, mouth.1 + 1.0),
            (mouth.0 + 1.8, mouth.1 + 1.0 + 5.0 * p.tongue),
            2.5,
        );
        fill(dc, &all(out), &tongue)?;
    }
    let smile: Vec<At> = bow(4.6, 3.4 * p.smile)
        .into_iter()
        .map(|q| (q.0, q.1 - 1.2 * p.smile))
        .collect();
    stroke(dc, &all(smile), false, 1.8, &ink)
}

/// At rest: its head over the edge at y = 0, and its fingers on it. `hides`:
/// so far it has gone behind the edge, of 1.
fn paint_peeking(dc: &ID2D1DeviceContext, g: &Ghost, hides: f32) -> Done {
    let (b, p) = (Brush(dc), g.pose());
    let (sin, cos) = p.lean.sin_cos();
    let down = 48.0 * (1.0 - p.out) + 56.0 * hides;
    let put = |(x, y): At| {
        let (x, y) = (x * p.wide, y * p.high);
        (x * cos - y * sin, x * sin + y * cos + down)
    };
    let shape: Vec<At> = ghost::peeking().into_iter().map(put).collect();
    // The light comes from above, which is to its right.
    let lit = [put((22.0, -40.0)), put((-22.0, 6.0))];
    let breath = 0.90 + 0.10 * (g.t * 1.6).sin();
    aura(
        dc,
        &shape,
        lit,
        p.light,
        (0.55 + 0.45 * p.glow) * breath * (1.0 - hides),
    )?;
    let coat = skin(dc, lit[0], lit[1], 0.90)?;
    let rim = b.solid(white(0.9))?;
    fill(dc, &shape, &coat)?;
    glassy(dc, &shape, lit)?;
    let shine = [(0.0, white(0.9)), (1.0, white(0.0))];
    let at = put((13.0, -36.0));
    fill(dc, &ghost::oval(at, (6.0, 5.0)), &b.round(at, (6.0, 5.0), &shine)?)?;
    face(dc, g, PEEKS, &put)?;
    for n in 0..8usize {
        let (hand, finger) = (if n < 4 { -1.0 } else { 1.0 }, (n % 4) as f32 - 1.5);
        let x = hand * 24.0 + finger * 4.6;
        let long = 9.0 - 0.9 * finger * finger + 3.0 * g.finger(n) - 16.0 * hides;
        let shape = ghost::limb((x, 4.0), (x, -long.max(-3.0)), 2.5);
        fill(dc, &shape, &coat)?;
        stroke(dc, &shape, true, 1.0, &b.solid(paint_of([150.0, 140.0, 215.0], 0.75))?)?;
        stroke(dc, &[(x - 0.9, -long + 0.5), (x - 0.9, -long + 3.0)], false, 1.0, &rim)?;
    }
    Ok(())
}

/// The rim of thick glass: rose where the light is, blue away from it.
fn glassy(dc: &ID2D1DeviceContext, shape: &[At], [from, to]: [At; 2]) -> Done {
    let b = Brush(dc);
    for (width, strong) in [(7.0, 0.16), (4.0, 0.26)] {
        let stops = [
            (0.0, paint_of([255.0, 158.0, 196.0], strong)),
            (0.5, paint_of([206.0, 160.0, 255.0], strong)),
            (1.0, paint_of([112.0, 150.0, 255.0], strong)),
        ];
        stroke(dc, shape, true, width, &b.linear(from, to, &stops)?)?;
    }
    stroke(dc, shape, true, 1.2, &b.solid(white(0.95))?)
}

/// Out in full, with its middle at this place.
fn paint_out(dc: &ID2D1DeviceContext, g: &Ghost, middle: At) -> Done {
    let (p, act, t, since) = (g.pose(), g.does(), g.t, g.time());
    let b = Brush(dc);
    let turned = g.spin.cos();
    let (sin, cos) = p.lean.sin_cos();
    let wide = p.wide * if turned.abs() < 0.12 { 0.12 } else { turned.abs() };
    // It leans over its foot.
    let put = |(x, y): At| {
        let (x, y) = (x * wide, (y - 34.0) * p.high);
        (
            middle.0 + p.dx + x * cos - y * sin,
            middle.1 + 34.0 + p.dy + x * sin + y * cos,
        )
    };
    let all = |points: Vec<At>| points.into_iter().map(put).collect::<Vec<At>>();
    let body = put((0.0, 0.0));
    let shape = all(ghost::outline(t));
    let lit = [put((-22.0, -36.0)), put((24.0, 36.0))];
    let breath = 0.92 + 0.08 * (t * 2.1).sin();
    aura(dc, &shape, lit, p.light, (0.55 + 0.45 * p.glow) * breath)?;

    if act == Act::Listen {
        for n in 0..3 {
            let u = (t * 0.8 + n as f32 / 3.0).fract();
            let r = 34.0 + 44.0 * u;
            let strong = (1.0 - u) * (0.18 + 0.75 * g.level());
            stroke(
                dc,
                &ghost::oval(body, (r, r)),
                true,
                2.2,
                &b.solid(paint_of(p.light, strong))?,
            )?;
        }
    }
    let turning = |k: f32, radii: At| {
        let a = t * 2.1 + k * std::f32::consts::TAU / 3.0;
        (
            (body.0 + radii.0 * a.cos(), body.1 - 6.0 + radii.1 * a.sin()),
            a.sin() < 0.0,
        )
    };
    let sparkle = |at: At, size: f32, color: [f32; 3], alpha: f32| {
        glow(dc, at, size * 1.9, color, 0.55 * alpha)?;
        fill(dc, &ghost::star(at, size), &b.solid(white(alpha))?)
    };
    let thinks = act == Act::Think;
    let ring = |behind: bool| -> windows::core::Result<()> {
        for k in 0..3 {
            let (at, back) = turning(k as f32, (44.0, 15.0));
            if thinks && back == behind {
                sparkle(at, if back { 4.0 } else { 6.0 }, p.light, if back { 0.6 } else { 1.0 })?;
            }
        }
        Ok(())
    };
    ring(true)?;

    // Body and arms, one skin. At the keyboard its arms come later, over it.
    let coat = skin(dc, lit[0], lit[1], 0.92)?;
    let edge = b.solid(paint_of([150.0, 140.0, 215.0], 0.75))?;
    if g.desk() < 0.5 {
        for (up, side) in [(p.left, -1.0), (p.right, 1.0)] {
            let arm = all(ghost::arm((side * 23.0, 3.0), 13.0, 4.6, up, side));
            fill(dc, &arm, &coat)?;
            stroke(dc, &arm, true, 1.0, &edge)?;
        }
    }
    fill(dc, &shape, &coat)?;
    // A soft shade at the lower right, and shine on its head.
    let low = put((16.0, 24.0));
    let stops = [
        (0.0, paint_of([148.0, 150.0, 240.0], 0.30)),
        (1.0, paint_of([148.0, 150.0, 240.0], 0.0)),
    ];
    fill(dc, &shape, &b.round(low, (34.0, 34.0), &stops)?)?;
    glassy(dc, &shape, lit)?;

    // The face; none from behind.
    if turned > 0.0 {
        let shine = [(0.0, white(0.95)), (1.0, white(0.0))];
        let at = put((-12.0, -30.0));
        fill(dc, &ghost::oval(at, (8.0, 5.0)), &b.round(at, (8.0, 5.0), &shine)?)?;
        face(dc, g, FACE, &put)?;
    }
    ring(false)?;

    let there = ghost::ease(g.desk());
    if there > 0.0 {
        let hit = g.busy().then_some(since);
        keyboard(
            dc,
            (middle.0 + p.dx, middle.1 + 32.0 + 14.0 * (1.0 - there)),
            hit,
            p.light,
            there,
        )?;
        for side in [-1.0f32, 1.0] {
            // One hand up, the other down.
            let taps = hit.map_or(0.0, |since| {
                (since * 21.0 + if side > 0.0 { 3.1 } else { 0.0 }).sin().max(0.0)
            });
            let along = hit.map_or(0.0, |since| 3.0 * (since * 4.3 + side).sin());
            let hand = (side * 13.0 + along, 27.0 - 6.0 * taps + 10.0 * (1.0 - there));
            let arm = ghost::limb(
                put((side * 24.0, 8.0)),
                (hand.0 + side * 3.0, hand.1 - 1.0),
                4.4 * there,
            );
            fill(dc, &arm, &coat)?;
            stroke(dc, &arm, true, 1.0, &edge)?;
            for finger in 0..4 {
                let x = hand.0 + (finger as f32 - 1.5) * 3.7;
                let bends = hit.map_or(0.0, |since| (since * 31.0 + finger as f32 * 2.3 + side).sin().max(0.0));
                let shape = ghost::limb((x, hand.1), (x, hand.1 + 6.5 - 2.5 * bends), 1.9 * there);
                fill(dc, &shape, &coat)?;
                stroke(dc, &shape, true, 0.8, &edge)?;
            }
            fill(
                dc,
                &ghost::oval((hand.0, hand.1 - 1.0), (7.0 * there, 4.4 * there)),
                &coat,
            )?;
        }
    }

    match act {
        Act::Shoot => arrows(dc, put((-34.0, -14.0)), since, p.light)?,
        Act::Done => {
            let left = (1.0 - since / 2.2).max(0.0);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0 + 0.3;
                let far = 30.0 + 46.0 * ghost::ease(since / 1.1);
                let at = (body.0 + far * a.cos(), body.1 + far * a.sin());
                sparkle(at, 3.0 + 4.0 * left, p.light, left)?;
            }
        }
        Act::Ask => {
            // Something to be seen from afar.
            let at = (body.0 - 36.0, body.1 - 38.0);
            glow(dc, at, 18.0, p.light, 0.8)?;
            let ink = b.solid(paint_of([255.0, 214.0, 120.0], 1.0))?;
            fill(dc, &ghost::oval((at.0, at.1 - 4.0), (2.8, 8.0)), &ink)?;
            fill(dc, &ghost::oval((at.0, at.1 + 9.0), (2.7, 2.7)), &ink)?;
        }
        _ => {}
    }
    Ok(())
}

/// Volleys of three arrows that fly off to the left, each its own way.
fn arrows(dc: &ID2D1DeviceContext, from: At, since: f32, color: [f32; 3]) -> windows::core::Result<()> {
    let b = Brush(dc);
    for k in 0..12usize {
        let (volley, n) = (k / 3, k % 3);
        let born = ghost::SHOT * (volley as f32 + 0.35) + 0.05 * n as f32;
        let u = (since - born) / 0.45;
        if !(0.0..1.0).contains(&u) {
            continue;
        }
        let a = [2.80f32, 3.25, 2.35][n] + 0.08 * (volley % 2) as f32;
        let (dx, dy) = (a.cos(), -a.sin());
        let far = 78.0 * (1.0 - (1.0 - u) * (1.0 - u));
        let tip = (from.0 + dx * far, from.1 + dy * far);
        let there = 1.0 - u * u * u;
        let along = |back: f32, aside: f32| (tip.0 - dx * back - dy * aside, tip.1 - dy * back + dx * aside);
        let tail = along(30.0 * (u * 3.0).min(1.0) + 6.0, 0.0);
        let trail = [(0.0, paint_of(color, 0.95 * there)), (1.0, paint_of(color, 0.0))];
        glow(dc, tip, 13.0, color, 0.8 * there)?;
        stroke(dc, &[tip, tail], false, 3.0, &b.linear(tip, tail, &trail)?)?;
        let head = [along(-6.0, 0.0), along(5.0, 5.0), along(2.0, 0.0), along(5.0, -5.0)];
        fill(dc, &head, &b.solid(white(there))?)?;
    }
    Ok(())
}

/// A tiny keyboard under its hands, where one key after the other lights up
/// while it is used.
fn keyboard(dc: &ID2D1DeviceContext, (x, y): At, since: Option<f32>, color: [f32; 3], there: f32) -> Done {
    let b = Brush(dc);
    let round = |[x, y, w, h]: [f32; 4], r: f32| ghost::card([x, y, w, h], r);
    glow(dc, (x, y), 46.0, color, 0.40 * there)?;
    let board = round([x - 31.0, y - 11.0, 62.0, 24.0], 6.0);
    fill(dc, &board, &b.solid(paint_of([24.0, 27.0, 44.0], 0.92 * there))?)?;
    stroke(dc, &board, true, 1.2, &b.solid(paint_of(color, 0.9 * there))?)?;
    let hit = since.map(|since| (since * 13.0) as usize * 7);
    for n in 0..24usize {
        let (row, place) = (n / 8, n % 8);
        let key = [x - 28.0 + place as f32 * 7.0, y - 8.0 + row as f32 * 6.4, 5.6, 5.0];
        let lit = hit.is_some_and(|hit| n == hit % 24 || n == (hit + 5) % 24);
        let ink = if lit {
            white(there)
        } else {
            paint_of(color, 0.30 * there)
        };
        fill(dc, &round(key, 1.6), &b.solid(ink)?)?;
    }
    Ok(())
}

/// The box on its way to the ghost: `ghostly` of it is ghost by now, and so
/// much of it is there.
fn paint_between(
    dc: &ID2D1DeviceContext,
    shape: &[At],
    (eyes, size): ([At; 2], At),
    ghostly: f32,
    there: f32,
    t: f32,
) -> Done {
    let b = Brush(dc);
    let (mut low, mut high) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for p in shape {
        low = (low.0.min(p.0), low.1.min(p.1));
        high = (high.0.max(p.0), high.1.max(p.1));
    }
    let glass = crate::theme::Glass::get(glass::theme());
    let (from, to) = (low, high);
    // Colours run along the edge while it flows.
    let turn = |n: usize| {
        let Rgb(r, g, bl) = glass.aurora[(n + (t * 9.0) as usize) % 5].rgb;
        [r, g, bl].map(f32::from)
    };
    let edge = |alpha: f32| -> [(f32, Paint); 5] {
        std::array::from_fn(|n| (n as f32 / 4.0, paint_of(turn(n), alpha * there)))
    };
    for (width, strong) in [(26.0, 0.10), (15.0, 0.16), (7.0, 0.30)] {
        stroke(dc, shape, true, width, &b.linear(from, to, &edge(strong))?)?;
    }
    let Rgb(r, g, bl) = glass.tint;
    fill(
        dc,
        shape,
        &b.solid(paint_of([r, g, bl].map(f32::from), 0.72 * (1.0 - ghostly) * there))?,
    )?;
    fill(dc, shape, &skin(dc, from, to, 0.97 * ghostly * there)?)?;
    stroke(dc, shape, true, 2.0, &b.linear(from, to, &edge(0.9))?)?;
    stroke(dc, shape, true, 1.0, &b.solid(white(0.8 * there))?)?;
    // Its eyes open at the end.
    let face = ghost::ease((ghostly - 0.55) / 0.45) * there;
    if face > 0.0 {
        let ink = b.solid(paint_of([34.0, 26.0, 66.0], face))?;
        for eye in eyes {
            let white = b.solid(white(face))?;
            fill(dc, &ghost::oval(eye, (size.0 * face, size.1 * face)), &white)?;
            fill(
                dc,
                &ghost::oval(eye, (size.0 * 0.56 * face, size.1 * 0.56 * face)),
                &ink,
            )?;
            stroke(dc, &ghost::oval(eye, (size.0 * face, size.1 * face)), true, 1.2, &ink)?;
        }
    }
    Ok(())
}
