//! From a drawing to its place on the screen: frame pixels to global physical
//! pixels, the words beside a shape, and the lines to trace.
//!
//! Lengths of the drawing itself (a badge, a gap, a line's width) are points:
//! they are multiplied by the scale of the monitor it is on.

use std::time::Duration;

use super::board::{DRAW_TIME, Placed, Rect, grown, holds};
use super::{Drawing, Place, Shape};
use crate::plan::Mapping;

type At = (f64, f64);

/// The font a text is set in. Sizes are in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    /// Beside a shape, and of a label: 12.5, semibold.
    Label,
    /// Of a text: 15, semibold.
    Text,
    /// Of a card: 12.5.
    Card,
}

/// Measures text the way it will be drawn.
pub trait TextMeasure {
    /// Width and height in points of `text`, wrapped at `width`.
    fn measure(&self, text: &str, font: Font, width: f64) -> (f64, f64);
}

/// One monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub bounds: Rect,
    /// Its DPI over 96.
    pub scale: f64,
}

/// The number of a step sits on a disc of this size.
pub const BADGE: f64 = 26.0;
/// Every drawn word starts with the mark of Parachute, so that none passes for
/// another app's. Its width with the gap after it.
pub const MARK: f64 = 18.0;
/// The line that says "Parachute" on a card.
pub const CARD_HEADER: f64 = 20.0;
/// Left and right of a card's text, and above and below it.
pub const CARD_PADDING: At = (14.0, 11.0);
const CARD_WIDTH: f64 = 260.0;
const LABEL_WIDTH: f64 = 280.0;

fn middle([x, y, w, h]: Rect) -> At {
    (x + w / 2.0, y + h / 2.0)
}

fn right([x, _, w, _]: Rect) -> f64 {
    x + w
}

fn bottom([_, y, _, h]: Rect) -> f64 {
    y + h
}

fn around((x, y): At, by: f64) -> Rect {
    grown([x, y, 0.0, 0.0], by)
}

/// The smallest rectangle around `points`.
pub fn bounds(points: &[At]) -> Rect {
    let low = |v: fn(&At) -> f64| points.iter().map(v).fold(f64::INFINITY, f64::min);
    let high = |v: fn(&At) -> f64| points.iter().map(v).fold(f64::NEG_INFINITY, f64::max);
    if points.is_empty() {
        return [0.0; 4];
    }
    let (x, y) = (low(|p| p.0), low(|p| p.1));
    [x, y, high(|p| p.0) - x, high(|p| p.1) - y]
}

/// The monitor that holds `at`, or the nearest one.
pub fn screen_of(at: At, screens: &[Screen]) -> Option<Screen> {
    let away = |s: &Screen| {
        let r = s.bounds;
        let x = (r[0] - at.0).max(at.0 - right(r)).max(0.0);
        let y = (r[1] - at.1).max(at.1 - bottom(r)).max(0.0);
        x.hypot(y)
    };
    let holding = screens.iter().find(|s| holds(s.bounds, at));
    holding
        .or_else(|| screens.iter().min_by(|a, b| away(a).total_cmp(&away(b))))
        .copied()
}

/// Where `d` goes. `map` is the frame the line was written for; `element` is
/// where its element is now, for a drawing with `#N`. None: there is no
/// element, or no monitor.
pub fn place(
    d: &Drawing,
    map: &Mapping,
    element: Option<Rect>,
    screens: &[Screen],
    words: &dyn TextMeasure,
) -> Option<Placed> {
    if d.shape == Shape::Answer {
        // It is read in Parachute's own window, not over the app.
        let nowhere = Placed {
            rect: [0.0; 4],
            points: Vec::new(),
            anchor: (0.0, 0.0),
            words: None,
            scale: 1.0,
        };
        return Some(nowhere);
    }
    let at = |p: &(i64, i64)| map.to_global(p.0, p.1).ok();
    let mut points = Vec::new();
    let rect = match &d.place {
        Place::Element(_) => element?,
        Place::At(p) => around(at(p)?, 0.0),
        Place::Area(area) => map.area(*area),
        Place::Circle(centre, r) => around(at(centre)?, *r as f64 * map.scale().0),
        Place::Path(path) => {
            points = path.iter().map(at).collect::<Option<Vec<_>>>()?;
            bounds(&points)
        }
        Place::Anywhere => return None,
    };
    let screen = screen_of(points.first().copied().unwrap_or(middle(rect)), screens)?;
    let s = screen.scale;
    let mut placed = Placed {
        rect,
        points,
        anchor: middle(rect),
        words: None,
        scale: s,
    };
    if element.is_some() && matches!(d.place, Place::Element(_)) {
        on_element(d.shape, rect, &screen, &mut placed);
    }
    if let Shape::Step(_) = d.shape {
        placed.rect = around(placed.anchor, BADGE / 2.0 * s);
    }
    if let Some(text) = &d.text {
        placed.words = Some(set(d.shape, text, &placed, &screen, words));
    }
    Some(placed)
}

/// On or at an element: around it, or just beside it.
fn on_element(shape: Shape, el: Rect, screen: &Screen, placed: &mut Placed) {
    let s = screen.scale;
    let (x, y) = middle(el);
    match shape {
        Shape::Box | Shape::Highlight => placed.rect = grown(el, 4.0 * s),
        Shape::Ellipse => {
            let [x, y, w, h] = el;
            placed.rect = [x - 10.0 * s, y - 8.0 * s, w + 20.0 * s, h + 16.0 * s];
        }
        Shape::Circle => placed.rect = around((x, y), el[2].hypot(el[3]) / 2.0 + 4.0 * s),
        Shape::Arrow => {
            placed.points = arrow_to(el, screen).to_vec();
            placed.rect = bounds(&placed.points);
        }
        // At its left edge, like a number in the margin.
        Shape::Step(_) => placed.anchor = (el[0] - 4.0 * s, y),
        Shape::Label => placed.anchor = (x, bottom(el) + 6.0 * s),
        _ => placed.anchor = (right(el) + 12.0 * s, el[1]),
    }
}

/// An arrow that comes from outside the element, from above on the left if the
/// screen has room there, and stops short of it.
fn arrow_to(el: Rect, screen: &Screen) -> [At; 2] {
    let (across, down) = (90.0 * screen.scale, 54.0 * screen.scale);
    let (left, top) = (el[0] - across, el[1] - down);
    let (far, low) = (right(el) + across, bottom(el) + down);
    let room = grown(screen.bounds, -12.0 * screen.scale);
    let from = [(left, top), (far, top), (left, low), (far, low)];
    let from = from.into_iter().find(|p| holds(room, *p)).unwrap_or((left, top));
    [from, edge(grown(el, 6.0 * screen.scale), from)]
}

/// Where the way from `p` to the middle of `r` meets its edge.
fn edge(r: Rect, p: At) -> At {
    let (x, y) = middle(r);
    let (dx, dy) = (p.0 - x, p.1 - y);
    // A distance of zero never meets that edge.
    let k = (r[2] / 2.0 / dx.abs()).min(r[3] / 2.0 / dy.abs()).min(1.0);
    (x + dx * k, y + dy * k)
}

/// `r` moved so that it is inside `room`; the left and the top come first.
fn into([x, y, w, h]: Rect, room: Rect) -> Rect {
    let x = x.min(right(room) - w).max(room[0]);
    let y = y.min(bottom(room) - h).max(room[1]);
    [x, y, w, h]
}

/// Where the words of a drawing go, always on its screen.
fn set(shape: Shape, text: &str, p: &Placed, screen: &Screen, words: &dyn TextMeasure) -> Rect {
    let s = screen.scale;
    let measure = |font, width| {
        let (w, h) = words.measure(text, font, width);
        (w * s, h * s)
    };
    let room = grown(screen.bounds, -8.0 * s);
    let at = p.anchor;
    match shape {
        Shape::Card => {
            let (w, h) = measure(Font::Card, CARD_WIDTH - 2.0 * CARD_PADDING.0);
            let w = (w + 2.0 * CARD_PADDING.0 * s).max(120.0 * s);
            let h = h + (2.0 * CARD_PADDING.1 + CARD_HEADER) * s;
            return card([w, h.min(room[3])], at, room, 14.0 * s);
        }
        Shape::Text => {
            let (w, h) = measure(Font::Text, screen.bounds[2] / s / 2.0);
            return into([at.0, at.1 - h / 2.0, w + MARK * s, h], room);
        }
        _ => {}
    }
    let (w, h) = measure(Font::Label, LABEL_WIDTH);
    let (w, h) = (w + (20.0 + MARK) * s, (h + 8.0 * s).max(22.0 * s));
    let [_, top, _, _] = p.rect;
    let (x, y) = middle(p.rect);
    // Beside the shape: that covers the least of an app, whose lists and forms
    // run down. Else under it, else over it.
    let (x, y) = match shape {
        Shape::Label => (at.0 - w / 2.0, at.1),
        Shape::Arrow => {
            // At its tail, away from its head.
            let (tail, head) = (p.points[0], p.points[1]);
            let up = tail.1 <= head.1;
            (
                tail.0 - w / 2.0,
                if up { tail.1 - h - 8.0 * s } else { tail.1 + 8.0 * s },
            )
        }
        Shape::Step(_) => {
            // In the margin on the left, else on the right.
            let left = p.rect[0] - 6.0 * s - w;
            let fits = left >= room[0];
            (if fits { left } else { right(p.rect) + 6.0 * s }, y - h / 2.0)
        }
        _ if right(p.rect) + 10.0 * s + w <= right(room) => (right(p.rect) + 10.0 * s, y - h / 2.0),
        _ if bottom(p.rect) + 8.0 * s + h <= bottom(room) => (x - w / 2.0, bottom(p.rect) + 8.0 * s),
        _ => (x - w / 2.0, top - h - 8.0 * s),
    };
    into([x, y, w, h], room)
}

/// A card right of `at`, else left of it, else under it.
fn card([w, h]: [f64; 2], at: At, room: Rect, gap: f64) -> Rect {
    let places = [(at.0 + gap, at.1), (at.0 - gap - w, at.1), (at.0, at.1 + gap)];
    let fits = |(x, _): &At| *x >= room[0] && x + w <= right(room);
    let (x, y) = places.into_iter().find(fits).unwrap_or(places[0]);
    into([x, y, w, h], room)
}

/// The width of a drawing's line, in points.
pub fn line_width(d: &Drawing) -> f64 {
    match (d.width, d.shape) {
        (Some(w), _) => w.into(),
        (None, Shape::Marker) => 16.0,
        (None, Shape::Arrow | Shape::Stroke | Shape::Pen) => 3.5,
        _ => 3.0,
    }
}

/// The line to trace for a shape, as short straight pieces. A closed one ends
/// where it began. Empty for a badge and for words.
pub fn outline(d: &Drawing, p: &Placed) -> Vec<At> {
    let [x, y, w, h] = p.rect;
    // `n` pieces of an ellipse around `at`, from `turn` on; whole turns are 1.
    let arc = |at: At, rx: f64, ry: f64, turn: f64, much: f64, n: usize| {
        (0..=n).map(move |i| {
            let (sin, cos) = ((turn + much * i as f64 / n as f64) * std::f64::consts::TAU).sin_cos();
            (at.0 + rx * cos, at.1 + ry * sin)
        })
    };
    match d.shape {
        Shape::Box | Shape::Highlight => {
            let r = (8.0 * p.scale).min(w.min(h) / 3.0);
            let (left, top, right, bottom) = (x + r, y + r, x + w - r, y + h - r);
            let corners = [
                ((left, top), 0.5),
                ((right, top), 0.75),
                ((right, bottom), 0.0),
                ((left, bottom), 0.25),
            ];
            let mut line: Vec<At> = corners
                .into_iter()
                .flat_map(|(at, turn)| arc(at, r, r, turn, 0.25, 8))
                .collect();
            line.push(line[0]);
            line
        }
        // From the top, the way a hand draws it.
        Shape::Circle | Shape::Ellipse => arc(middle(p.rect), w / 2.0, h / 2.0, 0.75, 1.0, 72).collect(),
        Shape::Arrow => match bend(p, d.straight) {
            Some(c) => curve(p.points[0], c, c, p.points[1]),
            None => p.points.clone(),
        },
        Shape::Line => p.points.clone(),
        Shape::Stroke | Shape::Pen | Shape::Marker => smooth(&p.points),
        Shape::Step(_) | Shape::Label | Shape::Card | Shape::Text | Shape::Answer => Vec::new(),
    }
}

/// What an arrow bends towards: up the screen. None: it is straight.
fn bend(p: &Placed, straight: bool) -> Option<At> {
    let (a, b) = (p.points[0], p.points[1]);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let far = dx.hypot(dy);
    if straight || far <= 1.0 {
        return None;
    }
    let (mut x, mut y) = (-dy / far, dx / far);
    if y > 0.0 || (y == 0.0 && x > 0.0) {
        (x, y) = (-x, -y);
    }
    // A cubic with both handles here bends less than a quadratic: by 3/2.
    let much = (far * 0.2).min(80.0 * p.scale) / 1.5;
    Some(((a.0 + b.0) / 2.0 + x * much, (a.1 + b.1) / 2.0 + y * much))
}

/// A cubic curve in 16 pieces.
fn curve(a: At, c1: At, c2: At, b: At) -> Vec<At> {
    let point = |i: u8| {
        let t = f64::from(i) / 16.0;
        let u = 1.0 - t;
        let mix =
            |v: fn(At) -> f64| u * u * u * v(a) + 3.0 * u * u * t * v(c1) + 3.0 * u * t * t * v(c2) + t * t * t * v(b);
        (mix(|p| p.0), mix(|p| p.1))
    };
    (0..=16).map(point).collect()
}

/// A smooth line through every point (Catmull-Rom).
fn smooth(points: &[At]) -> Vec<At> {
    let get = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut out: Vec<At> = points.first().copied().into_iter().collect();
    for i in 0..points.len() as isize - 1 {
        let (before, a, b, after) = (get(i - 1), get(i), get(i + 1), get(i + 2));
        let c1 = (a.0 + (b.0 - before.0) / 6.0, a.1 + (b.1 - before.1) / 6.0);
        let c2 = (b.0 - (after.0 - a.0) / 6.0, b.1 - (after.1 - a.1) / 6.0);
        out.extend(&curve(a, c1, c2, b)[1..]);
    }
    out
}

/// The head of an arrow: its tip and the two corners behind it.
pub fn head(d: &Drawing, p: &Placed) -> [At; 3] {
    let tip = p.points[1];
    let from = bend(p, d.straight).unwrap_or(p.points[0]);
    let angle = (tip.1 - from.1).atan2(tip.0 - from.0);
    let size = (11.0 + line_width(d) * 1.6) * p.scale;
    let corner = |turn: f64| {
        let (sin, cos) = (angle + turn).sin_cos();
        (tip.0 - cos * size, tip.1 - sin * size)
    };
    let spread = std::f64::consts::PI / 7.0;
    [tip, corner(-spread), corner(spread)]
}

/// The line from a card to what it is about. None: they are next to each other.
pub fn connector(d: &Drawing, p: &Placed) -> Option<[At; 2]> {
    let card = p.words.filter(|_| d.shape == Shape::Card)?;
    let about = if let Place::Element(_) = d.place {
        p.rect
    } else {
        around(p.anchor, 0.0)
    };
    let from = edge(card, middle(about));
    let to = edge(grown(about, 4.0 * p.scale), from);
    ((to.0 - from.0).hypot(to.1 - from.1) > 12.0 * p.scale).then_some([from, to])
}

fn length(line: &[At]) -> f64 {
    line.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}

/// The first part of `line`, `fraction` (0 to 1) of its length.
pub fn part(line: &[At], fraction: f64) -> Vec<At> {
    let mut left = length(line) * fraction.clamp(0.0, 1.0);
    let mut out: Vec<At> = line.first().copied().into_iter().collect();
    for w in line.windows(2) {
        let (dx, dy) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let long = dx.hypot(dy);
        if long > left {
            out.push((w[0].0 + dx * left / long, w[0].1 + dy * left / long));
            break;
        }
        out.push(w[1]);
        left -= long;
    }
    out
}

/// How long the drawing takes to appear: ink at its pace, 0.2 to 6 seconds.
pub fn draw_time(d: &Drawing, p: &Placed) -> Duration {
    let pace = match d.shape {
        Shape::Marker => 900,
        Shape::Stroke => 1400,
        Shape::Pen => 700,
        _ => return DRAW_TIME,
    };
    let pace = f64::from(d.speed.unwrap_or(pace)) * p.scale;
    Duration::from_secs_f64((length(&p.points) / pace).clamp(0.2, 6.0))
}

/// Every part of the screen the drawing covers, a little generously.
pub fn covers(d: &Drawing, p: &Placed) -> Vec<Rect> {
    let mut out: Vec<Rect> = p.words.into_iter().collect();
    let mut line = outline(d, p);
    if d.shape == Shape::Arrow {
        line.extend(head(d, p));
    }
    line.extend(connector(d, p).into_iter().flatten());
    if !line.is_empty() {
        out.push(grown(bounds(&line), (line_width(d) / 2.0 + 4.0) * p.scale));
    }
    if let Shape::Step(_) = d.shape {
        out.push(p.rect);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::draw::board::overlap;
    use crate::draw::{DrawLine, parse};

    /// Every letter is 7 points wide and every line 16 high.
    pub struct Fixed;
    impl TextMeasure for Fixed {
        fn measure(&self, text: &str, _: Font, width: f64) -> (f64, f64) {
            let fit = (width / 7.0) as usize;
            let (mut wide, mut lines) = (0, 0);
            for line in text.split('\n') {
                let n = line.chars().count();
                wide = wide.max(n.min(fit));
                lines += n.div_ceil(fit).max(1);
            }
            (wide as f64 * 7.0, lines as f64 * 16.0)
        }
    }

    const MAIN: Screen = Screen {
        bounds: [0.0, 0.0, 1920.0, 1080.0],
        scale: 1.0,
    };
    /// Above and left of the main one, at 150 percent.
    const OTHER: Screen = Screen {
        bounds: [-2560.0, -400.0, 2560.0, 1440.0],
        scale: 1.5,
    };
    const SCREENS: [Screen; 2] = [MAIN, OTHER];
    /// A frame of the whole main screen at its own size.
    const WHOLE: Mapping = Mapping {
        region: MAIN.bounds,
        frame: [1920, 1080],
    };

    fn drawing(line: &str, map: &Mapping) -> Drawing {
        let size = (map.frame[0].into(), map.frame[1].into());
        match parse(line, size) {
            Ok(DrawLine::Draw(d)) => d,
            other => panic!("{line}: {other:?}"),
        }
    }

    fn at(line: &str, map: &Mapping, el: Option<Rect>) -> (Drawing, Placed) {
        let d = drawing(line, map);
        let p = place(&d, map, el, &SCREENS, &Fixed).unwrap_or_else(|| panic!("{line}"));
        (d, p)
    }

    fn near(a: At, b: At) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn a_small_frame_of_another_monitor_lands_on_it() {
        // Half the size of the monitor.
        let map = Mapping {
            region: OTHER.bounds,
            frame: [1280, 720],
        };
        let (_, p) = at("box 0 0 640 360", &map, None);
        assert_eq!(p.rect, [-2560.0, -400.0, 1280.0, 720.0]);
        assert_eq!(p.scale, 1.5);
        assert_eq!(at("box 639 359 1 1", &map, None).1.rect, [-1282.0, 318.0, 2.0, 2.0]);
        let (_, c) = at("circle 640 360 100", &map, None);
        assert_eq!(c.rect, [-1279.0 - 200.0, 321.0 - 200.0, 400.0, 400.0]);
        let (_, pen) = at("pen 10 10 100 0 0 50", &map, None);
        assert_eq!(pen.points, [(-2539.0, -379.0), (-2339.0, -379.0), (-2339.0, -279.0)]);
        assert_eq!(pen.rect, [-2539.0, -379.0, 200.0, 100.0]);
        // A badge is 26 points, whatever the frame shows.
        assert_eq!(at("step 1 100 100", &map, None).1.rect[2], 39.0);
    }

    #[test]
    fn a_drawing_belongs_to_the_monitor_that_holds_it() {
        let of = |x, y| screen_of((x, y), &SCREENS).unwrap().scale;
        assert_eq!((of(5.0, 5.0), of(-5.0, 5.0)), (1.0, 1.5));
        assert_eq!((of(1900.0, 2000.0), of(-900.0, -900.0)), (1.0, 1.5), "the nearest");
        assert_eq!(screen_of((0.0, 0.0), &[]), None);
        assert_eq!(place(&drawing("step 1 5 5", &WHOLE), &WHOLE, None, &[], &Fixed), None);
    }

    #[test]
    fn on_an_element() {
        let el = [400.0, 300.0, 80.0, 24.0];
        let on = |line: &str| at(line, &WHOLE, Some(el)).1;
        assert_eq!(on("box #1").rect, [396.0, 296.0, 88.0, 32.0]);
        assert_eq!(on("ellipse #1").rect, [390.0, 292.0, 100.0, 40.0]);
        assert!(near(middle(on("circle #1").rect), (440.0, 312.0)));
        assert_eq!(on("step 2 #1").anchor, (396.0, 312.0), "in the margin");
        assert_eq!(on("label #1 \"x\"").words.unwrap()[1], 330.0, "under it");
        assert_eq!(place(&drawing("box #1", &WHOLE), &WHOLE, None, &SCREENS, &Fixed), None);

        // An arrow comes from outside and stops short of it.
        let arrow = on("arrow #1");
        assert!(holds(MAIN.bounds, arrow.points[0]) && !holds(el, arrow.points[0]));
        assert!(!holds(el, arrow.points[1]) && holds(grown(el, 7.0), arrow.points[1]));
        assert!(arrow.points[0].0 < el[0] && arrow.points[0].1 < el[1]);
        // In a corner of the screen it comes from another side.
        for corner in [
            [10.0, 10.0, 40.0, 20.0],
            [1880.0, 1050.0, 30.0, 20.0],
            [5.0, 1050.0, 30.0, 20.0],
        ] {
            let p = at("arrow #1", &WHOLE, Some(corner)).1;
            assert!(holds(grown(MAIN.bounds, -12.0), p.points[0]), "{corner:?}");
        }
    }

    #[test]
    fn labels_stand_beside_their_shape() {
        let words = |line: &str| at(line, &WHOLE, None).1.words.unwrap();
        // Two letters: 14 wide, 20 of padding and 18 for the mark.
        assert_eq!(words("box 100 100 50 40 \"Go\""), [160.0, 108.0, 52.0, 24.0]);
        assert_eq!(
            words("box 1800 100 100 40 \"Go\""),
            [1824.0, 148.0, 52.0, 24.0],
            "under"
        );
        assert_eq!(words("box 1800 1000 100 40 \"Go\""), [1824.0, 1048.0, 52.0, 24.0]);
        assert_eq!(
            words("box 1800 1020 100 40 \"Go\""),
            [1824.0, 988.0, 52.0, 24.0],
            "over"
        );
        assert_eq!(words("step 1 200 200 \"Go\"")[0], 200.5 - 13.0 - 6.0 - 52.0, "left");
        assert_eq!(words("step 1 40 200 \"Go\"")[0], 40.5 + 13.0 + 6.0, "right");
        // At the tail of an arrow, away from the head.
        assert_eq!(words("arrow 500 500 600 700 \"Go\"")[1], 500.5 - 24.0 - 8.0);
        assert_eq!(words("arrow 500 500 600 300 \"Go\"")[1], 500.5 + 8.0);
        assert_eq!(at("box 1 1 9 9", &WHOLE, None).1.words, None);
    }

    #[test]
    fn words_stay_on_the_screen() {
        let long = "word ".repeat(23);
        let tall = "a\\n".repeat(250) + "a";
        let room = grown(MAIN.bounds, -8.0);
        for (x, y) in [(0, 0), (1919, 0), (0, 1079), (1919, 1079), (900, 500)] {
            for line in [
                format!("label {x} {y} \"{long}\""),
                format!("text {x} {y} \"{long}\""),
                format!("card {x} {y} \"{long}\""),
                format!("card {x} {y} \"{tall}\""),
                format!("step 9 {x} {y} \"{long}\""),
                format!("arrow {x} {y} 800 400 \"{long}\""),
                format!("circle {x} {y} 900 \"{long}\""),
            ] {
                let [wx, wy, ww, wh] = at(&line, &WHOLE, None).1.words.unwrap();
                let inside = wx >= room[0] && wy >= room[1] && wx + ww <= right(room) && wy + wh <= bottom(room);
                assert!(inside, "{line}: {:?}", [wx, wy, ww, wh]);
            }
        }
    }

    #[test]
    fn cards_stand_beside_what_they_are_about() {
        let (d, p) = at("card 100 200 \"A note about this\"", &WHOLE, None);
        assert_eq!(p.words, Some([114.5, 200.5, 147.0, 58.0]));
        assert_eq!(connector(&d, &p), None, "right next to it");
        let (_, left) = at("card 1850 200 \"A note about this\"", &WHOLE, None);
        assert_eq!(right(left.words.unwrap()), 1850.5 - 14.0);
        let el = [400.0, 300.0, 80.0, 24.0];
        let (d, p) = at("card #3 \"A note about this\"", &WHOLE, Some(el));
        assert_eq!(p.words.unwrap()[0], 480.0 + 12.0 + 14.0);
        assert!(!overlap(p.words.unwrap(), el));
        let [from, to] = connector(&d, &p).unwrap();
        assert!(from.0 > to.0 && !holds(el, to) && holds(grown(el, 5.0), to));
        assert_eq!(connector(&drawing("box 1 1 5 5 \"x\"", &WHOLE), &p), None);
    }

    #[test]
    fn everything_grows_with_the_monitors_scale() {
        let el = [-1000.0, 300.0, 80.0, 24.0];
        let (d, p) = at("box #1 \"Go\"", &WHOLE, Some(el));
        assert_eq!(p.rect, [-1006.0, 294.0, 92.0, 36.0]);
        assert_eq!(p.words.unwrap()[2..], [78.0, 36.0]);
        assert_eq!(line_width(&d), 3.0, "points");
    }

    #[test]
    fn an_answer_is_not_placed_over_the_app() {
        for line in ["answer \"x\"", "answer 5 5 \"x\"", "answer #1 \"x\""] {
            let d = drawing(line, &WHOLE);
            let p = place(&d, &WHOLE, None, &SCREENS, &Fixed).unwrap();
            assert!(covers(&d, &p).is_empty() && outline(&d, &p).is_empty(), "{line}");
        }
    }

    #[test]
    fn arrows_bend_up_and_have_a_head() {
        let (d, p) = at("arrow 0 100 200 100", &WHOLE, None);
        let line = outline(&d, &p);
        assert_eq!((line[0], line[16]), (p.points[0], p.points[1]));
        // As far as a quadratic with its handle a fifth of the way up.
        assert!(near(line[8], (100.5, 100.5 - 20.0)), "{:?}", line[8]);
        let [tip, a, b] = head(&d, &p);
        assert_eq!(tip, p.points[1]);
        assert!(a.0 < tip.0 && b.0 < tip.0, "behind the tip");
        let (d, p) = at("arrow 0 100 200 100 straight width=10", &WHOLE, None);
        assert_eq!(outline(&d, &p), p.points);
        let [_, a, b] = head(&d, &p);
        assert!(near(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), (a.0, 100.5)));
        // Either way up.
        for line in ["arrow 300 300 300 100", "arrow 300 100 300 300", "arrow 200 100 0 100"] {
            let (d, p) = at(line, &WHOLE, None);
            let half = outline(&d, &p)[8];
            assert!(half.1 <= middle(p.rect).1 && half.0 <= middle(p.rect).0, "{line}");
        }
    }

    #[test]
    fn outlines() {
        let (d, p) = at("box 100 100 60 30", &WHOLE, None);
        let line = outline(&d, &p);
        assert!(near(line[0], *line.last().unwrap()), "closed");
        assert_eq!(bounds(&line), p.rect);
        let (d, p) = at("ellipse 100 100 60 30", &WHOLE, None);
        let line = outline(&d, &p);
        assert!(near(line[0], (130.0, 100.0)) && near(line[72], line[0]));
        // Smooth, and through every point.
        let (d, p) = at("stroke 0 0 50 40 100 0", &WHOLE, None);
        let line = outline(&d, &p);
        assert_eq!(line.len(), 33);
        assert_eq!([line[0], line[16], line[32]], p.points[..]);
        assert!(outline(&drawing("step 1 5 5", &WHOLE), &p).is_empty());
    }

    #[test]
    fn a_line_is_drawn_by_its_length() {
        let line = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        assert_eq!(part(&line, 0.75), [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0)]);
        assert_eq!(part(&line, 1.0), line);
        assert_eq!(part(&line, 0.0), [(0.0, 0.0), (0.0, 0.0)]);
        assert_eq!(part(&[], 0.5), []);
        let time = |line: &str| {
            let (d, p) = at(line, &WHOLE, None);
            draw_time(&d, &p).as_millis()
        };
        assert_eq!(time("pen 0 0 700 0"), 1000);
        assert_eq!(time("pen 0 0 700 0 speed=1400"), 500);
        assert_eq!(time("pen 0 0 1 0"), 200);
        assert_eq!(time("pen 0 0 700 0 speed=50"), 6000);
        assert_eq!(time("box 0 0 700 50"), 450);
    }

    #[test]
    fn what_a_drawing_covers_holds_all_of_it() {
        for line in [
            "box 100 100 50 40 \"Go\"",
            "arrow 300 300 600 300 \"Go\"",
            "stroke 100 300 200 100 300 300 400 100",
            "step 4 300 300 \"Go\"",
            "marker 100 100 300 0",
            "card 300 300 \"A note\"",
            "label 300 300 \"Go\"",
        ] {
            let (d, p) = at(line, &WHOLE, None);
            let covered = covers(&d, &p);
            let held = |q: At| covered.iter().any(|r| holds(grown(*r, 0.01), q));
            assert!(outline(&d, &p).into_iter().all(held), "{line}");
            assert!(held(p.anchor) || d.text.is_some(), "{line}");
            assert!(p.words.is_none_or(|w| covered.contains(&w)), "{line}");
        }
        // The arrow's bend rises above both of its ends.
        let (d, p) = at("arrow 300 300 600 300", &WHOLE, None);
        assert!(covers(&d, &p)[0][1] < 280.0);
    }
}
