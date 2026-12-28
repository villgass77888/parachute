//! A window on glass: its picture, the light around it, and its real
//! controls, all from one [`Page`]. The window itself decides what is on the
//! page and what a press does.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap1, ID2D1DeviceContext};
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::{RDW_NOCHILDREN, RDW_VALIDATE, RedrawWindow, ScreenToClient};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_DOWN, VK_LBUTTON, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetDlgCtrlID, GetWindowRect, HTCAPTION, HTCLIENT, IsChild, IsWindowVisible, KillTimer, MSG,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetTimer, SetWindowPos, WINDOW_STYLE, WINDOWPOS, WM_CHAR,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_NCHITTEST, WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER, WM_WINDOWPOSCHANGED,
    WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU, WindowFromPoint,
};

use super::aurora::border;
use super::controls::{self, Controls, GlassStyle};
use super::frost::Frost;
use super::glass::{self, APPEARS, Card, Devices, Glowing, Halo, Shape, Surface, grain, plain_card};
use super::letters::Letters;
use super::mark;
use super::paint::high_contrast;
use super::parts::{Painter, Sizes, State, truths};
use super::pill;
use super::wave::Pictures;
use super::window::{self, Window};
use crate::aurora::{self, Aurora, End, Mode, Way};
use crate::glass::Look;
use crate::layout::{self, Page, Part};
use crate::motion::{Calm, Flags, Newcomer, Store};
use crate::theme::{Skin, SystemColors, Theme, scale};
use crate::wave::{self, Kind, Wave};

/// Of a window that is a sheet; with `WS_EX_NOREDIRECTIONBITMAP`.
pub const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);

/// Of the timer that lets lights move.
const BEAT: usize = 0xBEA7;
/// Two ticks of the clock of Windows: about 30 pictures a second.
const BEAT_MS: u32 = 30;
/// Of the timer that a wave runs on. Not one frame right after the other:
/// Windows would give nobody else on this thread a paint or a timer.
const WAVE: usize = 0xBEA8;
/// The least there is. Each frame then waits for the screen.
const WAVE_MS: u32 = 10;
/// Of the timer that everything else moves on, for the same reason as slow.
const MOVE: usize = 0xBEA9;
/// Whether less movement is wanted is asked again after so long.
const ASKED: Duration = Duration::from_secs(2);

thread_local! {
    /// The window that moves. Only one does at a time: the one that the user
    /// touched last.
    static MOVER: Cell<isize> = const { Cell::new(0) };
    /// All sheets there are.
    static SHEETS: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
    static TASK: Cell<bool> = const { Cell::new(false) };
}

fn handle(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

fn invalidate(hwnd: HWND) {
    // SAFETY: any handle may be asked; it paints later.
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(hwnd), None, false);
    }
}

/// The user touched something in this window: it is the one that moves.
pub fn wake(hwnd: HWND) {
    // SAFETY: any handle may be asked.
    if unsafe { IsWindowVisible(hwnd) }.as_bool() {
        MOVER.set(hwnd.0 as isize);
    }
    invalidate(hwnd);
}

/// The question or the listening mark came or went: all windows look again
/// whether they may move.
pub fn look_again() {
    SHEETS.with_borrow(|all| all.iter().for_each(|hwnd| invalidate(handle(*hwnd))));
}

/// A task runs, or not: then no light follows the pointer, which the agent may
/// move.
pub fn task(runs: bool) {
    if TASK.replace(runs) != runs {
        look_again();
    }
}

/// What holds in every window, now.
fn flags() -> Flags {
    Flags {
        task: TASK.get(),
        question: pill::asked().is_some(),
        microphone: mark::visible(),
        moving_light: glass::wave_wanted(),
    }
}

/// What it is painted with; made again when Windows' settings change.
struct Clothes {
    theme: Theme,
    skin: Skin,
    system: Option<SystemColors>,
    look: Look,
    /// Lights may move.
    lively: bool,
}

/// What kind of sheet it is; sizes at 96 DPI.
#[derive(Debug, Clone, Copy)]
pub struct Form {
    /// Of its corners.
    pub radius: i32,
    /// This much of its top moves the window.
    pub header: i32,
    /// Only half the light around it.
    pub half: bool,
    /// While a wave runs a button counts once it can be seen where it is.
    /// These count at once.
    pub at_once: &'static [i32],
    /// These count once the others can be seen as well.
    pub with: &'static [(i32, &'static [i32])],
}

/// A window that appeared so short a time ago gets no wave.
const NEW: Duration = Duration::from_millis(150);
/// What [`Sheet::keep`] keeps is what was there, for so long.
const KEPT: Duration = Duration::from_millis(500);
/// A field comes back in so many seconds.
const BACK: f32 = 0.1;

/// What the window shows, all of it.
struct Shown {
    page: Page,
    states: Vec<State>,
    clock: Option<f32>,
}

/// A wave crosses the window. What it paints is a picture: the page, the
/// controls and what they do are the new ones already.
struct Running {
    wave: Wave,
    since: Instant,
    old: Shown,
    /// None: they have to be made.
    pictures: Option<Pictures>,
    /// The new page is not what is in its picture.
    stale: bool,
    /// Fields that the user has touched: they are back.
    back: Vec<i32>,
}

impl Running {
    fn time(&self) -> f32 {
        self.since.elapsed().as_secs_f32()
    }

    fn solid(&self, part: &Part) -> u8 {
        let there = (self.time() - self.wave.settles(part.at)) / BACK;
        if self.back.contains(&part.id) {
            return 255;
        }
        (there.clamp(0.0, 1.0) * 255.0) as u8
    }
}

pub struct Sheet {
    pub controls: Controls,
    /// Of a page without controls: what each part is like.
    states: RefCell<Option<Vec<State>>>,
    letters: Letters,
    surface: RefCell<Option<Surface>>,
    halo: RefCell<Option<Halo>>,
    /// The blurred picture under it, where Windows makes one.
    frost: RefCell<Option<Frost>>,
    noise: RefCell<Option<ID2D1Bitmap1>>,
    devices: RefCell<Devices>,
    clothes: RefCell<Clothes>,
    page: RefCell<Page>,
    dpi: Cell<u32>,
    /// Something listens or works.
    live: Cell<Option<Mode>>,
    /// Since when it does, where lights may move.
    clock: Cell<Option<Instant>>,
    /// The light on the edge while something does, when it was last moved on,
    /// and whether there is any that moves.
    aurora: RefCell<Aurora>,
    flowed: Cell<Option<Instant>>,
    flows: Cell<bool>,
    /// What goes on ends like this.
    end: Cell<End>,
    /// The timer [`BEAT`] runs, each so many milliseconds.
    beats: Cell<Option<u32>>,
    wave: RefCell<Option<Running>>,
    /// What it showed, a moment ago.
    kept: RefCell<Option<(Instant, Shown)>>,
    appeared: Cell<Option<Instant>>,
    /// What is on its way. A new one has everything where it goes.
    store: RefCell<Store>,
    /// Another page has come, and this is what was on the one before.
    turned: RefCell<Option<Vec<Part>>>,
    /// The last frame.
    last: Cell<Option<Instant>>,
    /// The timer [`MOVE`] runs.
    moves: Cell<bool>,
    /// How much may move, and since when that is known.
    calm: Cell<Option<(Instant, Calm)>>,
    /// The page asks for a yes: it shows what is, at once.
    guarded: Cell<bool>,
    pointer: Cell<(i32, i32)>,
    form: Form,
    /// Last, so that it goes last.
    pub window: Window,
}

/// The message presses a button, or in a field the one Enter stands for.
fn presses(msg: &MSG, typed: bool) -> bool {
    let key = |keys: &[VIRTUAL_KEY]| keys.iter().any(|k| msg.wParam.0 == usize::from(k.0));
    match msg.message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => !typed,
        WM_KEYDOWN => key(&[VK_RETURN]) || !typed && key(&[VK_SPACE, VK_LEFT, VK_UP, VK_RIGHT, VK_DOWN]),
        _ => false,
    }
}

/// The parts of a page that has come. What was there before, just so, stays.
fn newcomers(parts: &[Part], before: &[Part]) -> Vec<Newcomer> {
    let was_there = |part: &Part| {
        let same = |b: &Part| (b.id, b.at, &b.kind, &b.text) == (part.id, part.at, &part.kind, &part.text);
        before.iter().any(same)
    };
    let new = |part: &Part| Newcomer {
        id: part.id,
        at: part.at,
        steady: layout::steady(part, parts) || was_there(part),
    };
    parts.iter().map(new).collect()
}

fn clothes(devices: &Devices) -> Result<Clothes, String> {
    let (theme, system) = (glass::theme(), high_contrast());
    let facts = glass::facts(devices.kind);
    Ok(Clothes {
        theme,
        skin: Skin::new(theme, system),
        system,
        look: crate::glass::look(&facts).ok_or("this computer cannot draw the window")?,
        lively: crate::glass::lively(&facts),
    })
}

impl Sheet {
    pub fn new(window: Window, dpi: u32, form: Form) -> Result<Sheet, String> {
        let said = |e: windows::core::Error| format!("glass: {e}");
        let devices = Devices::shared().map_err(said)?;
        let sheet = Sheet {
            controls: Controls::new(window.hwnd),
            states: RefCell::new(None),
            letters: Letters::new().map_err(said)?,
            surface: RefCell::new(None),
            halo: RefCell::new(None),
            frost: RefCell::new(None),
            noise: RefCell::new(None),
            clothes: RefCell::new(clothes(&devices)?),
            devices: RefCell::new(devices),
            page: RefCell::new(Page {
                size: (1, 1),
                parts: Vec::new(),
            }),
            dpi: Cell::new(dpi),
            live: Cell::new(None),
            clock: Cell::new(None),
            aurora: RefCell::default(),
            flowed: Cell::new(None),
            flows: Cell::new(false),
            end: Cell::default(),
            beats: Cell::new(None),
            wave: RefCell::new(None),
            kept: RefCell::new(None),
            appeared: Cell::new(None),
            store: RefCell::default(),
            turned: RefCell::default(),
            last: Cell::new(None),
            moves: Cell::new(false),
            calm: Cell::new(None),
            guarded: Cell::new(false),
            pointer: Cell::default(),
            form,
            window,
        };
        SHEETS.with_borrow_mut(|all| all.push(sheet.window.hwnd.0 as isize));
        sheet.restyle(dpi)?;
        Ok(sheet)
    }

    pub fn dpi(&self) -> u32 {
        self.dpi.get()
    }

    /// How large text is.
    pub fn sizes(&self) -> Sizes<'_> {
        Sizes(&self.letters)
    }

    /// Windows' settings, the look or the scale are not what they were.
    pub fn restyle(&self, dpi: u32) -> Result<(), String> {
        self.end_wave();
        self.rest();
        self.dpi.set(dpi);
        let new = clothes(&self.devices.borrow())?;
        self.controls.style(GlassStyle::new(dpi, &new.skin.glass));
        self.clothes.replace(new);
        self.noise.replace(None);
        self.light();
        self.repaint();
        Ok(())
    }

    /// Have a light around the card, or none, as the look says.
    fn light(&self) {
        let wanted = matches!(
            self.clothes.borrow().look,
            Look::Painted { halo: true, .. } | Look::Live { .. }
        );
        let mut halo = self.halo.borrow_mut();
        if !wanted {
            *halo = None;
        } else if halo.is_none() {
            // Without it the card has an outer line.
            let made = Halo::new(&self.devices.borrow(), self.window.hwnd);
            *halo = made.map_err(|e| eprintln!("{e}")).ok();
        }
        // Not in a low window: the words in it are few and small, and the
        // question before a risky step is one.
        let wanted = matches!(self.clothes.borrow().look, Look::Live { .. }) && !self.form.half;
        let mut frost = self.frost.borrow_mut();
        if !wanted {
            *frost = None;
        } else if frost.is_none() {
            let made = Frost::new(self.window.hwnd);
            *frost = made.map_err(|e| eprintln!("{e}")).ok();
        }
    }

    /// A page that asks for a yes, or whether the user is sure, stays still.
    /// Say it before the page is set.
    pub fn guard(&self, on: bool) {
        self.guarded.set(on);
    }

    /// Everything is where it goes, and the clock stops.
    fn rest(&self) {
        self.store.replace(Store::default());
        self.calm.set(None);
        self.stop_moving();
    }

    fn stop_moving(&self) {
        if MOVER.get() == self.window.hwnd.0 as isize {
            MOVER.set(0);
        }
        if self.moves.replace(false) {
            // SAFETY: our own window and timer.
            let _ = unsafe { KillTimer(Some(self.window.hwnd), MOVE) };
        }
    }

    /// How much may move in this window, whatever is on its page.
    fn calm(&self) -> Calm {
        if let Some((since, calm)) = self.calm.get()
            && since.elapsed() < ASKED
        {
            return calm;
        }
        let calm = crate::glass::calm(&glass::facts(self.devices.borrow().kind));
        self.calm.set(Some((Instant::now(), calm)));
        calm
    }

    /// Windows shows more or less movement than before. Unlike `restyle` it
    /// leaves what is being typed alone.
    pub fn ask_calm(&self) {
        self.calm.set(None);
        let lively = crate::glass::lively(&glass::facts(self.devices.borrow().kind));
        self.set_lively(lively);
        self.repaint();
    }

    /// Lights may run by themselves, or not: one that runs ends.
    pub fn set_lively(&self, lively: bool) {
        self.clothes.borrow_mut().lively = lively;
        if !lively {
            self.end_wave();
        }
        self.follow();
    }

    /// A light runs by itself; for the tests.
    pub fn running(&self) -> bool {
        self.clock.get().is_some() || self.wave.borrow().is_some()
    }

    /// The same for now: only the window that was touched last moves.
    fn calm_now(&self) -> Calm {
        let (mover, own) = (MOVER.get(), self.window.hwnd.0 as isize);
        // SAFETY: our own window.
        let there = unsafe { IsWindowVisible(self.window.hwnd) }.as_bool();
        if self.guarded.get() || !there || mover != 0 && mover != own {
            Calm::Still
        } else {
            self.calm()
        }
    }

    /// The window under the pointer, if it is this one or in it, and where the
    /// pointer is, at 96 DPI.
    fn under(&self) -> Option<(HWND, (f32, f32))> {
        let mut at = POINT::default();
        // SAFETY: a valid out pointer; any place may be asked for its window.
        unsafe {
            GetCursorPos(&mut at).ok()?;
            let there = WindowFromPoint(at);
            if there != self.window.hwnd && !IsChild(self.window.hwnd, there).as_bool() {
                return None;
            }
            let _ = ScreenToClient(self.window.hwnd, &mut at);
            let unit = |v: i32| v as f32 * 96.0 / self.dpi.get().max(1) as f32;
            Some((there, (unit(at.x), unit(at.y))))
        }
    }

    /// The pointer moved over it. Only a light needs to know: what is under it
    /// says so itself.
    fn pointed(&self) {
        let mut at = POINT::default();
        // SAFETY: a valid out pointer.
        let _ = unsafe { GetCursorPos(&mut at) };
        if self.pointer.replace((at.x, at.y)) == (at.x, at.y) || self.states.borrow().is_some() {
            return;
        }
        let flags = flags();
        let light = flags.moving_light && !flags.task && !flags.question && !flags.microphone;
        if light && !self.guarded.get() && self.calm() == Calm::Full {
            wake(self.window.hwnd);
        }
    }

    /// One frame further. As long as something moves the next one comes.
    fn go_on(&self, page: &Page, states: &[State], at: Option<(f32, f32)>) {
        // SAFETY: no pointers.
        let held = unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        let truths = truths(&page.parts, states, at.filter(|_| held));
        let now = Instant::now();
        let since = self
            .last
            .replace(Some(now))
            .map_or(0.0, |last| (now - last).as_secs_f32());
        let moves = {
            let mut store = self.store.borrow_mut();
            if let Some(id) = self.controls.entered() {
                store.tap(id);
            }
            store.aim(&truths, at, flags(), self.calm_now());
            if let Some(before) = self.turned.take() {
                store.enter(&newcomers(&page.parts, &before));
            }
            store.step(since)
        };
        if !moves {
            return self.stop_moving();
        }
        MOVER.set(self.window.hwnd.0 as isize);
        if !self.moves.replace(true) {
            // SAFETY: our own window and timer.
            unsafe { SetTimer(Some(self.window.hwnd), MOVE, WAVE_MS, None) };
        }
    }

    /// The screen has taken the last frame: there is room for one more.
    fn free(&self) -> bool {
        self.surface.borrow().as_ref().is_none_or(Surface::free)
    }

    /// Something moves in it; for the tests.
    pub fn moving(&self) -> bool {
        self.moves.get()
    }

    /// There is light at the pointer; for the tests.
    pub fn lit(&self) -> bool {
        self.store.borrow().light().is_some()
    }

    /// It shows just this already.
    pub fn shows(&self, page: &Page, live: Option<Mode>) -> bool {
        self.live.get() == live && *self.page.borrow() == *page
    }

    /// The page that is set next is another one: it flows in.
    pub fn turns(&self) {
        // SAFETY: our own window.
        if unsafe { IsWindowVisible(self.window.hwnd) }.as_bool() {
            self.turned.replace(Some(self.page.borrow().parts.clone()));
        }
    }

    /// What goes on in it was done when it ends next, and not stopped. Say it
    /// before the page is set.
    pub fn is_done(&self) {
        self.end.set(End::Done);
    }

    /// A step is done, or an answer has come: all of the light, for a moment.
    pub fn spur(&self) {
        self.aurora.borrow_mut().spur();
    }

    /// Light runs round the edge once: something has come into use. Not in a
    /// low window, where the words about who receives something are in its way.
    pub fn once(&self) {
        if layout::under_light(&self.page.borrow(), aurora::REACH as i32) {
            return;
        }
        self.aurora.borrow_mut().once();
        self.flows.set(true);
        self.follow();
        self.repaint();
    }

    fn lives(&self, live: Option<Mode>) {
        let end = self.end.take();
        self.live.set(live);
        let mut aurora = self.aurora.borrow_mut();
        aurora.rest(!self.form.half && !self.guarded.get());
        match live {
            Some(mode) => aurora.begin(mode),
            None => aurora.end(end),
        }
    }

    /// What is in the window now. Place it when its size changed.
    pub fn set(&self, page: Page, live: Option<Mode>) {
        self.lives(live);
        self.controls.show(&page);
        if let Some(running) = self.wave.borrow_mut().as_mut() {
            running.stale = true;
            if self.page.borrow().size != page.size {
                running.wave = running.wave.resized(page.size);
                running.pictures = None;
            }
        }
        self.page.replace(page);
        self.fade();
        self.follow();
        self.repaint();
    }

    /// How loud it is now: nothing else in the window changes.
    pub fn hear(&self, levels: &[u8]) {
        for part in &mut self.page.borrow_mut().parts {
            if let layout::Kind::Bars(bars) = &mut part.kind {
                let n = bars.len().min(levels.len());
                *bars = levels[levels.len() - n..].to_vec();
            }
        }
        self.loud(levels);
        if let Some(running) = self.wave.borrow_mut().as_mut() {
            running.stale = true;
        }
        self.repaint();
    }

    fn loud(&self, levels: &[u8]) {
        let last = levels.last().map_or(0.0, |level| f32::from(*level) / 255.0);
        self.aurora.borrow_mut().hear(last);
    }

    fn shown(&self) -> Shown {
        let page = self.page.borrow().clone();
        Shown {
            states: self.controls.stand_ins(&page, self.under().map(|u| u.0)),
            page,
            clock: self.clock.get().map(|since| since.elapsed().as_secs_f32()),
        }
    }

    /// What is there now is what the next wave starts from, if one comes soon.
    /// For a change that takes several steps.
    pub fn keep(&self) {
        if self.may_wave() {
            self.kept.replace(Some((Instant::now(), self.shown())));
        }
    }

    fn may_wave(&self) -> bool {
        let clothes = self.clothes.borrow();
        wave::allowed(clothes.look, clothes.lively, glass::wave_wanted())
            // SAFETY: our own window.
            && unsafe { IsWindowVisible(self.window.hwnd) }.as_bool()
            && self.appeared.get().is_none_or(|at| at.elapsed() >= NEW)
            && !controls::composing()
            && pill::asked().is_none()
            && self.devices.borrow().wave().is_some()
    }

    /// [`Sheet::set`], and light crosses the window from `from`, where it
    /// happened. All that is new is there at once, as without it.
    pub fn set_waving(&self, page: Page, live: Option<Mode>, kind: Kind, from: (i32, i32)) {
        let kept = self.kept.take().filter(|(at, _)| at.elapsed() < KEPT);
        if !self.may_wave() {
            return self.set(page, live);
        }
        // One that has only begun still shows what was there before it.
        let begun = self.wave.take().filter(|r| r.wave.pulls(r.time())).map(|r| r.old);
        let old = begun.or(kept.map(|(_, old)| old)).unwrap_or_else(|| self.shown());
        self.wave.replace(Some(Running {
            wave: Wave::new(kind, page.size, self.form.radius, from),
            since: Instant::now(),
            old,
            pictures: None,
            stale: true,
            back: Vec::new(),
        }));
        // What moves goes on from where the wave leaves it.
        self.rest();
        self.turned.take();
        // SAFETY: our own window and timer.
        unsafe { SetTimer(Some(self.window.hwnd), WAVE, WAVE_MS, None) };
        self.set(page, live);
    }

    /// The fields are as solid as the wave says; all of them without one.
    fn fade(&self) {
        let (wave, page) = (self.wave.borrow(), self.page.borrow());
        self.controls.fade(|id| {
            let part = page.parts.iter().find(|p| p.id == id);
            wave.as_ref().zip(part).map_or(255, |(r, part)| r.solid(part))
        });
    }

    pub fn waving(&self) -> bool {
        self.wave.borrow().is_some()
    }

    pub fn end_wave(&self) {
        if self.wave.take().is_some() {
            // SAFETY: our own window and timer.
            let _ = unsafe { KillTimer(Some(self.window.hwnd), WAVE) };
            self.store.replace(Store::default());
            self.fade();
            // They start where the picture had them.
            self.clock.set(self.clock.get().map(|_| Instant::now()));
            self.repaint();
        }
    }

    /// Tab, Enter and Esc. True when `msg` is done with.
    pub fn takes(&self, msg: &MSG) -> bool {
        if let Some(running) = self.wave.borrow_mut().as_mut() {
            // SAFETY: any handle may be asked.
            let id = unsafe { GetDlgCtrlID(msg.hwnd) };
            let page = self.page.borrow();
            if let Some(part) = page.parts.iter().find(|p| p.kind.is_used() && p.id == id) {
                let typed = matches!(part.kind, layout::Kind::Field(_) | layout::Kind::Area(_));
                if self.too_early(running, &page, id, presses(msg, typed)) {
                    return true;
                }
                if matches!(msg.message, WM_KEYDOWN | WM_CHAR | WM_LBUTTONDOWN) {
                    running.stale = true;
                    if typed && !running.back.contains(&id) {
                        running.back.push(id);
                    }
                }
            }
        }
        self.fade();
        self.controls.takes(msg)
    }

    /// The user cannot see yet what they press.
    fn too_early(&self, running: &Running, page: &Page, id: i32, presses: bool) -> bool {
        let now = running.time();
        let there = |id: i32| {
            let part = page.parts.iter().find(|p| p.id == id);
            part.is_none_or(|p| now >= running.wave.settles(p.at))
        };
        let others = self.form.with.iter().filter(|(of, _)| *of == id);
        let all = || there(id) && others.flat_map(|(_, ids)| *ids).all(|id| there(*id));
        presses && !self.form.at_once.contains(&id) && !all()
    }

    /// What is in a window that has no controls at all: the parts are only
    /// painted. True when the picture is there.
    pub fn set_painted(&self, page: Page, states: Vec<State>, live: Option<Mode>) -> bool {
        if self.live.get() != live {
            self.lives(live);
            self.follow();
        }
        let levels = page.parts.iter().find_map(|p| match &p.kind {
            layout::Kind::Bars(levels) => Some(levels),
            _ => None,
        });
        if let Some(levels) = levels {
            self.loud(levels);
        }
        self.states.replace(Some(states));
        self.page.replace(page);
        self.paint()
    }

    /// Where a part of the page is in the window, in pixels.
    pub fn place_of(&self, id: i32) -> Option<RECT> {
        let page = self.page.borrow();
        let part = page.parts.iter().find(|p| p.id == id)?;
        let [x, y, w, h] = part.at.map(|v| scale(v, self.dpi.get()));
        Some(RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        })
    }

    /// The middle of a part, at 96 DPI.
    pub fn middle_of(&self, id: i32) -> Option<(i32, i32)> {
        self.page.borrow().middle_of(id)
    }

    /// It came on screen: let it appear softly. Nothing moves, so everything
    /// is in its place from the first moment.
    pub fn appear(&self) {
        self.appeared.set(Some(Instant::now()));
        if self.clothes.borrow().lively && glass::wave_wanted() {
            // Made now, so that the first wave does not stumble.
            let devices = self.devices.borrow();
            let _ = (devices.wave(), devices.aurora());
        }
        if glass::moves() {
            if let Some(surface) = self.surface.borrow().as_ref() {
                surface.appear();
            }
            if let Some(halo) = self.halo.borrow().as_ref() {
                halo.appear();
            }
            if let Some(frost) = self.frost.borrow().as_ref() {
                frost.appear(APPEARS);
            }
        }
    }

    /// In pixels.
    pub fn size(&self) -> (i32, i32) {
        let (w, h) = self.page.borrow().size;
        (scale(w, self.dpi.get()), scale(h, self.dpi.get()))
    }

    /// Put its left top corner there.
    pub fn place(&self, (x, y): (i32, i32)) {
        let (w, h) = self.size();
        // SAFETY: our own window.
        unsafe {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.window.hwnd, None, x, y, w, h, flags);
        }
        self.repaint();
    }

    /// Paint it soon.
    pub fn repaint(&self) {
        invalidate(self.window.hwnd);
    }

    /// Lights move only in a window that is there.
    fn keep_time(&self, there: bool) {
        let there = there && self.clothes.borrow().lively;
        let live = there && self.live.get().is_some();
        if live != self.clock.get().is_some() {
            self.clock.set(live.then(Instant::now));
        }
        // What goes on is over, but its light is not gone yet.
        let wanted = live || there && self.flows.get();
        let brisk = self.flows.get() && self.aurora.borrow().brisk();
        let every = wanted.then_some(if brisk { WAVE_MS } else { BEAT_MS });
        if every == self.beats.replace(every) {
            return;
        }
        // SAFETY: our own window and timer.
        unsafe {
            if let Some(every) = every {
                SetTimer(Some(self.window.hwnd), BEAT, every, None);
            } else {
                let _ = KillTimer(Some(self.window.hwnd), BEAT);
            }
        }
    }

    /// The light goes where the window is, and only while that is there.
    fn follow(&self) {
        // SAFETY: our own window.
        let there = unsafe { IsWindowVisible(self.window.hwnd) }.as_bool();
        self.keep_time(there);
        if !there {
            self.end_wave();
            self.rest();
            self.turned.take();
            self.aurora.borrow_mut().put_out();
            self.flows.set(false);
        }
        if let Ok(frost) = self.frost.try_borrow()
            && let Some(frost) = frost.as_ref()
        {
            let mut r = RECT::default();
            // SAFETY: our own window and a valid out pointer.
            if there && unsafe { GetWindowRect(self.window.hwnd, &mut r) }.is_ok() {
                let at = [r.left, r.top, r.right - r.left, r.bottom - r.top];
                let radius = self.form.radius as f32 * self.dpi.get() as f32 / 96.0;
                frost.follow(self.window.hwnd, at, radius);
            } else {
                frost.hide();
            }
        }
        let Ok(mut halo) = self.halo.try_borrow_mut() else {
            return;
        };
        let Some(halo) = halo.as_mut() else { return };
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        let there =
            unsafe { IsWindowVisible(self.window.hwnd).as_bool() && GetWindowRect(self.window.hwnd, &mut r).is_ok() };
        if there {
            let glow = Glowing {
                card: (0.0, 0.0),
                radius: self.form.radius as f32,
                theme: self.clothes.borrow().theme,
                more: false,
                half: self.form.half,
            };
            let at = [r.left, r.top, r.right - r.left, r.bottom - r.top];
            if let Err(e) = halo.follow(at, self.dpi.get(), glow) {
                eprintln!("light: {e}");
            }
            self.light_lives(halo);
        } else {
            halo.put_out();
        }
        halo.show(there);
    }

    /// How lights that run by themselves are painted here now. Never ask while
    /// the question itself is being painted.
    fn way(&self) -> Way {
        let clothes = self.clothes.borrow();
        aurora::way(
            clothes.look,
            clothes.lively,
            flags(),
            self.guarded.get(),
            self.live.get(),
        )
    }

    /// The light around the window knows whether something goes on in it.
    fn light_lives(&self, halo: &mut Halo) {
        // SAFETY: our own window. What nobody sees lights up when it is shown.
        if !unsafe { IsWindowVisible(self.window.hwnd) }.as_bool() {
            return;
        }
        let live = self.live.get();
        if live.is_none() && halo.lit() == (0.0, false) {
            return;
        }
        let moves = self.way() == Way::Flows;
        if let Err(e) = halo.live(live.is_some(), moves, live == Some(Mode::Working)) {
            eprintln!("light: {e}");
        }
    }

    /// The light on the edge, one frame further.
    fn flow(&self) -> (Way, Option<aurora::Shown>) {
        if self.aurora.borrow().idle() {
            self.flowed.set(None);
            self.flows.set(false);
            return (Way::Never, None);
        }
        let way = self.way();
        let now = Instant::now();
        let since = self
            .flowed
            .replace(Some(now))
            .map_or(0.0, |last| (now - last).as_secs_f32());
        let mut aurora = self.aurora.borrow_mut();
        let shown = match way {
            Way::Flows => {
                aurora.light_up();
                self.flows.set(aurora.step(since));
                aurora.now()
            }
            _ => {
                aurora.put_out();
                self.flows.set(false);
                aurora.mode().filter(|_| way != Way::Never).map(aurora::Shown::still)
            }
        };
        (way, shown)
    }

    /// Some light still flows round its edge; for the tests.
    pub fn flowing(&self) -> bool {
        self.flows.get()
    }

    /// Nothing goes on, and only the slow light in the corners drifts; for the
    /// tests.
    pub fn resting(&self) -> bool {
        self.flows.get() && self.aurora.borrow().mode() == Some(aurora::Mode::Resting)
    }

    /// How much of the light around it is there because something goes on in
    /// it, and whether that breathes; for the tests.
    pub fn halo_lit(&self) -> Option<(f32, bool)> {
        self.halo.borrow().as_ref().map(Halo::lit)
    }

    /// The card itself, `w` wide and `h` high.
    fn card(&self, dc: &ID2D1DeviceContext, (w, h): (f32, f32), radius: f32) -> windows::core::Result<()> {
        let mut noise = self.noise.borrow_mut();
        let noise = match noise.as_ref() {
            Some(noise) => noise,
            None => noise.insert(grain(dc)?),
        };
        let card = Card {
            shape: Shape([0.0, 0.0, w, h], radius),
            theme: self.clothes.borrow().theme,
            calm: self.form.half,
            alone: self.halo.borrow().is_none(),
            tint: match self.frost.borrow().is_some() {
                true => crate::glass::clear(self.clothes.borrow().theme, self.guarded.get()),
                false => 1000,
            },
        };
        card.paint(dc, noise)
    }

    /// One frame of the wave, and `light` over it. False when there is none, or
    /// no more.
    fn draw_wave(&self, surface: &Surface, light: Option<&aurora::Block>) -> windows::core::Result<bool> {
        let mut running = self.wave.borrow_mut();
        let Some(running) = running.as_mut() else {
            return Ok(false);
        };
        let (devices, dpi) = (self.devices.borrow(), self.dpi.get());
        // The question before a risky step has the user's eyes for itself.
        let over = running.time() >= running.wave.end || pill::asked().is_some();
        let Some(pass) = devices.wave().filter(|_| !over) else {
            return Ok(false);
        };
        let clothes = self.clothes.borrow();
        let page = self.page.borrow();
        let size = (page.size.0 as f32, page.size.1 as f32);
        let radius = self.form.radius as f32;
        let paint = |dc: &ID2D1DeviceContext, shown: &Shown| {
            // The corners too: the shader cuts them. Not where the card can be
            // seen through: twice as much of it would be another colour.
            if self.frost.borrow().is_none() {
                self.card(dc, size, 0.0)?;
            }
            self.card(dc, size, radius)?;
            let painter = Painter {
                dc,
                letters: &self.letters,
                skin: &clothes.skin,
                card: Shape([0.0, 0.0, size.0, size.1], radius),
                clock: shown.clock,
                store: None,
            };
            painter.paint(&shown.page.parts, &shown.states)
        };
        let dc = surface.dc();
        let pictures = match running.pictures.take() {
            Some(there) => there,
            None => {
                let new = pass.pictures(dc, surface.pixels(), dpi)?;
                new.paint(dc, 0, |dc| paint(dc, &running.old))?;
                running.stale = true;
                new
            }
        };
        if std::mem::take(&mut running.stale) {
            let new = Shown {
                page: page.clone(),
                states: self.controls.stand_ins(&page, self.under().map(|u| u.0)),
                clock: self.clock.get().map(|_| 0.0),
            };
            pictures.paint(dc, 1, |dc| paint(dc, &new))?;
        }
        let part = dpi as f32 / 96.0;
        let block = running.wave.block(
            running.time(),
            pictures.size,
            part,
            clothes.theme,
            &clothes.skin.glass.prism,
        );
        surface.wave_frame(|onto| {
            pass.draw(onto, &pictures, &block)?;
            match devices.aurora().zip(light) {
                Some((pass, light)) => pass.draw(onto, surface.pixels(), light),
                None => Ok(()),
            }
        })?;
        running.pictures = Some(pictures);
        Ok(true)
    }

    fn draw(&self) -> windows::core::Result<()> {
        let (size, dpi) = (self.size(), self.dpi.get());
        let mut surface = self.surface.borrow_mut();
        let surface = match surface.as_mut() {
            Some(surface) => {
                surface.resize(size, dpi)?;
                surface
            }
            None => surface.insert(Surface::new(&self.devices.borrow(), self.window.hwnd, size, dpi)?),
        };
        let (way, shown) = self.flow();
        // SAFETY: our own window.
        self.keep_time(unsafe { IsWindowVisible(self.window.hwnd) }.as_bool());
        if let Ok(mut halo) = self.halo.try_borrow_mut()
            && let Some(halo) = halo.as_mut()
        {
            self.light_lives(halo);
        }
        let (theme, radius) = (self.clothes.borrow().theme, self.form.radius as f32);
        let devices = self.devices.borrow().clone();
        // On a pill one brush is enough.
        let round = 2 * self.form.radius >= self.page.borrow().size.1;
        let pass = devices.aurora().filter(|_| way == Way::Flows && !round);
        let block = shown
            .filter(|_| pass.is_some())
            .map(|shown| shown.block(surface.pixels(), dpi as f32 / 96.0, radius, theme));
        match self.draw_wave(surface, block.as_ref()) {
            Ok(true) => {
                self.fade();
                return Ok(());
            }
            Ok(false) => {}
            // The page is there without it as well.
            Err(e) => eprintln!("wave: {e}"),
        }
        self.end_wave();
        let (page, clothes) = (self.page.borrow(), self.clothes.borrow());
        let painted = self.states.borrow().clone();
        let moving = painted.is_none();
        let under = self.under();
        let states = painted.unwrap_or_else(|| self.controls.states(&page, under.map(|u| u.0)));
        if moving {
            self.go_on(&page, &states, under.map(|u| u.1));
        }
        let store = self.store.borrow();
        let pixels = surface.pixels();
        let over = pass
            .zip(block)
            .map(|(pass, block)| move |onto: &ID3D11Texture2D| pass.draw(onto, pixels, &block));
        let edge = shown.filter(|_| over.is_none());
        let draw = |dc: &ID2D1DeviceContext| {
            let (w, h) = (page.size.0 as f32, page.size.1 as f32);
            let card = Shape([0.0, 0.0, w, h], radius);
            match &clothes.system {
                Some(colors) => plain_card(dc, [0.0, 0.0, w, h], colors)?,
                None => self.card(dc, (w, h), radius)?,
            }
            if let Some(edge) = &edge {
                border(dc, card, edge, theme, way != Way::Line)?;
            }
            let painter = Painter {
                dc,
                letters: &self.letters,
                skin: &clothes.skin,
                card,
                clock: self.clock.get().map(|since| since.elapsed().as_secs_f32()),
                store: moving.then_some(&*store),
            };
            painter.paint(&page.parts, &states)
        };
        surface.frame_under(draw, over)
    }

    /// Answer WM_PAINT. False when there is no picture.
    pub fn paint(&self) -> bool {
        // SAFETY: our own window.
        unsafe {
            // Not the fields in it: they still have to paint themselves.
            let _ = RedrawWindow(Some(self.window.hwnd), None, None, RDW_VALIDATE | RDW_NOCHILDREN);
        }
        let Err(first) = self.draw() else { return true };
        // The graphics card may have gone, or its driver was changed: once
        // more, with everything new.
        eprintln!("glass: {first}");
        self.surface.replace(None);
        self.halo.replace(None);
        self.noise.replace(None);
        let failed = self.devices.borrow().clone();
        let Ok(devices) = failed.after() else {
            // Nothing asks again by itself; the next message does.
            self.rest();
            return false;
        };
        self.devices.replace(devices);
        // Another device may be able to do less.
        if let Ok(new) = clothes(&self.devices.borrow()) {
            self.clothes.replace(new);
        }
        self.light();
        self.follow();
        if let Err(e) = self.draw() {
            eprintln!("glass: {e}");
            self.rest();
            return false;
        }
        true
    }

    /// The messages that are the same in every sheet. None: it is not one of
    /// them, or Windows has to handle it too.
    pub fn message(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match msg {
            WM_PAINT => {
                self.paint();
            }
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_TIMER if matches!(wparam.0, BEAT | WAVE | MOVE) && !self.free() => {}
            WM_TIMER if matches!(wparam.0, BEAT | WAVE) => self.repaint(),
            WM_TIMER if wparam.0 == MOVE => {
                if MOVER.get() != self.window.hwnd.0 as isize {
                    // Another window was touched: this one is done at once.
                    self.stop_moving();
                }
                self.repaint();
            }
            // Of a control in it, too. Windows still has to set the pointer.
            WM_SETCURSOR => {
                self.pointed();
                return None;
            }
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                controls::tell_leaving(self.window.hwnd, msg == WM_NCMOUSEMOVE);
                self.pointed();
                return None;
            }
            WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
                self.repaint();
                return None;
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return Some(self.controls.colors(wparam)),
            // `paint` paints the buttons.
            WM_DRAWITEM => {}
            WM_NCHITTEST => {
                let (x, y) = point();
                let mut at = POINT { x, y };
                // SAFETY: our own window and a valid in and out pointer.
                unsafe {
                    let _ = ScreenToClient(self.window.hwnd, &mut at);
                }
                let header = (0..scale(self.form.header, self.dpi.get())).contains(&at.y);
                let answer = if header { HTCAPTION } else { HTCLIENT };
                return Some(LRESULT(answer as isize));
            }
            WM_LBUTTONDOWN if self.controls.strip(&self.page.borrow(), point()) => {}
            WM_WINDOWPOSCHANGED => {
                // SAFETY: Windows passes the change.
                let change = unsafe { &*(lparam.0 as *const WINDOWPOS) };
                if change.flags.contains(SWP_SHOWWINDOW) {
                    self.controls.came_on_screen();
                }
                self.follow();
                return None;
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd
    }

    /// It is there and can be used, but is not seen yet: the ghost still turns
    /// into it.
    pub fn cover(&self, on: bool) {
        let halo = self.halo.borrow().as_ref().map(Halo::hwnd);
        let frost = self.frost.borrow().as_ref().map(Frost::hwnd);
        for hwnd in [Some(self.window.hwnd), halo, frost].into_iter().flatten() {
            window::cloak(hwnd, on);
        }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        self.stop_moving();
        let own = self.window.hwnd.0 as isize;
        let _ = SHEETS.try_with(|all| all.borrow_mut().retain(|hwnd| *hwnd != own));
    }
}
