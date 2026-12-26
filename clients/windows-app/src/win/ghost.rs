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
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, ID2D1Brush, ID2D1DeviceContext, ID2D1PathGeometry1};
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

/// The side of what is painted, and where in it the ghost is; at 96 DPI.
const SIDE: i32 = 220;
const MIDDLE: At = (124.0, 120.0);
/// From its middle to the right and the lower edge of the screen.
const FROM_EDGE: (i32, i32) = (56, 60);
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
    /// Its middle on the screen; None: in the corner.
    home: Cell<Option<(i32, i32)>>,
    there: Cell<bool>,
    last: Cell<Option<Instant>>,
    every: Cell<Option<u32>>,
    /// Where the button went down, where the ghost was, and whether it moved.
    held: Cell<Option<Held>>,
    /// Takes the clicks. Last, so that it goes last.
    window: Window,
}

type Held = (POINT, (i32, i32), bool);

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
    /// Its middle on the screen.
    fn middle(&self) -> Option<(i32, i32)> {
        let screen = Monitor::main();
        if self.home.get().is_some() {
            return self.home.get();
        }
        let (_, work) = screen.sides()?;
        self.dpi.set(screen.dpi);
        let part = |v| scale(v, screen.dpi);
        Some((work[2] - part(FROM_EDGE.0), work[3] - part(FROM_EDGE.1)))
    }

    /// Where the picture and the place for clicks are, in pixels.
    fn places(&self, middle: (i32, i32)) -> ([i32; 4], [i32; 4]) {
        let part = |v: f32| (v * self.dpi.get() as f32 / 96.0).round() as i32;
        let (w, h) = (part(ghost::HALF.0), part(ghost::HALF.1));
        let side = part(SIDE as f32);
        (
            [middle.0 - part(MIDDLE.0), middle.1 - part(MIDDLE.1), side, side],
            [middle.0 - w, middle.1 - h, 2 * w, 2 * h],
        )
    }

    fn appear(&self, from: Option<[i32; 4]>) -> Result<(), String> {
        let (Some((devices, lively)), Some(middle)) = (lively(), self.middle()) else {
            return Ok(());
        };
        let (picture, clicks) = self.places(middle);
        self.stage.replace(Some(Stage::new(&devices, picture, self.dpi.get())?));
        self.there.set(true);
        self.last.set(None);
        self.ghost.borrow_mut().hover = false;
        self.turning.replace(None);
        match from.filter(|_| lively) {
            Some(from) => {
                let turning = self.turn(&devices, from, middle, false)?;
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
        let Some(middle) = self.middle() else { return };
        let (picture, _) = self.places(middle);
        if let Some(stage) = self.stage.borrow().as_ref() {
            if let Err(e) = self.paint(stage) {
                eprintln!("ghost: {e}");
            }
            stage.show(picture);
        }
    }

    fn turn(&self, devices: &Devices, the_box: [i32; 4], middle: (i32, i32), to_box: bool) -> Result<Turning, String> {
        let dpi = self.dpi.get();
        let round = scale(ROUND, dpi);
        let (_, clicks) = self.places(middle);
        let [left, top, right, bottom] = [
            the_box[0].min(clicks[0]) - round,
            the_box[1].min(clicks[1]) - round,
            the_box[2].max(clicks[0] + clicks[2]) + round,
            the_box[3].max(clicks[1] + clicks[3]) + round,
        ];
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
        let (x, y) = (part(middle.0 - left), part(middle.1 - top));
        let ghost: Vec<At> = ghost::outline(self.ghost.borrow().t)
            .into_iter()
            .map(|p| (p.0 + x, p.1 + y))
            .collect();
        let (from, to) = if to_box { (ghost, card) } else { (card, ghost) };
        let stage = Stage::new(devices, at, dpi)?;
        stage.show(at);
        Ok(Turning {
            stage,
            to_box,
            from,
            to,
            since: Instant::now(),
            seen: false,
            over: false,
        })
    }

    fn vanish(&self, to: [i32; 4]) -> bool {
        self.there.set(false);
        self.window.hide();
        self.held.set(None);
        let turning = lively()
            .filter(|(_, lively)| *lively)
            .zip(self.middle())
            .and_then(|((devices, _), middle)| {
                self.turn(&devices, to, middle, true).map_err(|e| eprintln!("{e}")).ok()
            });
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
        self.pace();
    }

    fn draw_ghost(&self) -> windows::core::Result<()> {
        let stage = self.stage.borrow();
        let Some(stage) = stage.as_ref().filter(|s| s.surface.free()) else {
            return Ok(());
        };
        let now = Instant::now();
        let since = self.last.replace(Some(now)).map_or(0.0, |l| (now - l).as_secs_f32());
        self.ghost.borrow_mut().step(since);
        self.paint(stage)
    }

    fn paint(&self, stage: &Stage) -> windows::core::Result<()> {
        let ghost = *self.ghost.borrow();
        stage.surface.frame(|dc| paint(dc, &ghost, MIDDLE))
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
                    .frame(|dc| paint_between(dc, &shape, ghostly, there, t))?;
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
        let mut to = (home.0 + by.0, home.1 + by.1);
        // It stays on the screen it is over.
        if let Some((_, work)) = window::pointer_monitor().sides() {
            let (w, h) = (scale(30, self.dpi.get()), scale(40, self.dpi.get()));
            to.0 = to.0.clamp(work[0] + w, (work[2] - w).max(work[0] + w));
            to.1 = to.1.clamp(work[1] + h, (work[3] - h).max(work[1] + h));
        }
        self.home.set(Some(to));
        self.settle();
    }

    /// Where it belongs.
    fn settle(&self) {
        let Some(middle) = self.middle().filter(|_| self.there.get()) else {
            return;
        };
        let (picture, clicks) = self.places(middle);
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
            open.ghost.borrow_mut().hover = true;
            controls::tell_leaving(hwnd, false);
            open.drag();
        }
        WM_MOUSELEAVE => open.ghost.borrow_mut().hover = false,
        WM_LBUTTONDOWN => {
            let mut at = POINT::default();
            // SAFETY: a valid out pointer; our own window.
            unsafe {
                let _ = GetCursorPos(&mut at);
                SetCapture(hwnd);
            }
            open.held.set(open.middle().map(|middle| (at, middle, false)));
        }
        WM_LBUTTONUP => {
            let held = open.held.take();
            // SAFETY: no pointers.
            unsafe {
                let _ = ReleaseCapture();
            }
            if held.is_some_and(|(_, _, moved)| !moved) {
                (open.host.open)();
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
    // SAFETY: objects of one factory.
    unsafe { dc.DrawGeometry(&path, brush, width, None) };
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

/// The ghost with its middle at this place.
pub fn paint(dc: &ID2D1DeviceContext, g: &Ghost, middle: At) -> windows::core::Result<()> {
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

    // Its light: the colour of what it does, and warm white close by.
    let breath = 0.92 + 0.08 * (t * 2.1).sin();
    glow(dc, body, 86.0, p.light, 0.50 * p.glow * breath)?;
    glow(dc, body, 56.0, [255.0, 246.0, 226.0], 0.60 * p.glow * breath)?;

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

    // Body and arms, one skin.
    let (light, shade) = (put((-22.0, -36.0)), put((24.0, 36.0)));
    let coat = skin(dc, light, shade, 0.97)?;
    let arms = [(p.left, -1.0), (p.right, 1.0)].map(|(up, side)| {
        let from = (side * 23.0, if act == Act::Type { 8.0 } else { 3.0 });
        all(ghost::arm(from, 13.0, 4.6, up, side))
    });
    let rim = b.solid(white(0.9))?;
    let shape = all(ghost::outline(t));
    for part in arms.iter().chain([&shape]) {
        stroke(dc, part, true, 3.0, &b.solid(paint_of(p.light, 0.35))?)?;
    }
    for arm in &arms {
        fill(dc, arm, &coat)?;
        stroke(dc, arm, true, 1.0, &rim)?;
    }
    fill(dc, &shape, &coat)?;
    // A soft shade at the lower right, and shine on its head.
    let low = put((16.0, 24.0));
    let stops = [
        (0.0, paint_of([148.0, 150.0, 240.0], 0.34)),
        (1.0, paint_of([148.0, 150.0, 240.0], 0.0)),
    ];
    fill(dc, &shape, &b.round(low, (34.0, 34.0), &stops)?)?;
    stroke(dc, &shape, true, 1.2, &rim)?;

    // The face; none from behind.
    if turned > 0.0 {
        let shine = [(0.0, white(0.95)), (1.0, white(0.0))];
        let at = put((-10.0, -28.0));
        fill(dc, &ghost::oval(at, (10.0, 6.0)), &b.round(at, (10.0, 6.0), &shine)?)?;
        let ink = [30.0, 24.0, 56.0];
        for side in [-1.0f32, 1.0] {
            let cheek = put((side * 16.5 + p.look.0 * 0.6, 0.5 + p.look.1 * 0.6));
            let blush = [
                (0.0, paint_of([255.0, 150.0, 190.0], 0.42)),
                (1.0, paint_of([255.0, 150.0, 190.0], 0.0)),
            ];
            fill(
                dc,
                &ghost::oval(cheek, (6.0, 4.0)),
                &b.round(cheek, (6.0, 4.0), &blush)?,
            )?;
            let eye = (side * 9.2 + p.look.0, -10.5 + p.look.1);
            let high = (7.2 * (1.0 - p.lids)).max(0.9);
            fill(dc, &all(ghost::oval(eye, (4.7, high))), &b.solid(paint_of(ink, 1.0))?)?;
            if p.lids < 0.6 {
                let spot = (eye.0 - 1.4, eye.1 - 2.8);
                fill(dc, &all(ghost::oval(spot, (1.7, 2.1))), &b.solid(white(1.0))?)?;
                let spot = (eye.0 + 1.5, eye.1 + 2.6);
                fill(dc, &all(ghost::oval(spot, (0.8, 1.0))), &b.solid(white(0.75))?)?;
            }
        }
        let mouth = (p.look.0, 1.5 + p.look.1);
        if act == Act::Ask {
            fill(dc, &all(ghost::oval(mouth, (2.4, 3.0))), &b.solid(paint_of(ink, 1.0))?)?;
        } else {
            let line = (0..=10)
                .map(|k| {
                    let u = k as f32 / 5.0 - 1.0;
                    (
                        mouth.0 + 4.2 * u,
                        mouth.1 + 3.4 * p.smile * (1.0 - u * u) - 1.6 * p.smile,
                    )
                })
                .collect();
            stroke(dc, &all(line), false, 1.7, &b.solid(paint_of(ink, 0.95))?)?;
        }
    }
    ring(false)?;

    match act {
        Act::Shoot => arrows(dc, put((-34.0, -4.0)), since, p.light)?,
        Act::Type => keyboard(dc, (middle.0 + p.dx, middle.1 + 33.0), since, p.light)?,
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
        Act::Rest => {
            // Two little stars that come and go.
            for (n, (x, y)) in [(34.0, -30.0), (-38.0, 6.0)].into_iter().enumerate() {
                let on = (t * 1.3 + n as f32 * 2.4).sin().max(0.0);
                sparkle((body.0 + x, body.1 + y), 2.0 + 3.0 * on, p.light, 0.9 * on)?;
            }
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

/// A tiny keyboard under its hands, where one key after the other lights up.
fn keyboard(dc: &ID2D1DeviceContext, (x, y): At, since: f32, color: [f32; 3]) -> windows::core::Result<()> {
    let b = Brush(dc);
    let there = ghost::ease(since / 0.15) * ghost::ease((1.7 - since) / 0.2);
    let round = |[x, y, w, h]: [f32; 4], r: f32| ghost::card([x, y, w, h], r);
    glow(dc, (x, y), 46.0, color, 0.40 * there)?;
    let board = round([x - 31.0, y - 11.0, 62.0, 24.0], 6.0);
    fill(dc, &board, &b.solid(paint_of([24.0, 27.0, 44.0], 0.92 * there))?)?;
    stroke(dc, &board, true, 1.2, &b.solid(paint_of(color, 0.9 * there))?)?;
    let hit = (since * 13.0) as usize * 7;
    for n in 0..24usize {
        let (row, place) = (n / 8, n % 8);
        let key = [x - 28.0 + place as f32 * 7.0, y - 8.0 + row as f32 * 6.4, 5.6, 5.0];
        let lit = n == hit % 24 || n == (hit + 5) % 24;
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
fn paint_between(dc: &ID2D1DeviceContext, shape: &[At], ghostly: f32, there: f32, t: f32) -> windows::core::Result<()> {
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
        let wide = (high.0 - low.0).min(90.0) / 59.0;
        let middle = ((low.0 + high.0) / 2.0, low.1 + 38.0);
        for side in [-1.0, 1.0] {
            let eye = (middle.0 + side * 9.2 * wide, middle.1 - 10.5);
            fill(
                dc,
                &ghost::oval(eye, (4.7 * wide, 7.2 * face)),
                &b.solid(paint_of([30.0, 24.0, 56.0], face))?,
            )?;
        }
    }
    Ok(())
}
