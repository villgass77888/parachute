//! What is drawn at this moment, with its limits. The session owns the board;
//! what shows it only gets copies.

use std::time::{Duration, Instant};

use super::{Drawing, Shape};

/// Drawings at once. The oldest one that fades makes room for a new one.
pub const MAX_ON_SCREEN: usize = 24;
/// Of these, the ones that stay until they are erased.
pub const MAX_KEPT: usize = 8;
/// How long a drawing stays once it is drawn, unless it is kept.
pub const LIFE: Duration = Duration::from_secs(6);
/// How long a shape takes to appear. Ink has a pace of its own.
pub const DRAW_TIME: Duration = Duration::from_millis(450);
const FADE_IN: Duration = Duration::from_millis(150);
pub const FADE_OUT: Duration = Duration::from_millis(800);

/// 0 to 1: how much there is at `now` of something that fades in from `start`,
/// and out from `until` if that is ever.
pub fn fade(start: Instant, until: Option<Instant>, now: Instant) -> f32 {
    let part = |from: Instant, of: Duration| now.saturating_duration_since(from).as_secs_f32() / of.as_secs_f32();
    let out = until.map_or(0.0, |until| part(until, FADE_OUT));
    part(start, FADE_IN).min(1.0) * (1.0 - out).max(0.0)
}

/// X Y W H in global physical pixels.
pub type Rect = [f64; 4];

/// They share an area, not just an edge.
pub fn overlap([ax, ay, aw, ah]: Rect, [bx, by, bw, bh]: Rect) -> bool {
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

pub fn holds([x, y, w, h]: Rect, (px, py): (f64, f64)) -> bool {
    (x..x + w).contains(&px) && (y..y + h).contains(&py)
}

/// `r` with `by` more on every side.
pub fn grown([x, y, w, h]: Rect, by: f64) -> Rect {
    [x - by, y - by, w + 2.0 * by, h + 2.0 * by]
}

/// Where a drawing is on the screen, in global physical pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The bounds of the shape itself, without its words. Of a label, a text
    /// and a card: the element or the point it is about.
    pub rect: Rect,
    /// The ends of a line or an arrow, the points of a stroke and of ink.
    pub points: Vec<(f64, f64)>,
    /// Where a badge, a text and a card are attached.
    pub anchor: (f64, f64),
    /// Its label, text or card.
    pub words: Option<Rect>,
    /// How many pixels a point is on its monitor.
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Its number on the board, never used again.
    pub key: u64,
    pub drawing: Drawing,
    pub placed: Placed,
    /// The part of the screen that the frame it was placed from showed. When
    /// that is somewhere else, the drawing is about nothing.
    pub region: Rect,
    pub start: Instant,
    pub draw_time: Duration,
}

impl Item {
    /// It stays until it is erased. The written answer always does.
    pub fn kept(&self) -> bool {
        self.drawing.keep || self.drawing.shape == Shape::Answer
    }

    /// When it starts to fade.
    pub fn until(&self) -> Option<Instant> {
        (!self.kept()).then(|| self.start + self.draw_time + LIFE)
    }

    /// 0 to 1: it fades in, holds, and fades out.
    pub fn opacity(&self, now: Instant) -> f32 {
        fade(self.start, self.until(), now)
    }

    /// 0 to 1: how much of it is drawn. All of it at once when the user wants
    /// less motion (`still`).
    pub fn progress(&self, now: Instant, still: bool) -> f32 {
        if still || self.draw_time.is_zero() {
            return 1.0;
        }
        let part = now.saturating_duration_since(self.start).as_secs_f32() / self.draw_time.as_secs_f32();
        let part = part.min(1.0);
        match self.drawing.shape {
            // A pen goes at an even pace.
            Shape::Stroke | Shape::Pen | Shape::Marker => part,
            _ => 1.0 - (1.0 - part).powi(3),
        }
    }

    /// It is still changing: fading, or being drawn.
    pub fn moving(&self, now: Instant) -> bool {
        now < self.start + self.draw_time.max(FADE_IN) || self.until().is_some_and(|until| now >= until)
    }

    pub fn gone(&self, now: Instant) -> bool {
        self.until().is_some_and(|until| now >= until + FADE_OUT)
    }
}

/// What adding a drawing did.
#[derive(Debug, PartialEq, Eq)]
pub struct Added {
    pub key: u64,
    /// The drawings that made room for it: the one it replaces, or the oldest.
    pub gone: Vec<u64>,
}

#[derive(Debug, Default)]
pub struct Board {
    items: Vec<Item>,
    last_key: u64,
    paused: bool,
}

impl Board {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    fn kept(&self) -> usize {
        self.items.iter().filter(|i| i.kept()).count()
    }

    /// Put `item` on the board under a new key. An error is one of the
    /// client's (`draw_paused`, `draw_limit`), and nothing changed.
    pub fn add(&mut self, mut item: Item) -> Result<Added, String> {
        if self.paused {
            return Err("draw_paused: the user turned drawing off".into());
        }
        let same = |i: &Item| i.drawing.id.is_some() && i.drawing.id == item.drawing.id;
        let old = self.items.iter().position(same);
        let takes_a_place = item.kept() && !old.is_some_and(|i| self.items[i].kept());
        if takes_a_place && self.kept() >= MAX_KEPT {
            return Err(format!(
                "draw_limit: at most {MAX_KEPT} kept drawings; erase some first"
            ));
        }
        let mut gone = Vec::new();
        self.last_key += 1;
        item.key = self.last_key;
        if let Some(i) = old {
            gone.push(self.items[i].key);
            // It keeps its place among the others, under and over them.
            self.items[i] = item;
        } else {
            while self.items.len() >= MAX_ON_SCREEN {
                // There is always one: only MAX_KEPT are kept.
                let Some(i) = self.items.iter().position(|i| !i.kept()) else {
                    return Err(format!("draw_limit: {MAX_ON_SCREEN} drawings on screen; clear first"));
                };
                gone.push(self.items.remove(i).key);
            }
            self.items.push(item);
        }
        Ok(Added {
            key: self.last_key,
            gone,
        })
    }

    /// Take away every drawing that `which` names, and say what went.
    pub fn take(&mut self, which: impl Fn(&Item) -> bool) -> Vec<Item> {
        let (gone, stay) = std::mem::take(&mut self.items).into_iter().partition(|i| which(i));
        self.items = stay;
        gone
    }

    pub fn erase(&mut self, id: &str) -> Vec<Item> {
        self.take(|i| i.drawing.id.as_deref() == Some(id))
    }

    /// The eraser: every drawing that `area` touches.
    pub fn erase_area(&mut self, area: Rect) -> Vec<Item> {
        self.take(|i| overlap(grown(i.placed.rect, 2.0), area) || holds(area, i.placed.anchor))
    }

    pub fn clear(&mut self) -> Vec<Item> {
        std::mem::take(&mut self.items)
    }

    /// Drawings that have faded.
    pub fn expire(&mut self, now: Instant) -> Vec<Item> {
        self.take(|i| i.gone(now))
    }

    /// The user turned drawing off or on again. Off takes everything away.
    /// None when it was so already.
    pub fn pause(&mut self, on: bool) -> Option<Vec<Item>> {
        if std::mem::replace(&mut self.paused, on) == on {
            return None;
        }
        Some(if on { self.clear() } else { Vec::new() })
    }
}

/// The ids of `items` that have one, for `draw.event`.
pub fn ids(items: &[Item]) -> Vec<String> {
    items.iter().filter_map(|i| i.drawing.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::{DrawLine, parse};

    fn item(line: &str, start: Instant) -> Item {
        let Ok(DrawLine::Draw(drawing)) = parse(line, (100, 100)) else {
            panic!("{line}");
        };
        Item {
            key: 0,
            drawing,
            placed: Placed {
                rect: [0.0, 0.0, 10.0, 10.0],
                points: vec![],
                anchor: (5.0, 10.0),
                words: None,
                scale: 1.0,
            },
            region: [0.0, 0.0, 100.0, 100.0],
            start,
            draw_time: DRAW_TIME,
        }
    }

    fn names(items: &[Item]) -> Vec<&str> {
        items
            .iter()
            .map(|i| i.drawing.id.as_deref().unwrap_or_default())
            .collect()
    }

    #[test]
    fn too_many_on_screen_push_out_the_oldest_not_kept() {
        let (mut b, now) = (Board::default(), Instant::now());
        b.add(item("box 0 0 9 9 @k keep", now)).unwrap();
        let first = b.add(item("box 0 0 9 9", now)).unwrap();
        for _ in 2..MAX_ON_SCREEN {
            assert!(b.add(item("box 0 0 9 9", now)).unwrap().gone.is_empty());
        }
        assert_eq!(b.items().len(), MAX_ON_SCREEN);
        let last = b.add(item("box 0 0 9 9", now)).unwrap();
        assert_eq!(last.gone, [first.key]);
        assert_eq!(b.items().len(), MAX_ON_SCREEN);
        assert_eq!(b.items()[0].drawing.id.as_deref(), Some("k"));
        let mut keys: Vec<u64> = b.items().iter().map(|i| i.key).collect();
        keys.dedup();
        assert_eq!(keys.len(), MAX_ON_SCREEN, "a key is used once");
    }

    #[test]
    fn kept_drawings_are_capped() {
        let (mut b, now) = (Board::default(), Instant::now());
        for i in 0..MAX_KEPT {
            b.add(item(&format!("box 0 0 9 9 @k{i} keep"), now)).unwrap();
        }
        for line in ["box 0 0 9 9 keep", "box 0 0 9 9 @new keep", "answer \"stays too\""] {
            assert!(b.add(item(line, now)).unwrap_err().starts_with("draw_limit"), "{line}");
        }
        // One that fades has room, but can not become a kept one.
        b.add(item("box 0 0 9 9 @f", now)).unwrap();
        assert!(b.add(item("box 0 0 9 9 @f keep", now)).is_err());
        assert_eq!(b.items().len(), MAX_KEPT + 1, "a refusal changes nothing");
        // A kept one drawn again replaces itself.
        b.add(item("circle 9 9 4 @k0 keep", now)).unwrap();
        assert_eq!(b.kept(), MAX_KEPT);
        assert_eq!(b.erase("k0").len(), 1);
        b.add(item("box 0 0 9 9 keep", now)).unwrap();
    }

    #[test]
    fn the_same_id_replaces() {
        let (mut b, now) = (Board::default(), Instant::now());
        let a = b.add(item("box 0 0 9 9 @a", now)).unwrap();
        b.add(item("box 0 0 9 9 @b", now)).unwrap();
        // Two without an id are two drawings.
        b.add(item("box 0 0 9 9", now)).unwrap();
        b.add(item("box 0 0 9 9", now)).unwrap();
        let mut moved = item("arrow 1 1 5 5 @a", now);
        moved.placed.rect[0] = 50.0;
        let again = b.add(moved).unwrap();
        assert_eq!(again.gone, [a.key]);
        assert_ne!(again.key, a.key);
        assert_eq!(names(b.items()), ["a", "b", "", ""]);
        assert_eq!(b.items()[0].placed.rect[0], 50.0);
    }

    #[test]
    fn erase_clear_and_expire() {
        let (mut b, now) = (Board::default(), Instant::now());
        b.add(item("box 0 0 9 9 @a keep", now)).unwrap();
        let mut far = item("box 0 0 9 9 @b", now);
        (far.placed.rect, far.placed.anchor) = ([50.0, 50.0, 10.0, 10.0], (80.0, 55.0));
        b.add(far.clone()).unwrap();
        b.add(item("answer \"c\" @c", now)).unwrap();
        assert!(b.erase("nothing").is_empty());
        assert!(b.erase_area([20.0, 20.0, 9.0, 9.0]).is_empty());
        assert_eq!(names(&b.erase_area([61.0, 61.0, 9.0, 9.0])), ["b"], "touched, almost");
        b.add(far).unwrap();
        assert_eq!(names(&b.erase_area([79.0, 54.0, 3.0, 3.0])), ["b"], "by its words");
        assert_eq!(names(&b.erase("c")), ["c"]);
        b.add(item("box 0 0 9 9 @d", now)).unwrap();
        let end = now + DRAW_TIME + LIFE + FADE_OUT;
        assert!(b.expire(end - Duration::from_millis(1)).is_empty());
        assert_eq!(names(&b.expire(end)), ["d"], "a is kept");
        b.add(item("box 0 0 9 9", now)).unwrap();
        let all = b.clear();
        assert_eq!(ids(&all), ["a"], "only named ones have an id");
        assert_eq!((all.len(), b.items().len()), (2, 0));
        assert!(b.clear().is_empty());
    }

    #[test]
    fn drawings_of_a_region_that_is_gone_are_taken() {
        let (mut b, now) = (Board::default(), Instant::now());
        b.add(item("box 0 0 9 9 @here", now)).unwrap();
        let mut other = item("box 0 0 9 9 @there keep", now);
        other.region = [5.0, 0.0, 100.0, 100.0];
        let region = other.region;
        b.add(other).unwrap();
        assert_eq!(names(&b.take(|i| i.region != region)), ["here"]);
        assert_eq!(names(b.items()), ["there"]);
    }

    #[test]
    fn paused_drawing_takes_all_away_and_refuses() {
        let (mut b, now) = (Board::default(), Instant::now());
        b.add(item("box 0 0 9 9 @a keep", now)).unwrap();
        assert_eq!(b.pause(false), None);
        assert_eq!(names(&b.pause(true).unwrap()), ["a"]);
        assert_eq!(b.pause(true), None);
        assert!(b.paused());
        assert!(b.add(item("box 0 0 9 9", now)).unwrap_err().starts_with("draw_paused"));
        assert_eq!(b.pause(false), Some(vec![]));
        b.add(item("box 0 0 9 9", now)).unwrap();
    }

    #[test]
    fn it_fades_in_and_out_and_is_drawn_at_a_pace() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let it = item("box 0 0 9 9", start);
        assert_eq!((it.opacity(at(0)), it.opacity(at(200))), (0.0, 1.0));
        assert_eq!((it.progress(at(0), false), it.progress(at(450), false)), (0.0, 1.0));
        assert!(it.progress(at(100), false) > 0.4, "quick at first");
        assert_eq!(it.progress(at(0), true), 1.0);
        let end = 450 + 6000;
        assert_eq!(it.opacity(at(end)), 1.0);
        assert!((it.opacity(at(end + 400)) - 0.5).abs() < 0.01);
        assert_eq!(it.opacity(at(end + 801)), 0.0);
        assert!(!it.gone(at(end + 799)) && it.gone(at(end + 800)));
        // Only while it changes does the screen have to be drawn again.
        assert!(it.moving(at(0)) && !it.moving(at(500)) && !it.moving(at(end - 1)) && it.moving(at(end)));

        let pen = item("pen 1 1 5 5", start);
        assert!((pen.progress(at(225), false) - 0.5).abs() < 0.01, "an even pace");

        for line in ["box 0 0 9 9 keep", "answer \"stays\""] {
            let kept = item(line, start);
            assert!(kept.kept() && !kept.gone(at(1 << 30)), "{line}");
            assert_eq!(kept.opacity(at(1 << 30)), 1.0);
        }
    }

    #[test]
    fn rectangles() {
        let r = [0.0, 0.0, 10.0, 10.0];
        assert!(overlap(r, [9.0, 9.0, 5.0, 5.0]) && !overlap(r, [10.0, 0.0, 5.0, 5.0]));
        assert!(overlap(r, [2.0, 2.0, 1.0, 1.0]) && overlap([2.0, 2.0, 1.0, 1.0], r));
        assert!(holds(r, (0.0, 9.9)) && !holds(r, (10.0, 5.0)) && !holds(r, (-0.1, 5.0)));
        assert_eq!(grown(r, 2.0), [-2.0, -2.0, 14.0, 14.0]);
    }
}
