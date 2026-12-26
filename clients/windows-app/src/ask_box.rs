//! What the ask box says and where it goes, pure. [`crate::shell`] fills a
//! [`View`]; `win::ask_box` shows it.

use freefall_client_core::protocol::Mode;
use freefall_windows::winlist::{RawWindow, SHELL_CLASSES};

use crate::glass::{self, Icon};
use crate::layout::{self, Dot, Flow, Font, Ink, Kind, Measure, PLAIN, Page, Tone};
use crate::screens::sentence;
use crate::session::Scope;
use crate::shell::{MODES, mode_name};
use crate::tooltip;

/// Everything in the box but the request being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub mode: Mode,
    pub meaning: &'static str,
    /// Who receives what, in full.
    pub who: String,
    pub state: String,
    /// A task runs: Stop instead of Send, and the mode stays as it is.
    pub busy: bool,
    /// What Casper said, then what the user should know; may be empty.
    pub answer: String,
    pub problem: Option<String>,
    /// The one button beside it.
    pub help: Option<Help>,
    /// The user speaks, or is about to.
    pub hears: Option<Hears>,
    pub shortcut: String,
    /// The state in one word.
    pub chip: &'static str,
    /// What the user asked, while that is worked on.
    pub asked: Option<String>,
    /// Nothing can be asked yet.
    pub no_model: bool,
    /// Drive can be chosen: the user allowed it (`Shell::allows`).
    pub drive: bool,
}

/// What helps with a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Help {
    /// The same request again.
    Retry,
    /// The settings, where the key that was refused can be typed again.
    Key,
    /// The settings, where the models are.
    Model,
}

impl Help {
    fn button(self) -> (i32, &'static str) {
        match self {
            Help::Retry => (RETRY, "Retry"),
            Help::Key => (KEY, "Change the key"),
            Help::Model => (MODELS, "Pick a model"),
        }
    }
}

/// The microphone, from when it is asked for until it is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hears {
    /// It is open.
    pub open: bool,
    /// The user holds the keys; else a button was pressed.
    pub by_key: bool,
}

/// What only the window knows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Now {
    /// The answer it shows is on the clipboard.
    pub copied: bool,
    /// How loud it was, the last moment last; [`BARS`] of them.
    pub levels: Vec<u8>,
    /// The microphone is open for so long.
    pub seconds: u64,
}

pub const TITLE: i32 = 200;
pub const FIELD: i32 = 201;
pub const SEND: i32 = 202;
/// What the mode is, while it cannot be changed.
pub const MODE: i32 = 203;
pub const SETTINGS: i32 = 204;
pub const MEANING: i32 = 205;
pub const WHO: i32 = 206;
pub const STATE: i32 = 207;
pub const STOP: i32 = 208;
pub const ANSWER: i32 = 209;
pub const COPY: i32 = 210;
pub const PROBLEM: i32 = 211;
pub const RETRY: i32 = 212;
pub const SHORTCUT: i32 = 213;
pub const TALK: i32 = 214;
pub const CLOSE: i32 = 215;
pub const CHIP: i32 = 216;
pub const ASKED: i32 = 217;
/// One for each of [`MODES`], in their order.
pub const MODE_FIRST: i32 = 220;

/// Opens the settings, beside the words that no model is chosen.
pub const PICK: i32 = 218;
/// Opens them where the key can be changed that was not accepted.
pub const KEY: i32 = 230;
/// Opens them on the models: the company does not know the one that is chosen.
pub const MODELS: i32 = 231;

/// What was said is forgotten.
pub const CANCEL: i32 = 219;

/// So many looks at the level are shown.
pub const BARS: usize = 42;

pub const WIDTH: i32 = 440;
/// The top of the box, to move it by.
pub const HEADER: i32 = 56;
/// The answer scrolls when it is higher, or when the screen is too small.
const ANSWER_MOST: i32 = 220;
const ANSWER_LEAST: i32 = 68;
/// Of a long request, only so much is shown again.
const ASKED_MOST: i32 = 80;

/// The order of Tab and of screen readers. What is not here comes first.
const ORDER: [i32; 25] = [
    TITLE,
    FIELD,
    SEND,
    CANCEL,
    TALK,
    ASKED,
    MODE,
    MODE_FIRST,
    MODE_FIRST + 1,
    MODE_FIRST + 2,
    MODE_FIRST + 3,
    SETTINGS,
    MEANING,
    WHO,
    STATE,
    PICK,
    STOP,
    ANSWER,
    COPY,
    PROBLEM,
    RETRY,
    KEY,
    MODELS,
    SHORTCUT,
    CLOSE,
];

/// All of the box, for a screen that is `work` high without the taskbar.
pub fn page(view: &View, now: &Now, m: &dyn Measure, work: i32) -> Page {
    let normal = arrange(view, now, m, false, ANSWER_MOST);
    if !glass::compact(normal.size.1, work) {
        return normal;
    }
    let small = arrange(view, now, m, true, ANSWER_MOST);
    match small.size.1 + 24 - work {
        over if over > 0 => arrange(view, now, m, true, (ANSWER_MOST - over).max(ANSWER_LEAST)),
        _ => small,
    }
}

fn arrange(view: &View, now: &Now, m: &dyn Measure, compact: bool, answer_most: i32) -> Page {
    let (top, side) = if compact { (14, 18) } else { (20, 24) };
    let mut f = Flow::new(m, compact, (side, WIDTH - side), top);
    let (left, right) = (f.left, f.right);
    let one_line = |font: Font, text: &str| m.size(font, text, 1000).0;
    // An old answer is not in the way of the next request.
    let answer = if view.busy || view.hears.is_none() {
        view.answer.as_str()
    } else {
        ""
    };

    let y = f.y;
    f.put(PLAIN, Kind::Mark, "", [left, y + 4, 28, 28]);
    let name = [left + 40, y + 7, one_line(Font::Heading, "Casper") + 2, 22];
    f.put(PLAIN, Kind::Text(Font::Heading, Ink::Text), "Casper", name);
    let (close, gear) = ([right - 36, y, 36, 36], [right - 76, y, 36, 36]);
    f.put(CLOSE, Kind::IconButton(Icon::Close), "Close", close);
    f.put(SETTINGS, Kind::IconButton(Icon::Gear), "Settings", gear);
    let dot = if view.busy || view.hears.is_some_and(|h| h.open) {
        Dot::Live
    } else {
        Dot::Ready
    };
    let wide = layout::chip_width(m, view.chip, dot);
    f.put(CHIP, Kind::Chip(dot), view.chip, [gear[0] - 8 - wide, y + 6, wide, 24]);
    f.y += 36;
    f.gap(20);

    if view.busy || view.hears.is_some() {
        f.text(STATE, Font::Title, Ink::Text, &view.state);
        f.gap(12);
    } else if !compact {
        f.text(TITLE, Font::Title, Ink::Text, ASK);
        f.gap(12);
    }

    match view.hears {
        Some(hears) => listening(&mut f, hears, now),
        None => {
            let y = f.y;
            let (hint, room) = if view.busy {
                ("One request at a time", 56)
            } else {
                ("Type it, or press the microphone", 100)
            };
            let field = layout::Field {
                large: true,
                secret: false,
                hint: hint.into(),
                room,
            };
            f.put(FIELD, Kind::Field(field), ASK, [left, y, right - left, 56]);
            let mut talk = [right - 46, y + 10, 36, 36];
            if !view.busy {
                f.put(SEND, Kind::Round(Icon::Send), "Send", [right - 48, y + 8, 40, 40]);
                talk[0] = right - 92;
            }
            f.put(TALK, Kind::IconButton(Icon::Microphone), "Talk", talk);
            f.y += 56;
        }
    }

    if view.busy || view.hears.is_some() {
        if let Some(asked) = view.asked.as_ref().filter(|_| view.hears.is_none()) {
            f.gap(12);
            let (y, wide) = (f.y, right - left - 32);
            let high = f.height(Font::Body, asked, wide).min(ASKED_MOST);
            f.put(
                PLAIN,
                Kind::Panel(20),
                "",
                [left, y, right - left, 12 + 16 + 4 + high + 12],
            );
            let label = [left + 16, y + 12, wide, 16];
            f.put(PLAIN, Kind::Text(Font::Label, Ink::Muted), "You asked", label);
            let words = [left + 16, y + 32, wide, high];
            f.put(ASKED, Kind::Text(Font::Body, Ink::Text), asked, words);
            f.y += high + 44;
        }
        f.gap(if view.hears.is_some() { 16 } else { 12 });
        let y = f.y;
        let name = mode_name(view.mode);
        let wide = layout::chip_width(m, name, Dot::None);
        f.put(MODE, Kind::Chip(Dot::None), name, [left, y, wide, 24]).on = true;
        let words = left + wide + 12;
        let high = f.height(Font::Sub, view.meaning, right - words);
        let at = [words, y + 3, right - words, high];
        f.put(MEANING, Kind::Text(Font::Sub, Ink::Muted), view.meaning, at);
        f.y += (high + 3).max(24);
    } else {
        f.gap(16);
        let modes = MODES.map(|mode| {
            let n = MODE_FIRST + MODES.iter().position(|m| *m == mode).unwrap_or_default() as i32;
            (
                n,
                mode_name(mode),
                mode == view.mode,
                mode == Mode::Drive && !view.drive,
            )
        });
        f.segments(&modes);
        f.gap(12);
        f.text(MEANING, Font::Sub, Ink::Muted, view.meaning);
    }
    f.gap(16);
    f.strip(WHO, Icon::Look, &view.who);

    if !answer.is_empty() {
        f.gap(16);
        let y = f.y;
        let label = "Casper says";
        let wide = one_line(Font::Label, label) + 2;
        f.put(PLAIN, Kind::Text(Font::Label, Ink::Muted), label, [left, y, wide, 16]);
        if !view.busy {
            // It ends where the box ends.
            let wide = one_line(Font::Caption, &view.state).min(right - left - wide - 16) + 1;
            let at = [right - wide, y, wide, 16];
            f.put(STATE, Kind::Text(Font::Caption, Ink::Muted), &view.state, at);
        }
        f.y += 16;
        f.gap(8);
        // Windows' own letters in the control are a little wider than ours.
        let wide = (right - left - 18 - 6 - layout::STRIP) * 24 / 25;
        let high = (f.height(Font::Body, answer, wide) + 28).min(answer_most);
        let at = [left, f.y, right - left, high];
        f.put(ANSWER, Kind::Area(label), answer, at);
        f.y += high;
    }
    if let Some(problem) = &view.problem {
        f.gap(12);
        let y = f.y;
        let help = view.help.map(|help| (Kind::QuietSmall(None), help.button()));
        let wide = help.as_ref().map(|(kind, (_, label))| f.button_width(kind, label));
        let end = right - 12 - wide.map_or(0, |wide| wide + 12);
        let words = left + 12 + 32 + 12;
        let high = f.height(Font::Sub, problem, end - words);
        let inner = high.max(32);
        f.put(PLAIN, Kind::Strip, "", [left, y, right - left, inner + 24]);
        let tile = [left + 12, y + 12 + (inner - 32) / 2, 32, 32];
        f.put(PLAIN, Kind::Tile(Icon::Warning, Tone::Stopped), "", tile);
        let at = [words, y + 12 + (inner - high) / 2, end - words, high];
        f.put(PROBLEM, Kind::Text(Font::Sub, Ink::Stopped), problem, at);
        if let Some((kind, (id, label))) = help {
            f.button(id, kind, label, right - 12, (y + 12 + (inner - 32) / 2, 32));
        }
        f.y += inner + 24;
    }
    f.gap(16);

    let (mut end, mut line) = (right, layout::CAP_HEIGHT);
    if view.busy || !answer.is_empty() {
        line = 32;
        let y = f.y;
        end = if view.busy {
            f.button(STOP, Kind::QuietSmall(Some(Icon::Stop)), "Stop", right, (y, line))
        } else {
            let (icon, label) = if now.copied {
                (Icon::Tick, "Copied")
            } else {
                (Icon::Copy, "Copy")
            };
            f.button(COPY, Kind::QuietSmall(Some(icon)), label, right, (y, line))
        } - 12;
    }
    let text = match view.hears {
        _ if view.busy => "Esc Esc stops it too",
        None => &view.shortcut,
        Some(Hears { open: false, .. }) => "The microphone is not on yet.",
        Some(Hears { by_key: true, .. }) => "The microphone is on. Nothing is sent until you let go.",
        Some(_) => "The microphone is on. Nothing is sent until you press Done.",
    };
    let mut keys_from = left;
    if !view.busy && view.hears.is_none() && answer.is_empty() {
        // The state, and the keys behind it where both fit.
        let y = f.y;
        let pick = view.no_model.then_some(Kind::Main(None));
        let room = end
            - left
            - pick
                .as_ref()
                .map_or(0, |kind| f.button_width(kind, "Pick a model") + 12);
        let state = one_line(Font::Caption, &view.state) + 1;
        let keys = layout::keys_width(m, text);
        let beside = pick.is_none() && state + 16 + keys <= room;
        let wide = if beside { state } else { room };
        let high = f.height(Font::Caption, &view.state, wide);
        let row = if pick.is_some() { high.max(40) } else { high.max(line) };
        let at = [left, y + (row - high) / 2, wide, high];
        f.put(STATE, Kind::Text(Font::Caption, Ink::Muted), &view.state, at);
        if let Some(kind) = pick {
            f.button(PICK, kind, "Pick a model", right, (y, 40));
        }
        if beside {
            keys_from = end - keys;
        } else {
            f.y += row;
            f.gap(8);
        }
    }
    let y = f.y;
    if layout::keys_width(m, text) <= end - keys_from {
        let at = [
            keys_from,
            y + (line - layout::CAP_HEIGHT) / 2,
            end - keys_from,
            layout::CAP_HEIGHT,
        ];
        f.put(SHORTCUT, Kind::Keys, text, at);
        f.y += line;
    } else {
        let high = f.height(Font::Caption, text, end - keys_from);
        let row = line.max(high);
        let at = [keys_from, y + (row - high) / 2, end - keys_from, high];
        f.put(SHORTCUT, Kind::Text(Font::Caption, Ink::Muted), text, at);
        f.y += row;
    }
    let place = |id: i32| ORDER.iter().position(|o| *o == id).map_or(0, |n| n + 1);
    f.parts.sort_by_key(|p| place(p.id));
    f.page(WIDTH, top)
}

/// Where the field was, while the user speaks.
fn listening(f: &mut Flow, hears: Hears, now: &Now) {
    const ORB: i32 = 40;
    let (left, right, top) = (f.left, f.right, f.y);
    let (from, to) = (left + 18, right - 18);
    let words = match hears {
        Hears { open: false, .. } => "You can speak in a moment.",
        Hears { by_key: true, .. } => "What Casper heard shows here when you let go.",
        _ => "What Casper heard shows here when you press Done.",
    };
    let high = f.height(Font::Body, words, to - from);
    f.put(
        PLAIN,
        Kind::Well(hears.open),
        "",
        [left, top, right - left, 16 + ORB + 12 + high + 16],
    );
    f.put(PLAIN, Kind::Orb(hears.open), "", [from, top + 16, ORB, ORB]);
    if hears.open {
        let time = format!("{}:{:02}", now.seconds / 60, now.seconds % 60);
        // As wide as any time, so that nothing moves when it goes on.
        let (wide, line) = f.m.size(Font::Caption, "00:00", 1000);
        let at = [to - wide, top + 16 + (ORB - line) / 2, wide, line];
        f.put(PLAIN, Kind::Text(Font::Caption, Ink::Muted), &time, at);
        let (bars, end) = (from + ORB + 14, to - wide - 12);
        let n = usize::try_from((end - bars) / layout::BAR_STEP).unwrap_or(0);
        // The last moment is always there.
        let shown = now.levels[now.levels.len().saturating_sub(n)..].to_vec();
        let wide = shown.len() as i32 * layout::BAR_STEP;
        if wide > 0 {
            f.put(
                PLAIN,
                Kind::Bars(shown),
                "",
                [bars, top + 16 + (ORB - 32) / 2, wide, 32],
            );
        }
    }
    let at = [from, top + 16 + ORB + 12, to - from, high];
    f.put(PLAIN, Kind::Text(Font::Body, Ink::Muted), words, at);
    f.y = at[1] + high + 16;
    f.gap(12);

    let (y, line) = (f.y, 40);
    let cancel = left + f.button_width(&Kind::Quiet(None), "Cancel");
    f.button(CANCEL, Kind::Quiet(None), "Cancel", cancel, (y, line));
    if hears.by_key {
        // No button to press: the hands are on the keys.
        let says = "Let go of the keys to send";
        let (wide, high) = f.m.size(Font::Sub, says, right - cancel - 12);
        let at = [right - wide, y + (line - high) / 2, wide, high];
        f.put(PLAIN, Kind::Text(Font::Sub, Ink::Muted), says, at);
    } else {
        f.button(TALK, Kind::Main(Some(Icon::Tick)), "Done", right, (y, line));
    }
    f.y += line;
}

/// The box asks this, and its field has it as its name.
const ASK: &str = "What should Casper do?";

/// "A", "A and B", "A, B and C".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// The line that names who receives data.
pub fn who(names: &[String], scope: &Scope) -> String {
    if names.is_empty() {
        return "Everything stays on this computer.".into();
    }
    let what = match scope {
        Scope::Screen(screen) => sentence(&screen.name),
        Scope::App(app) => format!("The windows of {app}"),
    };
    format!("{what} and what you type go to {}.", list(names))
}

/// The same for the tray while a task runs. It never leaves out that there
/// are more who receive data than it names.
pub fn working(names: &[String], scope: &Scope) -> String {
    let what = match scope {
        Scope::Screen(screen) => screen.name.clone(),
        Scope::App(app) => format!("the windows of {app}"),
    };
    let stop = "Esc twice stops it.";
    let said = match names {
        [] => format!("Casper sees {what}. Nothing leaves this PC. {stop}"),
        names => format!("Casper sends {what} to {}. {stop}", list(names)),
    };
    if said.encode_utf16().count() <= tooltip::MAX_UNITS {
        return said;
    }
    let short = match names {
        [] => "Casper sees one app. Nothing leaves this PC.".to_string(),
        [_] => "Casper sends what it sees to one company.".to_string(),
        names => format!("Casper sends what it sees to {} companies.", names.len()),
    };
    format!("{short} Open it to read more. {stop}")
}

/// The window the user was in: `front`, or the topmost app window when that
/// is ours or the taskbar, which a click on the tray icon brings to the front.
/// `all` is every top-level window, topmost first.
pub fn in_use(front: isize, all: &[RawWindow], own: u32) -> Option<isize> {
    let shell = |w: &RawWindow| SHELL_CLASSES.contains(&w.class.as_str());
    let an_app = |w: &&RawWindow| {
        let [left, top, right, bottom] = w.bounds;
        w.visible && !w.cloaked && !w.iconic && w.pid != own && !shell(w) && right > left && bottom > top
    };
    let mut apps = all.iter().filter(an_app);
    let first = apps
        .clone()
        .find(|w| w.hwnd == front && !TRAY_CLASSES.contains(&w.class.as_str()));
    // Tool windows float above the app they belong to.
    let below = || apps.find(|w| !w.tool && !w.see_through && !TRAY_CLASSES.contains(&w.class.as_str()));
    first.or_else(below).map(|w| w.hwnd)
}

/// Where the tray keeps the icons that do not fit, on Windows 11 and 10.
const TRAY_CLASSES: [&str; 2] = ["TopLevelWindowForOverflowXamlIsland", "NotifyIconOverflowWindow"];

/// Left, top, right, bottom in pixels.
pub type Sides = [i32; 4];

/// Where a box of `size` goes: `gap` from the corner of the screen that has
/// the tray. `work` is `screen` without the taskbar. Never above or left of
/// `work`, so that the field and the title stay in reach.
pub fn corner(screen: Sides, work: Sides, size: (i32, i32), gap: i32) -> (i32, i32) {
    // The tray is at the end of the taskbar: right, or at the bottom of an
    // upright one.
    let left_bar = work[0] > screen[0];
    let top_bar = work[1] > screen[1];
    let x = if left_bar {
        work[0] + gap
    } else {
        work[2] - gap - size.0
    };
    let y = if top_bar { work[1] + gap } else { work[3] - gap - size.1 };
    (x.max(work[0]), y.max(work[1]))
}

/// A box the user moved keeps its place, inside `work`.
pub fn keep_inside(at: (i32, i32), work: Sides, size: (i32, i32)) -> (i32, i32) {
    (
        at.0.min(work[2] - size.0).max(work[0]),
        at.1.min(work[3] - size.1).max(work[1]),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::layout::fake;
    use crate::shell::mode_meaning;

    fn screen() -> Scope {
        Scope::Screen(crate::screens::Shared {
            path: "right".into(),
            name: "screen 2 (on the right)".into(),
        })
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    pub(crate) fn view() -> View {
        View {
            mode: Mode::DryRun,
            meaning: mode_meaning(Mode::DryRun),
            who: "Screen 1 and what you type go to Anthropic.".into(),
            state: "Ready. Nothing is running.".into(),
            busy: false,
            answer: String::new(),
            problem: None,
            help: None,
            hears: None,
            shortcut: "Ctrl+Alt+Space opens this box".into(),
            chip: "Ready",
            asked: None,
            no_model: false,
            drive: false,
        }
    }

    fn now() -> Now {
        Now {
            levels: vec![90; BARS],
            seconds: 6,
            ..Now::default()
        }
    }

    fn views() -> Vec<(&'static str, View)> {
        let answer = View {
            state: "Done. Nothing is running.".into(),
            chip: "Done",
            answer: "I would open Budget 2026 in Excel and add a row.\nThis was a dry run.".into(),
            ..view()
        };
        let working = View {
            state: "Working on your request".into(),
            chip: "Working",
            busy: true,
            asked: Some("Add last month's electric bill to my budget sheet.".into()),
            ..view()
        };
        let long = "Many words that go on and on. ".repeat(40);
        let hears = |open, by_key, view: &View| View {
            state: if open { "Listening" } else { "Starting the microphone" }.into(),
            chip: if open { "Listening" } else { "Starting" },
            hears: Some(Hears { open, by_key }),
            ..view.clone()
        };
        vec![
            ("starting", hears(false, true, &view())),
            ("keys held", hears(true, true, &answer)),
            ("speaking", hears(true, false, &view())),
            ("speaking while it works", hears(true, false, &working)),
            ("idle", view()),
            (
                "two shortcuts",
                View {
                    shortcut: "Ctrl+Alt+Space opens this box. Hold Ctrl+Alt+Shift+V to talk".into(),
                    ..view()
                },
            ),
            (
                "no model",
                View {
                    state: "No model yet. Pick who does the thinking first.".into(),
                    no_model: true,
                    ..view()
                },
            ),
            (
                "long answer and problem",
                View {
                    answer: long.clone(),
                    problem: Some(long[..200].into()),
                    help: Some(Help::Retry),
                    who: long[..300].into(),
                    ..answer.clone()
                },
            ),
            ("answer", answer),
            (
                "working and an answer",
                View {
                    asked: Some(long.clone()),
                    answer: "So far.".into(),
                    ..working.clone()
                },
            ),
            ("working", working),
            (
                "a refused key",
                View {
                    problem: Some("Anthropic did not accept the key.".into()),
                    help: Some(Help::Key),
                    ..view()
                },
            ),
            (
                "an unknown model",
                View {
                    problem: Some("Anthropic does not know the model a-model-with-quite-a-long-name-20261226.".into()),
                    help: Some(Help::Model),
                    ..view()
                },
            ),
            (
                "problem",
                View {
                    problem: Some("The model did not answer.".into()),
                    ..view()
                },
            ),
        ]
    }

    #[test]
    fn everything_in_the_box_has_its_own_place() {
        // The height of 1080 pixels without the taskbar at 100, 125 and 150 %,
        // and of a small screen at 150 %.
        for work in [1032, 816, 672, 464] {
            for (name, view) in views() {
                let page = page(&view, &now(), &fake::Letters, work);
                fake::check(&page, &format!("{name}, {work}"));
                // The last: words that no real request makes so long.
                if !name.starts_with("long") && !name.contains("and an") {
                    assert!(page.size.1 + 24 <= work, "{name}: {} in {work}", page.size.1);
                }
            }
        }
    }

    #[test]
    fn the_box_is_as_high_as_it_was_drawn() {
        let high = |work| page(&view(), &now(), &fake::Letters, work).size.1;
        assert_eq!(high(1032), 390);
        assert!(high(400) < 300, "small on a small screen: {}", high(400));
    }

    #[test]
    fn who_receives_data_and_the_mode_are_always_there_in_full() {
        for (name, view) in views() {
            for work in [1032, 464] {
                let page = page(&view, &now(), &fake::Letters, work);
                for (id, text) in [(WHO, view.who.as_str()), (MEANING, view.meaning)] {
                    let part = page.parts.iter().find(|p| p.id == id).unwrap();
                    assert_eq!(part.text, text, "{name}");
                    let font = match part.kind {
                        Kind::Text(font, _) => font,
                        _ => panic!("{name}: {part:?}"),
                    };
                    assert_eq!(fake::Letters.size(font, text, part.at[2]).1, part.at[3], "{name}");
                }
            }
        }
    }

    #[test]
    fn the_microphone_looks_open_only_while_it_is() {
        for (name, view) in views() {
            let parts = page(&view, &now(), &fake::Letters, 1032).parts;
            let open = view.hears.is_some_and(|h| h.open);
            let warm = |p: &layout::Part| matches!(p.kind, Kind::Orb(true) | Kind::Well(true) | Kind::Bars(_));
            assert_eq!(
                parts.iter().filter(|p| warm(p)).count(),
                if open { 3 } else { 0 },
                "{name}"
            );
            assert_eq!(parts.iter().any(|p| p.text == "0:06"), open, "{name}");
            let bars = parts.iter().find_map(|p| match &p.kind {
                Kind::Bars(levels) => Some(levels.len()),
                _ => None,
            });
            assert!(bars.is_none_or(|n| (30..=BARS).contains(&n)), "{name}: {bars:?}");
        }
    }

    #[test]
    fn what_can_be_pressed_is_what_can_be_done_now() {
        let ids = |view: &View| {
            let page = page(view, &now(), &fake::Letters, 1032);
            let used = page.parts.iter().filter(|p| p.kind.is_used() && !p.off);
            used.map(|p| p.id).collect::<Vec<_>>()
        };
        let modes = [MODE_FIRST, MODE_FIRST + 1, MODE_FIRST + 2];
        let idle = [&[FIELD, SEND, TALK], &modes[..], &[SETTINGS, CLOSE]].concat();
        assert_eq!(ids(&view()), idle, "Drive cannot be chosen");
        let allowed = View { drive: true, ..view() };
        assert!(ids(&allowed).contains(&(MODE_FIRST + 3)), "it was allowed");
        let all = views();
        let find = |name: &str| &all.iter().find(|v| v.0 == name).unwrap().1;
        assert_eq!(ids(find("working")), [FIELD, TALK, SETTINGS, STOP, CLOSE]);
        let answer = [&[FIELD, SEND, TALK], &modes[..], &[SETTINGS, ANSWER, COPY, CLOSE]].concat();
        assert_eq!(ids(find("answer")), answer);
        assert!(ids(find("no model")).contains(&PICK));
        // One button for a problem, and never two.
        let helps = |name: &str| {
            let all = ids(find(name));
            [RETRY, KEY, MODELS]
                .into_iter()
                .filter(|id| all.contains(id))
                .collect::<Vec<_>>()
        };
        assert!(helps("problem").is_empty());
        assert_eq!(helps("long answer and problem"), [RETRY]);
        assert_eq!(helps("a refused key"), [KEY]);
        assert_eq!(helps("an unknown model"), [MODELS]);
        // While the user speaks: to finish it, to forget it, and to stop.
        assert_eq!(ids(find("speaking")), [CANCEL, TALK, SETTINGS, CLOSE]);
        assert_eq!(ids(find("keys held")), [CANCEL, SETTINGS, CLOSE]);
        assert_eq!(
            ids(find("speaking while it works")),
            [CANCEL, TALK, SETTINGS, STOP, CLOSE]
        );
    }

    #[test]
    fn everyone_who_receives_data_is_named() {
        let app = Scope::App("notepad".into());
        assert_eq!(who(&[], &screen()), "Everything stays on this computer.");
        assert_eq!(
            who(&names(&["OpenAI"]), &screen()),
            "Screen 2 (on the right) and what you type go to OpenAI."
        );
        assert_eq!(
            who(&names(&["OpenAI", "Google", "Example"]), &app),
            "The windows of notepad and what you type go to OpenAI, Google and Example."
        );
    }

    #[test]
    fn the_tray_says_what_goes_where_and_never_names_only_some() {
        assert_eq!(
            working(&names(&["OpenAI"]), &screen()),
            "Casper sends screen 2 (on the right) to OpenAI. Esc twice stops it."
        );
        assert_eq!(
            working(&[], &Scope::App("notepad".into())),
            "Casper sees the windows of notepad. Nothing leaves this PC. Esc twice stops it."
        );
        let long = "x".repeat(tooltip::MAX_UNITS);
        for (who, scope, says) in [
            (names(&[&long, "Google"]), screen(), "2 companies"),
            (names(&["Google"]), Scope::App(long.clone()), "one company"),
            (names(&[]), Scope::App(long.clone()), "Nothing leaves"),
        ] {
            let said = working(&who, &scope);
            assert!(said.contains(says) && said.contains("Esc twice"), "{said}");
            assert!(said.encode_utf16().count() <= tooltip::MAX_UNITS, "{said}");
        }
    }

    #[test]
    fn the_box_goes_to_the_tray_wherever_the_taskbar_is() {
        let screen = [0, 0, 1920, 1080];
        let at = |work| corner(screen, work, (400, 300), 12);
        assert_eq!(at([0, 0, 1920, 1032]), (1508, 720), "bottom");
        assert_eq!(at([0, 48, 1920, 1080]), (1508, 60), "top");
        assert_eq!(at([64, 0, 1920, 1080]), (76, 768), "left");
        assert_eq!(at([0, 0, 1856, 1080]), (1444, 768), "right");
        assert_eq!(at(screen), (1508, 768), "hidden");
        assert_eq!(corner(screen, screen, (400, 2000), 12).1, 0, "its top stays in reach");
        // The main screen may be right of another one.
        assert_eq!(
            corner([-1920, 0, 0, 1080], [-1920, 0, 0, 1032], (400, 300), 12),
            (-412, 720)
        );
    }

    #[test]
    fn the_front_goes_back_to_the_app_and_not_to_the_taskbar() {
        let window = |hwnd: isize, class: &str| RawWindow {
            hwnd,
            pid: 7,
            visible: true,
            cloaked: false,
            iconic: false,
            tool: false,
            bounds: [0, 0, 800, 600],
            class: class.into(),
            hosted: vec![],
            frame_host: false,
            see_through: false,
            excluded_from_capture: false,
        };
        let ours = RawWindow {
            pid: 1,
            ..window(1, "ParachuteWindow")
        };
        let palette = RawWindow {
            tool: true,
            ..window(4, "Palette")
        };
        let hidden = RawWindow {
            iconic: true,
            ..window(5, "Notepad")
        };
        let all = [
            ours,
            window(2, "Shell_TrayWnd"),
            window(3, TRAY_CLASSES[0]),
            palette,
            hidden,
            window(6, "Notepad"),
            window(8, "Browser"),
            window(9, "Progman"),
        ];
        assert_eq!(in_use(8, &all, 1), Some(8), "the one in front");
        assert_eq!(in_use(4, &all, 1), Some(4), "also when it is a tool window");
        for front in [1, 2, 3, 5, 9, 77] {
            assert_eq!(in_use(front, &all, 1), Some(6), "{front}: the topmost app");
        }
        assert_eq!(in_use(9, &all[7..], 1), None, "only the desktop");
    }

    #[test]
    fn a_moved_box_stays_where_it_is_and_on_the_screen() {
        let work = [0, 0, 1920, 1032];
        assert_eq!(keep_inside((100, 200), work, (400, 300)), (100, 200));
        assert_eq!(keep_inside((1800, 900), work, (400, 300)), (1520, 732));
        assert_eq!(keep_inside((-50, -50), work, (400, 300)), (0, 0));
    }
}
