//! What is in a window on glass and where, pure
//! (docs/windows-ui-design.md, sections 4.3, 5 and 6). `win::controls` makes
//! the real controls of a [`Page`], and `win::parts` paints them.
//!
//! All sizes are at 96 DPI. Places are left, top, width, height.

use crate::glass::Icon;
use crate::models::Mark;
use crate::theme::{Glass, Theme, Type, Types};

pub type Place = [i32; 4];

/// A part that nobody asks about.
pub const PLAIN: i32 = -1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Display,
    Title,
    Heading,
    Body,
    Field,
    Sub,
    Caption,
    Label,
    Button,
    ButtonSmall,
}

impl Font {
    pub fn of(self, t: &Types) -> Type {
        match self {
            Font::Display => t.display,
            Font::Title => t.title,
            Font::Heading => t.heading,
            Font::Body => t.body,
            Font::Field => t.field,
            Font::Sub => t.sub,
            Font::Caption => t.caption,
            Font::Label => t.label,
            Font::Button => t.button,
            Font::ButtonSmall => t.button_small,
        }
    }

    fn get(self) -> Type {
        // The sizes are the same in both.
        self.of(&Glass::get(Theme::Dark).types)
    }
}

/// How large text is.
pub trait Measure {
    /// Width and height, with no line wider than `width`.
    fn size(&self, font: Font, text: &str, width: i32) -> (i32, i32);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Text,
    Muted,
    Good,
    Live,
    Stopped,
}

/// What the square behind an icon says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Waiting,
    Stopped,
    /// Not available.
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dot {
    None,
    Ready,
    /// Something listens or works.
    Live,
}

/// Whether a company can be used now, on the dot before its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Have {
    /// Its key is saved, or it needs none.
    Yes,
    No,
    /// Windows does not say.
    Unknown,
    /// Not a question here: no dot.
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    // Only painted.
    /// A box around other parts, and the radius of its corners.
    Panel(i32),
    /// The box around segments.
    Bar,
    /// Behind the list at the side of the window.
    Side,
    /// Behind words about safety, who receives what, and what went wrong: no
    /// light shines through it.
    Strip,
    /// A thin line between two rows.
    Line,
    /// Parachute's own mark.
    Mark,
    Tile(Icon, Tone),
    /// How many steps are reached, of how many.
    Dashes(u8, u8),
    /// The time that is left, of 1000, along the bottom of the card.
    Time(u16),

    /// Around what the microphone hears: true while it is open.
    Well(bool),
    /// The microphone: true while it is open.
    Orb(bool),
    /// How loud it was, the last moment at the right; each to 255.
    Bars(Vec<u8>),

    /// An icon alone, before a line.
    Sign(Icon),
    /// Something waits behind the name beside it.
    Spot,

    // Read: a control that only holds the words, for screen readers.
    Text(Font, Ink),
    /// Every line in the middle.
    Middle(Font, Ink),
    Chip(Dot),
    /// A company. A " (new)" at its end is painted as a chip.
    Receiver,
    /// Keys, then words: see [`keys`].
    Keys,

    // Used: real controls, painted by Parachute.
    /// The one main button of a window.
    Main(Option<Icon>),
    Quiet(Option<Icon>),
    QuietSmall(Option<Icon>),
    /// Its text is only its name.
    IconButton(Icon),
    /// The same as a main button, round.
    Round(Icon),
    /// One of a few choices beside each other.
    Segment,
    /// One of the pages in a list at the side.
    Entry(Icon),
    /// One of the filters above a list.
    Filter,
    /// One of a few choices under each other: its name, then on the next line
    /// what that means.
    Row(Icon),
    /// One of a few companies beside each other.
    Pick(Have),
    /// One model of a list, on a pill of its own: its name, then on the next
    /// line what is known of it.
    Model(Mark),
    Switch,
    /// To type in. The place is that of the box around it.
    Field(Field),
    /// Lines to read, select and copy. The place is that of the box around it.
    Area(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// The large one of the ask box.
    pub large: bool,
    /// Dots instead of letters.
    pub secret: bool,
    /// Shown while nothing is typed.
    pub hint: String,
    /// Free at the right, for buttons in the box.
    pub room: i32,
}

/// Of the bars of a level: how wide one is with the space after it.
pub const BAR_STEP: i32 = 6;

/// Beside the text of an area, for its scroll thumb.
pub const STRIP: i32 = 12;

impl Kind {
    /// Under other parts.
    pub fn is_ground(&self) -> bool {
        matches!(
            self,
            Kind::Panel(_) | Kind::Well(_) | Kind::Bar | Kind::Side | Kind::Strip | Kind::Field(_) | Kind::Area(_)
        )
    }

    /// Has a control of Windows'.
    pub fn is_control(&self) -> bool {
        !matches!(
            self,
            Kind::Panel(_)
                | Kind::Bar
                | Kind::Side
                | Kind::Strip
                | Kind::Line
                | Kind::Mark
                | Kind::Tile(..)
                | Kind::Dashes(..)
                | Kind::Sign(_)
                | Kind::Spot
                | Kind::Time(_)
                | Kind::Well(_)
                | Kind::Orb(_)
                | Kind::Bars(_)
        )
    }

    /// Pressed, to do something at once.
    pub fn is_button(&self) -> bool {
        matches!(
            self,
            Kind::Main(_) | Kind::Quiet(_) | Kind::QuietSmall(_) | Kind::IconButton(_) | Kind::Round(_)
        )
    }

    /// One of a group: the arrow keys go from one to the next.
    pub fn is_choice(&self) -> bool {
        self.choices() > 0
    }

    /// Choices of the same kind beside each other are one group; 0: no choice.
    pub fn choices(&self) -> u8 {
        match self {
            Kind::Segment | Kind::Entry(_) | Kind::Filter => 1,
            Kind::Pick(_) => 2,
            Kind::Model(_) => 3,
            Kind::Row(_) => 4,
            _ => 0,
        }
    }

    /// The arrow keys only go from one to the next: choosing it can open the
    /// field for a key, or write the settings.
    pub fn is_walked(&self) -> bool {
        self.choices() > 1
    }

    /// The keyboard can come to it.
    pub fn is_used(&self) -> bool {
        self.is_button() || self.is_choice() || matches!(self, Kind::Switch | Kind::Field(_) | Kind::Area(_))
    }

    /// The same control can become the other one.
    pub fn same_control(&self, other: &Kind) -> bool {
        let class = |k: &Kind| match k {
            k if !k.is_control() => 0,
            k if k.is_button() => 1,
            k if k.is_choice() => 7 + i32::from(k.choices()),
            Kind::Switch => 3,
            Kind::Field(f) => 4 + i32::from(f.secret),
            Kind::Area(_) => 6,
            _ => 7,
        };
        class(self) == class(other)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: i32,
    pub kind: Kind,
    /// What it says, or its name.
    pub text: String,
    /// What a screen reader calls a button whose text does not say enough;
    /// else empty.
    pub name: String,
    pub at: Place,
    /// Chosen, or switched on.
    pub on: bool,
    /// It cannot be used now.
    pub off: bool,
}

/// It is there in full from the first frame when its page comes in: a field
/// and all beside it, and every sentence. Any of them may say who receives
/// something, how to stop, or what went wrong; only a title never does.
pub fn steady(part: &Part, page: &[Part]) -> bool {
    let holds = |k: &Kind| matches!(k, Kind::Field(_) | Kind::Area(_) | Kind::Strip | Kind::Well(_));
    let [x, y, w, h] = part.at;
    let within = |[a, b, c, d]: Place| x >= a && y >= b && x + w <= a + c && y + h <= b + d;
    let beside = |p: &Part| {
        let [_, b, _, d] = p.at;
        matches!(p.kind, Kind::Field(_) | Kind::Area(_)) && part.kind.is_button() && y < b + d && b < y + h
    };
    let says = match part.kind {
        Kind::Text(font, ink) | Kind::Middle(font, ink) => {
            ink == Ink::Stopped || !matches!(font, Font::Display | Font::Title)
        }
        _ => part.kind == Kind::Receiver,
    };
    says || holds(&part.kind) || page.iter().any(|p| beside(p) || holds(&p.kind) && within(p.at))
}

/// Words on a strip, which say who receives something, reach into a light
/// that comes `reach` far from the edge of the card.
pub fn under_light(page: &Page, reach: i32) -> bool {
    let (width, height) = page.size;
    let near = |[x, y, w, h]: Place| x < reach || y < reach || x + w > width - reach || y + h > height - reach;
    let says = |p: &Part| matches!(p.kind, Kind::Text(..) | Kind::Middle(..) | Kind::Receiver);
    let on = |p: &Part, [a, b, c, d]: Place| {
        let [x, y, w, h] = p.at;
        x >= a && y >= b && x + w <= a + c && y + h <= b + d
    };
    let strips: Vec<Place> = page
        .parts
        .iter()
        .filter(|p| p.kind == Kind::Strip)
        .map(|p| p.at)
        .collect();
    let mut words = page.parts.iter().filter(|p| says(p));
    words.any(|p| near(p.at) && strips.iter().any(|s| on(p, *s)))
}

impl Part {
    /// Where the control of a field or an area is, in the box around it.
    pub fn inside(&self) -> Place {
        let [x, y, w, h] = self.at;
        match &self.kind {
            Kind::Field(f) => {
                let (pad, font) = if f.large { (18, Font::Field) } else { (14, Font::Body) };
                let line = font.get().line;
                [x + pad, y + (h - line) / 2, w - pad - f.room.max(pad), line]
            }
            Kind::Area(_) => [x + 18, y + 14, w - 18 - 6 - STRIP, h - 28],
            _ => self.at,
        }
    }
}

/// The keys at the start of a text, and the rest of it: "Ctrl+Alt+Space opens
/// this box", "Esc Esc stops it".
pub fn keys(text: &str) -> (Vec<&str>, &str) {
    let first = text.split(' ').next().unwrap_or_default();
    if first.contains('+') {
        let caps = first.split('+').filter(|k| !k.is_empty()).collect();
        return (caps, text[first.len()..].trim_start());
    }
    let (mut caps, mut rest) = (Vec::new(), text);
    while let Some(after) = rest.strip_prefix("Esc") {
        if !after.is_empty() && !after.starts_with(' ') {
            break;
        }
        caps.push("Esc");
        rest = after.trim_start();
    }
    (caps, rest)
}

const CAP_PAD: i32 = 6;
const CAP_LEAST: i32 = 24;
pub const CAP_HEIGHT: i32 = 22;
const CAP_GAP: i32 = 4;

/// Words, and where they are: left and width.
type Words<'a> = (&'a str, i32, i32);

/// Where the keys and the words of a [`Kind::Keys`] at `x` are.
pub fn key_places<'a>(m: &dyn Measure, text: &'a str, x: i32) -> (Vec<Words<'a>>, Words<'a>) {
    let (caps, rest) = keys(text);
    let mut left = x;
    let mut places = Vec::new();
    for cap in caps {
        let wide = (m.size(Font::Label, cap, 1000).0 + 2 * CAP_PAD).max(CAP_LEAST);
        places.push((cap, left, wide));
        left += wide + CAP_GAP;
    }
    if !places.is_empty() {
        left += CAP_GAP;
    }
    (places, (rest, left, m.size(Font::Caption, rest, 1000).0))
}

/// How wide the keys and the words of a [`Kind::Keys`] are together.
pub fn keys_width(m: &dyn Measure, text: &str) -> i32 {
    let (_, (_, left, wide)) = key_places(m, text, 0);
    left + wide + 1
}

pub fn chip_width(m: &dyn Measure, text: &str, dot: Dot) -> i32 {
    let dot = if dot == Dot::None { 0 } else { 8 + 6 };
    m.size(Font::Label, text, 1000).0 + 20 + dot
}

/// A window's whole inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub size: (i32, i32),
    /// In the order of Tab and of screen readers.
    pub parts: Vec<Part>,
}

impl Page {
    pub fn middle_of(&self, id: i32) -> Option<(i32, i32)> {
        let part = self.parts.iter().find(|p| p.id == id)?;
        let [x, y, w, h] = part.at;
        Some((x + w / 2, y + h / 2))
    }
}

/// Puts parts under each other.
pub struct Flow<'a> {
    pub m: &'a dyn Measure,
    /// Small measures, for a small screen.
    pub compact: bool,
    pub left: i32,
    pub right: i32,
    pub y: i32,
    pub parts: Vec<Part>,
}

impl<'a> Flow<'a> {
    pub fn new(m: &'a dyn Measure, compact: bool, (left, right): (i32, i32), y: i32) -> Flow<'a> {
        Flow {
            m,
            compact,
            left,
            right,
            y,
            parts: Vec::new(),
        }
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    /// A gap of the normal look, or the small one in its place.
    pub fn pick(&self, gap: i32) -> i32 {
        match gap {
            _ if !self.compact => gap,
            24.. => 10,
            16.. => 8,
            12.. => 6,
            _ => gap,
        }
    }

    pub fn gap(&mut self, gap: i32) {
        self.y += self.pick(gap);
    }

    pub fn button_height(&self) -> i32 {
        if self.compact { 36 } else { 40 }
    }

    /// The part that was put last can be changed: `on`, `off`.
    pub fn put(&mut self, id: i32, kind: Kind, text: &str, at: Place) -> &mut Part {
        self.parts.push(Part {
            id,
            kind,
            text: text.into(),
            name: String::new(),
            at,
            on: false,
            off: false,
        });
        self.parts.last_mut().expect("just put")
    }

    pub fn height(&self, font: Font, text: &str, width: i32) -> i32 {
        self.m.size(font, text, width).1
    }

    /// Text over the whole width, and go below it.
    pub fn text(&mut self, id: i32, font: Font, ink: Ink, text: &str) {
        let at = [self.left, self.y, self.width(), self.height(font, text, self.width())];
        self.put(id, Kind::Text(font, ink), text, at);
        self.y += at[3];
    }

    /// Lines of text in the middle, not wider than `most`.
    pub fn middle(&mut self, id: i32, font: Font, ink: Ink, text: &str, most: i32) {
        let wide = self.width().min(most);
        let at = [
            self.left + (self.width() - wide) / 2,
            self.y,
            wide,
            self.height(font, text, wide),
        ];
        self.put(id, Kind::Middle(font, ink), text, at);
        self.y += at[3];
    }

    /// How wide a button with this label is.
    pub fn button_width(&self, kind: &Kind, label: &str) -> i32 {
        let (font, pad, icon) = match kind {
            Kind::QuietSmall(icon) => (Font::ButtonSmall, 14, icon.is_some()),
            Kind::Main(icon) | Kind::Quiet(icon) => (Font::Button, 20, icon.is_some()),
            Kind::Filter => (Font::Caption, 10, false),
            Kind::Pick(have) => {
                let dot = if *have == Have::Plain { 0 } else { 8 + 8 };
                return self.m.size(Font::ButtonSmall, label, 1000).0 + 2 * 14 + dot;
            }
            _ => return 36,
        };
        self.m.size(font, label, 1000).0 + 2 * pad + if icon { 14 + 8 } else { 0 }
    }

    /// A button that ends at `right`; returns where it begins.
    pub fn button(&mut self, id: i32, kind: Kind, label: &str, right: i32, (y, height): (i32, i32)) -> i32 {
        let wide = self.button_width(&kind, label);
        self.put(id, kind, label, [right - wide, y, wide, height]);
        right - wide
    }

    /// A strip with an icon and a safety line, in full.
    pub fn strip(&mut self, id: i32, icon: Icon, text: &str) {
        const TILE: i32 = 32;
        let pad = self.pick(12);
        let words = self.left + 16 + TILE + 12;
        let wide = self.right - 16 - words;
        let high = self.height(Font::Sub, text, wide);
        let inner = high.max(TILE);
        let y = self.y;
        self.put(PLAIN, Kind::Strip, "", [self.left, y, self.width(), inner + 2 * pad]);
        self.put(
            PLAIN,
            Kind::Tile(icon, Tone::Good),
            "",
            [self.left + 16, y + pad + (inner - TILE) / 2, TILE, TILE],
        );
        let at = [words, y + pad + (inner - high) / 2, wide, high];
        self.put(id, Kind::Text(Font::Sub, Ink::Text), text, at);
        self.y += inner + 2 * pad;
    }

    /// Choices beside each other in one box: id, name, chosen, cannot be chosen.
    pub fn segments(&mut self, choices: &[(i32, &str, bool, bool)]) {
        const INSET: i32 = 4;
        let height = 40;
        let n = choices.len().max(1) as i32;
        self.put(PLAIN, Kind::Bar, "", [self.left, self.y, self.width(), height]);
        let (from, all) = (self.left + INSET, self.width() - 2 * INSET);
        for (i, (id, name, on, off)) in choices.iter().enumerate() {
            let i = i as i32;
            let (left, end) = (from + all * i / n, from + all * (i + 1) / n);
            let at = [left, self.y + INSET, end - left, height - 2 * INSET];
            let part = self.put(*id, Kind::Segment, name, at);
            (part.on, part.off) = (*on, *off);
        }
        self.y += height;
    }

    /// `below`: from the last part to the end of the card.
    pub fn page(self, width: i32, below: i32) -> Page {
        Page {
            size: (width, self.y + below),
            parts: self.parts,
        }
    }
}

/// For tests on any OS: every letter of a font is as wide as
/// the average one of the real font.
#[cfg(test)]
pub mod fake {
    use super::*;

    pub struct Letters;

    impl Measure for Letters {
        fn size(&self, font: Font, text: &str, width: i32) -> (i32, i32) {
            let t = font.get();
            let wide = |s: &str| (s.chars().count() as f32 * t.size as f32 * 0.44).ceil() as i32;
            let (mut lines, mut most) = (0, 0);
            for paragraph in text.split('\n') {
                let mut line = String::new();
                for word in paragraph.split(' ') {
                    let longer = if line.is_empty() {
                        word.into()
                    } else {
                        format!("{line} {word}")
                    };
                    if !line.is_empty() && wide(&longer) > width {
                        most = most.max(wide(&line));
                        lines += 1;
                        line = word.into();
                    } else {
                        line = longer;
                    }
                }
                most = most.max(wide(&line));
                lines += 1;
            }
            (most.min(width), lines * t.line)
        }
    }

    /// What must hold for every page: nothing outside, nothing on something
    /// else, and all that is clicked is large enough.
    pub fn check(page: &Page, name: &str) {
        let (w, h) = page.size;
        for p in &page.parts {
            let [x, y, pw, ph] = p.at;
            let inside = x >= 0 && y >= 0 && x + pw <= w && y + ph <= h && pw > 0 && ph > 0;
            assert!(inside, "{name}: {p:?} is outside of {w} x {h}");
            let clicked = p.kind.is_used() && !matches!(p.kind, Kind::Switch | Kind::Filter);
            assert!(!clicked || (pw >= 32 && ph >= 32), "{name}: {p:?} is too small");
        }
        for (i, a) in page.parts.iter().enumerate() {
            for b in &page.parts[i + 1..] {
                // A box holds other parts; its own words do not.
                let place = |p: &Part| match p.kind {
                    Kind::Panel(_) | Kind::Well(_) | Kind::Bar | Kind::Side | Kind::Strip | Kind::Spot => None,
                    _ => Some(p.inside()),
                };
                let (Some(p), Some(q)) = (place(a), place(b)) else {
                    continue;
                };
                let apart = p[0] + p[2] <= q[0] || q[0] + q[2] <= p[0] || p[1] + p[3] <= q[1] || q[1] + q[3] <= p[1];
                assert!(apart, "{name}: {a:?} and {b:?}");
            }
        }
        let mut ids: Vec<i32> = page.parts.iter().map(|p| p.id).filter(|id| *id != PLAIN).collect();
        let all = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all, "{name}: two parts with one id");
        for p in page.parts.iter().filter(|p| p.kind.is_used()) {
            assert!(p.id != PLAIN, "{name}: {p:?} has no id");
            let named = !p.text.is_empty() || matches!(p.kind, Kind::Field(_));
            assert!(named, "{name}: {p:?} has no name");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_words_are_told_apart() {
        for (text, caps, rest) in [
            (
                "Ctrl+Alt+Space opens this box",
                vec!["Ctrl", "Alt", "Space"],
                "opens this box",
            ),
            ("Esc Esc stops it too", vec!["Esc", "Esc"], "stops it too"),
            ("Esc", vec!["Esc"], ""),
            ("Escape room", vec![], "Escape room"),
            ("Nothing is running.", vec![], "Nothing is running."),
            ("", vec![], ""),
        ] {
            assert_eq!(keys(text), (caps, rest), "{text}");
        }
        let (caps, (rest, x, wide)) = key_places(&fake::Letters, "Esc Esc stops it", 10);
        assert_eq!((caps[0].1, caps[1].1), (10, 10 + caps[0].2 + 4));
        assert!(rest == "stops it" && x > caps[1].1 + caps[1].2 && wide > 0);
    }

    #[test]
    fn gaps_shrink_only_on_a_small_screen() {
        let gaps = |compact| {
            let f = Flow::new(&fake::Letters, compact, (0, 100), 0);
            [4, 8, 12, 16, 20, 24, 28].map(|g| f.pick(g))
        };
        assert_eq!(gaps(false), [4, 8, 12, 16, 20, 24, 28]);
        assert_eq!(gaps(true), [4, 8, 6, 8, 8, 10, 10]);
    }

    #[test]
    fn long_words_make_a_strip_higher_and_are_never_cut() {
        let mut f = Flow::new(&fake::Letters, false, (24, 416), 0);
        f.strip(1, Icon::Look, "Short.");
        assert_eq!(f.y, 56);
        let one = f.y;
        f.strip(2, Icon::Look, &"Screen 1 and what you type go to them. ".repeat(6));
        assert!(f.y - one > 90, "{}", f.y - one);
        let page = f.page(440, 20);
        let words = page.parts.last().unwrap();
        assert_eq!(words.at[3], fake::Letters.size(Font::Sub, &words.text, words.at[2]).1);
        fake::check(&page, "strips");
    }

    #[test]
    fn segments_fill_their_bar_without_a_gap() {
        let mut f = Flow::new(&fake::Letters, false, (24, 415), 0);
        f.segments(&[(1, "A", true, false), (2, "B", false, false), (3, "C", false, true)]);
        let s: Vec<_> = f.parts[1..].iter().map(|p| (p.at[0], p.at[0] + p.at[2])).collect();
        assert_eq!((s[0].0, s[2].1), (28, 411));
        assert!(s[0].1 == s[1].0 && s[1].1 == s[2].0);
        assert!(f.parts[1].on && f.parts[3].off && !f.parts[2].on);
    }
}
