//! Brushes, fonts and text from [`crate::theme`], at a window's DPI.

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush, DC_BRUSH,
    DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC, GetStockObject, GetSysColor, HBRUSH,
    HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, ReleaseDC, RoundRect, SRCCOPY, SYS_COLOR_INDEX,
    SelectObject, SetBkColor, SetBkMode, SetDCBrushColor, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, SPI_GETHIGHCONTRAST, SystemParametersInfoW};
use windows::core::HSTRING;

use crate::theme::{Palette, Rgb, SystemColors, Tokens, scale};

fn color(c: Rgb) -> COLORREF {
    COLORREF(c.colorref())
}

/// The user's colours when high contrast is on.
fn high_contrast() -> Option<SystemColors> {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: a sized out structure.
    let on = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&raw mut hc).cast()),
            Default::default(),
        )
    }
    .is_ok()
        && hc.dwFlags.contains(HCF_HIGHCONTRASTON);
    let system = |index: SYS_COLOR_INDEX| {
        // SAFETY: no pointers.
        let c = unsafe { GetSysColor(index) };
        Rgb(c as u8, (c >> 8) as u8, (c >> 16) as u8)
    };
    on.then(|| SystemColors {
        window: system(COLOR_WINDOW),
        window_text: system(COLOR_WINDOWTEXT),
        highlight: system(COLOR_HIGHLIGHT),
        highlight_text: system(COLOR_HIGHLIGHTTEXT),
    })
}

pub struct Font(HFONT);

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: made in `Look::new`, deleted once.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.0.0));
        }
    }
}

impl Font {
    /// For WM_SETFONT: the control must go before this does.
    pub fn handle(&self) -> HFONT {
        self.0
    }
}

/// What a window is painted with. Make it again when the DPI or the system
/// colours change.
pub struct Look {
    pub dpi: u32,
    pub palette: Palette,
    pub title: Font,
    pub heading: Font,
    pub body: Font,
    pub caption: Font,
}

impl Look {
    pub fn new(dpi: u32) -> Look {
        let t = Tokens::get();
        let family = HSTRING::from(&t.font);
        let font = |size: i32, weight: i32| {
            // SAFETY: a string that outlives the call. A null font only means the system's own.
            Font(unsafe {
                CreateFontW(
                    -scale(size, dpi),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET,
                    OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS,
                    CLEARTYPE_QUALITY,
                    0,
                    &family,
                )
            })
        };
        Look {
            dpi,
            palette: Palette::new(t, high_contrast()),
            title: font(t.title, 600),
            heading: font(t.heading, 600),
            body: font(t.body, 400),
            caption: font(t.caption, 400),
        }
    }

    pub fn px(&self, size: i32) -> i32 {
        scale(size, self.dpi)
    }
}

pub struct Canvas<'a> {
    pub dc: HDC,
    pub look: &'a Look,
    pub width: i32,
    pub height: i32,
}

impl Canvas<'_> {
    pub fn fill(&self, rect: RECT, c: Rgb) {
        // SAFETY: a device context being painted; the brush is deleted after use.
        unsafe {
            let brush = CreateSolidBrush(color(c));
            FillRect(self.dc, &rect, brush);
            let _ = DeleteObject(HGDIOBJ(brush.0));
        }
    }

    /// A filled card with a hairline and round corners.
    pub fn card(&self, r: RECT) {
        let p = &self.look.palette;
        self.rounded(r, Tokens::get().radius_card, p.card, p.line, 1);
    }

    /// `radius` and `width`, of the line around it, are at 96 DPI.
    pub fn rounded(&self, r: RECT, radius: i32, fill: Rgb, line: Rgb, width: i32) {
        let radius = self.look.px(radius);
        // SAFETY: as in `fill`; the old pen and brush go back first.
        unsafe {
            let brush = CreateSolidBrush(color(fill));
            let pen = CreatePen(PS_SOLID, self.look.px(width).max(1), color(line));
            let old = (
                SelectObject(self.dc, HGDIOBJ(brush.0)),
                SelectObject(self.dc, HGDIOBJ(pen.0)),
            );
            let _ = RoundRect(self.dc, r.left, r.top, r.right, r.bottom, radius, radius);
            SelectObject(self.dc, old.0);
            SelectObject(self.dc, old.1);
            let _ = DeleteObject(HGDIOBJ(brush.0));
            let _ = DeleteObject(HGDIOBJ(pen.0));
        }
    }

    pub fn text(&self, text: &str, font: &Font, c: Rgb, mut rect: RECT, format: DRAW_TEXT_FORMAT) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: a live device context; the old font goes back.
        unsafe {
            let old = SelectObject(self.dc, HGDIOBJ(font.0.0));
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, color(c));
            DrawTextW(self.dc, &mut units, &mut rect, format | DT_NOPREFIX | DT_END_ELLIPSIS);
            SelectObject(self.dc, old);
        }
    }
}

/// How high `text` is in `font`, wrapped to `width`.
pub fn text_height(hwnd: HWND, text: &str, font: &Font, width: i32) -> i32 {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT {
        right: width,
        ..Default::default()
    };
    // SAFETY: a window of this thread; its device context goes back with the old font in it.
    unsafe {
        let dc = GetDC(Some(hwnd));
        let old = SelectObject(dc, HGDIOBJ(font.0.0));
        DrawTextW(dc, &mut units, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(dc, old);
        ReleaseDC(Some(hwnd), dc);
    }
    r.bottom
}

/// Answer WM_CTLCOLORSTATIC: the text's colour, and the brush behind it.
pub fn control_colors(dc: HDC, ink: Rgb, behind: Rgb) -> HBRUSH {
    // SAFETY: the device context of the message; the brush is Windows' own.
    unsafe {
        SetTextColor(dc, color(ink));
        SetBkColor(dc, color(behind));
        SetDCBrushColor(dc, color(behind));
        HBRUSH(GetStockObject(DC_BRUSH).0)
    }
}

/// Answer WM_DRAWITEM for a button. `main` is the one action of the window.
pub fn button(dc: HDC, look: &Look, r: RECT, label: &str, main: bool, focus: bool, down: bool) {
    let c = Canvas {
        dc,
        look,
        width: r.right,
        height: r.bottom,
    };
    let p = &look.palette;
    let radius = Tokens::get().radius_control;
    let (fill, ink, line) = match main {
        true => (p.action, p.action_text, p.action),
        false => (p.card, p.text, p.line),
    };
    c.fill(r, p.canvas);
    c.rounded(r, radius, fill, line, 1);
    if focus {
        let inset = look.px(3);
        let inside = RECT {
            left: r.left + inset,
            top: r.top + inset,
            right: r.right - inset,
            bottom: r.bottom - inset,
        };
        c.rounded(inside, radius, fill, ink, 1);
    }
    let shift = if down { look.px(1) } else { 0 };
    let at = RECT {
        top: r.top + shift,
        bottom: r.bottom + shift,
        ..r
    };
    c.text(label, &look.body, ink, at, DT_CENTER | DT_SINGLELINE | DT_VCENTER);
}

/// Answer WM_PAINT: `draw` paints a bitmap that is then shown at once, so
/// nothing flickers.
pub fn paint(hwnd: HWND, look: &Look, draw: impl FnOnce(&Canvas)) {
    // SAFETY: a window of this thread, inside its WM_PAINT; everything made
    // here is released here.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(hwnd, &mut ps);
        let mut r = RECT::default();
        let _ = GetClientRect(hwnd, &mut r);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, r.right.max(1), r.bottom.max(1));
        let old = SelectObject(dc, HGDIOBJ(bitmap.0));
        let canvas = Canvas {
            dc,
            look,
            width: r.right,
            height: r.bottom,
        };
        canvas.fill(r, look.palette.canvas);
        draw(&canvas);
        let _ = BitBlt(screen, 0, 0, r.right, r.bottom, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let _ = DeleteDC(dc);
        let _ = EndPaint(hwnd, &ps);
    }
}
