//! Colours, sizes and fonts, from `assets/parachute/tokens.json`. Nothing
//! else in the app names a colour. The Windows side makes brushes and fonts.

use std::sync::OnceLock;

use serde_json::Value;

const TOKENS: &str = include_str!("../../../assets/parachute/tokens.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    fn parse(text: &str) -> Option<Rgb> {
        let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
        let n = u32::from_str_radix(hex, 16).ok()?;
        Some(Rgb((n >> 16) as u8, (n >> 8) as u8, n as u8))
    }

    /// A Win32 COLORREF: 0x00BBGGRR.
    pub fn colorref(self) -> u32 {
        u32::from(self.0) | u32::from(self.1) << 8 | u32::from(self.2) << 16
    }

    fn luminance(self) -> f64 {
        let part = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(self.0) + 0.7152 * part(self.1) + 0.0722 * part(self.2)
    }
}

/// The WCAG contrast of two colours, 1 to 21.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tokens {
    pub emerald: Rgb,
    pub emerald_deep: Rgb,
    pub mist: Rgb,
    pub white: Rgb,
    pub canvas: Rgb,
    pub line: Rgb,
    pub line_strong: Rgb,
    pub ink: Rgb,
    pub ink_muted: Rgb,
    pub ember: Rgb,
    pub ember_wash: Rgb,
    pub ember_ink: Rgb,
    pub waiting: Rgb,
    pub stopped: Rgb,
    pub font: String,
    /// In pixels at 96 DPI, as every size here.
    pub title: i32,
    pub heading: i32,
    pub body: i32,
    pub caption: i32,
    pub radius_card: i32,
    pub radius_control: i32,
    pub space: [i32; 5],
}

impl Tokens {
    fn read(text: &str) -> Result<Tokens, String> {
        let all: Value = serde_json::from_str(text).map_err(|e| format!("tokens.json: {e}"))?;
        let color = |name: &str| {
            let text = all["color"][name].as_str().unwrap_or_default();
            Rgb::parse(text).ok_or(format!("tokens.json: no colour {name}"))
        };
        let size = |group: &str, name: &str| {
            let n = all[group][name].as_i64().filter(|n| (1..=200).contains(n));
            n.map(|n| n as i32)
                .ok_or(format!("tokens.json: no size {group}.{name}"))
        };
        let space: Vec<i32> = serde_json::from_value(all["space"].clone()).map_err(|e| format!("tokens.json: {e}"))?;
        Ok(Tokens {
            emerald: color("emerald")?,
            emerald_deep: color("emerald_deep")?,
            mist: color("mist")?,
            white: color("white")?,
            canvas: color("canvas")?,
            line: color("line")?,
            line_strong: color("line_strong")?,
            ink: color("ink")?,
            ink_muted: color("ink_muted")?,
            ember: color("ember")?,
            ember_wash: color("ember_wash")?,
            ember_ink: color("ember_ink")?,
            waiting: color("waiting")?,
            stopped: color("stopped")?,
            font: all["font"]["family"]
                .as_str()
                .ok_or("tokens.json: no font")?
                .to_string(),
            title: size("font", "title")?,
            heading: size("font", "heading")?,
            body: size("font", "body")?,
            caption: size("font", "caption")?,
            radius_card: size("radius", "card")?,
            radius_control: size("radius", "control")?,
            space: space.try_into().map_err(|_| "tokens.json: space needs 5 sizes")?,
        })
    }

    /// The tokens this program was built with.
    pub fn get() -> &'static Tokens {
        static TOKENS_READ: OnceLock<Tokens> = OnceLock::new();
        // The file is part of the program and a test reads it.
        TOKENS_READ.get_or_init(|| Tokens::read(TOKENS).expect("the built-in tokens"))
    }
}

/// The kinds of text in a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Title,
    Heading,
    Body,
    Muted,
    /// Something is wrong.
    Problem,
}

/// A size at 96 DPI on a screen with `dpi`.
pub fn scale(size: i32, dpi: u32) -> i32 {
    ((i64::from(size) * i64::from(dpi) + 48) / 96) as i32
}

/// The fills a window is painted with, and the text on each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub canvas: Rgb,
    pub card: Rgb,
    pub line: Rgb,
    /// Around a field.
    pub line_strong: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    /// Stopped, refused, failed.
    pub stopped: Rgb,
    pub action: Rgb,
    pub action_text: Rgb,
    /// A running task's dot.
    pub live: Rgb,
    /// The page that is open, among others.
    pub selected: Rgb,
    pub selected_text: Rgb,
}

/// The user's colours when Windows high contrast is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemColors {
    pub window: Rgb,
    pub window_text: Rgb,
    pub highlight: Rgb,
    pub highlight_text: Rgb,
}

impl Palette {
    /// `system` is Some in high contrast: then nothing but the user's colours.
    pub fn new(tokens: &Tokens, system: Option<SystemColors>) -> Palette {
        match system {
            Some(s) => Palette {
                canvas: s.window,
                card: s.window,
                line: s.window_text,
                line_strong: s.window_text,
                text: s.window_text,
                text_muted: s.window_text,
                stopped: s.window_text,
                action: s.highlight,
                action_text: s.highlight_text,
                live: s.highlight,
                selected: s.highlight,
                selected_text: s.highlight_text,
            },
            None => Palette {
                canvas: tokens.canvas,
                card: tokens.white,
                line: tokens.line,
                line_strong: tokens.line_strong,
                text: tokens.ink,
                text_muted: tokens.ink_muted,
                stopped: tokens.stopped,
                action: tokens.emerald,
                action_text: tokens.white,
                live: tokens.ember,
                selected: tokens.mist,
                selected_text: tokens.emerald_deep,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_tokens_read_and_a_broken_file_says_what_is_missing() {
        let t = Tokens::get();
        assert_eq!(t.emerald, Rgb(0x04, 0x78, 0x57));
        assert_eq!(t.font, "Segoe UI");
        assert_eq!(t.space, [4, 8, 12, 16, 24]);
        let e = Tokens::read(&TOKENS.replace("\"ember_ink\": \"#", "\"ember_ink\": \"")).unwrap_err();
        assert_eq!(e, "tokens.json: no colour ember_ink");
        assert!(Tokens::read("{}").is_err());
    }

    #[test]
    fn contrast_is_the_known_one() {
        let (black, white) = (Rgb(0, 0, 0), Rgb(255, 255, 255));
        assert!((contrast(black, white) - 21.0).abs() < 1e-9);
        assert!((contrast(white, white) - 1.0).abs() < 1e-9);
        assert!((contrast(Rgb(0x77, 0x77, 0x77), white) - 4.48).abs() < 0.01);
    }

    #[test]
    fn text_on_every_fill_can_be_read() {
        let t = Tokens::get();
        let p = Palette::new(t, None);
        for (name, text, fill) in [
            ("text on canvas", p.text, p.canvas),
            ("text on a card", p.text, p.card),
            ("muted on canvas", p.text_muted, p.canvas),
            ("muted on a card", p.text_muted, p.card),
            ("the main button", p.action_text, p.action),
            ("the open page", p.selected_text, p.selected),
            ("ember note", t.ember_ink, t.ember_wash),
            ("waiting on a card", t.waiting, p.card),
            ("stopped on a card", t.stopped, p.card),
            ("waiting on canvas", t.waiting, p.canvas),
            ("stopped on canvas", t.stopped, p.canvas),
        ] {
            let c = contrast(text, fill);
            assert!(c >= 4.5, "{name}: {c:.2}");
        }
    }

    #[test]
    fn high_contrast_uses_only_the_users_colours() {
        let s = SystemColors {
            window: Rgb(0, 0, 0),
            window_text: Rgb(255, 255, 0),
            highlight: Rgb(0, 0, 255),
            highlight_text: Rgb(255, 255, 255),
        };
        let p = Palette::new(Tokens::get(), Some(s));
        assert_eq!((p.canvas, p.card), (s.window, s.window));
        assert_eq!(
            (p.text, p.text_muted, p.line),
            (s.window_text, s.window_text, s.window_text)
        );
        assert_eq!((p.action, p.action_text), (s.highlight, s.highlight_text));
    }

    #[test]
    fn sizes_follow_the_screens_dpi() {
        assert_eq!([96, 120, 144, 192].map(|dpi| scale(13, dpi)), [13, 16, 20, 26]);
        assert_eq!(Rgb(1, 2, 3).colorref(), 0x030201);
    }
}
