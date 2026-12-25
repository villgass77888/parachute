//! The command lines the brain sends in `computer.commands`, the same grammar
//! as the Python and Swift parsers:
//!
//! ```text
//! move X Y            click X Y [left|right|middle] [xN]    double X Y
//! drag X1 Y1 X2 Y2    scroll X Y DX DY                       type "text"
//! press KEY[+KEY]     hold KEY | release KEY                 wait MS
//! press #N            type #N "text"                         focus #N
//! open "App or folder"
//! point X Y ["label"]     point #N ["label"]     clear        (shown, never input)
//! circle X Y R            arrow X1 Y1 X2 Y2      highlight X Y W H
//! inspect/say/done/note/task ...         (no input: acknowledged as noop)
//! ```
//!
//! The brain strips bullets, backticks and `click(...)` brackets, then sends
//! most lines as the model wrote them: `hotkey ctrl+t`, `click 10, 20` and
//! `type hello` arrive like that and must mean here what the brain checked.
//! Element lines always arrive in the form above.
//!
//! TODO(draw): drawing on screen (box, circle, arrow, step, label, card, pen,
//! marker, erase, clear, answer; `x-draw` in protocol/freefall-protocol.v1.json
//! and docs/draw.md) is not implemented on Windows and Linux yet. These clients
//! do not send the `draw` capability, so the brain sends them only `point` and
//! the v1 ink lines ([`ShowLine`]): read and acknowledged as `noop`, not shown yet.
//! An overlay per display, the checks and `draw.event` come later.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// Lines that show something on screen and never post input. Coordinates and
/// sizes are frame pixels, as sent: not checked against the frame here.
#[derive(Debug, Clone, PartialEq)]
pub enum ShowLine {
    /// `label` is empty when the line has none.
    Point {
        x: i64,
        y: i64,
        label: String,
    },
    PointElement {
        n: u32,
        label: String,
    },
    Circle {
        x: i64,
        y: i64,
        r: i64,
    },
    Arrow {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Highlight {
        x: i64,
        y: i64,
        w: i64,
        h: i64,
    },
    Clear,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Move {
        x: i64,
        y: i64,
    },
    Click {
        x: i64,
        y: i64,
        button: Button,
        count: u32,
    },
    Double {
        x: i64,
        y: i64,
    },
    Drag {
        x1: i64,
        y1: i64,
        x2: i64,
        y2: i64,
    },
    Scroll {
        x: i64,
        y: i64,
        dx: i64,
        dy: i64,
    },
    Type {
        text: String,
    },
    Press {
        keys: Vec<String>,
    },
    Hold {
        key: String,
    },
    Release {
        key: String,
    },
    Wait {
        ms: u64,
    },
    PressElement {
        n: u32,
    },
    TypeElement {
        n: u32,
        text: String,
    },
    FocusElement {
        n: u32,
    },
    /// Open or bring forward an app, or open a folder, by name. Posts no input
    /// events, but it acts.
    Open {
        target: String,
    },
    /// point, circle, arrow, highlight, clear: shown, never posted.
    Show(ShowLine),
    /// say, done, note, task, inspect, `point "text"`: nothing is posted.
    NoInput {
        verb: String,
    },
}

pub const MAX_TYPE_CHARS: usize = 2_000;
pub const MAX_WAIT_MS: u64 = 10_000;
pub const MAX_OPEN_CHARS: usize = 200;
pub const MAX_LABEL_CHARS: usize = 120;

impl Line {
    pub fn is_element(&self) -> bool {
        matches!(
            self,
            Line::PressElement { .. } | Line::TypeElement { .. } | Line::FocusElement { .. }
        )
    }
    /// The frame-pixel point a pointer line acts on (first point for drag).
    pub fn point(&self) -> Option<(i64, i64)> {
        match *self {
            Line::Move { x, y } | Line::Click { x, y, .. } | Line::Double { x, y } | Line::Scroll { x, y, .. } => {
                Some((x, y))
            }
            Line::Drag { x1, y1, .. } => Some((x1, y1)),
            _ => None,
        }
    }
    pub fn posts_input(&self) -> bool {
        !matches!(self, Line::NoInput { .. } | Line::Show(_) | Line::Wait { .. })
    }
}

/// Arguments, separated by spaces or commas.
fn tokens(rest: &str) -> impl Iterator<Item = &str> {
    rest.split(|c: char| c.is_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
}

/// A whole or decimal number in the i32 range, rounded half to even like the
/// Python and Swift parsers. No exponents.
pub(crate) fn int(tok: Option<&str>) -> Result<i64, String> {
    let t = tok.ok_or("missing number")?;
    let unsigned = t.strip_prefix('-').unwrap_or(t);
    let (whole, part) = unsigned.split_once('.').unwrap_or((unsigned, "0"));
    if [whole, part]
        .iter()
        .any(|s| s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err("not a number".into());
    }
    let v = t.parse::<f64>().map_err(|_| "not a number")?;
    if !(i32::MIN as f64..=i32::MAX as f64).contains(&v) {
        return Err("number out of range".into());
    }
    Ok(v.round_ties_even() as i64)
}

/// `#N` and what follows it.
pub(crate) fn element_id(rest: &str) -> Result<(u32, &str), String> {
    let digits = rest.strip_prefix('#').ok_or("missing #N")?;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    let (n, tail) = digits.split_at(end);
    match n.parse::<u32>() {
        Ok(n) if (1..=100_000).contains(&n) && !tail.starts_with(is_word) => Ok((n, tail.trim())),
        _ => Err("bad element id".into()),
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_quoted(s: &str) -> bool {
    s.len() >= 2 && s.starts_with(['"', '\'']) && s.chars().next() == s.chars().last()
}

/// The text of a line: quoted (`"` or `'`, with `\\ \" \' \n \t` escapes) or as
/// written. An unknown escape stays as it is, so the client types exactly the
/// text the brain checked.
fn unquote(s: &str) -> Result<String, String> {
    let s = s.trim();
    let Some(quote) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) else {
        return Ok(s.into());
    };
    let mut escaped = false;
    let closed = s[1..].chars().any(|c| {
        let end = !escaped && c == quote;
        escaped = !escaped && c == '\\';
        end
    });
    if !closed {
        return Err("unterminated string".into());
    }
    if !is_quoted(s) {
        return Ok(s.into());
    }
    Ok(unescape(&s[1..s.len() - 1]))
}

/// The escapes inside quotes: `\\ \" \' \n \t`; any other stays as it is.
pub(crate) fn unescape(inner: &str) -> String {
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(c @ ('"' | '\'' | '\\')) => out.push(c),
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    out
}

/// Zero of every script's decimal digits; 1 to 9 follow it (Unicode category
/// Nd). Python's `\d` and `float()` read them, so a model may write them.
#[rustfmt::skip]
const ZEROS: [u32; 68] = [
    0x0030, 0x0660, 0x06F0, 0x07C0, 0x0966, 0x09E6, 0x0A66, 0x0AE6, 0x0B66, 0x0BE6, 0x0C66, 0x0CE6, 0x0D66,
    0x0DE6, 0x0E50, 0x0ED0, 0x0F20, 0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0x1A80, 0x1A90, 0x1B50,
    0x1BB0, 0x1C40, 0x1C50, 0xA620, 0xA8D0, 0xA900, 0xA9D0, 0xA9F0, 0xAA50, 0xABF0, 0xFF10, 0x104A0, 0x10D30,
    0x11066, 0x110F0, 0x11136, 0x111D0, 0x112F0, 0x11450, 0x114D0, 0x11650, 0x116C0, 0x11730, 0x118E0,
    0x11950, 0x11C50, 0x11D50, 0x11DA0, 0x11F50, 0x16A60, 0x16AC0, 0x16B50, 0x1D7CE, 0x1D7D8, 0x1D7E2,
    0x1D7EC, 0x1D7F6, 0x1E140, 0x1E2F0, 0x1E4F0, 0x1E950, 0x1FBF0,
];

fn digit(c: char) -> Option<char> {
    if c.is_ascii_digit() {
        return Some(c);
    }
    let c = c as u32;
    let zero = ZEROS[..ZEROS.partition_point(|&z| z <= c)].last()?;
    char::from_digit(c - zero, 10)
}

/// Whitespace as Python's `\s` and `str.split()` see it.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// A number at the start of `s` (`-12.5`, digits of any script), read as
/// [`int`] does, and what follows it.
fn leading_int(s: &str) -> Result<(i64, &str), String> {
    let digits = |s: &str| s.find(|c| digit(c).is_none()).unwrap_or(s.len());
    let start = usize::from(s.starts_with('-'));
    let mut end = start + digits(&s[start..]);
    if let Some(part) = s[end..].strip_prefix('.') {
        // `5.` is 5 and a dot: the dot belongs to what follows.
        if digits(part) > 0 {
            end += 1 + digits(part);
        }
    }
    let ascii: String = s[..end].chars().map(|c| digit(c).unwrap_or(c)).collect();
    Ok((int(Some(&ascii))?, &s[end..]))
}

/// The label after a point: nothing, or an optional `:` and one string in
/// quotes. Runs of whitespace become one space.
fn label(tail: &str) -> Result<String, String> {
    let tail = tail.trim_matches(is_space);
    let tail = tail.strip_prefix(':').unwrap_or(tail).trim_matches(is_space);
    if tail.is_empty() {
        return Ok(String::new());
    }
    if !is_quoted(tail) {
        return Err("point takes an optional quoted label".into());
    }
    let text = unescape(&tail[1..tail.len() - 1]);
    let words: Vec<&str> = text.split(is_space).filter(|w| !w.is_empty()).collect();
    let text = words.join(" ");
    if text.chars().count() > MAX_LABEL_CHARS || text.chars().any(char::is_control) {
        return Err("bad point label".into());
    }
    Ok(text)
}

/// `point X Y ["label"]`, `point #N ["label"]`. The brain sends `point X Y` as
/// the model wrote it and stops the whole task when the client refuses it, so
/// this takes every form the brain's parser takes (`commands.py`, `point`).
fn point(rest: &str) -> Result<Line, String> {
    let rest = rest.trim_matches(is_space);
    if rest.starts_with('#') {
        let (n, tail) = element_id(rest)?;
        let label = label(tail)?;
        return Ok(Line::Show(ShowLine::PointElement { n, label }));
    }
    if is_quoted(rest) {
        // `point "the Save button"`: the brain resolves it to a place itself.
        return Ok(Line::NoInput { verb: "point".into() });
    }
    let between = |c: char| is_space(c) || c == ',';
    let (x, rest) = leading_int(rest)?;
    if !rest.starts_with(between) {
        return Err("point needs X Y".into());
    }
    let (y, tail) = leading_int(rest.trim_start_matches(between))?;
    let label = label(tail)?;
    Ok(Line::Show(ShowLine::Point { x, y, label }))
}

/// Exactly `N` numbers and nothing after them.
fn numbers<const N: usize>(rest: &str) -> Result<[i64; N], String> {
    let mut toks = tokens(rest);
    let mut out = [0; N];
    for v in &mut out {
        *v = int(toks.next())?;
    }
    match toks.next() {
        Some(extra) => Err(format!("unexpected {extra}")),
        None => Ok(out),
    }
}

/// The v1 ink lines, which the brain always sends in one form: whole numbers
/// with one space between.
fn ink(verb: &str, rest: &str) -> Result<Line, String> {
    Ok(Line::Show(match verb {
        "circle" => {
            let [x, y, r] = numbers(rest)?;
            ShowLine::Circle { x, y, r }
        }
        "arrow" => {
            let [x1, y1, x2, y2] = numbers(rest)?;
            ShowLine::Arrow { x1, y1, x2, y2 }
        }
        "highlight" => {
            let [x, y, w, h] = numbers(rest)?;
            ShowLine::Highlight { x, y, w, h }
        }
        _ => {
            let [] = numbers(rest)?;
            ShowLine::Clear
        }
    }))
}

fn typed(text: String) -> Result<String, String> {
    match text.chars().count() {
        0 => Err("type needs text".into()),
        n if n > MAX_TYPE_CHARS => Err("text too long".into()),
        _ => Ok(text),
    }
}

/// `cmd+shift+t`, `ctrl + t`, `cmd++` (cmd and "+").
fn combo(rest: &str) -> Result<Vec<String>, String> {
    if !rest.contains('+') {
        return Ok(vec![tokens(rest).next().ok_or("missing key")?.to_ascii_lowercase()]);
    }
    let text = rest.split_whitespace().collect::<String>().to_ascii_lowercase();
    let mut keys: Vec<String> = text.split('+').map(String::from).collect();
    if text.ends_with("++") {
        keys.truncate(keys.len() - 2);
        keys.push("+".into());
    }
    if keys.iter().any(String::is_empty) {
        return Err("empty key in combo".into());
    }
    Ok(keys)
}

/// Other names the brain accepts for a verb and sends on unchanged.
fn canonical(verb: &str) -> &str {
    match verb {
        "doubleclick" | "double_click" | "dblclick" => "double",
        "rightclick" | "right_click" => "click",
        "mouse_move" | "hover" => "move",
        "key" | "hotkey" | "keypress" => "press",
        "sleep" => "wait",
        "finish" => "done",
        "write" => "type",
        v => v,
    }
}

pub fn parse(line: &str) -> Result<Line, String> {
    let line = line.trim();
    let end = line
        .find(|c: char| !(c.is_ascii_alphabetic() || c == '_'))
        .unwrap_or(line.len());
    let (word, rest) = line.split_at(end);
    if rest.starts_with(is_word) {
        return Err(format!(
            "unknown verb {}",
            line.split_whitespace().next().unwrap_or_default()
        ));
    }
    let word = word.to_ascii_lowercase();
    let right = matches!(word.as_str(), "rightclick" | "right_click");
    let verb = canonical(&word);
    let rest = rest.trim();
    if verb == "focus" || (matches!(verb, "press" | "click" | "type") && rest.starts_with('#')) {
        return element(verb, right, rest);
    }
    let quoted = rest.strip_prefix(':').unwrap_or(rest); // `type: "text"` is accepted too
    let mut toks = tokens(rest);
    Ok(match verb {
        "move" => Line::Move {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "click" => {
            let (x, y) = (int(toks.next())?, int(toks.next())?);
            let mut button = if right { Button::Right } else { Button::Left };
            let mut count = 1;
            for t in toks {
                match t.to_ascii_lowercase().as_str() {
                    "left" => button = Button::Left,
                    "right" => button = Button::Right,
                    "middle" => button = Button::Middle,
                    "x1" => count = 1,
                    "x2" => count = 2,
                    "x3" => count = 3,
                    _ => return Err(format!("unknown click option {t}")),
                }
            }
            Line::Click { x, y, button, count }
        }
        "double" => Line::Double {
            x: int(toks.next())?,
            y: int(toks.next())?,
        },
        "drag" => Line::Drag {
            x1: int(toks.next())?,
            y1: int(toks.next())?,
            x2: int(toks.next())?,
            y2: int(toks.next())?,
        },
        "scroll" => Line::Scroll {
            x: int(toks.next())?,
            y: int(toks.next())?,
            dx: int(toks.next())?,
            dy: int(toks.next())?,
        },
        "type" => Line::Type {
            text: typed(unquote(quoted)?)?,
        },
        "press" => Line::Press { keys: combo(rest)? },
        "hold" | "release" => {
            let mut key = toks.next().ok_or("missing key")?.to_ascii_lowercase();
            if key == "mouse" {
                // hold mouse [left|right|middle] / release mouse [...]: a button, left by default.
                let button = toks
                    .next()
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_else(|| "left".into());
                if !matches!(button.as_str(), "left" | "right" | "middle") {
                    return Err(format!("unknown mouse button {button:?}"));
                }
                key = format!("mouse_{button}");
            }
            if verb == "hold" {
                Line::Hold { key }
            } else {
                Line::Release { key }
            }
        }
        "wait" => match int(toks.next())? {
            ms if (0..=MAX_WAIT_MS as i64).contains(&ms) => Line::Wait { ms: ms as u64 },
            _ => return Err("wait out of range".into()),
        },
        "open" => {
            let target = unquote(quoted)?;
            if target.trim().is_empty()
                || target.chars().count() > MAX_OPEN_CHARS
                || target.chars().any(char::is_control)
            {
                return Err("open needs an app or folder name".into());
            }
            Line::Open { target }
        }
        "point" => point(rest)?,
        "circle" | "arrow" | "highlight" | "clear" => ink(verb, rest)?,
        "inspect" | "say" | "done" | "note" | "task" => Line::NoInput { verb: verb.into() },
        "" => return Err("empty line".into()),
        other => return Err(format!("unknown verb {other}")),
    })
}

/// `press #N`, `click #N`, `type #N "text"`, `focus #N`.
fn element(verb: &str, right: bool, rest: &str) -> Result<Line, String> {
    let (n, tail) = element_id(rest)?;
    if verb == "type" {
        if !is_quoted(tail) {
            return Err("type #N needs quoted text".into());
        }
        return Ok(Line::TypeElement {
            n,
            text: typed(unquote(tail)?)?,
        });
    }
    if right || !tail.is_empty() {
        return Err(format!("{verb} #N takes no options"));
    }
    Ok(if verb == "focus" {
        Line::FocusElement { n }
    } else {
        Line::PressElement { n }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_demo_script_and_elements() {
        assert_eq!(parse("move 640 360").unwrap(), Line::Move { x: 640, y: 360 });
        assert_eq!(
            parse("click 640 360 right x2").unwrap(),
            Line::Click {
                x: 640,
                y: 360,
                button: Button::Right,
                count: 2
            }
        );
        assert_eq!(
            parse(r#"type "hello \"you\"\n""#).unwrap(),
            Line::Type {
                text: "hello \"you\"\n".into()
            }
        );
        assert_eq!(
            parse("press cmd+Space").unwrap(),
            Line::Press {
                keys: vec!["cmd".into(), "space".into()]
            }
        );
        assert_eq!(parse("press #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(parse("click #3").unwrap(), Line::PressElement { n: 3 });
        assert_eq!(
            parse(r#"type #2 "Jev""#).unwrap(),
            Line::TypeElement {
                n: 2,
                text: "Jev".into()
            }
        );
        assert_eq!(parse("focus #9").unwrap(), Line::FocusElement { n: 9 });
        assert_eq!(
            parse(r#"say "This is a dry run.""#).unwrap(),
            Line::NoInput { verb: "say".into() }
        );
        assert_eq!(parse("drag 1 2 3 4").unwrap().point(), Some((1, 2)));
        assert_eq!(parse("hold Control").unwrap(), Line::Hold { key: "control".into() });
        assert_eq!(
            parse("hold mouse").unwrap(),
            Line::Hold {
                key: "mouse_left".into()
            }
        );
        assert_eq!(
            parse("hold mouse right").unwrap(),
            Line::Hold {
                key: "mouse_right".into()
            }
        );
        assert_eq!(
            parse("release mouse").unwrap(),
            Line::Release {
                key: "mouse_left".into()
            }
        );
        assert_eq!(parse("release all").unwrap(), Line::Release { key: "all".into() });
        assert!(parse("hold mouse sideways").is_err());
    }

    /// Lines the Python parser accepts and sends on unchanged.
    #[test]
    fn reads_lines_as_models_write_them() {
        let click = |x, y, button| Line::Click { x, y, button, count: 1 };
        assert_eq!(parse("CLICK 10, 20").unwrap(), click(10, 20, Button::Left));
        assert_eq!(parse("click 10.6 20.5").unwrap(), click(11, 20, Button::Left)); // half to even
        assert_eq!(parse("right_click 3 4").unwrap(), click(3, 4, Button::Right));
        assert_eq!(parse("double_click 3 4").unwrap(), Line::Double { x: 3, y: 4 });
        assert_eq!(parse("hover 3 4").unwrap(), Line::Move { x: 3, y: 4 });
        assert_eq!(parse("sleep 250 ms").unwrap(), Line::Wait { ms: 250 });
        for (line, keys) in [
            ("hotkey ctrl + t", ["ctrl", "t"]),
            ("press cmd++", ["cmd", "+"]),
            ("press cmd+,", ["cmd", ","]),
        ] {
            assert_eq!(
                parse(line).unwrap(),
                Line::Press {
                    keys: keys.map(String::from).into()
                },
                "{line}"
            );
        }
        for (line, text) in [
            ("type hello", "hello"),
            ("write 'hi'", "hi"),
            (r#"type: "a""#, "a"),
            (r#"type "it\'s""#, "it's"),
            (r#"type "C:\dir""#, r"C:\dir"),
            (r#"type "a" b"#, r#""a" b"#),
        ] {
            assert_eq!(parse(line).unwrap(), Line::Type { text: text.into() }, "{line}");
        }
    }

    #[test]
    fn parses_open() {
        let open = parse(r#"open "Notepad""#).unwrap();
        assert_eq!(
            open,
            Line::Open {
                target: "Notepad".into()
            }
        );
        assert!(open.posts_input(), "open acts, so the mode gate applies");
    }

    #[test]
    fn reads_the_older_ink_lines() {
        for (line, show) in [
            ("circle 100 80 24", ShowLine::Circle { x: 100, y: 80, r: 24 }),
            (
                "arrow 1 2 3 4",
                ShowLine::Arrow {
                    x1: 1,
                    y1: 2,
                    x2: 3,
                    y2: 4,
                },
            ),
            (
                "highlight 10 20 300 40",
                ShowLine::Highlight {
                    x: 10,
                    y: 20,
                    w: 300,
                    h: 40,
                },
            ),
            ("clear", ShowLine::Clear),
        ] {
            let l = parse(line).unwrap();
            assert!(!l.posts_input() && l.point().is_none(), "{line} is never input");
            assert_eq!(l, Line::Show(show), "{line}");
        }
    }

    /// Every form here is one the brain's parser accepts and sends on as written.
    #[test]
    fn reads_point_as_models_write_it() {
        for (line, x, y, label) in [
            ("point 5 6", 5, 6, ""),
            ("Point 5, 6", 5, 6, ""),
            ("point 5,,6", 5, 6, ""),
            ("point 5.5 6.5", 6, 6, ""), // half to even
            (r#"point 5 6 "Search box""#, 5, 6, "Search box"),
            ("point 40, 18: 'Here'", 40, 18, "Here"),
            ("point 5 6:'x'", 5, 6, "x"),
            (r#"point 5 6"x""#, 5, 6, "x"),
            (r#"point 5 6 """#, 5, 6, ""),
            (r#"point 5 6 "a\n  b""#, 5, 6, "a b"),
            (r#"point 5 6 "a" b""#, 5, 6, r#"a" b"#),
            (r#"point 5 6 "C:\""#, 5, 6, r"C:\"),
            ("point\t5\t6\t\"a\tb\"", 5, 6, "a b"),
            ("point\x1c5\x1c6\x1c\"a\x1cb\"", 5, 6, "a b"),
            ("point \u{96b} \u{96c}", 5, 6, ""),   // Devanagari digits
            ("point \u{665}.\u{661} 6", 5, 6, ""), // Arabic-Indic digits
        ] {
            let label = label.into();
            assert_eq!(parse(line), Ok(Line::Show(ShowLine::Point { x, y, label })), "{line:?}");
        }
        for (line, n, label) in [("point #3", 3, ""), (r#"point #12 "Say \"hi\"""#, 12, r#"Say "hi""#)] {
            let label = label.into();
            assert_eq!(
                parse(line),
                Ok(Line::Show(ShowLine::PointElement { n, label })),
                "{line:?}"
            );
        }
        assert_eq!(
            parse(r#"point "the Save button""#),
            Ok(Line::NoInput { verb: "point".into() })
        );
        let longest = format!("point 5 6 \"{}\"", "\u{e9}".repeat(MAX_LABEL_CHARS));
        assert!(parse(&longest).is_ok(), "counted in characters, not bytes");
        let longer = format!("point 5 6 \"{}\"", "a".repeat(MAX_LABEL_CHARS + 1));
        assert!(parse(&longer).is_err());
    }

    #[test]
    fn digits_of_every_script_are_found() {
        assert!(ZEROS.is_sorted());
        assert_eq!(digit('7'), Some('7'));
        assert_eq!(digit('\u{96f}'), Some('9'));
        assert_eq!(digit('\u{970}'), None, "a sign right after the digits");
        assert_eq!(digit('\u{1d7ff}'), Some('9'), "the last of five sets in a row");
        assert_eq!(digit('/'), None);
        assert_eq!(digit('\u{b2}'), None, "superscript two is not a decimal digit");
    }

    #[test]
    fn rejects_malformed_lines() {
        for bad in [
            "",
            "click",
            "click 1",
            "click 1 2 sideways",
            "click 1 2 x9",
            "click 1e3 2",
            "click1 2",
            r#"type "cut off"#,
            r#"type """#,
            "press",
            "press a++b",
            "press +",
            "focus 3",
            "press #0",
            "press #3 x2",
            "right_click #3",
            "type #2 hello",
            "hold mouse sideways",
            "wait 99999",
            "scroll 0 0 0 2147483648",
            r#"open """#,
            "open \"a\nb\"",
            "rm -rf /",
            "point",
            "point here",
            "point 5",
            "point 5x6",
            "point 5 6 Search box",
            r#"point 5 6""#,
            "point 5 6.",
            "point 5 2147483648",
            "point 5 6 \"\u{7}\"",
            "point #0",
            "point #3 box",
            "circle 1 2",
            "circle 1 2 3 4",
            "arrow 1 2 3",
            "highlight 1 2 3 4 color=red",
            "circle a b c",
            "clear all",
            "box 1 2 3 4",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let long = format!("type \"{}\"", "a".repeat(MAX_TYPE_CHARS + 1));
        assert!(parse(&long).is_err());
    }
}
