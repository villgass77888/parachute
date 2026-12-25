//! A window on glass: its picture, the light around it, and its real
//! controls, all from one [`Page`]. The window itself decides what is on the
//! page and what a press does.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Gdi::{RDW_NOCHILDREN, RDW_VALIDATE, RedrawWindow, ScreenToClient};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTCAPTION, HTCLIENT, IsWindowVisible, KillTimer, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetTimer, SetWindowPos, WINDOW_STYLE, WINDOWPOS, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND,
    WM_LBUTTONDOWN, WM_NCHITTEST, WM_PAINT, WM_TIMER, WM_WINDOWPOSCHANGED, WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU,
};

use super::controls::{Controls, GlassStyle};
use super::glass::{self, Card, Devices, Glowing, Halo, Shape, Surface, grain, plain_card};
use super::letters::Letters;
use super::paint::high_contrast;
use super::parts::{Painter, Sizes, State};
use super::window::Window;
use crate::glass::{Device, Look};
use crate::layout::Page;
use crate::theme::{Skin, SystemColors, Theme, scale};

/// Of a window that is a sheet; with `WS_EX_NOREDIRECTIONBITMAP`.
pub const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);

/// Of the timer that lets lights move.
const BEAT: usize = 0xBEA7;
const BEAT_MS: u32 = 33;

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
}

pub struct Sheet {
    pub controls: Controls,
    /// Of a page without controls: what each part is like.
    states: RefCell<Option<Vec<State>>>,
    letters: Letters,
    surface: RefCell<Option<Surface>>,
    halo: RefCell<Option<Halo>>,
    noise: RefCell<Option<ID2D1Bitmap1>>,
    devices: RefCell<Devices>,
    clothes: RefCell<Clothes>,
    page: RefCell<Page>,
    dpi: Cell<u32>,
    /// Something listens or works: the light is warm.
    live: Cell<bool>,
    /// Since when lights move.
    clock: Cell<Option<Instant>>,
    form: Form,
    /// Last, so that it goes last.
    pub window: Window,
}

fn clothes(devices: &Devices) -> Result<Clothes, String> {
    let (theme, system) = (glass::theme(), high_contrast());
    let facts = glass::facts(devices.kind);
    Ok(Clothes {
        theme,
        skin: Skin::new(theme, system),
        system,
        look: crate::glass::look(&facts).ok_or("this computer cannot draw the window")?,
        // It costs too much without a graphics card, and over a network.
        lively: facts.animations && !facts.battery_saver && !facts.remote && devices.kind == Device::Hardware,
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
            noise: RefCell::new(None),
            clothes: RefCell::new(clothes(&devices)?),
            devices: RefCell::new(devices),
            page: RefCell::new(Page {
                size: (1, 1),
                parts: Vec::new(),
            }),
            dpi: Cell::new(dpi),
            live: Cell::new(false),
            clock: Cell::new(None),
            form,
            window,
        };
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
    }

    /// It shows just this already.
    pub fn shows(&self, page: &Page, live: bool) -> bool {
        self.live.get() == live && *self.page.borrow() == *page
    }

    /// What is in the window now. Place it when its size changed.
    pub fn set(&self, page: Page, live: bool) {
        self.live.set(live);
        self.controls.show(&page);
        self.page.replace(page);
        self.follow();
        self.repaint();
    }

    /// What is in a window that has no controls at all: the parts are only
    /// painted. True when the picture is there.
    pub fn set_painted(&self, page: Page, states: Vec<State>) -> bool {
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

    /// It came on screen: let it appear softly. Nothing moves, so everything
    /// is in its place from the first moment.
    pub fn appear(&self) {
        if glass::moves() {
            if let Some(surface) = self.surface.borrow().as_ref() {
                surface.appear();
            }
            if let Some(halo) = self.halo.borrow().as_ref() {
                halo.appear();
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
        // SAFETY: our own window.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.window.hwnd), None, false);
        }
    }

    /// Lights move only in a window that is there.
    fn keep_time(&self, there: bool) {
        let wanted = there && self.live.get() && self.clothes.borrow().lively;
        if wanted == self.clock.get().is_some() {
            return;
        }
        self.clock.set(wanted.then(Instant::now));
        // SAFETY: our own window and timer.
        unsafe {
            if wanted {
                SetTimer(Some(self.window.hwnd), BEAT, BEAT_MS, None);
            } else {
                let _ = KillTimer(Some(self.window.hwnd), BEAT);
            }
        }
    }

    /// The light goes where the window is, and only while that is there.
    fn follow(&self) {
        // SAFETY: our own window.
        self.keep_time(unsafe { IsWindowVisible(self.window.hwnd) }.as_bool());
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
                live: self.live.get(),
                half: self.form.half,
            };
            let at = [r.left, r.top, r.right - r.left, r.bottom - r.top];
            if let Err(e) = halo.follow(at, self.dpi.get(), glow) {
                eprintln!("light: {e}");
            }
        }
        halo.show(there);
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
        let (page, clothes) = (self.page.borrow(), self.clothes.borrow());
        let painted = self.states.borrow().clone();
        let states = painted.unwrap_or_else(|| self.controls.states(&page));
        surface.frame(|dc| {
            let (w, h) = (page.size.0 as f32, page.size.1 as f32);
            match &clothes.system {
                Some(colors) => plain_card(dc, [0.0, 0.0, w, h], colors)?,
                None => {
                    let mut noise = self.noise.borrow_mut();
                    let noise = match noise.as_ref() {
                        Some(noise) => noise,
                        None => noise.insert(grain(dc)?),
                    };
                    let card = Card {
                        shape: Shape([0.0, 0.0, w, h], self.form.radius as f32),
                        theme: clothes.theme,
                        live: self.live.get(),
                        alone: self.halo.borrow().is_none(),
                    };
                    card.paint(dc, noise)?;
                }
            }
            let painter = Painter {
                dc,
                letters: &self.letters,
                skin: &clothes.skin,
                card: Shape([0.0, 0.0, w, h], self.form.radius as f32),
                clock: self.clock.get().map(|since| since.elapsed().as_secs_f32()),
            };
            painter.paint(&page.parts, &states)
        })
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
        let Ok(devices) = failed.after() else { return false };
        self.devices.replace(devices);
        self.light();
        self.follow();
        let again = self.draw();
        again.map_err(|e| eprintln!("glass: {e}")).is_ok()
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
            WM_TIMER if wparam.0 == BEAT => self.repaint(),
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => return Some(self.controls.glass_colors(wparam)),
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
}
