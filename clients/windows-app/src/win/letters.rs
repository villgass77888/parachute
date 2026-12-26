//! Text and icons on glass, in the kinds of [`crate::theme::Types`]. Sizes
//! are at 96 DPI.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, ID2D1Brush, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat,
    IDWriteTextLayout, IDWriteTextLayout1,
};
use windows::core::{BOOL, HSTRING, Interface, w};

use crate::glass::Icon;
use crate::theme::{Tokens, Type};

/// Letters from this size on have the shapes made for large text.
const LARGE: i32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    /// As many lines as it needs.
    Wrap,
    /// The same, with every line in the middle.
    Centre,
    /// One line, with "…" where it is cut.
    Cut,
    /// One line in the middle, both ways.
    Middle,
}

/// Sets and measures text; each thread has its own.
pub struct Letters {
    factory: IDWriteFactory,
    fonts: IDWriteFontCollection,
    small: HSTRING,
    large: HSTRING,
    icons: HSTRING,
    formats: RefCell<HashMap<Type, IDWriteTextFormat>>,
    /// Of icons, by their size.
    signs: RefCell<HashMap<u32, IDWriteTextFormat>>,
    /// What was drawn last: a window that moves draws the same words again.
    set: RefCell<HashMap<Words, IDWriteTextLayout>>,
}

/// A text, how it is set, and in how much room.
type Words = (String, Type, Fit, [u32; 2]);

/// So many texts are kept.
const KEPT: usize = 256;

fn has(fonts: &IDWriteFontCollection, family: &HSTRING) -> bool {
    let (mut index, mut found) = (0, BOOL(0));
    // SAFETY: a string that outlives the call and valid out pointers.
    unsafe { fonts.FindFamilyName(family, &mut index, &mut found) }.is_ok() && found.as_bool()
}

impl Letters {
    pub fn new() -> windows::core::Result<Letters> {
        // SAFETY: valid out pointers; the objects release themselves.
        let (factory, fonts) = unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            factory.GetSystemFontCollection(&mut fonts, false)?;
            (factory, fonts.ok_or(windows::Win32::Foundation::E_POINTER)?)
        };
        // Windows 11 has the first ones, Windows 10 only the second.
        let first = |name: &str, or: &str| {
            let name = HSTRING::from(name);
            if has(&fonts, &name) { name } else { or.into() }
        };
        let plain = &Tokens::get().font;
        Ok(Letters {
            small: first("Segoe UI Variable Text", plain),
            large: first("Segoe UI Variable Display", plain),
            icons: first("Segoe Fluent Icons", "Segoe MDL2 Assets"),
            factory,
            fonts,
            formats: RefCell::default(),
            signs: RefCell::default(),
            set: RefCell::default(),
        })
    }

    fn make(&self, family: &HSTRING, size: f32, weight: i32) -> windows::core::Result<IDWriteTextFormat> {
        // SAFETY: strings that outlive the call.
        unsafe {
            self.factory.CreateTextFormat(
                family,
                None,
                DWRITE_FONT_WEIGHT(weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )
        }
    }

    fn format(&self, kind: Type) -> windows::core::Result<IDWriteTextFormat> {
        if let Some(made) = self.formats.borrow().get(&kind) {
            return Ok(made.clone());
        }
        let family = if kind.size >= LARGE { &self.large } else { &self.small };
        let (size, line) = (kind.size as f32, kind.line as f32);
        let format = self.make(family, size, kind.weight)?;
        // Every line is as high as the design says, whatever the font wants:
        // Segoe UI reaches 1.08 above the line it stands on and 0.25 below.
        // On a low line the letters move up rather than lose their feet.
        let base = ((line - 1.33 * size) / 2.0 + 1.08 * size).min(line - 0.27 * size);
        // SAFETY: no pointers.
        unsafe { format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, base) }?;
        self.formats.borrow_mut().insert(kind, format.clone());
        Ok(format)
    }

    fn layout(&self, text: &str, kind: Type, fit: Fit, [w, h]: [f32; 2]) -> windows::core::Result<IDWriteTextLayout> {
        let (format, units) = (self.format(kind)?, text.encode_utf16().collect::<Vec<_>>());
        // SAFETY: the text is copied; structures that outlive the calls.
        unsafe {
            let layout = self.factory.CreateTextLayout(&units, &format, w, h)?;
            if kind.tracking != 0 {
                let all = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: units.len() as u32,
                };
                let more = kind.tracking as f32 / 10.0;
                layout
                    .cast::<IDWriteTextLayout1>()?
                    .SetCharacterSpacing(0.0, more, 0.0, all)?;
            }
            if fit == Fit::Centre {
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            }
            if matches!(fit, Fit::Cut | Fit::Middle) {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let cut = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                let dots = self.factory.CreateEllipsisTrimmingSign(&format)?;
                layout.SetTrimming(&cut, &dots)?;
            }
            if fit == Fit::Middle {
                layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            Ok(layout)
        }
    }

    /// Width and height of `text` when no line is wider than `width`, in whole
    /// units: the same words then wrap the same when they are drawn.
    pub fn measure(&self, text: &str, kind: Type, width: i32) -> windows::core::Result<(i32, i32)> {
        let mut m = DWRITE_TEXT_METRICS::default();
        let layout = self.layout(text, kind, Fit::Wrap, [width as f32, 1e5])?;
        // SAFETY: a valid out pointer.
        unsafe { layout.GetMetrics(&mut m) }?;
        let lines = m.lineCount.max(1) as i32;
        Ok((m.widthIncludingTrailingWhitespace.ceil() as i32, lines * kind.line))
    }

    /// `text` in the box: left, top, width, height.
    pub fn draw(
        &self,
        dc: &ID2D1DeviceContext,
        text: &str,
        kind: Type,
        fit: Fit,
        [x, y, w, h]: [f32; 4],
        brush: &ID2D1Brush,
    ) -> windows::core::Result<()> {
        let key = (text.to_owned(), kind, fit, [w, h].map(f32::to_bits));
        let mut set = self.set.borrow_mut();
        if let Some(there) = set.get(&key) {
            put(dc, there, (x, y), brush);
            return Ok(());
        }
        let new = self.layout(text, kind, fit, [w, h])?;
        put(dc, &new, (x, y), brush);
        if set.len() >= KEPT {
            set.clear();
        }
        set.insert(key, new);
        Ok(())
    }

    /// An icon of this size in the middle of the box.
    pub fn icon(
        &self,
        dc: &ID2D1DeviceContext,
        icon: Icon,
        size: f32,
        at: [f32; 4],
        brush: &ID2D1Brush,
    ) -> windows::core::Result<()> {
        self.sign(dc, icon.code(), size, at, brush)
    }

    /// The same, by [`Icon::code`].
    pub fn sign(
        &self,
        dc: &ID2D1DeviceContext,
        code: u16,
        size: f32,
        [x, y, w, h]: [f32; 4],
        brush: &ID2D1Brush,
    ) -> windows::core::Result<()> {
        let mut signs = self.signs.borrow_mut();
        let format = match signs.get(&size.to_bits()) {
            Some(there) => there.clone(),
            None => {
                let new = self.make(&self.icons, size, 400)?;
                // SAFETY: no pointers.
                unsafe {
                    new.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    new.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                }
                signs.insert(size.to_bits(), new.clone());
                new
            }
        };
        // SAFETY: the text is copied.
        let layout = unsafe { self.factory.CreateTextLayout(&[code], &format, w, h) }?;
        put(dc, &layout, (x, y), brush);
        Ok(())
    }

    /// The icon font of this Windows has it.
    pub fn knows(&self, icon: Icon) -> windows::core::Result<bool> {
        let (mut index, mut found) = (0, BOOL(0));
        // SAFETY: a string that outlives the call and valid out pointers.
        unsafe {
            self.fonts.FindFamilyName(&self.icons, &mut index, &mut found)?;
            let font = self.fonts.GetFontFamily(index)?.GetFont(0)?;
            Ok(font.HasCharacter(icon.code().into())?.as_bool())
        }
    }
}

fn put(dc: &ID2D1DeviceContext, layout: &IDWriteTextLayout, at: (f32, f32), brush: &ID2D1Brush) {
    // An ellipse has the point type that the call wants.
    let mut place = D2D1_ELLIPSE::default();
    (place.point.X, place.point.Y) = at;
    // SAFETY: live objects of this thread.
    unsafe { dc.DrawTextLayout(place.point, layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP) }
}
