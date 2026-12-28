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
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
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
use super::{ask_box, aurora, controls};
use crate::ghost::{self, Act, At, Flight, Ghost, HIGHER, SMALLER, View};
use crate::theme::{Paint, Rgb, scale};

pub const GHOST_CLASS: PCWSTR = w!("ParachuteGhost");
const LIGHT_CLASS: PCWSTR = w!("ParachuteGhostLight");

/// The picture; at 96 DPI. It goes beyond the side of the screen, where
/// nothing is painted as long as the ghost holds on to that side.
const WIDE: i32 = 240;
const HIGH: i32 = 260;
/// Where in it the middle of the ghost is when it is out.
const MIDDLE: At = (120.0, 148.0);
/// Then it is so far from the side.
const FROM_SIDE: f32 = 42.0;
/// From its level to the lower edge of the screen.
const FROM_FOOT: i32 = 40;
/// So far beyond box and ghost the light on the way reaches.
const ROUND: i32 = 100;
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
    /// Paints the ghost behind what else is in the picture.
    pass: aurora::Pass,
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
        let pass = aurora::Pass::ghost(&devices.dxgi).map_err(said)?;
        Ok(Stage { surface, pass, window })
    }

    /// `draw` is in front, and the ghost behind it.
    fn frame(
        &self,
        size: (i32, i32),
        ghost: &Ghost,
        view: &View,
        draw: impl FnOnce(&ID2D1DeviceContext) -> Done,
    ) -> Done {
        let block = ghost.block(view);
        let size = (size.0.max(1) as u32, size.1.max(1) as u32);
        self.surface
            .frame_under(draw, Some(|onto: &ID3D11Texture2D| self.pass.draw(onto, size, &block)))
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
    /// Where the ghost is in it.
    view: View,
    size: (i32, i32),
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
    /// Where the button went down, and whether it moved.
    held: Cell<Option<(POINT, bool)>>,
    /// The user carries it, or it is on its way to the side; in pixels.
    flight: Cell<Option<Flight>>,
    /// Takes the clicks. Last, so that it goes last.
    window: Window,
}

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
        flight: Cell::new(None),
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
        let part = |v: f32| (v * self.unit()).round() as i32;
        let (x, y) = self.flight.get().map_or(self.home_of(spot), |f| f.at);
        let (x, y) = (x.round() as i32, y.round() as i32);
        let picture = [
            x - part(MIDDLE.0),
            y - part(MIDDLE.1),
            part(WIDE as f32),
            part(HIGH as f32),
        ];
        let clicks = if self.ghost.borrow().comes() || self.flight.get().is_some() {
            let (w, h) = (part(ghost::HALF.0 * SMALLER), part(ghost::HALF.1 * SMALLER));
            [x - w, y - h, 2 * w, 2 * h]
        } else {
            let (w, h) = (part(54.0), part(33.0));
            let left = if spot.right { spot.side - w } else { spot.side };
            [left, spot.y - part(HIGHER) - h, w, 2 * h]
        };
        (picture, clicks)
    }

    /// Pixels in a unit.
    fn unit(&self) -> f32 {
        self.dpi.get() as f32 / 96.0
    }

    /// Its middle when it is out at this side, in pixels.
    fn home_of(&self, spot: Spot) -> At {
        (spot.side as f32 - spot.way() * FROM_SIDE * self.unit(), spot.y as f32)
    }

    /// Where it is in a picture that begins at this place.
    fn view(&self, spot: Spot, [left, top]: [i32; 2]) -> View {
        let part = |v: f32| v / self.unit();
        let (x, y) = self.flight.get().map_or(self.home_of(spot), |f| f.at);
        let g = self.ghost.borrow();
        View {
            at: (part(x - left as f32), part(y - top as f32)),
            edge: part((spot.side - left) as f32),
            right: spot.right,
            free: g.carried() && g.front() >= 1.0,
            scale: self.unit(),
            there: 1.0,
        }
    }

    fn appear(&self, from: Option<[i32; 4]>) -> Result<(), String> {
        let (Some((devices, lively)), Some(spot)) = (lively(), self.spot()) else {
            return Ok(());
        };
        self.flight.set(None);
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
        let view = self.view(spot, [left, top]);
        let g = *self.ghost.borrow();
        let way = spot.way();
        let ghost: Vec<At> = if g.front() > 0.5 {
            let put = |(x, y): At| (view.at.0 + SMALLER * x, view.at.1 + SMALLER * y);
            ghost::outline(g.t).into_iter().map(put).collect()
        } else {
            // It lies on its side, the same way round as the box.
            let put = |(x, y): At| (view.edge + way * y, view.at.1 - HIGHER - way * x);
            let mut shape: Vec<At> = ghost::peeking().into_iter().map(put).collect();
            // Both begin at the lower left, so nothing is twisted on the way.
            let low = |p: &At| p.1 - p.0;
            let first = (0..shape.len()).max_by(|a, b| low(&shape[*a]).total_cmp(&low(&shape[*b])));
            shape.rotate_left(first.unwrap_or(0));
            shape
        };
        let (from, to) = if to_box { (ghost, card) } else { (card, ghost) };
        let stage = Stage::new(devices, at, dpi)?;
        stage.show(at);
        Ok(Turning {
            stage,
            to_box,
            from,
            to,
            view,
            size: (at[2], at[3]),
            since: Instant::now(),
            seen: false,
            over: false,
        })
    }

    fn vanish(&self, to: [i32; 4]) -> bool {
        self.there.set(false);
        self.window.hide();
        self.opens.set(None);
        let turning = lively()
            .filter(|(_, lively)| *lively)
            .zip(self.spot())
            .and_then(|((devices, _), spot)| self.turn(&devices, to, spot, true).map_err(|e| eprintln!("{e}")).ok());
        self.held.set(None);
        self.flight.set(None);
        self.ghost.borrow_mut().carry(false);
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
                _ if self.flight.get().is_some() => Some(MOVING_MS),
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
        let (x, y) = self.flight.get().map_or(self.home_of(spot), |f| f.at);
        let up = if self.ghost.borrow().front() < 0.5 {
            HIGHER * self.unit()
        } else {
            0.0
        };
        let by = ((at.x as f32 - x) * spot.way(), at.y as f32 - y + up);
        let far = by.0.hypot(by.1).max(300.0);
        let mut ghost = self.ghost.borrow_mut();
        ghost.way = spot.way();
        ghost.sees((by.0 / far, by.1 / far));
    }

    /// It follows the hand, or glides to its side.
    fn fly(&self, since: f32) {
        let mut speed = (0.0, 0.0);
        if let (Some(mut flight), Some(spot)) = (self.flight.get(), self.spot()) {
            let (unit, home) = (self.unit(), self.home_of(spot));
            let mut at = POINT::default();
            // SAFETY: a valid out pointer.
            let to = match flight.held && unsafe { GetCursorPos(&mut at) }.is_ok() {
                true => (at.x as f32, at.y as f32 + 6.0 * unit),
                false => home,
            };
            flight.step(to, since);
            speed = (flight.speed.0 / unit, flight.speed.1 / unit);
            let (far, calm) = (flight.far(home) / unit, speed.0.hypot(speed.1) < 30.0);
            let still = !lively().is_some_and(|(_, lively)| lively);
            if !flight.held && far < 70.0 {
                // Near the side it turns, and holds on to it.
                self.ghost.borrow_mut().carry(false);
            }
            let there = !flight.held && (still || far < 1.0 && calm);
            if there {
                self.ghost.borrow_mut().carry(false);
            }
            self.flight.set((!there).then_some(flight));
            self.settle();
        }
        self.ghost.borrow_mut().blows(speed, since);
    }

    fn draw_ghost(&self) -> windows::core::Result<()> {
        let stage = self.stage.borrow();
        let Some(stage) = stage.as_ref().filter(|s| s.surface.free()) else {
            return Ok(());
        };
        let now = Instant::now();
        let since = self.last.replace(Some(now)).map_or(0.0, |l| (now - l).as_secs_f32());
        self.fly(since);
        self.look();
        self.ghost.borrow_mut().step(since);
        self.paint(stage)
    }

    fn paint(&self, stage: &Stage) -> windows::core::Result<()> {
        let ghost = *self.ghost.borrow();
        let Some(spot) = self.spot() else { return Ok(()) };
        let ([left, top, w, h], _) = self.places(spot);
        let view = self.view(spot, [left, top]);
        stage.frame((w, h), &ghost, &view, |dc| paint(dc, &ghost, &view))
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
                // The ghost itself appears in its shape, which is gone at the end.
                let mut view = turning.view;
                view.there = ghost::ease((ghostly - 0.35) / 0.45);
                let there = there.min(1.0 - ghost::ease((ghostly - 0.60) / 0.40));
                let now = Instant::now();
                let since = self.last.replace(Some(now)).map_or(0.0, |l| (now - l).as_secs_f32());
                self.ghost.borrow_mut().step(since);
                let ghost = *self.ghost.borrow();
                turning.stage.frame(turning.size, &ghost, &view, |dc| {
                    paint_between(dc, &shape, ghostly, there, t)
                })?;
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
        let Some((from, moved)) = self.held.get() else {
            return;
        };
        let (mut at, near) = (POINT::default(), scale(5, self.dpi.get()));
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut at) }.is_err() || moved || (at.x - from.x).abs().max((at.y - from.y).abs()) < near
        {
            return;
        }
        self.held.set(Some((from, true)));
        let Some(spot) = self.spot().filter(|_| self.turning.borrow().is_none()) else {
            return;
        };
        // Out it comes, whole, and hangs from the pointer.
        self.opens.set(None);
        self.ghost.borrow_mut().carry(true);
        let now = self.flight.get();
        self.flight.set(Some(Flight {
            at: now.map_or(self.home_of(spot), |f| f.at),
            speed: now.map_or((0.0, 0.0), |f| f.speed),
            held: true,
        }));
        self.pace();
    }

    /// The user let go of it: it glides to the side that is nearer, or to the
    /// one it was thrown at.
    fn let_go(&self) {
        self.held.set(None);
        let Some(mut flight) = self.flight.get().filter(|f| f.held) else {
            return;
        };
        flight.held = false;
        self.flight.set(Some(flight));
        if let Some((_, work)) = window::pointer_monitor().sides() {
            let part = |v| scale(v, self.dpi.get());
            let right = flight.at.0 + 0.25 * flight.speed.0 >= (work[0] + work[2]) as f32 / 2.0;
            let (high, low) = (work[1] + part(MIDDLE.1 as i32), work[3] - part(FROM_FOOT));
            let y = (flight.at.1 + 0.10 * flight.speed.1) as i32;
            self.home.set(Some(Spot {
                side: if right { work[2] } else { work[0] },
                y: y.clamp(high, low.max(high)),
                right,
            }));
        }
        self.pace();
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
            open.held.set(Some((at, false)));
        }
        WM_LBUTTONUP => {
            let held = open.held.get();
            open.let_go();
            // SAFETY: no pointers.
            unsafe {
                let _ = ReleaseCapture();
            }
            if held.is_some_and(|(_, moved)| !moved) {
                open.clicked();
            }
        }
        WM_CAPTURECHANGED => open.let_go(),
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
            open.flight.set(None);
            open.ghost.borrow_mut().carry(false);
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

/// The skin: white where the light is, icy blue away from it.
fn skin(dc: &ID2D1DeviceContext, from: At, to: At, alpha: f32) -> windows::core::Result<ID2D1Brush> {
    let stops = [
        (0.0, paint_of([255.0, 255.0, 255.0], alpha)),
        (0.45, paint_of([238.0, 246.0, 255.0], alpha)),
        (0.78, paint_of([200.0, 224.0, 255.0], alpha)),
        (1.0, paint_of([140.0, 186.0, 255.0], alpha)),
    ];
    Brush(dc).linear(from, to, &stops)
}

type Done = windows::core::Result<()>;

/// What flies round the ghost, in front of it.
pub fn paint(dc: &ID2D1DeviceContext, g: &Ghost, view: &View) -> Done {
    let (act, t, since, p) = (g.does(), g.t, g.time(), g.pose());
    let there = ghost::ease(g.front() * 2.0 - 1.0);
    if there <= 0.0 {
        return Ok(());
    }
    let b = Brush(dc);
    let way = if view.right { 1.0 } else { -1.0 };
    let body = (view.at.0 + way * SMALLER * p.dx, view.at.1 + SMALLER * p.dy);
    let sparkle = |at: At, size: f32, alpha: f32| {
        // Nothing of it is on the next screen.
        let beyond = (at.0 - view.edge) * way + 2.0 * size;
        let alpha = there
            * alpha
            * if view.free {
                1.0
            } else {
                (-beyond / 6.0).clamp(0.0, 1.0)
            };
        glow(dc, at, size * 1.9, p.light, 0.55 * alpha)?;
        fill(dc, &ghost::star(at, size), &b.solid(white(alpha))?)
    };
    match act {
        Act::Listen => {
            for n in 0..3 {
                let u = (t * 0.8 + n as f32 / 3.0).fract();
                let r = 30.0 + 40.0 * u;
                let strong = there * (1.0 - u) * (0.18 + 0.75 * g.level());
                // The half that is away from the side.
                let half = (0..=40).map(|k| {
                    let a = std::f32::consts::PI * (0.5 + k as f32 / 40.0);
                    (body.0 + way * r * a.cos(), body.1 + r * a.sin())
                });
                let points: Vec<At> = half.collect();
                let (inner, outer) = ((body.0, body.1), (body.0 - way * r, body.1));
                let stops = [(0.0, paint_of(p.light, 0.0)), (0.7, paint_of(p.light, strong))];
                stroke(dc, &points, false, 2.0, &b.linear(inner, outer, &stops)?)?;
            }
        }
        Act::Think if g.desk() < 0.5 => {
            for k in 0..3 {
                let a = t * 2.1 + k as f32 * std::f32::consts::TAU / 3.0;
                let at = (body.0 + 36.0 * a.cos(), body.1 - 6.0 + 12.0 * a.sin());
                // Behind it none is seen.
                let seen = if a.sin() < 0.0 {
                    ghost::ease((a.cos().abs() - 0.55) / 0.3)
                } else {
                    1.0
                };
                sparkle(at, if a.sin() < 0.0 { 3.2 } else { 4.8 }, seen)?;
            }
        }
        Act::Shoot => arrows(dc, (body.0 - way * 27.0, body.1 - 11.0), way, since, p.light)?,
        Act::Done => {
            let left = (1.0 - since / 2.2).max(0.0);
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0 + 0.3;
                let far = 24.0 + 40.0 * ghost::ease(since / 1.1);
                let at = (body.0 + far * a.cos(), body.1 + far * a.sin());
                sparkle(at, 2.6 + 3.4 * left, left)?;
            }
        }
        Act::Ask => {
            // Something to be seen from afar.
            let at = (body.0 - way * 31.0, body.1 - 33.0);
            glow(dc, at, 16.0, p.light, 0.8 * there)?;
            let ink = b.solid(white(there))?;
            fill(dc, &ghost::oval((at.0, at.1 - 4.0), (2.5, 7.0)), &ink)?;
            fill(dc, &ghost::oval((at.0, at.1 + 8.0), (2.4, 2.4)), &ink)?;
        }
        _ => {}
    }
    Ok(())
}

/// Volleys of three arrows that fly off, away from the side, each its own way.
fn arrows(dc: &ID2D1DeviceContext, from: At, way: f32, since: f32, color: [f32; 3]) -> windows::core::Result<()> {
    let b = Brush(dc);
    for k in 0..12usize {
        let (volley, n) = (k / 3, k % 3);
        let born = ghost::SHOT * (volley as f32 + 0.35) + 0.05 * n as f32;
        let u = (since - born) / 0.45;
        if !(0.0..1.0).contains(&u) {
            continue;
        }
        let a = [2.80f32, 3.25, 2.35][n] + 0.08 * (volley % 2) as f32;
        let (dx, dy) = (way * a.cos(), -a.sin());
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

/// The box on its way to the ghost: `ghostly` of it is ghost by now, and so
/// much of it is there.
fn paint_between(dc: &ID2D1DeviceContext, shape: &[At], ghostly: f32, there: f32, t: f32) -> Done {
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
    stroke(dc, shape, true, 1.0, &b.solid(white(0.8 * there))?)
}
