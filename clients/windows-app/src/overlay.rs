//! What the overlay shows at a moment, pure. The session places the drawings
//! (`draw::place` in the core); [`Layer`] turns them into [`Ink`], and
//! `win::overlay` puts that on the screen.
//!
//! Nothing here reaches outside `draw::place::covers`: the session checks that
//! part of the screen for password fields, and only that part.

use std::f64::consts::PI;
use std::time::{Duration, Instant};

use freefall_client_core::backend::Pointed;
use freefall_client_core::draw::board::{FADE_OUT, Item, LIFE, Rect, fade, grown, overlap};
use freefall_client_core::draw::place::{
    CARD_HEADER, CARD_PADDING, Font, MARK, TextMeasure, connector, covers, head, length, line_width, outline, part,
    pointer_covers,
};
use freefall_client_core::draw::{Drawing, Shape};

use crate::NAME;
use crate::theme::{Palette, Rgb, Tokens, contrast};

type At = (f64, f64);
/// Red, green, blue and alpha, 0 to 1.
pub type Paint = [f32; 4];

/// The ring around the pointer when it arrives.
const RING: Duration = Duration::from_millis(600);
/// The pointer, from its tip, in points.
const ARROW: [At; 7] = [
    (0.0, 0.0),
    (0.0, 21.0),
    (5.0, 16.5),
    (9.0, 25.0),
    (12.5, 23.5),
    (8.5, 15.0),
    (15.0, 15.0),
];

/// One thing to paint, in global physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Ink {
    Line {
        points: Vec<At>,
        width: f64,
        paint: Paint,
        dashed: bool,
    },
    /// What lies inside `points`.
    Fill { points: Vec<At>, paint: Paint },
    /// A rectangle with round corners; a disc when `radius` is half its side.
    Plate { area: Rect, radius: f64, paint: Paint },
    /// Words from the top left of `area`, wrapped at its width and never
    /// outside it.
    Words {
        text: String,
        font: Font,
        area: Rect,
        scale: f64,
        paint: Paint,
        /// Around the letters, where they stand on the app itself.
        edge: Option<Paint>,
    },
}

/// What the session wants on the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    Show(Box<Item>),
    Point(Pointed),
    Unpoint,
    Remove(Vec<u64>),
    Clear,
}

/// When the layer changes next by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Now,
    At(Instant),
    Never,
}

#[derive(Debug, Default)]
pub struct Layer {
    items: Vec<Item>,
    pointer: Option<Pointed>,
}

impl Layer {
    pub fn on(&mut self, order: Order) {
        match order {
            Order::Show(item) => self.items.push(*item),
            Order::Point(p) => self.pointer = Some(p),
            Order::Unpoint => self.pointer = None,
            Order::Remove(keys) => self.items.retain(|i| !keys.contains(&i.key)),
            Order::Clear => *self = Layer::default(),
        }
    }

    /// Forget what has faded. True when there was any.
    pub fn expire(&mut self, now: Instant) -> bool {
        let before = (self.items.len(), self.pointer.is_some());
        self.items.retain(|i| !i.gone(now));
        self.pointer.take_if(|p| now >= p.start + LIFE + FADE_OUT);
        before != (self.items.len(), self.pointer.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.pointer.is_none()
    }

    pub fn next(&self, now: Instant) -> Next {
        let pointer = self.pointer.as_ref();
        let pointing = pointer.is_some_and(|p| now < p.start + RING || now >= p.start + LIFE);
        if pointing || self.items.iter().any(|i| i.moving(now)) {
            return Next::Now;
        }
        let ends = self.items.iter().filter_map(Item::until);
        ends.chain(pointer.map(|p| p.start + LIFE))
            .min()
            .map_or(Next::Never, Next::At)
    }

    /// Something is on this monitor.
    pub fn touches(&self, monitor: Rect) -> bool {
        let shown = |i: &Item| i.drawing.shape != Shape::Answer;
        let mut parts = self
            .items
            .iter()
            .filter(|i| shown(i))
            .flat_map(|i| covers(&i.drawing, &i.placed))
            .chain(self.pointer.map(|p| pointer_covers(p.at, p.scale)));
        parts.any(|r| overlap(r, monitor))
    }

    /// Everything on the screen at `now`, from the bottom up. `still`: the user
    /// wants less motion.
    pub fn inks(&self, now: Instant, still: bool, words: &dyn TextMeasure, look: &Palette) -> Vec<Ink> {
        let mut out = Vec::new();
        for item in &self.items {
            draw(item, now, still, words, look, &mut out);
        }
        if let Some(p) = &self.pointer {
            point(p, now, still, &mut out);
        }
        out
    }
}

fn paint(c: Rgb, alpha: f32) -> Paint {
    let part = |v: u8| f32::from(v) / 255.0;
    [part(c.0), part(c.1), part(c.2), alpha]
}

fn black(alpha: f32) -> Paint {
    [0.0, 0.0, 0.0, alpha]
}

fn disc(at: At, radius: f64, paint: Paint) -> Ink {
    Ink::Plate {
        area: grown([at.0, at.1, 0.0, 0.0], radius),
        radius,
        paint,
    }
}

fn line(points: Vec<At>, width: f64, paint: Paint) -> Ink {
    Ink::Line {
        points,
        width,
        paint,
        dashed: false,
    }
}

/// White or ink, whichever is read better on `fill`.
fn text_on(fill: Rgb) -> Rgb {
    let t = Tokens::get();
    if contrast(t.white, fill) >= contrast(t.ink, fill) {
        t.white
    } else {
        t.ink
    }
}

/// The mark of Parachute, 14 points wide: every drawn word starts with it.
fn mark(at: At, s: f64, fill: Paint, ink: Paint, out: &mut Vec<Ink>) {
    out.push(disc(at, 7.0 * s, fill));
    let (x, y, r) = (at.0, at.1 - 0.4 * s, 4.3 * s);
    let dome = (0..=12).map(|i| {
        let (sin, cos) = (PI * (1.0 + f64::from(i) / 12.0)).sin_cos();
        (x + r * cos, y + r * sin)
    });
    out.push(Ink::Fill {
        points: dome.collect(),
        paint: ink,
    });
    out.push(line(vec![(x - r, y), (x, at.1 + 4.2 * s), (x + r, y)], s, ink));
}

/// Words on a tag, with a white edge that keeps it apart from what is under it.
fn tag(text: &str, area: Rect, s: f64, fill: Rgb, alpha: f32, out: &mut Vec<Ink>) {
    let [x, y, w, h] = area;
    let radius = (h / 2.0).min(11.0 * s);
    let on = text_on(fill);
    out.push(Ink::Plate {
        area,
        radius,
        paint: paint(Tokens::get().white, alpha),
    });
    out.push(Ink::Plate {
        area: grown(area, -s),
        radius: radius - s,
        paint: paint(fill, alpha),
    });
    mark(
        (x + 15.0 * s, y + h / 2.0),
        s,
        paint(on, alpha),
        paint(fill, alpha),
        out,
    );
    out.push(Ink::Words {
        text: text.into(),
        font: Font::Label,
        area: [x + (10.0 + MARK) * s, y + 4.0 * s, w - (20.0 + MARK) * s, h - 8.0 * s],
        scale: s,
        paint: paint(on, alpha),
        edge: None,
    });
}

fn draw(item: &Item, now: Instant, still: bool, words: &dyn TextMeasure, look: &Palette, out: &mut Vec<Ink>) {
    let (d, p) = (&item.drawing, &item.placed);
    let alpha = item.opacity(now);
    // An answer is read in the ask box.
    if alpha <= 0.0 || d.shape == Shape::Answer {
        return;
    }
    let (s, t) = (p.scale, Tokens::get());
    let k = f64::from(item.progress(now, still));
    let (fill, own) = match d.color {
        Some([r, g, b, a]) => (Rgb(r, g, b), f32::from(a) / 255.0),
        None => (t.emerald, 1.0),
    };
    let color = |much: f32| paint(fill, own * alpha * much);
    // What comes at the end of the drawing, from this part of it on.
    let later = |from: f64| alpha * ((k - from) / (1.0 - from)).clamp(0.0, 1.0) as f32;
    let text = d.text.as_deref().unwrap_or_default();
    match (d.shape, p.words) {
        (Shape::Label, Some(area)) => tag(text, area, s, fill, alpha, out),
        (Shape::Text, Some([x, y, w, h])) => {
            let shade = paint(text_on(fill), alpha);
            mark((x + 7.0 * s, y + h / 2.0), s, paint(fill, alpha), shade, out);
            out.push(Ink::Words {
                text: text.into(),
                font: Font::Text,
                area: [x + MARK * s, y, w - MARK * s, h],
                scale: s,
                paint: paint(fill, alpha),
                edge: Some(paint(text_on(fill), 0.7 * alpha)),
            });
        }
        (Shape::Card, Some(area)) => {
            if let Some([from, to]) = connector(d, p) {
                out.push(Ink::Line {
                    points: vec![from, to],
                    width: 1.5 * s,
                    paint: color(0.8),
                    dashed: true,
                });
                out.push(disc(to, 3.0 * s, color(1.0)));
            }
            card(text, area, s, paint(fill, alpha), alpha, look, out);
        }
        (Shape::Step(n), label) => {
            let at = (p.rect[0] + p.rect[2] / 2.0, p.rect[1] + p.rect[3] / 2.0);
            let radius = p.rect[2] / 2.0 * (0.6 + 0.4 * k);
            out.push(disc(at, radius, paint(t.white, alpha)));
            out.push(disc(at, radius - 2.0 * s, paint(fill, alpha)));
            let n = n.to_string();
            let (w, h) = words.measure(&n, Font::Label, p.rect[2]);
            out.push(Ink::Words {
                text: n,
                font: Font::Label,
                area: [at.0 - w * s / 2.0, at.1 - h * s / 2.0, w * s, h * s],
                scale: s,
                paint: paint(text_on(fill), alpha),
                edge: None,
            });
            if let (Some(area), true) = (label, k > 0.5) {
                tag(text, area, s, fill, later(0.5), out);
            }
        }
        (Shape::Marker, _) => out.push(line(part(&outline(d, p), k), line_width(d) * s, color(0.38))),
        (_, label) => {
            trace(d, item, k, color, alpha, out);
            if d.shape == Shape::Arrow && k > 0.8 {
                let head = head(d, p).to_vec();
                let much = later(0.8) / alpha;
                let around = head.iter().chain(&head[..1]).copied().collect();
                out.push(line(around, 2.5 * s, black(0.28 * later(0.8))));
                out.push(Ink::Fill {
                    points: head,
                    paint: color(much),
                });
            }
            if let (Some(area), true) = (label, k > 0.6) {
                tag(text, area, s, fill, later(0.6), out);
            }
        }
    }
}

/// The line of a shape as far as it is drawn: a soft glow, a dark halo for
/// light apps, then the line itself.
fn trace(d: &Drawing, item: &Item, k: f64, color: impl Fn(f32) -> Paint, alpha: f32, out: &mut Vec<Ink>) {
    let (p, s, w) = (&item.placed, item.placed.scale, line_width(d));
    let whole = outline(d, p);
    // The line of an arrow ends inside its head, not at the tip.
    let back = match d.shape {
        Shape::Arrow => {
            let [tip, a, b] = head(d, p);
            (tip.0 - (a.0 + b.0) / 2.0).hypot(tip.1 - (a.1 + b.1) / 2.0) * 0.8 / length(&whole).max(1.0)
        }
        _ => 0.0,
    };
    let drawn = part(&whole, k * (1.0 - back));
    let glow = [(8.0, color(0.1)), (6.0, color(0.14)), (4.0, color(0.18))];
    for (more, paint) in glow.into_iter().chain([(2.5, black(0.28 * alpha)), (0.0, color(1.0))]) {
        out.push(line(drawn.clone(), (w + more) * s, paint));
    }
    if matches!(d.shape, Shape::Box | Shape::Highlight) && k >= 1.0 {
        out.push(Ink::Fill {
            points: whole,
            paint: color(0.08),
        });
    }
}

/// A note. Its first line says whose it is, so that it passes for no other
/// app's and not for Windows' own.
fn card(text: &str, area: Rect, s: f64, accent: Paint, alpha: f32, look: &Palette, out: &mut Vec<Ink>) {
    let [x, y, w, h] = area;
    let radius = f64::from(Tokens::get().radius_card) * s;
    let (left, top) = (x + CARD_PADDING.0 * s, y + CARD_PADDING.1 * s);
    let wide = w - 2.0 * CARD_PADDING.0 * s;
    out.push(Ink::Plate {
        area,
        radius,
        paint: paint(look.line_strong, alpha),
    });
    out.push(Ink::Plate {
        area: grown(area, -s),
        radius: radius - s,
        paint: paint(look.card, alpha),
    });
    out.push(Ink::Plate {
        area: [x + 5.0 * s, y + 10.0 * s, 3.0 * s, h - 20.0 * s],
        radius: 1.5 * s,
        paint: accent,
    });
    let brand = paint(look.action, alpha);
    mark(
        (left + 7.0 * s, top + 8.0 * s),
        s,
        brand,
        paint(look.action_text, alpha),
        out,
    );
    let words = |text: &str, area, c| Ink::Words {
        text: text.into(),
        font: Font::Card,
        area,
        scale: s,
        paint: paint(c, alpha),
        edge: None,
    };
    let after = MARK * s;
    out.push(words(
        NAME,
        [left + after, top - 0.5 * s, wide - after, CARD_HEADER * s],
        look.text_muted,
    ));
    let under = top + CARD_HEADER * s;
    let tall = y + h - CARD_PADDING.1 * s - under;
    out.push(words(text, [left, under, wide, tall], look.text));
}

/// The agent's own pointer. It is there at once and does not travel: on its way
/// it would pass over what nobody checked. The real pointer never moves.
fn point(p: &Pointed, now: Instant, still: bool, out: &mut Vec<Ink>) {
    let alpha = fade(p.start, Some(p.start + LIFE), now);
    if alpha <= 0.0 {
        return;
    }
    let (s, t) = (p.scale, Tokens::get());
    let k = now.saturating_duration_since(p.start).as_secs_f64() / RING.as_secs_f64();
    if !still && k < 1.0 {
        let radius = (4.0 + 8.0 * k) * s;
        let ring = (0..=36).map(|i| {
            let (sin, cos) = (PI * f64::from(i) / 18.0).sin_cos();
            (p.at.0 + radius * cos, p.at.1 + radius * sin)
        });
        out.push(line(
            ring.collect(),
            2.0 * s,
            paint(t.emerald, alpha * (1.0 - k as f32)),
        ));
    }
    let arrow: Vec<At> = ARROW.iter().map(|(x, y)| (p.at.0 + x * s, p.at.1 + y * s)).collect();
    let around: Vec<At> = arrow.iter().chain(&arrow[..1]).copied().collect();
    out.push(line(around.clone(), 5.0 * s, black(0.2 * alpha)));
    out.push(line(around, 3.0 * s, paint(t.white, alpha)));
    out.push(Ink::Fill {
        points: arrow,
        paint: paint(t.emerald, alpha),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_client_core::draw::place::{Screen, draw_time, place};
    use freefall_client_core::draw::{DrawLine, parse};
    use freefall_client_core::fakes::Fixed;
    use freefall_client_core::plan::Mapping;

    const EVERY: [&str; 15] = [
        "box 300 300 120 60 \"Here\"",
        "highlight 300 300 120 60",
        "circle 400 400 60 \"This one\"",
        "ellipse 300 300 200 90",
        "line 100 100 500 300",
        "arrow 100 100 500 300 \"Click it\" width=24",
        "arrow 500 300 480 290 straight",
        "stroke 100 100 300 160 500 90",
        "step 3 400 400 \"Then this\"",
        "label 400 400 \"A tag\"",
        "card 400 400 \"A note of some length that takes more than one line of a card\"",
        "text 400 400 \"Only words\"",
        "pen 100 100 200 60 200 -70",
        "marker 100 100 200 60",
        "answer \"Read this\"",
    ];

    fn item(text: &str, scale: f64, start: Instant) -> Item {
        let Ok(DrawLine::Draw(drawing)) = parse(text, (1000, 800)) else {
            panic!("{text}: {:?}", parse(text, (1000, 800)));
        };
        let map = Mapping {
            frame: [1000, 800],
            region: [0.0, 0.0, 1000.0, 800.0],
        };
        let screen = Screen {
            bounds: [0.0, 0.0, 1000.0, 800.0],
            scale,
        };
        let placed = place(&drawing, &map, None, &[screen], &Fixed).unwrap();
        Item {
            key: 1,
            draw_time: draw_time(&drawing, &placed),
            drawing,
            placed,
            region: map.region,
            start,
        }
    }

    fn look() -> Palette {
        Palette::new(Tokens::get(), None)
    }

    fn inks(layer: &Layer, now: Instant) -> Vec<Ink> {
        layer.inks(now, false, &Fixed, &look())
    }

    fn bounds(points: &[At], by: f64) -> Rect {
        let least = |v: fn(&At) -> f64| points.iter().map(v).fold(f64::MAX, f64::min);
        let most = |v: fn(&At) -> f64| points.iter().map(v).fold(f64::MIN, f64::max);
        let (x, y) = (least(|p| p.0), least(|p| p.1));
        grown([x, y, most(|p| p.0) - x, most(|p| p.1) - y], by)
    }

    fn reach(ink: &Ink) -> Rect {
        match ink {
            Ink::Line { points, width, .. } => bounds(points, width / 2.0),
            Ink::Fill { points, .. } => bounds(points, 0.0),
            Ink::Plate { area, .. } | Ink::Words { area, .. } => *area,
        }
    }

    fn within(r: Rect, [x, y, w, h]: Rect) -> bool {
        let slack = 1e-6;
        r[0] >= x - slack && r[1] >= y - slack && r[0] + r[2] <= x + w + slack && r[1] + r[3] <= y + h + slack
    }

    /// The part of its life that is not a plain wait.
    fn moments(i: &Item) -> impl Iterator<Item = Instant> {
        let (start, drawn) = (i.start, i.draw_time);
        let end = i.until().map(|u| u + FADE_OUT / 2);
        (0..=20).map(move |n| start + drawn * n / 20).chain(end)
    }

    #[test]
    fn nothing_is_painted_outside_what_the_session_checked() {
        let start = Instant::now();
        for scale in [1.0, 1.5, 2.0] {
            for text in EVERY {
                let i = item(text, scale, start);
                let checked = covers(&i.drawing, &i.placed);
                let mut layer = Layer::default();
                layer.on(Order::Show(Box::new(i.clone())));
                let mut painted = 0;
                for now in moments(&i) {
                    for ink in inks(&layer, now) {
                        let r = reach(&ink);
                        assert!(
                            checked.iter().any(|c| within(r, *c)),
                            "{text} x{scale}: {ink:?} {checked:?}"
                        );
                        painted += 1;
                    }
                }
                assert_eq!(painted == 0, i.drawing.shape == Shape::Answer, "{text}");
            }
            let mut layer = Layer::default();
            let at = (500.0, 400.0);
            layer.on(Order::Point(Pointed { at, scale, start }));
            for ms in [1, 100, 300, 599, 700, 6100] {
                let inks = inks(&layer, start + Duration::from_millis(ms));
                assert!(inks.len() >= 3);
                for ink in inks {
                    assert!(within(reach(&ink), pointer_covers(at, scale)), "{ms}: {ink:?}");
                }
            }
        }
    }

    #[test]
    fn a_line_grows_and_its_head_and_words_come_last() {
        let start = Instant::now();
        let i = item("arrow 100 100 500 300 \"Click it\"", 1.0, start);
        let mut layer = Layer::default();
        layer.on(Order::Show(Box::new(i.clone())));
        let kinds = |now| {
            let inks = inks(&layer, now);
            let words = inks.iter().any(|i| matches!(i, Ink::Words { .. }));
            let fills = inks.iter().any(|i| matches!(i, Ink::Fill { .. }));
            (words, fills, bounds_of(&inks))
        };
        fn bounds_of(inks: &[Ink]) -> f64 {
            inks.iter()
                .map(|i| match i {
                    Ink::Line { points, .. } => points.last().unwrap().0,
                    _ => 0.0,
                })
                .fold(0.0, f64::max)
        }
        let early = kinds(start + i.draw_time / 10);
        assert_eq!((early.0, early.1), (false, false));
        assert!(early.2 > 100.0 && early.2 < 400.0, "{}", early.2);
        let done = kinds(start + i.draw_time);
        assert_eq!((done.0, done.1), (true, true));
        assert!(done.2 >= 499.0, "the head is at the tip: {}", done.2);
        // With less motion it is all there at once, and still fades in.
        let still = layer.inks(start + Duration::from_millis(75), true, &Fixed, &look());
        assert!(still.iter().any(|i| matches!(i, Ink::Words { .. })));
    }

    #[test]
    fn it_is_painted_again_only_while_something_changes() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut layer = Layer::default();
        assert_eq!(layer.next(start), Next::Never);
        let i = item("box 300 300 120 60", 1.0, start);
        layer.on(Order::Show(Box::new(i.clone())));
        assert_eq!(layer.next(at(100)), Next::Now);
        let until = i.until().unwrap();
        assert_eq!(layer.next(at(500)), Next::At(until));
        assert_eq!(layer.next(until), Next::Now);
        assert!(!layer.expire(until));
        assert!(layer.expire(until + FADE_OUT) && layer.is_empty());

        layer.on(Order::Show(Box::new(item("box 300 300 120 60 keep", 1.0, start))));
        assert_eq!(layer.next(at(60_000)), Next::Never);
        let pointed = Pointed {
            at: (5.0, 5.0),
            scale: 1.0,
            start: at(60_000),
        };
        layer.on(Order::Point(pointed));
        assert_eq!(layer.next(at(60_100)), Next::Now);
        assert_eq!(layer.next(at(61_000)), Next::At(at(60_000) + LIFE));
        assert!(layer.expire(at(60_000) + LIFE + FADE_OUT) && !layer.is_empty());
        layer.on(Order::Remove(vec![7]));
        assert!(!layer.is_empty());
        layer.on(Order::Remove(vec![1]));
        assert!(layer.is_empty());
        layer.on(Order::Point(pointed));
        layer.on(Order::Unpoint);
        assert!(layer.is_empty());
        layer.on(Order::Point(pointed));
        layer.on(Order::Clear);
        assert!(layer.is_empty());
    }

    #[test]
    fn only_monitors_with_a_drawing_are_touched() {
        let start = Instant::now();
        let mut layer = Layer::default();
        layer.on(Order::Show(Box::new(item("answer \"Read this\"", 1.0, start))));
        let (one, two) = ([0.0, 0.0, 1000.0, 800.0], [1000.0, 0.0, 1000.0, 800.0]);
        assert!(!layer.touches(one), "an answer is in the ask box");
        layer.on(Order::Show(Box::new(item("box 300 300 120 60", 1.0, start))));
        assert!(layer.touches(one) && !layer.touches(two));
    }

    #[test]
    fn words_can_be_read_on_any_colour() {
        let start = Instant::now();
        let read = |color: &str| {
            let i = item(&format!("label 400 400 \"A tag\" color={color}"), 1.0, start);
            let mut layer = Layer::default();
            layer.on(Order::Show(Box::new(i)));
            let all = inks(&layer, start + Duration::from_secs(1));
            all.into_iter().find_map(|i| match i {
                Ink::Words { paint, .. } => Some(paint),
                _ => None,
            })
        };
        let t = Tokens::get();
        assert_eq!(read("#FFEE00"), Some(paint(t.ink, 1.0)));
        assert_eq!(read("#102040"), Some(paint(t.white, 1.0)));
    }

    #[test]
    fn a_card_says_whose_it_is() {
        let start = Instant::now();
        let mut layer = Layer::default();
        layer.on(Order::Show(Box::new(item(
            "card 400 400 \"Your password expired\"",
            1.0,
            start,
        ))));
        let all = inks(&layer, start + Duration::from_secs(1));
        let words: Vec<&str> = all
            .iter()
            .filter_map(|i| match i {
                Ink::Words { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(words, ["Parachute", "Your password expired"]);
    }
}
