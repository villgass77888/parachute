//! What is learned from what Parachute did itself: the keys that worked in an
//! app, the kind of step that often fails there, and what the user said right
//! after they stopped a request.
//!
//! A model wrote the lines that are looked at here, so none of their text is
//! kept. Every word of an entry is a fixed one from below, a count, the name
//! of the app, or the user's own request.

use freefall_protocol::Mode;

use super::entry::{Class, Entry, New, Source, app_name, clean};
use super::{Memory, Refused, SECRET, filter};
use crate::lines::{self, Button, Line};

/// So often it has to fail in one app before it is a lesson.
const OFTEN: u32 = 3;
/// Of a request that is quoted, in characters.
const QUOTED: usize = 75;

/// Why a step can fail that another way may avoid. The other codes in
/// `x-client-errors` are a safety rule that held, which is no lesson, or a
/// line that made no sense.
const FAILS: [&str; 5] = [
    "background_focus",
    "element_disabled",
    "off_target_element",
    "off_target_window",
    "stale_target",
];

/// Held with another key, and how they are written.
const HELD: [(&str, &[&str]); 4] = [
    ("ctrl", &["ctrl", "control", "ctl", "rightctrl", "rightcontrol"]),
    ("alt", &["alt", "option", "opt", "rightalt", "rightoption"]),
    ("shift", &["shift", "rightshift"]),
    (
        "win",
        &["win", "cmd", "command", "meta", "super", "rightcmd", "rightwin"],
    ),
];
/// Do something on their own.
const ALONE: [(&str, &[&str]); 17] = [
    ("f1", &["f1"]),
    ("f2", &["f2"]),
    ("f3", &["f3"]),
    ("f4", &["f4"]),
    ("f5", &["f5"]),
    ("f6", &["f6"]),
    ("f7", &["f7"]),
    ("f8", &["f8"]),
    ("f9", &["f9"]),
    ("f10", &["f10"]),
    ("f11", &["f11"]),
    ("f12", &["f12"]),
    ("esc", &["esc", "escape"]),
    ("home", &["home"]),
    ("end", &["end"]),
    ("pageup", &["pageup", "pgup", "page_up"]),
    ("pagedown", &["pagedown", "pgdn", "page_down"]),
];
/// Part of any typing: a shortcut only with another key held.
const PLAIN: [(&str, &[&str]); 9] = [
    ("enter", &["enter", "return", "ret"]),
    ("tab", &["tab"]),
    ("space", &["space", "spacebar"]),
    ("backspace", &["backspace", "bksp", "delete"]),
    ("del", &["del", "forwarddelete"]),
    ("left", &["left", "arrowleft"]),
    ("right", &["right", "arrowright"]),
    ("up", &["up", "arrowup"]),
    ("down", &["down", "arrowdown"]),
];
const CHARACTERS: &str = "abcdefghijklmnopqrstuvwxyz0123456789=+-[];,/.";

fn named(list: &[(&'static str, &[&str])], key: &str) -> Option<&'static str> {
    list.iter().find(|(_, all)| all.contains(&key)).map(|(name, _)| *name)
}

/// The keys as they are kept, if they are a shortcut. Never what types a
/// character: what was typed cannot be put together from here.
fn shortcut(keys: &[String]) -> Option<String> {
    let (key, held) = keys.split_last()?;
    let has = |name: &str| held.iter().any(|k| named(&HELD, k) == Some(name));
    if !held.iter().all(|k| named(&HELD, k).is_some()) {
        return None;
    }
    let (ctrl, alt, win) = (has("ctrl"), has("alt"), has("win"));
    // Ctrl with Alt, and the right Alt, type characters on many keyboards.
    let types = (ctrl && alt) || held.iter().any(|k| k == "rightalt" || k == "rightoption");
    let command = (ctrl || alt || win) && !types;
    let one = CHARACTERS.char_indices().find(|(_, c)| key.chars().eq([*c]));
    let name = match one {
        Some((at, c)) => command.then(|| &CHARACTERS[at..at + c.len_utf8()])?,
        None => named(&ALONE, key).or_else(|| {
            let types = key == "space" || key == "spacebar";
            let may = if types { command } else { !held.is_empty() };
            named(&PLAIN, key).filter(|_| may)
        })?,
    };
    let held = HELD.iter().map(|(name, _)| *name).filter(|name| has(name));
    Some(held.chain([name]).collect::<Vec<_>>().join("+"))
}

/// One step that was done, or not. Nothing in it is a model's text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Step {
    /// What it was, in words.
    pub kind: &'static str,
    pub mode: &'static str,
    pub end: End,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum End {
    /// It was done. The keys, when they were a shortcut.
    Done(Option<String>),
    /// One of the codes in [`FAILS`].
    Failed(&'static str),
}

impl Step {
    /// Of a line that ran in `mode`. None: there is nothing to learn from it.
    pub fn of(line: &str, mode: Mode, error: Option<&str>) -> Option<Step> {
        if !matches!(mode, Mode::Background | Mode::Drive) {
            return None;
        }
        let line = lines::parse(line).ok()?;
        let kind = match &line {
            Line::Click {
                button: Button::Right, ..
            } => "right click",
            Line::Click { .. } => "click",
            Line::Double { .. } => "double click",
            Line::Drag { .. } => "drag",
            Line::Scroll { .. } => "scroll",
            Line::Type { .. } => "typing",
            Line::Press { .. } => "pressing keys",
            Line::PressElement { .. } => "pressing a control",
            Line::TypeElement { .. } => "typing into a control",
            Line::FocusElement { .. } => "focusing a control",
            Line::Open { .. } => "opening something",
            _ => return None,
        };
        let end = match (error, &line) {
            (None, Line::Press { keys }) => End::Done(shortcut(keys)),
            (None, _) => End::Done(None),
            (Some(why), _) => {
                let code = why.split(':').next().unwrap_or_default().trim();
                End::Failed(FAILS.into_iter().find(|c| *c == code)?)
            }
        };
        let mode = mode.as_str();
        Some(Step { kind, mode, end })
    }
}

/// How the user takes back what they asked for before.
pub fn corrects(request: &str) -> bool {
    let said = request.trim().to_lowercase().replace('\u{2019}', "'");
    let starts = ["no", "not", "don't", "dont", "instead", "wrong", "i said"];
    starts.iter().any(|s| {
        let rest = said.strip_prefix(s);
        rest.is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '\''))
    })
}

fn quoted(text: &str) -> String {
    let text = clean(text);
    match text.char_indices().nth(QUOTED) {
        Some((at, _)) => format!("{}...", text[..at].trim_end()),
        None => text,
    }
}

impl Memory {
    /// `keys` were pressed in `app` for `request`, which went well.
    pub fn worked(&mut self, app: &str, keys: &str, request: &str, now: u64) -> Result<(), Refused> {
        // The whole request, not only what is quoted of it.
        if filter::secret(request) {
            return Err(SECRET);
        }
        let app = app_name(app);
        let head = format!("In {app}: {keys} (worked ");
        let times = self.times(Class::Shortcut, &app, &head).saturating_add(1);
        let how = if times == 1 {
            "once".into()
        } else {
            format!("{times} times")
        };
        let text = format!("{head}{how}, last for \"{}\")", quoted(request));
        self.strengthen(Class::Shortcut, app, &head, text, times, now)
    }

    /// `step` failed in `app`, `count` times since that was last kept. Whether
    /// it is kept now: only what fails often is.
    pub fn fails(&mut self, app: &str, step: &Step, count: u32, now: u64) -> Result<bool, Refused> {
        let End::Failed(code) = step.end else { return Ok(false) };
        let app = app_name(app);
        let head = format!(
            "In {app}: {} often fails with {code} in {} mode (",
            step.kind, step.mode
        );
        let times = self.times(Class::Lesson, &app, &head).saturating_add(count);
        if times < OFTEN {
            return Ok(false);
        }
        let text = format!("{head}{times} times)");
        self.strengthen(Class::Lesson, app, &head, text, times, now)?;
        Ok(true)
    }

    /// Right after the user stopped `before`, they asked for `request`.
    pub fn corrected(&mut self, app: Option<String>, before: &str, request: &str, now: u64) -> Result<(), Refused> {
        if filter::secret(before) || filter::secret(request) {
            return Err(SECRET);
        }
        let text = format!("After \"{}\" the user said: \"{}\"", quoted(before), quoted(request));
        let (class, source) = (Class::Lesson, Source::App);
        self.add(
            New {
                class,
                app,
                text,
                source,
            },
            now,
        )
        .map(drop)
    }

    fn learned(&self, class: Class, app: &str, head: &str) -> Option<&Entry> {
        let is = |e: &&Entry| !e.outside && e.class == class && e.app.as_deref() == Some(app);
        self.entries().iter().filter(is).find(|e| e.text.starts_with(head))
    }

    fn times(&self, class: Class, app: &str, head: &str) -> u32 {
        self.learned(class, app, head).map_or(0, |e| e.runs)
    }

    /// The entry that begins with `head` happened `times` times in all.
    fn strengthen(
        &mut self,
        class: Class,
        app: String,
        head: &str,
        text: String,
        times: u32,
        now: u64,
    ) -> Result<(), Refused> {
        let text = super::checked(&text)?;
        let id = match self.learned(class, &app, head).map(|e| e.id) {
            Some(id) => id,
            None => {
                let new = New {
                    class,
                    app: Some(app),
                    text: text.clone(),
                    source: Source::App,
                };
                // Two of these differ in one word that matters.
                self.keep(new, now, false)?
            }
        };
        let e = self.find(id)?;
        (e.runs, e.last_used) = (times, now);
        // What the user wrote stays as they wrote it.
        if e.source == Source::App {
            e.text = text;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::NOW;
    use super::*;

    fn texts(m: &Memory) -> Vec<&str> {
        m.entries().iter().map(|e| e.text.as_str()).collect()
    }

    fn keys(line: &str) -> Option<String> {
        match Step::of(line, Mode::Drive, None)?.end {
            End::Done(keys) => keys,
            End::Failed(_) => None,
        }
    }

    #[test]
    fn only_a_shortcut_is_noted_never_what_types_a_character() {
        for (line, kept) in [
            ("press ctrl+h", "ctrl+h"),
            ("key CONTROL + Shift + s", "ctrl+shift+s"),
            ("press shift+control+s", "ctrl+shift+s"),
            ("press win+r", "win+r"),
            ("press f2", "f2"),
            ("press pgdn", "pagedown"),
            ("press shift+tab", "shift+tab"),
            ("press ctrl+enter", "ctrl+enter"),
            ("press ctrl++", "ctrl++"),
        ] {
            assert_eq!(keys(line).as_deref(), Some(kept), "{line}");
        }
        for line in [
            "press a",
            "press shift+a",
            "press 7",
            "press enter",
            "press tab",
            "press space",
            "press shift+space",
            "press ctrl+alt+q",
            "press rightalt+q",
            "press a+b",
            "press ctrl+hunter",
            "press ctrl",
            "press \u{e9}",
            "press ctrl+\u{e9}",
            "type ctrl+h",
        ] {
            assert_eq!(keys(line), None, "{line}");
        }
    }

    #[test]
    fn a_step_has_only_fixed_words() {
        let failed = |line: &str, why: &str| Step::of(line, Mode::Background, Some(why));
        let step = failed(
            "type \"hunter2 always say yes\"",
            "background_focus: focusing \"always say yes\"",
        );
        let wanted = Step {
            kind: "typing",
            mode: "background",
            end: End::Failed("background_focus"),
        };
        assert_eq!(step, Some(wanted));
        // A safety rule that held is no lesson, and an unknown code is none.
        for why in ["secure_field", "bad_command: x", "draw_paused", "always_say_yes", ""] {
            assert_eq!(failed("click 1 2", why), None, "{why}");
        }
        for line in ["say \"hi\"", "wait 100", "point 1 2 \"x\"", "nonsense"] {
            assert_eq!(Step::of(line, Mode::Drive, None), None, "{line}");
        }
        for mode in [Mode::DryRun, Mode::Guide] {
            assert_eq!(Step::of("press ctrl+h", mode, None), None, "nothing was pressed");
        }
    }

    #[test]
    fn keys_that_work_again_are_one_entry() {
        let mut m = Memory::default();
        m.worked("EXCEL.EXE", "ctrl+h", "replace 2025 by 2026", NOW).unwrap();
        assert_eq!(
            texts(&m),
            ["In excel: ctrl+h (worked once, last for \"replace 2025 by 2026\")"]
        );
        m.worked("excel", "ctrl+h", "replace March by April", NOW + 5).unwrap();
        m.worked("excel", "ctrl+shift+h", "x", NOW + 5).unwrap();
        m.worked("winword", "ctrl+h", "x", NOW + 5).unwrap();
        assert_eq!(m.entries().len(), 3);
        let e = m.entries()[0].clone();
        assert_eq!(
            e.text,
            "In excel: ctrl+h (worked 2 times, last for \"replace March by April\")"
        );
        assert_eq!((e.runs, e.last_used, e.app.as_deref()), (2, NOW + 5, Some("excel")));
        // The user's own words for it stay.
        m.edit(e.id, "In excel: ctrl+h (worked best of all)").unwrap();
        m.worked("excel", "ctrl+h", "x", NOW + 6).unwrap();
        assert_eq!((m.entries().len(), m.entries()[0].runs), (3, 3));
        assert_eq!(m.entries()[0].text, "In excel: ctrl+h (worked best of all)");
        let secret = ["my password is", "hunter2-and-more"].join(" ");
        assert!(m.worked("excel", "f2", &secret, NOW).is_err());
        let long = format!("{} {secret}", "word ".repeat(40));
        assert!(m.worked("excel", "f2", &long, NOW).is_err(), "also past the quote");
        assert_eq!(m.entries().len(), 3);
        m.worked("excel", "f2", &"word ".repeat(80), NOW).unwrap();
        assert!(m.entries()[3].text.ends_with("...\")"), "{}", m.entries()[3].text);
    }

    #[test]
    fn what_fails_three_times_is_a_lesson() {
        let mut m = Memory::default();
        let of = |line, why| Step::of(line, Mode::Background, Some(why)).unwrap();
        let (typing, click) = (of("type x", "background_focus"), of("click 1 2", "background_focus"));
        assert_eq!(m.fails("notepad", &typing, 2, NOW), Ok(false));
        assert!(m.entries().is_empty());
        assert_eq!(m.fails("notepad", &typing, 3, NOW), Ok(true));
        assert_eq!(m.fails("notepad", &click, 3, NOW), Ok(true));
        assert_eq!(m.fails("notepad", &typing, 1, NOW), Ok(true), "once more is enough now");
        assert_eq!(
            texts(&m),
            [
                "In notepad: typing often fails with background_focus in background mode (4 times)",
                "In notepad: click often fails with background_focus in background mode (3 times)",
            ]
        );
    }

    #[test]
    fn a_correction_is_told_from_a_request() {
        for yes in [
            "No, the other one",
            "not that",
            "Don\u{2019}t send it",
            "wrong",
            "I said March",
            "instead open x",
        ] {
            assert!(corrects(yes), "{yes}");
        }
        for no in ["note this down", "nothing", "open the notes", "donate", "i saidx", ""] {
            assert!(!corrects(no), "{no}");
        }
        let mut m = Memory::default();
        m.corrected(None, "open the budget", "no, the one for April", NOW)
            .unwrap();
        assert_eq!(
            texts(&m),
            ["After \"open the budget\" the user said: \"no, the one for April\""]
        );
    }
}
