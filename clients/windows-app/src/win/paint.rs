//! Brushes, fonts and text from [`crate::theme`], at a window's DPI.

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_END_ELLIPSIS, DT_NOPREFIX, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetSysColor, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect, SRCCOPY,
    SYS_COLOR_INDEX, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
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
        let radius = self.look.px(Tokens::get().radius_card);
        // SAFETY: as in `fill`; the old pen and brush go back first.
        unsafe {
            let brush = CreateSolidBrush(color(self.look.palette.card));
            let pen = CreatePen(PS_SOLID, self.look.px(1).max(1), color(self.look.palette.line));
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
