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
    /// In the drawn mark.
    pub emerald_bright: Rgb,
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
            emerald_bright: color("emerald_bright")?,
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

/// A colour laid over what is behind it, in thousandths: 1000 hides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint {
    pub rgb: Rgb,
    pub alpha: u16,
}

impl Paint {
    /// "#RRGGBB", or "#RRGGBB 4.5%".
    fn parse(text: &str) -> Option<Paint> {
        let (rgb, alpha) = match text.split_once(' ') {
            None => (text, 1000.0),
            Some((rgb, share)) => (rgb, share.strip_suffix('%')?.parse::<f64>().ok()? * 10.0),
        };
        let whole = (0.0..=1000.0).contains(&alpha).then_some(alpha.round() as u16)?;
        Some(Paint {
            rgb: Rgb::parse(rgb)?,
            alpha: whole,
        })
    }

    /// What is seen over `under`.
    pub fn over(self, under: Rgb) -> Rgb {
        let mix = |top: u8, under: u8| {
            let a = u32::from(self.alpha);
            ((u32::from(top) * a + u32::from(under) * (1000 - a) + 500) / 1000) as u8
        };
        let (t, u) = (self.rgb, under);
        Rgb(mix(t.0, u.0), mix(t.1, u.1), mix(t.2, u.2))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

/// A kind of text, at 96 DPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Type {
    pub size: i32,
    pub line: i32,
    pub weight: i32,
    /// Between two letters, in tenths.
    pub tracking: i32,
}

/// The kinds of text on glass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Types {
    pub display: Type,
    pub title: Type,
    pub heading: Type,
    pub body: Type,
    pub field: Type,
    pub sub: Type,
    pub caption: Type,
    pub label: Type,
    pub button: Type,
    pub button_small: Type,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Radii {
    pub card: i32,
    pub question: i32,
    pub compact: i32,
    pub panel: i32,
    pub strip: i32,
    /// A box with several lines in it.
    pub lines: i32,
    /// The most a row to press is rounded. What is lower is a pill.
    pub row: i32,
    pub tile: i32,
    pub tile_hero: i32,
    pub key_cap: i32,
}

/// The glass look in one theme (docs/windows-ui-design.md, section 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glass {
    pub tint: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub emerald_text: Rgb,
    pub ember_text: Rgb,
    pub waiting_text: Rgb,
    pub stopped_text: Rgb,
    pub primary: Rgb,
    pub primary_ink: Rgb,
    pub ember: Rgb,
    /// An icon on ember.
    pub on_ember: Rgb,
    pub well: Rgb,
    /// Behind words about safety: no light is under them.
    pub strip: Rgb,
    pub segment_text: Rgb,
    pub tile_ink: Rgb,
    pub focus: Rgb,
    pub well_line: Paint,
    pub panel: Paint,
    pub panel_strong: Paint,
    pub segment: Paint,
    pub line: Paint,
    pub quiet: Paint,
    /// A quiet part under the pointer, and while it is pressed.
    pub over: Paint,
    pub down: Paint,
    pub quiet_line: Paint,
    pub tile: Paint,
    pub tile_wait: Paint,
    pub tile_stop: Paint,
    pub tile_plain: Paint,
    pub edge: Paint,
    pub edge_top: Paint,
    pub dash: Paint,
    /// The light under the pointer.
    pub light: Paint,
    pub sheen: Paint,
    pub grain: Paint,
    pub shadow_far: Paint,
    pub shadow_near: Paint,
    /// From the card's top left corner: at once, and after a fifth of the way.
    pub rim: [Paint; 2],
    /// Behind the list at the side of a window: at its top, and at its foot.
    pub side: [Paint; 2],
    /// Laid over the main button under the pointer, and while it is pressed.
    pub on_primary: [Paint; 2],
    /// The colours in the card (`crate::glass::pools`).
    pub pools: [Paint; 5],
    /// The colours of light that moves and of what is chosen: emerald, blue,
    /// violet, magenta, gold. Never of a word or an icon.
    pub aurora: [Paint; 5],
    /// How much of the light around the card is shown.
    pub halo_percent: u16,
    pub prism: Prism,
    pub radius: Radii,
    pub space: [i32; 8],
    pub types: Types,
}

/// The colours of the wave (`crate::wave`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prism {
    pub crest: Rgb,
    pub mint: Rgb,
    pub emerald: Rgb,
    pub sky: Rgb,
    pub violet: Rgb,
    /// Ahead of the crest when a request goes out: ember.
    pub warm: Rgb,
    /// There at any other time.
    pub calm: Rgb,
    /// When something was stopped, instead of the others.
    pub grey: Rgb,
    pub stopped: Rgb,
}

impl Glass {
    fn read(text: &str, theme: Theme) -> Result<Glass, String> {
        let all: Value = serde_json::from_str(text).map_err(|e| format!("tokens.json: {e}"))?;
        let all = &all["glass"];
        let of = match theme {
            Theme::Dark => &all["dark"],
            Theme::Light => &all["light"],
        };
        let missing = |name: &str| format!("tokens.json: no glass {name}");
        let parse = |v: &Value, name: &str| v.as_str().and_then(Paint::parse).ok_or(missing(name));
        let paint = |name: &str| parse(&of[name], name);
        let color = |name: &str| paint(name).and_then(|p| (p.alpha == 1000).then_some(p.rgb).ok_or(missing(name)));
        let five = |name: &str| -> Result<[Paint; 5], String> {
            let all = of[name].as_array().filter(|a| a.len() == 5).ok_or(missing(name))?;
            let read: Result<Vec<Paint>, String> = all.iter().map(|v| parse(v, name)).collect();
            read?.try_into().map_err(|_| missing(name))
        };
        let light = |name: &str| of["wave"][name].as_str().and_then(Rgb::parse).ok_or(missing(name));
        let radius = |name: &str| {
            let n = all["radius"][name].as_i64().filter(|n| (1..=100).contains(n));
            n.map(|n| n as i32).ok_or(missing(name))
        };
        let kind = |name: &str| {
            let v: Option<[i32; 4]> = serde_json::from_value(all["type"][name].clone()).ok();
            v.map(|[size, line, weight, tracking]| Type {
                size,
                line,
                weight,
                tracking,
            })
            .ok_or(missing(name))
        };
        Ok(Glass {
            tint: color("tint")?,
            text: color("text")?,
            muted: color("muted")?,
            emerald_text: color("emerald_text")?,
            ember_text: color("ember_text")?,
            waiting_text: color("waiting_text")?,
            stopped_text: color("stopped_text")?,
            primary: color("primary")?,
            primary_ink: color("primary_ink")?,
            ember: color("ember")?,
            on_ember: color("on_ember")?,
            well: color("well")?,
            strip: color("strip")?,
            segment_text: color("segment_text")?,
            tile_ink: color("tile_ink")?,
            focus: color("focus")?,
            well_line: paint("well_line")?,
            panel: paint("panel")?,
            panel_strong: paint("panel_strong")?,
            segment: paint("segment")?,
            line: paint("line")?,
            quiet: paint("quiet")?,
            over: paint("over")?,
            down: paint("down")?,
            quiet_line: paint("quiet_line")?,
            tile: paint("tile")?,
            tile_wait: paint("tile_wait")?,
            tile_stop: paint("tile_stop")?,
            tile_plain: paint("tile_plain")?,
            edge: paint("edge")?,
            edge_top: paint("edge_top")?,
            dash: paint("dash")?,
            light: paint("light")?,
            sheen: paint("sheen")?,
            grain: paint("grain")?,
            shadow_far: paint("shadow_far")?,
            shadow_near: paint("shadow_near")?,
            rim: [parse(&of["rim"][0], "rim")?, parse(&of["rim"][1], "rim")?],
            side: [parse(&of["side"][0], "side")?, parse(&of["side"][1], "side")?],
            on_primary: [
                parse(&of["on_primary"][0], "on_primary")?,
                parse(&of["on_primary"][1], "on_primary")?,
            ],
            pools: five("pools")?,
            aurora: five("aurora")?,
            halo_percent: of["halo_percent"]
                .as_u64()
                .filter(|n| *n <= 100)
                .ok_or(missing("halo_percent"))? as u16,
            prism: Prism {
                crest: light("crest")?,
                mint: light("mint")?,
                emerald: light("emerald")?,
                sky: light("sky")?,
                violet: light("violet")?,
                warm: color("ember")?,
                calm: light("calm")?,
                grey: light("grey")?,
                stopped: light("stopped")?,
            },
            radius: Radii {
                card: radius("card")?,
                question: radius("question")?,
                compact: radius("compact")?,
                panel: radius("panel")?,
                strip: radius("strip")?,
                lines: radius("lines")?,
                row: radius("row")?,
                tile: radius("tile")?,
                tile_hero: radius("tile_hero")?,
                key_cap: radius("key_cap")?,
            },
            space: serde_json::from_value(all["space"].clone()).map_err(|_| missing("space"))?,
            types: Types {
                display: kind("display")?,
                title: kind("title")?,
                heading: kind("heading")?,
                body: kind("body")?,
                field: kind("field")?,
                sub: kind("sub")?,
                caption: kind("caption")?,
                label: kind("label")?,
                button: kind("button")?,
                button_small: kind("button_small")?,
            },
        })
    }

    /// The look this program was built with.
    pub fn get(theme: Theme) -> &'static Glass {
        static READ: OnceLock<[Glass; 2]> = OnceLock::new();
        // The file is part of the program and a test reads it.
        let read = |theme| Glass::read(TOKENS, theme).expect("the built-in look");
        let both = READ.get_or_init(|| [read(Theme::Dark), read(Theme::Light)]);
        &both[theme as usize]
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
    /// Of what cannot be used.
    pub gray_text: Rgb,
}

/// What the parts of a window on glass are painted with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skin {
    pub theme: Theme,
    pub glass: Glass,
    /// In high contrast: what cannot be used has this colour. Otherwise it is
    /// painted weaker.
    pub gray: Option<Rgb>,
}

impl Skin {
    /// `system` is Some in high contrast: then nothing but the user's colours.
    pub fn new(theme: Theme, system: Option<SystemColors>) -> Skin {
        let glass = Glass::get(theme).clone();
        let Some(s) = system else {
            return Skin {
                theme,
                glass,
                gray: None,
            };
        };
        let whole = |rgb| Paint { rgb, alpha: 1000 };
        let none = Paint {
            rgb: s.window,
            alpha: 0,
        };
        let line = whole(s.window_text);
        Skin {
            theme,
            gray: Some(s.gray_text),
            glass: Glass {
                text: s.window_text,
                muted: s.window_text,
                emerald_text: s.window_text,
                ember_text: s.window_text,
                waiting_text: s.window_text,
                stopped_text: s.window_text,
                tile_ink: s.window_text,
                tint: s.window,
                well: s.window,
                strip: s.window,
                primary: s.highlight,
                primary_ink: s.highlight_text,
                ember: s.highlight,
                on_ember: s.highlight_text,
                segment_text: s.highlight_text,
                focus: s.highlight,
                segment: whole(s.highlight),
                well_line: line,
                quiet_line: line,
                line,
                edge: line,
                dash: line,
                panel: none,
                panel_strong: none,
                quiet: none,
                over: none,
                down: none,
                tile: none,
                tile_wait: none,
                tile_stop: none,
                tile_plain: none,
                edge_top: none,
                light: none,
                sheen: none,
                on_primary: [none, none],
                pools: [none; 5],
                // What is chosen has a line around it then too.
                aurora: [line; 5],
                grain: none,
                shadow_far: none,
                shadow_near: none,
                rim: [none, none],
                side: [none, none],
                halo_percent: 0,
                // No wave runs then.
                prism: Prism {
                    crest: s.window_text,
                    mint: s.window_text,
                    emerald: s.window_text,
                    sky: s.window_text,
                    violet: s.window_text,
                    warm: s.window_text,
                    calm: s.window_text,
                    grey: s.window_text,
                    stopped: s.window_text,
                },
                ..glass
            },
        }
    }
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
    fn high_contrast_has_no_colour_but_the_users() {
        let s = SystemColors {
            window: Rgb(1, 1, 1),
            window_text: Rgb(2, 2, 2),
            highlight: Rgb(3, 3, 3),
            highlight_text: Rgb(4, 4, 4),
            gray_text: Rgb(5, 5, 5),
        };
        for theme in [Theme::Dark, Theme::Light] {
            let skin = Skin::new(theme, Some(s));
            assert_eq!(skin.gray, Some(s.gray_text));
            // Whatever is added to the look later is looked at too.
            let all = format!("{:?}", skin.glass);
            let mut colors = all.split("Rgb(").skip(1).map(|c| c.split(')').next().unwrap());
            assert!(
                colors.all(|c| ["1, 1, 1", "2, 2, 2", "3, 3, 3", "4, 4, 4"].contains(&c)),
                "{all}"
            );
            assert_eq!(Skin::new(theme, None).glass, *Glass::get(theme));
        }
    }

    #[test]
    fn the_glass_look_reads_and_a_broken_one_says_what_is_missing() {
        let (dark, light) = (Glass::get(Theme::Dark), Glass::get(Theme::Light));
        assert_eq!((dark.tint, light.tint), (Rgb(0x0B, 0x0D, 0x0E), Rgb(0xF5, 0xF6, 0xF8)));
        assert_eq!(dark.sheen.alpha, 45);
        assert_eq!((dark.space[0], dark.space[7]), (4, 32));
        assert_eq!(dark.types.title.size, 24);
        for (have, bad, missing) in [
            ("\"halo_percent\": 80", "\"halo_percent\": 180", "halo_percent"),
            ("\"tint\": \"#0B0D0E\"", "\"tint\": \"#0B0D0E 50%\"", "tint"),
            ("\"pools\": [\"#34D399 10%\",", "\"pools\": [", "pools"),
            ("\"#FFFFFF 11%\"", "\"#FFFFFF 11\"", "well_line"),
        ] {
            let e = Glass::read(&TOKENS.replace(have, bad), Theme::Dark).unwrap_err();
            assert_eq!(e, format!("tokens.json: no glass {missing}"));
        }
    }

    #[test]
    fn a_colour_is_laid_over_another() {
        let half = Paint::parse("#FF0000 50%").unwrap();
        assert_eq!(half.over(Rgb(0, 0, 200)), Rgb(128, 0, 100));
        assert_eq!(Paint::parse("#010203").unwrap().over(Rgb(9, 9, 9)), Rgb(1, 2, 3));
        for wrong in ["#FFF", "#FFFFFF 101%", "#FFFFFF -1%", "#FFFFFF x%", "#FFFFFF 5"] {
            assert_eq!(Paint::parse(wrong), None, "{wrong}");
        }
    }

    /// Every text on everything it can stand on, at every place of the card
    /// and with every light at its strongest.
    #[test]
    fn text_on_glass_can_be_read() {
        for theme in [Theme::Dark, Theme::Light] {
            let g = Glass::get(theme);
            let mut lowest: Vec<(&str, f64)> = Vec::new();
            let mut check = |name: &'static str, text: Rgb, fill: Rgb| {
                let c = contrast(text, fill);
                assert!(c >= 4.5, "{theme:?} {name} on {fill:?}: {c:.2}");
                match lowest.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, low)) => *low = low.min(c),
                    None => lowest.push((name, c)),
                }
            };
            let grid = 48;
            let at = |n: i32| n as f32 / (grid - 1) as f32;
            let places = (0..grid * grid).map(|n| (at(n % grid), at(n / grid)));
            let mut cards = Vec::new();
            for (x, y) in places {
                let card = crate::glass::card_at(theme, x, y);
                for card in [card, g.sheen.over(card)] {
                    cards.extend([card, g.light.over(card)]);
                }
            }
            let mut fills = cards.clone();
            for paint in [g.panel, g.panel_strong, g.quiet, g.over, g.down] {
                fills.extend(cards.iter().map(|card| paint.over(*card)));
            }
            // A button stands on a panel too.
            for paint in [g.quiet, g.over, g.down] {
                fills.extend(cards.iter().map(|card| paint.over(g.panel.over(*card))));
            }
            for solid in [g.well, g.strip] {
                fills.push(solid);
                fills.extend([g.quiet, g.over, g.down].map(|paint| paint.over(solid)));
            }
            for fill in fills {
                check("text", g.text, fill);
                check("muted", g.muted, fill);
                check("emerald", g.emerald_text, fill);
                check("ember", g.ember_text, fill);
                check("waiting", g.waiting_text, fill);
                check("stopped", g.stopped_text, fill);
            }
            for card in &cards {
                check("a tile's icon", g.tile_ink, g.tile.over(*card));
                check("a waiting tile", g.waiting_text, g.tile_wait.over(*card));
                check("a stopped tile", g.stopped_text, g.tile_stop.over(*card));
                check("a plain tile", g.muted, g.tile_plain.over(*card));
            }
            // The light of a press, as strong as it gets and on its way out,
            // while the words go back to muted (`Lively::words`).
            let mix = |a: Rgb, b: Rgb, t: f64| {
                let of = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
                Rgb(of(a.0, b.0), of(a.1, b.1), of(a.2, b.2))
            };
            let with = |light: Rgb, share: f64, fill: Rgb| mix(fill, light, share);
            let (body, _) = crate::motion::peaks(false, theme == Theme::Light);
            let [_, blue, violet, ..] = g.aurora.map(|p| p.rgb);
            let stops = [(violet, 0.5), (blue, 0.7), (g.prism.crest, 1.0)];
            let grounds: Vec<Rgb> = cards.iter().step_by(7).copied().chain([g.well, g.strip]).collect();
            for card in grounds {
                for under in [card, g.panel.over(card)] {
                    for fill in [under, g.quiet.over(under), g.over.over(under), g.down.over(under)] {
                        for (color, share) in stops {
                            for step in 1..=4 {
                                let strong = f64::from(step) / 4.0;
                                let lit = with(color, share * strong * f64::from(body), fill);
                                check("text on a press", g.text, lit);
                                check("muted on a press", mix(g.muted, g.text, strong), lit);
                            }
                        }
                    }
                }
            }
            // The aurora where words begin. It lies on them too, also while
            // there is light at the pointer.
            let cap = f64::from(crate::aurora::cap(theme));
            for (x, y) in (0..grid * grid).map(|n| (at(n % grid), at(n / grid))) {
                let card = crate::glass::card_at(theme, x, y);
                let plain = [card, g.sheen.over(card), g.strip, g.well];
                for ground in plain.into_iter().chain(plain.map(|c| g.light.over(c))) {
                    for color in g.aurora.map(|p| p.rgb).into_iter().chain([g.prism.crest]) {
                        let lit = |of| with(color, cap, of);
                        check("text under the aurora", lit(g.text), lit(ground));
                        check("muted under the aurora", lit(g.muted), lit(ground));
                        check("emerald under the aurora", lit(g.emerald_text), lit(ground));
                        check("ember under the aurora", lit(g.ember_text), lit(ground));
                        check("waiting under the aurora", lit(g.waiting_text), lit(ground));
                        check("stopped under the aurora", lit(g.stopped_text), lit(ground));
                    }
                }
            }
            let (body, _) = crate::motion::peaks(true, theme == Theme::Light);
            let light = if theme == Theme::Light { g.text } else { g.prism.crest };
            let pressed = with(light, f64::from(body), g.primary);
            check("the main button, pressed", g.primary_ink, pressed);
            check("a chosen segment", g.segment_text, g.segment.over(g.well));
            check("the main button", g.primary_ink, g.primary);
            for paint in g.on_primary {
                check("the main button, lit", g.primary_ink, paint.over(g.primary));
            }
            // Lines need less: 3.
            for line in g.aurora {
                let c = contrast(line.over(g.tint), g.tint);
                assert!(c >= 3.0, "{theme:?} a line of {line:?}: {c:.2}");
            }
            println!("{theme:?}: {lowest:.2?}");
        }
    }

    #[test]
    fn high_contrast_uses_only_the_users_colours() {
        let s = SystemColors {
            window: Rgb(0, 0, 0),
            window_text: Rgb(255, 255, 0),
            highlight: Rgb(0, 0, 255),
            highlight_text: Rgb(255, 255, 255),
            gray_text: Rgb(5, 5, 5),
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
