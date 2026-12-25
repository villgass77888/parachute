//! Brushes, fonts and text from [`crate::theme`], at a window's DPI.

use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, CreateFontW, DC_BRUSH, DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_END_ELLIPSIS, DT_NOPREFIX,
    DT_SINGLELINE, DeleteObject, DrawTextW, GetDC, GetStockObject, GetSysColor, GetTextMetricsW, HBRUSH, HDC, HFONT,
    HGDIOBJ, OUT_DEFAULT_PRECIS, ReleaseDC, SYS_COLOR_INDEX, SelectObject, SetBkColor, SetDCBrushColor, SetTextColor,
    TEXTMETRICW,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::Controls::EM_GETMARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, SPI_GETHIGHCONTRAST, SendMessageW, SystemParametersInfoW,
};
use windows::core::HSTRING;

use crate::theme::{Palette, Rgb, SystemColors, Tokens, scale};

fn color(c: Rgb) -> COLORREF {
    COLORREF(c.colorref())
}

/// The user's colours when high contrast is on.
pub fn high_contrast() -> Option<SystemColors> {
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
        gray_text: system(COLOR_GRAYTEXT),
    })
}

/// The colours of a window now.
pub fn palette() -> Palette {
    Palette::new(Tokens::get(), high_contrast())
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

/// In the tokens' family; `size` is at 96 DPI.
pub fn font(size: i32, weight: i32, dpi: u32) -> Font {
    let family = HSTRING::from(&Tokens::get().font);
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

/// DrawTextW, without the meaning it gives `&`.
///
/// # Safety
/// `dc` is a live device context.
unsafe fn draw_text(dc: HDC, text: &str, r: &mut RECT, format: DRAW_TEXT_FORMAT) {
    // Windows reads the first letter even when told there is none.
    let mut units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let end = units.len() - 1;
    // SAFETY: the caller's device context; text with a real address.
    unsafe {
        DrawTextW(dc, &mut units[..end], r, format | DT_NOPREFIX);
    }
}

/// In an empty field, after it painted itself: what it is for.
pub fn hint(hwnd: HWND, text: &str, font: HFONT, ink: Rgb, ground: Rgb) {
    let mut r = RECT::default();
    // SAFETY: a control of this thread; its device context goes back with the
    // old font in it.
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
        let dc = GetDC(Some(hwnd));
        let old = SelectObject(dc, HGDIOBJ(font.0));
        SetTextColor(dc, color(ink));
        SetBkColor(dc, color(ground));
        // One point in from its margin, where the first letter will be.
        let margins = SendMessageW(hwnd, EM_GETMARGINS, None, None).0;
        r.left += 1 + (margins & 0xFFFF) as i32;
        draw_text(dc, text, &mut r, DT_SINGLELINE | DT_END_ELLIPSIS);
        SelectObject(dc, old);
        ReleaseDC(Some(hwnd), dc);
    }
}

/// How high a line of a control with this font is.
pub fn line_height(hwnd: HWND, font: HFONT) -> i32 {
    let mut m = TEXTMETRICW::default();
    // SAFETY: as above, with a valid out pointer.
    unsafe {
        let dc = GetDC(Some(hwnd));
        let old = SelectObject(dc, HGDIOBJ(font.0));
        let _ = GetTextMetricsW(dc, &mut m);
        SelectObject(dc, old);
        ReleaseDC(Some(hwnd), dc);
    }
    m.tmHeight
}
