//! One draw line. The brain writes them in one form (`draw.format_line`):
//!
//! ```text
//! VERB [K] [#N | numbers] ["text"] [@id] [color=] [icon=] [width=] [speed=] [straight] [keep]
//! ```
//!
//! and has checked them. What reaches the screen is checked here again.

use super::text::{asks_for_secret, unseen, without_links};
use super::{
    Color, DrawLine, Drawing, MAX_ANSWER, MAX_CARD, MAX_INK_MOVES, MAX_LABEL, MAX_STROKE_POINTS, MIN_ALPHA, Place,
    Point, Shape,
};
use crate::lines::{element_id, int, unescape};

const COLORS: [(&str, u32); 15] = [
    ("red", 0xFF3B30),
    ("orange", 0xFF9500),
    ("yellow", 0xFFCC00),
    ("green", 0x34C759),
    ("mint", 0x00C7BE),
    ("teal", 0x30B0C7),
    ("cyan", 0x32ADE6),
    ("blue", 0x007AFF),
    ("indigo", 0x5856D6),
    ("purple", 0xAF52DE),
    ("pink", 0xFF2D55),
    ("brown", 0xA2845E),
    ("gray", 0x8E8E93),
    ("white", 0xFFFFFF),
    ("black", 0x000000),
];

impl Shape {
    fn named(verb: &str) -> Option<Shape> {
        Some(match verb {
            "box" => Shape::Box,
            "highlight" => Shape::Highlight,
            "circle" => Shape::Circle,
            "ellipse" => Shape::Ellipse,
            "line" => Shape::Line,
            "arrow" => Shape::Arrow,
            "stroke" => Shape::Stroke,
            "step" => Shape::Step(0),
            "label" => Shape::Label,
            "card" => Shape::Card,
            "text" => Shape::Text,
            "pen" => Shape::Pen,
            "marker" => Shape::Marker,
            "answer" => Shape::Answer,
            _ => return None,
        })
    }

    fn takes_element(self) -> bool {
        !matches!(
            self,
            Shape::Line | Shape::Stroke | Shape::Text | Shape::Pen | Shape::Marker
        )
    }

    fn needs_text(self) -> bool {
        matches!(self, Shape::Label | Shape::Card | Shape::Text | Shape::Answer)
    }

    fn takes_text(self) -> bool {
        self.needs_text() || (self.takes_element() && self != Shape::Answer)
    }

    fn takes_icon(self) -> bool {
        matches!(self, Shape::Label | Shape::Card | Shape::Step(_) | Shape::Answer)
    }

    fn takes_width(self) -> bool {
        !self.takes_icon() && self != Shape::Text
    }

    fn takes_speed(self) -> bool {
        matches!(self, Shape::Stroke | Shape::Pen | Shape::Marker)
    }
}

/// Words split at spaces; one in quotes keeps its spaces and its quotes.
fn words(rest: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut rest = rest.trim_start_matches(' ');
    while !rest.is_empty() {
        let end = if let Some(inside) = rest.strip_prefix('"') {
            let mut escaped = false;
            let close = inside.find(|c| {
                let close = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                close
            });
            close.ok_or("unterminated quoted string")? + 2
        } else {
            rest.find([' ', '"']).unwrap_or(rest.len())
        };
        out.push(&rest[..end]);
        rest = rest[end..].trim_start_matches(' ');
    }
    Ok(out)
}

/// `line` for a frame of `size` pixels. An error says why it is not drawn.
pub fn parse(line: &str, size: (i64, i64)) -> Result<DrawLine, String> {
    let line = line.trim();
    let (verb, rest) = line.split_once(' ').unwrap_or((line, ""));
    let mut words = words(rest)?.into_iter().peekable();
    if verb == "clear" {
        return match words.next() {
            None => Ok(DrawLine::Clear),
            Some(_) => Err("clear takes nothing".into()),
        };
    }
    let number = |w: &&str| int(Some(w)).is_ok();
    let mut numbers = Vec::new();
    if verb == "erase" {
        while let Some(word) = words.next_if(number) {
            numbers.push(int(Some(word))?);
        }
        return match (&numbers[..], words.next(), words.next()) {
            ([], Some(id), None) if id.starts_with('@') => Ok(DrawLine::Erase(name(&id[1..])?)),
            ([x, y, w, h], None, None) => Ok(DrawLine::EraseArea(area(verb, [*x, *y, *w, *h], size)?)),
            _ => Err("erase needs @id or X Y W H".into()),
        };
    }
    let mut shape = Shape::named(verb).ok_or_else(|| format!("unknown drawing {verb}"))?;
    if let Shape::Step(_) = shape {
        let k = int(words.next()).map_err(|_| "step needs K X Y or K #N")?;
        let k = u8::try_from(k).ok().filter(|k| (1..=99).contains(k));
        shape = Shape::Step(k.ok_or("step number must be 1-99")?);
    }
    let element = match words.next_if(|w| w.starts_with('#')) {
        Some(_) if !shape.takes_element() => return Err(format!("{verb} takes coordinates, not #N")),
        Some(word) => match element_id(word)? {
            (n, "") => Some(n),
            _ => return Err(format!("bad element {word}")),
        },
        None => None,
    };
    if element.is_none() {
        while let Some(word) = words.next_if(number) {
            numbers.push(int(Some(word))?);
        }
    }
    let said = match words.next_if(|w| w.starts_with('"')) {
        Some(_) if !shape.takes_text() => return Err(format!("{verb} takes no text")),
        Some(word) => text(verb, shape, &unescape(&word[1..word.len() - 1]))?,
        None => None,
    };
    if shape.needs_text() && said.is_none() {
        return Err(format!("{verb} needs text"));
    }
    let mut drawing = Drawing {
        shape,
        place: match element {
            Some(n) => Place::Element(n),
            None => place(verb, shape, &numbers, size)?,
        },
        text: said,
        id: None,
        color: None,
        icon: None,
        width: None,
        speed: None,
        straight: false,
        keep: false,
    };
    for word in words {
        option(verb, &mut drawing, word)?;
    }
    Ok(DrawLine::Draw(drawing))
}

fn name(id: &str) -> Result<String, String> {
    let fine = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    match (1..=24).contains(&id.len()) && id.chars().all(fine) {
        true => Ok(id.into()),
        false => Err("bad id: 1-24 letters, digits, - or _".into()),
    }
}

fn option(verb: &str, d: &mut Drawing, word: &str) -> Result<(), String> {
    if let Some(id) = word.strip_prefix('@') {
        d.id = Some(name(id)?);
        return Ok(());
    }
    let within = |value: &str, low: i64, high: i64| {
        let n = int(Some(value)).ok().filter(|n| (low..=high).contains(n));
        n.ok_or_else(|| format!("{} must be {low}-{high}", word.split('=').next().unwrap_or(word)))
    };
    match word.split_once('=') {
        None if word == "keep" => d.keep = true,
        None if word == "straight" && d.shape == Shape::Arrow => d.straight = true,
        Some(("color", value)) => d.color = Some(color(value)?),
        Some(("icon", value)) if d.shape.takes_icon() => {
            let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.';
            if !(1..=48).contains(&value.len()) || !value.chars().all(fine) {
                return Err("bad icon: a name like star.fill".into());
            }
            if ["apple.logo", "applelogo"].contains(&value) {
                return Err(format!(
                    "icon {value} is not allowed: a drawing never wears the system's marks"
                ));
            }
            d.icon = Some(value.into());
        }
        Some(("width", value)) if d.shape.takes_width() => d.width = Some(within(value, 1, 24)? as u8),
        Some(("speed", value)) if d.shape.takes_speed() => d.speed = Some(within(value, 50, 4000)? as u16),
        _ => return Err(format!("unknown {verb} option")),
    }
    Ok(())
}

fn color(value: &str) -> Result<Color, String> {
    if let Some((_, rgb)) = COLORS.iter().find(|(name, _)| *name == value) {
        let [_, r, g, b] = rgb.to_be_bytes();
        return Ok([r, g, b, 0xFF]);
    }
    let hex = value.strip_prefix('#').filter(|h| matches!(h.len(), 6 | 8));
    let hex = hex.filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
    let n = hex.and_then(|h| u32::from_str_radix(&format!("{h:f<8}"), 16).ok());
    match n.ok_or("unknown color: a name or #RRGGBB")?.to_be_bytes() {
        [.., a] if a < MIN_ALPHA => Err(format!(
            "color {value} is nearly invisible: alpha at least {MIN_ALPHA:02x}"
        )),
        rgba => Ok(rgba),
    }
}

/// None: an empty label, which is no label.
fn text(verb: &str, shape: Shape, raw: &str) -> Result<Option<String>, String> {
    let lines = matches!(shape, Shape::Card | Shape::Answer);
    let (text, limit) = match shape {
        Shape::Card => (without_links(raw.trim()), MAX_CARD),
        Shape::Answer => (without_links(raw.trim()), MAX_ANSWER),
        _ => (raw.split_whitespace().collect::<Vec<_>>().join(" "), MAX_LABEL),
    };
    if text.is_empty() {
        return Ok(None);
    }
    if text.chars().count() > limit {
        return Err(format!("{verb} text longer than {limit} chars"));
    }
    if text.chars().any(|c| unseen(c) && !(lines && matches!(c, '\n' | '\t'))) {
        return Err(format!("{verb} text has characters that do not show"));
    }
    if asks_for_secret(&text) {
        return Err(format!(
            "{verb} text asks for a password or code: Parachute never asks for one on screen"
        ));
    }
    Ok(Some(text))
}

fn inside((x, y): Point, (w, h): (i64, i64)) -> bool {
    (0..w).contains(&x) && (0..h).contains(&y)
}

fn area(verb: &str, [x, y, w, h]: [i64; 4], size: (i64, i64)) -> Result<[i64; 4], String> {
    if w <= 0 || h <= 0 {
        return Err(format!("{verb} needs positive W H"));
    }
    if !inside((x, y), size) || x + w > size.0 || y + h > size.1 {
        return Err(format!("{verb} {x},{y} {w}x{h} runs outside screenshot"));
    }
    Ok([x, y, w, h])
}

fn place(verb: &str, shape: Shape, numbers: &[i64], size: (i64, i64)) -> Result<Place, String> {
    let pairs = || numbers.chunks_exact(2).map(|p| (p[0], p[1]));
    let even = numbers.len() % 2 == 0;
    let place = match (shape, numbers) {
        (Shape::Box | Shape::Highlight | Shape::Ellipse, [x, y, w, h]) => {
            return area(verb, [*x, *y, *w, *h], size).map(Place::Area);
        }
        (Shape::Circle, [x, y, r]) if *r > 0 && *r <= size.0.max(size.1) => Place::Circle((*x, *y), *r),
        (Shape::Circle, [_, _, _]) => return Err("circle needs a positive R, not larger than the screenshot".into()),
        (Shape::Line | Shape::Arrow, [x1, y1, x2, y2]) if (x1, y1) == (x2, y2) => {
            return Err(format!("{verb} needs two different points"));
        }
        (Shape::Line | Shape::Arrow, [_, _, _, _]) => Place::Path(pairs().collect()),
        (Shape::Stroke, _) if even && (2..=MAX_STROKE_POINTS).contains(&(numbers.len() / 2)) => {
            Place::Path(pairs().collect())
        }
        (Shape::Pen | Shape::Marker, _) if even && (2..=1 + MAX_INK_MOVES).contains(&(numbers.len() / 2)) => {
            let mut at = (0, 0);
            let moved = |(dx, dy)| {
                at = (at.0 + dx, at.1 + dy);
                at
            };
            Place::Path(pairs().map(moved).collect())
        }
        (Shape::Step(_) | Shape::Label | Shape::Card | Shape::Text | Shape::Answer, [x, y]) => Place::At((*x, *y)),
        (Shape::Answer, []) => Place::Anywhere,
        _ => return Err(format!("{verb} needs other numbers than these {}", numbers.len())),
    };
    let points = match &place {
        Place::At(p) | Place::Circle(p, _) => std::slice::from_ref(p),
        Place::Path(points) => points,
        _ => &[],
    };
    match points.iter().find(|p| !inside(**p, size)) {
        Some((x, y)) => Err(format!("{verb} point {x},{y} outside screenshot")),
        None => Ok(place),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (i64, i64) = (128, 96);

    fn drawing(line: &str) -> Drawing {
        match parse(line, SIZE) {
            Ok(DrawLine::Draw(d)) => d,
            other => panic!("{line}: {other:?}"),
        }
    }

    fn plain(shape: Shape, place: Place) -> Drawing {
        Drawing {
            shape,
            place,
            text: None,
            id: None,
            color: None,
            icon: None,
            width: None,
            speed: None,
            straight: false,
            keep: false,
        }
    }

    /// The cases of `everyShapeParses` in DrawTests.swift, as the brain sends them.
    #[test]
    fn every_shape_is_read() {
        let some = |s: &str| Some(s.to_string());
        let path = |p: &[Point]| Place::Path(p.to_vec());
        for (line, expected) in [
            (
                r#"box 10 10 50 20 "Save" @s color=red keep"#,
                Drawing {
                    text: some("Save"),
                    id: some("s"),
                    color: Some([0xFF, 0x3B, 0x30, 0xFF]),
                    keep: true,
                    ..plain(Shape::Box, Place::Area([10, 10, 50, 20]))
                },
            ),
            (
                "ellipse 10 10 30 20",
                plain(Shape::Ellipse, Place::Area([10, 10, 30, 20])),
            ),
            (
                "line 0 0 50 50 width=6",
                Drawing {
                    width: Some(6),
                    ..plain(Shape::Line, path(&[(0, 0), (50, 50)]))
                },
            ),
            (
                r#"arrow 10 80 40 18 "Go" straight"#,
                Drawing {
                    text: some("Go"),
                    straight: true,
                    ..plain(Shape::Arrow, path(&[(10, 80), (40, 18)]))
                },
            ),
            (
                "stroke 1 1 20 20 40 5 speed=300",
                Drawing {
                    speed: Some(300),
                    ..plain(Shape::Stroke, path(&[(1, 1), (20, 20), (40, 5)]))
                },
            ),
            (
                r#"step 2 40 40 "Then this""#,
                Drawing {
                    text: some("Then this"),
                    ..plain(Shape::Step(2), Place::At((40, 40)))
                },
            ),
            ("step 3 #4", plain(Shape::Step(3), Place::Element(4))),
            (
                r#"label 30 30 "Here" icon=star.fill"#,
                Drawing {
                    text: some("Here"),
                    icon: some("star.fill"),
                    ..plain(Shape::Label, Place::At((30, 30)))
                },
            ),
            (
                r#"card 30 30 "Line one\nLine two""#,
                Drawing {
                    text: some("Line one\nLine two"),
                    ..plain(Shape::Card, Place::At((30, 30)))
                },
            ),
            (
                "pen 10 10 20 0 0 20 width=3 speed=1600",
                Drawing {
                    width: Some(3),
                    speed: Some(1600),
                    ..plain(Shape::Pen, path(&[(10, 10), (30, 10), (30, 30)]))
                },
            ),
            ("marker 5 5 40 0", plain(Shape::Marker, path(&[(5, 5), (45, 5)]))),
            (
                r###"answer "## Steps\n1. Open\n2. Click""###,
                Drawing {
                    text: some("## Steps\n1. Open\n2. Click"),
                    ..plain(Shape::Answer, Place::Anywhere)
                },
            ),
            (
                r##"box #7 "Send \"all\"" color=#ff3b30cc"##,
                Drawing {
                    text: some("Send \"all\""),
                    color: Some([0xFF, 0x3B, 0x30, 0xCC]),
                    ..plain(Shape::Box, Place::Element(7))
                },
            ),
        ] {
            assert_eq!(parse(line, SIZE), Ok(DrawLine::Draw(expected)), "{line}");
        }
        assert_eq!(parse("erase @s", SIZE), Ok(DrawLine::Erase("s".into())));
        assert_eq!(parse("erase 0 0 10 10", SIZE), Ok(DrawLine::EraseArea([0, 0, 10, 10])));
        assert_eq!(parse(" clear ", SIZE), Ok(DrawLine::Clear));
    }

    /// `linesAreChecked` in DrawTests.swift, and what else must not show.
    #[test]
    fn lines_are_checked_again() {
        let long = |n: usize| "x".repeat(n);
        for (line, why) in [
            ("box 100 90 50 20", "outside screenshot"),
            ("box -1 0 5 5", "outside screenshot"),
            ("box 128 0 1 1", "outside screenshot"),
            ("box 1 1 0 5", "positive W H"),
            ("box 1 1 5", "other numbers"),
            ("box 1 1 5 5 5", "other numbers"),
            ("box 1 1 99999999999 5", "other numbers"),
            ("circle 64 48 200", "not larger than"),
            ("circle 64 48 0", "positive R"),
            ("circle 200 48 5", "outside screenshot"),
            ("pen 120 10 50 0", "170,10 outside"),
            ("pen 1 1", "other numbers"),
            ("stroke 1 1", "other numbers"),
            ("stroke 1 1 2", "other numbers"),
            ("stroke 1 1 200 1", "outside screenshot"),
            (&format!("stroke{}", " 1 1".repeat(49)), "other numbers"),
            (&format!("pen 1 1{}", " 1 0".repeat(65)), "other numbers"),
            ("box 1 1 5 5 frobnicate", "unknown box option"),
            ("box 1 1 5 5 straight", "unknown box option"),
            ("box 1 1 5 5 speed=300", "unknown box option"),
            ("box 1 1 5 5 icon=star", "unknown box option"),
            ("label 5 5 \"x\" width=3", "unknown label option"),
            ("box 1 1 5 5 color=chartreuse", "unknown color"),
            ("box 1 1 5 5 color=#ff00", "unknown color"),
            ("box 1 1 5 5 color=#ff000010", "nearly invisible"),
            ("box 1 1 5 5 color=#ff00003f", "nearly invisible"),
            ("box 1 1 5 5 @no!", "bad id"),
            ("box 1 1 5 5 @", "bad id"),
            (&format!("box 1 1 5 5 @{}", long(25)), "bad id"),
            ("step 0 5 5", "1-99"),
            ("step 100 5 5", "1-99"),
            ("step 5 5", "other numbers"),
            ("step", "needs K"),
            ("line 1 1 1 1", "two different points"),
            ("line #3", "not #N"),
            ("box #0", "element"),
            ("box #3x", "element"),
            ("label 5 5", "needs text"),
            ("label 5 5 \"\"", "needs text"),
            ("card 5 5 \" \\n \"", "needs text"),
            ("line 1 1 5 5 \"x\"", "takes no text"),
            (&format!("label 5 5 \"{}\"", long(121)), "longer than 120"),
            (&format!("answer \"{}\"", long(4001)), "longer than 4000"),
            (&format!("card 5 5 \"{}\"", long(601)), "longer than 600"),
            ("label 5 5 \"a\u{202E}b\"", "do not show"),
            ("card 5 5 \"a\u{7}b\"", "do not show"),
            ("label 5 5 \"open", "unterminated"),
            ("label 5 5 \"open\\\"", "unterminated"),
            ("label 5 5 \"x\" icon=apple.logo", "not allowed"),
            ("label 5 5 \"x\" icon=applelogo", "not allowed"),
            ("label 5 5 \"x\" icon=Star", "bad icon"),
            ("line 0 0 5 5 width=30", "width must be 1-24"),
            ("pen 1 1 2 2 speed=9", "speed must be 50-4000"),
            ("erase 1 1 5 5 @x", "erase needs"),
            ("erase", "erase needs"),
            ("clear all", "takes nothing"),
            ("scribble 1 1", "unknown drawing"),
            ("", "unknown drawing"),
            ("Box 1 1 5 5", "unknown drawing"),
        ] {
            let said = parse(line, SIZE).expect_err(line);
            assert!(said.contains(why), "{line}: {said}");
        }
        for line in [
            "box 0 0 128 96",
            "circle 0 0 128",
            "box 1 1 5 5 color=#ff000040",
            "box 1 1 5 5 \"\"",
            &format!("answer \"{}\"", "\u{e9}".repeat(4000)),
            &format!("pen 1 1{}", " 1 0".repeat(64)),
            "label 5 5 \"x\" icon=lock.fill",
        ] {
            assert!(parse(line, SIZE).is_ok(), "{line}");
        }
    }

    #[test]
    fn words_on_screen_are_plain_and_ask_for_nothing() {
        let text = |line: &str| drawing(line).text.unwrap();
        assert_eq!(text(r#"card 5 5 "See [here](javascript:alert(1)""#), "See here");
        assert_eq!(text("label 5 5 \" two\\n  words \""), "two words");
        assert_eq!(text("label 5 5 \"[a](b)\""), "[a](b)", "one line: shown as it is");
        for line in [
            r#"label 5 5 "Enter your password""#,
            r#"answer "Please type the verification code we sent""#,
            r#"card 5 5 "Confirm your Apple ID [passcode](x) here""#,
            r#"text 5 5 "What is your PIN?""#,
            r#"box 1 1 5 5 "Re-enter password""#,
            r#"step 1 5 5 "Paste the 2FA code""#,
            r#"arrow #3 "Type\nthe pin""#,
        ] {
            assert!(parse(line, SIZE).unwrap_err().contains("password or code"), "{line}");
        }
    }
}
