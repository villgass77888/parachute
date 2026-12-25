//! A window on glass: its picture, the light around it, and its real
//! controls, all from one [`Page`]. The window itself decides what is on the
//! page and what a press does.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTCAPTION, HTCLIENT, IsWindowVisible, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WINDOW_STYLE,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DRAWITEM, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_NCHITTEST, WM_PAINT,
    WM_WINDOWPOSCHANGED, WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU,
};

use super::controls::{Controls, GlassStyle};
use super::glass::{self, Card, Devices, Glowing, Halo, Shape, Surface, grain, plain_card};
use super::letters::Letters;
use super::paint::high_contrast;
use super::parts::{Painter, Sizes};
use super::window::Window;
use crate::glass::Look;
use crate::layout::Page;
use crate::theme::{Skin, SystemColors, Theme, scale};

/// Of a window that is a sheet; with `WS_EX_NOREDIRECTIONBITMAP`.
pub const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);

/// What it is painted with; made again when Windows' settings change.
struct Clothes {
    theme: Theme,
    skin: Skin,
    system: Option<SystemColors>,
    look: Look,
}

pub struct Sheet {
    pub controls: Controls,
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
    radius: i32,
    /// The top of the window moves it.
    header: i32,
    /// Last, so that it goes last.
    pub window: Window,
}

fn clothes(devices: &Devices) -> Result<Clothes, String> {
    let (theme, system) = (glass::theme(), high_contrast());
    Ok(Clothes {
        theme,
        skin: Skin::new(theme, system),
        system,
        look: glass::look(Some(devices)).ok_or("this computer cannot draw the window")?,
    })
}

impl Sheet {
    /// `radius` and `header`, by which it is moved, are at 96 DPI.
    pub fn new(window: Window, dpi: u32, radius: i32, header: i32) -> Result<Sheet, String> {
        let said = |e: windows::core::Error| format!("glass: {e}");
        let devices = Devices::new().map_err(said)?;
        let sheet = Sheet {
            controls: Controls::new(window.hwnd),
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
            radius,
            header,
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

    /// What is in the window now. Place it when its size changed.
    pub fn set(&self, page: Page, live: bool) {
        self.live.set(live);
        self.controls.show(&page);
        self.page.replace(page);
        self.follow();
        self.repaint();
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

    /// The light goes where the window is, and only while that is there.
    fn follow(&self) {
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
                radius: self.radius as f32,
                theme: self.clothes.borrow().theme,
                live: self.live.get(),
                half: false,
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
        let states = self.controls.states(&page);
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
                        shape: Shape([0.0, 0.0, w, h], self.radius as f32),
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
            };
            painter.paint(&page.parts, &states)
        })
    }

    /// Answer WM_PAINT.
    fn paint(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = ValidateRect(Some(self.window.hwnd), None);
        }
        let Err(first) = self.draw() else { return };
        // The graphics card may have gone, or its driver was changed: once
        // more, with everything new.
        eprintln!("glass: {first}");
        self.surface.replace(None);
        self.halo.replace(None);
        self.noise.replace(None);
        let Ok(devices) = Devices::new() else { return };
        self.devices.replace(devices);
        self.light();
        self.follow();
        if let Err(e) = self.draw() {
            eprintln!("glass: {e}");
        }
    }

    /// The messages that are the same in every sheet. None: it is not one of
    /// them, or Windows has to handle it too.
    pub fn message(&self, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || ((lparam.0 & 0xFFFF) as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match msg {
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(LRESULT(1)),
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
                let header = (0..scale(self.header, self.dpi.get())).contains(&at.y);
                let answer = if header { HTCAPTION } else { HTCLIENT };
                return Some(LRESULT(answer as isize));
            }
            WM_LBUTTONDOWN if self.controls.strip(&self.page.borrow(), point()) => {}
            WM_WINDOWPOSCHANGED => {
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
