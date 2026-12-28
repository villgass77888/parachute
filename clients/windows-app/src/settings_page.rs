//! What is in the settings window and where, pure
//! (docs/windows-ui-design.md, section 6.6). `win::settings_window` shows it
//! and does what a press asks for.
//!
//! A page that is higher than the window is shown in parts, cut only between
//! its rows: no line of it is ever half hidden, and a yes is only on the last.

use std::borrow::Cow;

use freefall_client_core::disclosure::{Goes, Speech};
use freefall_client_core::memory::{Entry, Source};

use crate::glass::{self, Icon};
use crate::layout::{self, Flow, Font, Ink, Kind, Measure, PLAIN, Page, Part, Tone};
use crate::memory::{self, Memories};
use crate::models::{self, Form, PROVIDERS, Provider, keys};
use crate::models_page;
pub use crate::models_page::Done;
use crate::remember;
use crate::settings::{CONFIRM_WAIT_S, Capture, Display, Look, Settings};
use crate::voice::{self, ENGINES};

/// Plus the page.
pub const PAGE: i32 = 200;
pub const PROVIDER: i32 = 210;
pub const MODEL: i32 = 211;
pub const ADDRESS: i32 = 212;
pub const SAVE: i32 = 214;
pub const WHO: i32 = 215;
/// Plus the row.
pub const PROVIDER_ROW: i32 = 220;
pub const CHECK: i32 = 240;
pub const EARLIER: i32 = 250;
pub const MORE: i32 = 251;
pub const BACK: i32 = 252;
pub const CLOSE: i32 = 253;
pub const TITLE: i32 = 254;
pub const NOTE: i32 = 255;
pub const MEMORY: i32 = 260;
pub const MEMORY_YES: i32 = 261;
pub const MEMORY_NO: i32 = 262;
pub const LEARN: i32 = 263;
pub const LEARN_YES: i32 = 264;
pub const LEARN_NO: i32 = 265;
pub const SENT: i32 = 266;
pub const OPEN_FILE: i32 = 267;
pub const ERASE: i32 = 268;
pub const ERASE_SURE: i32 = 269;
pub const ERASE_NOT: i32 = 270;
pub const ENTRIES: i32 = 271;
pub const ADD: i32 = 272;
/// The field for what is remembered, and its buttons.
pub const WORDS: i32 = 273;
pub const WORDS_SAVE: i32 = 274;
pub const WORDS_LEAVE: i32 = 275;
pub const FORGET_ONE: i32 = 276;
pub const KEEP_ONE: i32 = 277;
pub const LEFT_OUT: i32 = 278;
/// Leave this app out and forget what is about it, or not.
pub const OUT_YES: i32 = 279;
pub const OUT_NO: i32 = 290;
/// Instead of deleting an entry.
pub const PAUSE_ONE: i32 = 291;
/// Forget the group that is shown.
pub const CLEAR: i32 = 292;
pub const CLEAR_SURE: i32 = 293;
pub const CLEAR_NOT: i32 = 294;
/// All, then each group.
pub const GROUP: i32 = 280;
/// Plus the row.
pub const KEY_SET: i32 = 300;
pub const KEY_DELETE: i32 = 320;
pub const KEY_DELETE_LAST: i32 = 339;
pub const ENTRY: i32 = 340;
pub const ENTRY_SAVE: i32 = 341;
pub const ENTRY_LEAVE: i32 = 342;
pub const DELETE_ALL: i32 = 343;
pub const DELETE_SURE: i32 = 344;
pub const DELETE_NOT: i32 = 345;
/// Delete the one key that was asked about, or not.
pub const KEY_SURE: i32 = 346;
pub const KEY_NOT: i32 = 347;
pub const SCREEN: i32 = 400;
pub const ONE_APP: i32 = 401;
pub const APP: i32 = 402;
pub const HIDE: i32 = 403;
pub const FORGET: i32 = 404;
pub const WHICH_SCREEN: i32 = 405;
pub const CONFIRM: i32 = 410;
pub const WAIT: i32 = 411;
pub const DRIVE: i32 = 412;
pub const DRAW: i32 = 413;
pub const DRIVE_YES: i32 = 414;
pub const DRIVE_NO: i32 = 415;
pub const WAIT_LESS: i32 = 416;
pub const WAIT_MORE: i32 = 417;
pub const DRIVE_SCREEN: i32 = 418;
pub const DRIVE_SCREEN_YES: i32 = 419;
pub const OPEN_KEY: i32 = 420;
pub const STOP_KEY: i32 = 421;
pub const SHORTCUTS: i32 = 422;
pub const OWN_BRAIN: i32 = 423;
pub const SIGN_IN: i32 = 424;
pub const TALK_KEY: i32 = 425;
pub const DRIVE_SCREEN_NO: i32 = 426;
pub const VOICE: i32 = 430;
pub const VOICE_YES: i32 = 432;
pub const VOICE_NO: i32 = 433;
/// Plus the row.
pub const ENGINE: i32 = 434;
pub const LOOK: i32 = 440;
pub const LIGHT: i32 = 443;
/// The buttons of the entries, by where the entry is among
/// [`Memories::entries`].
pub const PIN: i32 = 1000;
pub const EDIT: i32 = 2000;
pub const DELETE: i32 = 3000;
pub const USE: i32 = 4000;
pub const USE_LAST: i32 = 4999;
/// On the Models page.
pub const MODEL_OTHER: i32 = 5200;
pub const ADDRESS_OPEN: i32 = 5201;
pub const ASK: i32 = 5202;
pub const KEY_HELP: i32 = 5204;
pub const AGAIN: i32 = 5205;
pub const REVERT: i32 = 5206;
pub const KEY_OPEN: i32 = 5207;
pub const MODEL_SAVE: i32 = 5208;
pub const MODEL_CANCEL: i32 = 5209;
/// Plus the row of the list.
pub const MODEL_ROW: i32 = 6000;
/// So many models are listed at most.
pub const MODEL_ROWS: usize = 16;
pub const SCREEN_ROW: i32 = 450;
pub const APP_ROW: i32 = 500;
/// The same apps, to leave them out of the memory.
pub const OUT_ROW: i32 = 750;
/// So many apps are listed at most.
pub const APPS: usize = 200;

pub const LOOKS: [(Look, &str); 3] = [
    (Look::Dark, "Dark"),
    (Look::Light, "Light"),
    (Look::System, "As Windows"),
];

pub const SIZE: (i32, i32) = (760, 560);
/// On a small screen.
const NARROW: i32 = 620;
const SIDE: i32 = 208;
const SIDE_NARROW: i32 = 64;
/// The top of the window, to move it by.
pub const HEADER: i32 = 56;
/// The strip that is always at the bottom of a page: the least of its height,
/// what is under it, and how much higher buttons make it.
const FOOT: i32 = 56;
const UNDER: i32 = 16;
const FOOT_BUTTONS: i32 = 48;
/// The least width of the words beside the buttons.
const FOOT_WORDS: i32 = 180;
/// Between two rows and around them.
const ROW_PAD: i32 = 10;
const ROW_LEAST: i32 = 56;
/// Above the first of many low rows, and below the last.
const EDGE: i32 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Model,
    Keys,
    Sharing,
    Safety,
    Shortcuts,
    General,
    Voice,
    Memory,
}

/// In the list at the side: its name, and what it is about.
pub const TABS: [(Tab, Icon, &str, &str); 8] = [
    (Tab::Model, Icon::Robot, "Models", ""),
    (
        Tab::Keys,
        Icon::Key,
        "Keys",
        "A saved key is never shown again. It stays in Windows, on this computer only.",
    ),
    (
        Tab::Sharing,
        Icon::Look,
        "Sharing",
        "What Casper may see while it works, and who may receive it.",
    ),
    (
        Tab::Safety,
        Icon::Shield,
        "Safety",
        "When Casper asks you first, and what it may do.",
    ),
    (
        Tab::Shortcuts,
        Icon::Lightning,
        "Shortcuts",
        "Keys that work in every app.",
    ),
    (
        Tab::General,
        Icon::Gear,
        "General",
        "How Casper looks, and how it starts.",
    ),
    (
        Tab::Voice,
        Icon::Microphone,
        "Voice",
        "Talk to Casper instead of typing.",
    ),
    (
        Tab::Memory,
        Icon::Bulb,
        "Memory",
        "What Casper learned, so it gets faster for you. It is kept on this computer.",
    ),
];

impl Tab {
    pub fn id(self) -> i32 {
        let n = TABS.iter().position(|t| t.0 == self);
        PAGE + n.unwrap_or_default() as i32
    }
}

/// What the memory is shown in, in the order of [`memory::group`].
pub const GROUPS: [(&str, Icon); 5] = [
    ("About you", Icon::Person),
    ("Apps", Icon::Window),
    ("Shortcuts and tricks", Icon::Lightning),
    ("Tasks", Icon::List),
    ("Preferences", Icon::Tick),
];

/// The row of the list that is not like the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// The field for a new one is open.
    New,
    /// This entry is being written anew.
    Edit(u64),
    /// It asks whether this entry is to be deleted.
    Delete(u64),
    /// It asks whether this app is to be left out, by where it is in the list.
    LeaveOut(usize),
}

/// What is there in place of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Over {
    Providers,
    Screens,
    Apps,
    /// The question before Drive.
    Drive,
    /// The question before Drive on the whole screen.
    DriveScreen,
    /// The question before the microphone, for this speech-to-text.
    Microphone(String),
    /// The question before a part of the memory goes there.
    Memory(Goes),
    /// The question before anything is learned.
    Learning,
    /// What of the memory went with the last request.
    Sent,
    /// All that is remembered.
    Entries,
    /// The apps, to leave some out of the memory.
    LeftOut,
}

/// What "are you sure" is asked about. A yes counts for this one only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sure {
    AllKeys,
    /// By its row in [`keys`].
    Key(usize),
    Memory,
    /// Into [`GROUPS`].
    Group(usize),
}

/// How what the last press led to is said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Fine,
    Wrong,
    /// It does not count yet.
    Waiting,
}

/// All that the window shows, but not where.
pub struct View<'a> {
    pub tab: Tab,
    pub over: Option<&'a Over>,
    pub settings: &'a Settings,
    pub form: &'a Form,
    /// Whether a key is saved, for each of [`keys`]; None: Windows does not say.
    pub saved: &'a [Option<bool>],
    /// The key row whose field is open.
    pub entering: Option<usize>,
    /// What was pressed once, and asks again.
    pub sure: Option<Sure>,
    pub screens: &'a [(Display, String)],
    /// Which of `screens` is shared.
    pub screen: usize,
    pub apps: &'a [String],
    /// Where the voice goes, if it does.
    pub speech: Option<Speech>,
    /// Where it would go that is asked about.
    pub asked: Option<Speech>,
    pub memory: &'a Memories,
    pub row: Option<Row>,
    /// Which of [`GROUPS`] is shown. None: all.
    pub group: Option<usize>,
    /// What the last press led to.
    pub note: Option<(Said, &'a str)>,
    /// Which part of the page is shown, unless `find` is in another one.
    pub part: usize,
    pub find: Option<i32>,
    /// Windows shows no animations.
    pub still: bool,
    /// A task runs.
    pub busy: bool,
    /// Who would receive data with what is picked, and was not agreed to.
    pub new_to: &'a [String],
    /// The field for a model's name is open.
    pub typing: bool,
    /// The name the user typed for the picked company, chosen or not.
    pub own: &'a str,
    /// The field for the address of a program on this computer is open.
    pub address_open: bool,
    /// The saved key to put another one in the place of: it was refused.
    pub changing: Option<usize>,
    /// The company to go back to, when the one that is set was refused.
    pub back: Option<&'a str>,
    pub done: Done,
}

impl View<'_> {
    fn has(&self, key: &str) -> bool {
        let n = keys().iter().position(|(_, name)| *name == key);
        n.and_then(|n| *self.saved.get(n)?).unwrap_or(false)
    }

    fn provider_line(&self, p: &Provider, address: Option<&str>) -> String {
        let own = self.settings.base_urls.get(p.vendor).map(String::as_str);
        let address = address.or(own).or(p.address).unwrap_or_default();
        p.sub_line(address, p.key.is_some_and(|key| self.has(key)))
    }

    /// What is in the group that is shown; nothing when all of them are.
    pub fn in_group(&self) -> Vec<&Entry> {
        let all = &self.memory.entries;
        let is = |e: &&Entry| self.group == Some(memory::group(e.class));
        all.iter().filter(is).collect()
    }

    fn sure_of_key(&self) -> String {
        let Some(Sure::Key(row)) = self.sure else {
            return String::new();
        };
        let all = keys();
        let Some((label, name)) = all.get(row) else {
            return String::new();
        };
        let set = Form::new(self.settings);
        let planner = set.picked().filter(|p| p.key_needed && p.key == Some(*name));
        let checks = set.check.and_then(models::check_key) == Some(*name);
        let then = match (planner, checks) {
            (Some(p), _) => format!(" {} stops working until you add a key again.", p.chip()),
            (None, true) => " Your steps are checked only on this computer until you add a key again.".into(),
            _ => String::new(),
        };
        format!("Delete the {label} key? You cannot get it back.{then}")
    }

    /// It asks for a yes, so it has the buttons for that.
    fn asks(&self) -> Option<(i32, i32, &'static str)> {
        match self.over? {
            Over::Drive => Some((DRIVE_NO, DRIVE_YES, "Yes, allow Drive")),
            Over::DriveScreen => Some((DRIVE_SCREEN_NO, DRIVE_SCREEN_YES, "Yes, the whole screen")),
            Over::Microphone(_) => Some((VOICE_NO, VOICE_YES, "Yes, use my microphone")),
            Over::Memory(_) => Some((MEMORY_NO, MEMORY_YES, "Yes, use memory")),
            Over::Learning => Some((LEARN_NO, LEARN_YES, "Yes, learn")),
            _ => None,
        }
    }

    /// The page asks for a yes, or whether the user is sure: nothing on it
    /// moves.
    pub fn guarded(&self) -> bool {
        self.asks().is_some() || self.sure.is_some() || matches!(self.row, Some(Row::Delete(_) | Row::LeaveOut(_)))
    }

    fn title(&self) -> &'static str {
        match self.over {
            None => TABS.iter().find(|t| t.0 == self.tab).map_or("", |t| t.2),
            Some(Over::Providers) => "Who plans the steps",
            Some(Over::Screens) => "Which screen",
            Some(Over::Apps) => "Which app",
            Some(Over::Drive) => "Let Casper use your mouse and keyboard?",
            Some(Over::DriveScreen) => "Let Drive use the whole screen?",
            Some(Over::Microphone(_)) => voice::question(&Speech::Off).0,
            Some(Over::Memory(to)) => remember::question(to).0,
            Some(Over::Learning) => remember::LEARNING.0,
            Some(Over::Sent) => "Sent last time",
            Some(Over::Entries) => "What it remembers",
            Some(Over::LeftOut) => "Apps left out",
        }
    }

    /// Below the title.
    fn lead(&self) -> &'static str {
        match self.over {
            None => TABS.iter().find(|t| t.0 == self.tab).map_or("", |t| t.3),
            Some(Over::Providers) => "It looks at your screen and decides what to do next.",
            Some(Over::Screens) => "Casper sees this screen when you ask for something.",
            Some(Over::Apps) => {
                "The apps that are open now and those you picked before. Windows Terminal is left out: its tabs can hold \
                 other programs."
            }
            Some(Over::Sent) => "The part of your memory that went along most recently, word for word.",
            Some(Over::LeftOut) => {
                "When you share only such an app, nothing is learned and nothing from your memory goes along. Password \
                 managers are always left out."
            }
            Some(Over::Entries) => "Change or delete anything here. It counts from your next request.",
            Some(Over::Drive | Over::DriveScreen | Over::Microphone(_) | Over::Memory(_) | Over::Learning) => "",
        }
    }
}

/// The page as it is shown.
pub struct Made {
    pub page: Page,
    /// Which part of it, of how many.
    pub part: usize,
    pub parts: usize,
}

/// `work`: the screen without the taskbar.
pub fn page(view: &View, m: &dyn Measure, work: (i32, i32)) -> Made {
    let compact = glass::compact(SIZE.1, work.1);
    let narrow = compact || work.0 < SIZE.0 + 40;
    let width = if narrow { NARROW } else { SIZE.0 };
    let height = SIZE.1.min(work.1 - 24).max(320);
    let side = if narrow { SIDE_NARROW } else { SIDE };
    let pad = if narrow { 24 } else { 32 };
    let (left, right) = (side + pad, width - pad);

    let mut f = Flow::new(m, compact, (left, right), 24);
    list(&mut f, view, narrow, side, height);
    top(&mut f, view, width);
    // The page with the most on it.
    f.gap(if view.tab == Tab::Model { 16 } else { 20 });
    let from = f.y;

    let mut body = Body {
        f: Flow::new(m, compact, (left, right), 0),
        cuts: vec![0],
    };
    fill(&mut body, view);
    let all = body.f.y;

    // How much there is room for depends on what is at the bottom, and that
    // on whether there is more than one part.
    let foot = foot(view);
    let room = |parts: usize, part: usize| {
        let (made, top) = bottom(m, &foot, (left, right, height), (part, parts));
        let end = if made.is_empty() { height - 20 } else { top - 12 };
        (made, end - from)
    };
    let (mut made, mut high) = room(1, 0);
    let mut parts = split(&body.cuts, all, high);
    let mut part = 0;
    if parts.len() > 1 {
        // The bottom with the most in it has to fit too.
        high = (0..3).map(|n| room(3, n).1).min().unwrap_or(high);
        parts = split(&body.cuts, all, high);
        let holds = |id: i32| {
            let y = body.f.parts.iter().find(|p| p.id == id)?.at[1];
            parts.iter().position(|(from, to)| (*from..*to).contains(&y))
        };
        part = view.find.and_then(holds).unwrap_or(view.part).min(parts.len() - 1);
        made = room(parts.len(), part).0;
    }
    f.parts.extend(shown(body.f.parts, parts[part], from));
    f.parts.extend(made);
    Made {
        page: Page {
            size: (width, height),
            parts: f.parts,
        },
        part,
        parts: parts.len(),
    }
}

/// The pages, at the side.
fn list(f: &mut Flow, view: &View, narrow: bool, side: i32, height: i32) {
    f.put(PLAIN, Kind::Side, "", [8, 8, side - 12, height - 16]);
    let mark = if narrow { (side - 28) / 2 } else { 24 };
    // All of them are there on the smallest screen too, and none is too small
    // to click.
    let (top, first, below) = if height < 360 { (8, 42, 6) } else { (20, 66, 12) };
    f.put(PLAIN, Kind::Mark, "", [mark, top, 28, 28]);
    if !narrow {
        let at = [mark + 40, top + 3, side - mark - 48, 22];
        f.put(PLAIN, Kind::Text(Font::Heading, Ink::Text), "Settings", at);
    }
    let each = (height - first - below) / TABS.len() as i32;
    let high = 40.min(each - 2);
    for (n, (tab, icon, name, _)) in TABS.iter().enumerate() {
        let at = [12, first + n as i32 * (high + 2), side - 24, high];
        let open = *tab == view.tab;
        let part = f.put(tab.id(), Kind::Entry(*icon), name, at);
        (part.on, part.name) = (open, (*name).into());
        // The page itself says it with more words.
        if *tab == Tab::Model && !open && view.waits().is_some() {
            part.name = format!("{name}, a change is waiting");
            let [x, y, w, h] = at;
            f.put(PLAIN, Kind::Spot, "", [x + w - 18, y + (h - 8) / 2, 8, 8]);
        }
    }
    if !narrow {
        let version = concat!("Casper ", env!("CARGO_PKG_VERSION"));
        let at = [24, height - 36, side - 40, 16];
        f.put(PLAIN, Kind::Text(Font::Caption, Ink::Muted), version, at);
    }
}

/// The title, and what the page is about or what happened.
fn top(f: &mut Flow, view: &View, width: i32) {
    let y = 18;
    let mut end = width - 18 - 36;
    f.put(CLOSE, Kind::IconButton(Icon::Close), "Close", [end, y, 36, 36]);
    if view.over.is_some() && view.asks().is_none() {
        end = f.button(BACK, Kind::QuietSmall(None), "Back", end - 8, (y + 2, 32));
    }
    let (title, wide) = (view.title(), end - 12 - f.left);
    let font = if f.compact { Font::Title } else { Font::Display };
    let high = f.height(font, title, wide);
    f.y = y + 6;
    let at = [f.left, f.y, wide, high];
    f.put(TITLE, Kind::Text(font, Ink::Text), title, at);
    f.y += high;
    let (ink, said) = match view.note {
        Some((Said::Fine, note)) => (Ink::Good, note),
        Some((Said::Wrong, note)) => (Ink::Stopped, note),
        Some((Said::Waiting, note)) => (Ink::Live, note),
        None => (Ink::Muted, view.lead()),
    };
    if view.tab == Tab::Model && view.over.is_none() {
        // Beside the title: what is below stays where it is with every pick.
        let from = f.left + f.m.size(font, title, wide).0 + 20;
        let (room, line) = (end - 12 - from, f.height(Font::Sub, "One", 1000));
        if !said.is_empty() && f.height(Font::Sub, said, room) <= line {
            let at = [from, y + 6 + (high - line) / 2 + 3, room, line];
            f.put(NOTE, Kind::Text(Font::Sub, ink), said, at);
            let title = f.parts.iter_mut().find(|p| p.id == TITLE);
            title.expect("just put").at[2] = from - 20 - f.left;
            return;
        }
    }
    if !said.is_empty() {
        f.y += 4;
        f.text(NOTE, Font::Sub, ink, said);
    }
}

/// What is always at the bottom of a page.
#[derive(Default)]
pub(crate) struct Foot {
    pub icon: Option<Icon>,
    pub text: String,
    pub ink: Option<Ink>,
    /// From the right: id, kind, label.
    pub buttons: Vec<(i32, Kind, Cow<'static, str>)>,
    /// The first button is a yes: it comes with the last part.
    pub yes: bool,
}

fn foot(view: &View) -> Foot {
    if let Some((no, yes, label)) = view.asks() {
        return Foot {
            text: "It is off until you say yes, and you can switch it off here at any time.".into(),
            buttons: vec![
                (yes, Kind::Main(None), label.into()),
                (no, Kind::Quiet(None), "Not now".into()),
            ],
            yes: true,
            ..Foot::default()
        };
    }
    if view.over == Some(&Over::Entries) {
        let these = view.in_group();
        if let Some(n) = view
            .group
            .filter(|n| !these.is_empty() && view.sure == Some(Sure::Group(*n)))
        {
            let which = match these.len() {
                1 => "Forget this one".into(),
                many => format!("Forget all {many} in \"{}\"", GROUPS[n].0),
            };
            let pinned = if these.iter().any(|e| e.pinned) {
                ", also what you pinned"
            } else {
                ""
            };
            return Foot {
                icon: Some(Icon::Warning),
                text: format!("{which}{pinned}? This cannot be undone."),
                ink: Some(Ink::Stopped),
                buttons: vec![
                    (CLEAR_SURE, Kind::QuietSmall(None), "Forget".into()),
                    (CLEAR_NOT, Kind::QuietSmall(None), "Keep".into()),
                ],
                ..Foot::default()
            };
        }
        return Foot {
            text: "What you pin stays. Most of the rest is forgotten after months without use.".into(),
            buttons: match view.row {
                Some(Row::New) => Vec::new(),
                None if !these.is_empty() => vec![(CLEAR, Kind::QuietSmall(None), "Forget these".into())],
                _ => vec![(ADD, Kind::QuietSmall(None), "Add something".into())],
            },
            ..Foot::default()
        };
    }
    let saved = view.note.is_some_and(|(said, _)| said == Said::Fine);
    let save = |id: i32| match saved {
        true => (id, Kind::Main(Some(Icon::Tick)), "Saved".into()),
        false => (id, Kind::Main(None), "Save".into()),
    };
    match view.tab {
        _ if view.over.is_some() => Foot::default(),
        Tab::Model => models_page::foot(view),
        Tab::Keys if view.sure == Some(Sure::AllKeys) => Foot {
            icon: Some(Icon::Warning),
            text: "Delete every key Casper saved? You cannot get them back.".into(),
            ink: Some(Ink::Stopped),
            buttons: vec![
                (DELETE_SURE, Kind::QuietSmall(None), "Delete them".into()),
                (DELETE_NOT, Kind::QuietSmall(None), "Keep them".into()),
            ],
            ..Foot::default()
        },
        Tab::Keys if matches!(view.sure, Some(Sure::Key(_))) => Foot {
            icon: Some(Icon::Warning),
            text: view.sure_of_key(),
            ink: Some(Ink::Stopped),
            buttons: vec![
                (KEY_SURE, Kind::QuietSmall(None), "Delete it".into()),
                (KEY_NOT, Kind::QuietSmall(None), "Keep it".into()),
            ],
            ..Foot::default()
        },
        Tab::Keys => {
            let any = view.saved.iter().any(|s| *s != Some(false));
            let delete = (DELETE_ALL, Kind::QuietSmall(None), "Delete all saved keys".into());
            Foot {
                text: "Casper does not try a key out when you save it.".into(),
                buttons: if any { vec![delete] } else { Vec::new() },
                ..Foot::default()
            }
        }
        Tab::Shortcuts => Foot {
            text: "\"Stop a task\" may stay empty: pressing Esc twice always stops.".into(),
            buttons: vec![save(SHORTCUTS)],
            ..Foot::default()
        },
        Tab::Memory if view.sure == Some(Sure::Memory) => Foot {
            icon: Some(Icon::Warning),
            text: "Forget everything Casper learned? This cannot be undone.".into(),
            ink: Some(Ink::Stopped),
            buttons: vec![
                (ERASE_SURE, Kind::QuietSmall(None), "Forget it all".into()),
                (ERASE_NOT, Kind::QuietSmall(None), "Keep it".into()),
            ],
            ..Foot::default()
        },
        Tab::Memory if view.memory.there || view.memory.sent.is_some() => Foot {
            text: "Kept in one file on this computer.".into(),
            buttons: vec![
                (ERASE, Kind::QuietSmall(None), "Forget everything".into()),
                (OPEN_FILE, Kind::QuietSmall(None), "Open the file".into()),
            ],
            ..Foot::default()
        },
        Tab::Sharing | Tab::Safety | Tab::General | Tab::Voice | Tab::Memory => Foot::default(),
    }
}

/// The parts of `foot`, and where it begins.
fn bottom(
    m: &dyn Measure,
    foot: &Foot,
    (left, right, height): (i32, i32, i32),
    (part, parts): (usize, usize),
) -> (Vec<Part>, i32) {
    let last = part + 1 == parts;
    let mut buttons = foot.buttons.clone();
    if foot.yes && !last {
        buttons.remove(0);
    }
    if parts > 1 {
        let more = (MORE, Kind::QuietSmall(None), "More".into());
        let earlier = (EARLIER, Kind::QuietSmall(None), "Go back up".into());
        // Where the yes will be is not where a hand already is.
        let at = buttons.len();
        buttons.insert(at, if last { earlier.clone() } else { more });
        if !last && part > 0 {
            buttons.push(earlier);
        }
    }
    if buttons.is_empty() && foot.text.is_empty() {
        return (Vec::new(), height);
    }
    let mut f = Flow::new(m, false, (left, right), 0);
    let tall = |kind: &Kind| if matches!(kind, Kind::QuietSmall(_)) { 32 } else { 40 };
    let wide: i32 = buttons.iter().map(|(_, k, label)| f.button_width(k, label) + 8).sum();
    let words = left + if foot.icon.is_some() { 12 + 32 + 12 } else { 16 };
    let room = right - 16 - words;
    // A low window has no room to give away.
    let (pad, under) = if height < SIZE.1 { (16, UNDER / 2) } else { (24, UNDER) };
    // The buttons stand beside the words, or under them where the words would
    // get too narrow to read well.
    let beside = room - wide - 8 >= FOOT_WORDS;
    let room = if beside { room - wide - 8 } else { room };
    let (high, said) = match foot.text.is_empty() {
        true => (0, 0),
        false => {
            let high = f.height(Font::Sub, &foot.text, room);
            (high, FOOT.max(high + pad))
        }
    };
    let all = match (said, buttons.is_empty()) {
        (0, _) => FOOT,
        (said, true) => said,
        (said, false) if beside => said,
        (said, false) => said + FOOT_BUTTONS,
    };
    let top = height - under - all;
    if said > 0 {
        f.put(PLAIN, Kind::Strip, "", [left, top, right - left, all]);
    }
    if let Some(icon) = foot.icon {
        let tone = if foot.ink == Some(Ink::Stopped) {
            Tone::Stopped
        } else {
            Tone::Good
        };
        f.put(
            PLAIN,
            Kind::Tile(icon, tone),
            "",
            [left + 12, top + (said - 32) / 2, 32, 32],
        );
    }
    if high > 0 {
        let ink = foot.ink.unwrap_or(Ink::Muted);
        let at = [words, top + (said - high) / 2, room, high];
        f.put(WHO, Kind::Text(Font::Sub, ink), &foot.text, at);
    }
    // In the order they are read.
    let mut end = right - if said > 0 { 12 } else { 0 } - wide + 8;
    let (line, line_high) = if said == 0 || beside {
        (top, all)
    } else {
        (top + said - 8, FOOT_BUTTONS)
    };
    for (id, kind, label) in buttons.into_iter().rev() {
        let (wide, high) = (f.button_width(&kind, &label), tall(&kind));
        f.put(id, kind, &label, [end, line + (line_high - high) / 2, wide, high]);
        end += wide + 8;
    }
    (f.parts, top)
}

/// Cut `all` into parts that are at most `room` high: from and to.
fn split(cuts: &[i32], all: i32, room: i32) -> Vec<(i32, i32)> {
    let mut parts = Vec::new();
    let mut from = 0;
    while all - from > room {
        let fits = cuts.iter().copied().filter(|c| *c > from && *c - from <= room).max();
        // One row that is higher than the room is still shown.
        let next = cuts.iter().copied().filter(|c| *c > from).min();
        let Some(to) = fits.or(next).filter(|to| *to < all) else {
            break;
        };
        parts.push((from, to));
        from = to;
    }
    parts.push((from, all));
    parts
}

/// What of `all` is between `from` and `to`, moved to begin at `top`.
fn shown(all: Vec<Part>, (from, to): (i32, i32), top: i32) -> Vec<Part> {
    let moved = |mut p: Part| {
        let [_, y, _, h] = p.at;
        let whole = y >= from && y + h <= to;
        match p.kind {
            Kind::Panel(_) => {
                let (y, end) = (y.max(from), (y + h).min(to));
                (p.at[1], p.at[3]) = (y, end - y);
                if end <= y {
                    return None;
                }
            }
            // Not along the edge of a cut.
            Kind::Line if y <= from || y + h >= to => return None,
            _ if !whole => return None,
            _ => {}
        }
        p.at[1] += top - from;
        Some(p)
    };
    all.into_iter().filter_map(moved).collect()
}

/// A page's own rows.
pub(crate) struct Body<'a> {
    pub f: Flow<'a>,
    /// Where it may be cut.
    cuts: Vec<i32>,
}

/// A panel with rows in it.
pub(crate) struct Panel {
    /// Where it stands among the parts.
    at: usize,
    top: i32,
}

impl Body<'_> {
    pub fn cut(&mut self) {
        self.cuts.push(self.f.y);
    }

    /// Before the next group.
    fn group(&mut self) {
        self.f.gap(20);
        self.cut();
    }

    pub fn label(&mut self, text: &str) {
        self.f.text(PLAIN, Font::Label, Ink::Muted, text);
        self.f.y += 8;
    }

    pub fn panel(&self) -> Panel {
        Panel {
            at: self.f.parts.len(),
            top: self.f.y,
        }
    }

    fn between(&mut self) {
        let at = [self.f.left + 16, self.f.y, self.f.width() - 32, 1];
        self.f.put(PLAIN, Kind::Line, "", at);
        self.cut();
    }

    pub fn end(&mut self, panel: Panel) {
        let at = [self.f.left, panel.top, self.f.width(), self.f.y - panel.top];
        self.f.put(PLAIN, Kind::Panel(24), "", at);
        let made = self.f.parts.pop();
        self.f.parts.extend(made);
        // Before what is in it.
        self.f.parts[panel.at..].rotate_right(1);
    }

    /// A name and what it means, with room for a control at the right. Returns
    /// where the middle of the row is.
    fn words(&mut self, title: &str, means: &str, room: i32) -> i32 {
        let f = &mut self.f;
        let (left, wide) = (f.left + 16, f.width() - 32 - 16 - room);
        let name = f.height(Font::Heading, title, wide);
        let sub = if means.is_empty() {
            0
        } else {
            2 + f.height(Font::Sub, means, wide)
        };
        let row = (name + sub + 2 * ROW_PAD).max(ROW_LEAST);
        let top = f.y + (row - name - sub) / 2;
        f.put(
            PLAIN,
            Kind::Text(Font::Heading, Ink::Text),
            title,
            [left, top, wide, name],
        );
        if !means.is_empty() {
            let at = [left, top + name + 2, wide, sub - 2];
            f.put(PLAIN, Kind::Text(Font::Sub, Ink::Muted), means, at);
        }
        let middle = f.y + row / 2;
        f.y += row;
        middle
    }

    fn switch(&mut self, id: i32, title: &str, means: &str, on: bool) -> &mut Part {
        let middle = self.words(title, means, 44);
        let at = [self.f.right - 16 - 44, middle - 12, 44, 24];
        let part = self.f.put(id, Kind::Switch, title, at);
        part.on = on;
        part
    }

    /// One of a few choices under each other, `high`, with room at the right.
    fn row(&mut self, id: i32, icon: Icon, text: &str, on: bool, (high, room): (i32, i32)) {
        let at = [self.f.left + 6, self.f.y + 2, self.f.width() - 12 - room, high - 4];
        self.f.put(id, Kind::Row(icon), text, at).on = on;
        self.f.y += high;
    }

    /// Choices beside each other: name, and whether it is chosen.
    fn segments<'n>(&mut self, first: i32, choices: impl Iterator<Item = (&'n str, bool)>) {
        let choices: Vec<_> = (first..)
            .zip(choices)
            .map(|(id, (name, on))| (id, name, on, false))
            .collect();
        self.f.segments(&choices);
    }

    /// A row to type in: what for, a field, and its buttons.
    pub fn typed(&mut self, [id, save, leave]: [i32; 3], text: &str, field: layout::Field, name: &str) {
        let (left, right, y) = (self.f.left + 16, self.f.right - 16, self.f.y);
        let caption = Kind::Text(Font::Caption, Ink::Muted);
        self.f.put(PLAIN, caption, text, [left, y + 8, right - left, 16]);
        let line = (y + 30, 40);
        let end = self.f.button(leave, Kind::Quiet(None), "Cancel", right, line);
        let end = self.f.button(save, Kind::Main(None), "Save", end - 8, line);
        let at = [left, line.0, end - 8 - left, 40];
        self.f.put(id, Kind::Field(field), name, at);
        // The field first, then its buttons.
        let first = self.f.parts.len() - 3;
        self.f.parts[first..].reverse();
        self.f.y += 80;
    }

    /// A name at the left, and a field.
    pub fn field(&mut self, id: i32, name: &str, hint: &str) {
        const NAME: i32 = 128;
        let f = &mut self.f;
        let high = if f.compact { 38 } else { 44 };
        let at = [f.left, f.y + (high - 20) / 2, NAME - 8, 20];
        f.put(PLAIN, Kind::Text(Font::Body, Ink::Text), name, at);
        let field = layout::Field {
            large: false,
            secret: false,
            hint: hint.into(),
            room: 0,
        };
        let at = [f.left + NAME, f.y, f.width() - NAME, high];
        f.put(id, Kind::Field(field), name, at);
        f.y += high;
    }
}

fn fill(b: &mut Body, view: &View) {
    match view.over {
        Some(Over::Providers) => providers(b, view),
        Some(Over::Screens) => {
            let rows = view.screens.iter().map(|(_, label)| label.clone());
            choices(b, SCREEN_ROW, Icon::Look, rows.collect(), Some(view.screen));
        }
        Some(Over::Apps) => apps(b, view),
        Some(Over::Drive) => texts(
            b,
            &[
                "In Drive, Casper moves your own mouse pointer and types with your own keyboard, in the app you share. \
                 You cannot use them for something else while it works.",
                "To stop it, press Esc twice, or just use your mouse or keyboard. Casper lets go at once.",
                "Esc may not reach Casper while a program that runs as administrator is in front. Switch to another \
                 window first, then press Esc twice.",
                "Its questions stay: it still asks you before risky steps.",
            ],
        ),
        Some(Over::DriveScreen) => texts(
            b,
            &[
                "Casper can then click and type in every program on the screen you share. Close what must not be \
                 touched: it cannot read the names of buttons there, so a wrong click is more likely.",
                "It asks before everything it types, and stays out of password managers and programs that run as \
                 administrator. Esc twice, or your own mouse or keyboard, stops it.",
            ],
        ),
        Some(Over::Microphone(_)) => {
            // Without a place to go to there is nothing to ask.
            let said = view.asked.as_ref().map(|to| voice::question(to).1);
            let said = said.unwrap_or_default();
            texts(b, &said.iter().map(String::as_str).collect::<Vec<_>>());
        }
        Some(Over::Memory(to)) => {
            let said = remember::question(to).1;
            texts(b, &said.iter().map(String::as_str).collect::<Vec<_>>());
        }
        Some(Over::Learning) => texts(b, &remember::LEARNING.1),
        Some(Over::Entries) => entries(b, view),
        Some(Over::LeftOut) => left_out(b, view),
        Some(Over::Sent) => {
            let sent = view.memory.sent.as_ref().map_or("", |memo| &memo.text);
            for line in sent.lines() {
                b.cut();
                b.f.text(PLAIN, Font::Body, Ink::Text, line);
                b.f.gap(8);
            }
        }
        None => match view.tab {
            Tab::Model => models_page::fill(b, view),
            Tab::Keys => key_rows(b, view),
            Tab::Sharing => sharing(b, view),
            Tab::Safety => safety(b, view.settings),
            Tab::Shortcuts => shortcuts(b),
            Tab::General => general(b, view.settings, view.still),
            Tab::Voice => talking(b, view),
            Tab::Memory => remembering(b, view),
        },
    }
}

fn texts(b: &mut Body, texts: &[&str]) {
    for text in texts {
        b.cut();
        b.f.text(PLAIN, Font::Body, Ink::Text, text);
        b.f.gap(16);
    }
}

fn choices(b: &mut Body, first: i32, icon: Icon, rows: Vec<String>, chosen: Option<usize>) {
    let panel = b.panel();
    b.f.y += EDGE;
    for (n, text) in rows.iter().enumerate() {
        if n > 0 {
            b.between();
        }
        b.row(first + n as i32, icon, text, chosen == Some(n), (48, 0));
    }
    b.f.y += EDGE;
    b.end(panel);
}

fn providers(b: &mut Body, view: &View) {
    let panel = b.panel();
    b.f.y += EDGE;
    for (n, p) in PROVIDERS.iter().enumerate() {
        if n > 0 {
            b.between();
        }
        let icon = match (p.address, p.key_needed) {
            (Some(_), _) => Icon::Window,
            (None, true) => Icon::Globe,
            (None, false) => Icon::List,
        };
        let text = format!("{}\n{}", p.label, view.provider_line(p, None));
        let on = view.form.provider == Some(n);
        b.row(PROVIDER_ROW + n as i32, icon, &text, on, (48, 0));
    }
    b.f.y += EDGE;
    b.end(panel);
}

fn apps(b: &mut Body, view: &View) {
    if view.apps.is_empty() {
        let text = "No app is open that can be shared. Open the one you want, then come back here.";
        b.f.text(PLAIN, Font::Body, Ink::Text, text);
        return;
    }
    let own = view.settings.private_app.as_ref();
    let is = |app: &String| own.is_some_and(|own| own.eq_ignore_ascii_case(app));
    let rows: Vec<String> = view.apps.iter().take(APPS).cloned().collect();
    let chosen = rows.iter().position(is);
    choices(b, APP_ROW, Icon::Window, rows, chosen);
}

/// A row of the Keys page.
const KEY_ROW: i32 = 48;

fn key_rows(b: &mut Body, view: &View) {
    let panel = b.panel();
    b.f.y += EDGE;
    for (n, (label, _)) in keys().into_iter().enumerate() {
        if n > 0 {
            b.between();
        }
        let id = n as i32;
        let (left, right, y) = (b.f.left + 16, b.f.right - 16, b.f.y);
        if view.entering == Some(n) {
            let text = format!("Type the {label} key, then save. Nobody sees it again.");
            let field = layout::Field {
                large: false,
                secret: true,
                hint: "Paste it here".into(),
                room: 0,
            };
            b.typed(
                [ENTRY, ENTRY_SAVE, ENTRY_LEAVE],
                &text,
                field,
                &format!("The {label} key"),
            );
            continue;
        }
        let (tone, ink, state) = match view.saved.get(n).copied().flatten() {
            Some(true) => (Tone::Good, Ink::Good, "Saved"),
            Some(false) => (Tone::Off, Ink::Muted, "Not set"),
            None => (Tone::Stopped, Ink::Stopped, "Cannot be read"),
        };
        let saved = tone != Tone::Off;
        let tile = [left, y + (KEY_ROW - 32) / 2, 32, 32];
        b.f.put(PLAIN, Kind::Tile(Icon::Key, tone), "", tile);
        let words = |y: i32, high: i32| [left + 44, y, right - left - 44 - 150, high];
        b.f.put(PLAIN, Kind::Text(Font::Heading, Ink::Text), label, words(y + 4, 22));
        b.f.put(PLAIN, Kind::Text(Font::Caption, ink), state, words(y + 26, 16));
        let line = (y + (KEY_ROW - 32) / 2, 32);
        let end = if saved { right - 40 } else { right };
        let set = if saved { "Replace" } else { "Add" };
        b.f.button(KEY_SET + id, Kind::QuietSmall(None), set, end, line);
        b.f.parts.last_mut().expect("just put").name = format!("{set} the {label} key");
        if saved {
            let name = format!("Delete the {label} key");
            let at = [right - 32, line.0, 32, 32];
            b.f.put(KEY_DELETE + id, Kind::IconButton(Icon::Delete), &name, at);
        }
        b.f.y += KEY_ROW;
    }
    b.f.y += EDGE;
    b.end(panel);
}

fn sharing(b: &mut Body, view: &View) {
    let s = view.settings;
    let one = s.capture == Capture::App;
    b.label("What it may see");
    let panel = b.panel();
    let label = "Change";
    let kind = Kind::QuietSmall(Some(Icon::Opens));
    let (wide, right) = (b.f.button_width(&kind, label), b.f.right - 16);
    let top = b.f.y;
    let screen = view.screens.get(view.screen).map_or("", |(_, label)| label);
    let app = s.private_app.as_deref().unwrap_or("Pick the app first");
    let room = wide + 16;
    let row = (ROW_LEAST, room);
    b.row(SCREEN, Icon::Look, &format!("A full screen\n{screen}"), !one, row);
    b.f.put(PLAIN, Kind::Line, "", [b.f.left + 16, b.f.y, b.f.width() - 32, 1]);
    b.row(ONE_APP, Icon::Window, &format!("Only one app\n{app}"), one, row);
    // After both choices, so that the arrow keys go from one to the other.
    for (n, id, name) in [(0, WHICH_SCREEN, "Change the screen"), (1, APP, "Change the app")] {
        let y = top + n * ROW_LEAST + (ROW_LEAST - 32) / 2;
        b.f.button(id, kind.clone(), label, right, (y, 32));
        b.f.parts.last_mut().expect("just put").name = name.into();
    }
    b.end(panel);
    b.group();
    let panel = b.panel();
    b.switch(
        HIDE,
        "Black out password managers",
        "In every picture Casper takes, whatever it shares.",
        s.hide_password_managers,
    );
    b.end(panel);
    b.group();
    b.label("Who may receive it");
    let panel = b.panel();
    let (label, kind) = ("Forget", Kind::QuietSmall(None));
    let wide = b.f.button_width(&kind, label);
    let middle = b.words(
        "The companies you agreed to",
        "Casper remembers them. If you take that back, nothing is sent until you agree again.",
        wide,
    );
    let right = b.f.right - 16;
    b.f.button(FORGET, kind, label, right, (middle - 16, 32));
    b.f.parts.last_mut().expect("just put").name = "Forget what I agreed to".into();
    b.end(panel);
}

/// `by` more seconds to answer in, or fewer.
pub fn wait(now: u64, by: i64) -> u64 {
    now.saturating_add_signed(by)
        .clamp(*CONFIRM_WAIT_S.start(), *CONFIRM_WAIT_S.end())
}

fn safety(b: &mut Body, s: &Settings) {
    b.label("Before a risky step");
    let panel = b.panel();
    b.switch(
        CONFIRM,
        "Ask me before risky steps",
        "Such as sending, buying or deleting. When this is off, Casper asks less often, but it still asks before the \
         most serious ones.",
        s.confirm_risky,
    );
    b.between();
    let middle = b.words(
        "Wait for my answer",
        "No answer in that time is a no. The countdown stops while your pointer is on the question.",
        120,
    );
    let (right, y) = (b.f.right - 16, middle - 16);
    let less = b.f.put(
        WAIT_LESS,
        Kind::IconButton(Icon::Less),
        "Wait shorter",
        [right - 120, y, 32, 32],
    );
    less.off = wait(s.confirm_wait_s, -1) == s.confirm_wait_s;
    let text = format!("{} s", s.confirm_wait_s);
    let at = [right - 88, middle - 11, 56, 22];
    b.f.put(WAIT, Kind::Middle(Font::Heading, Ink::Text), &text, at);
    let more = b.f.put(
        WAIT_MORE,
        Kind::IconButton(Icon::More),
        "Wait longer",
        [right - 32, y, 32, 32],
    );
    more.off = wait(s.confirm_wait_s, 1) == s.confirm_wait_s;
    b.end(panel);
    b.group();
    let panel = b.panel();
    b.switch(
        DRAW,
        "Let Casper point and draw",
        "Only over the app you share; on a full screen it only points. One Esc clears it all.",
        s.draw,
    );
    b.between();
    let means = if !s.auto_start_brain {
        "Only with the brain that Casper starts itself: see General."
    } else {
        "Unlocks Drive. Pressing Esc twice stops it."
    };
    let drive = b.switch(DRIVE, "Let Casper use my mouse and keyboard", means, s.drive_consent);
    // A yes can always be taken back.
    drive.off = !s.auto_start_brain && !s.drive_consent;
    b.between();
    let screen = b.switch(
        DRIVE_SCREEN,
        "Drive on the whole screen",
        "In every program on the screen you share, not only in one app.",
        s.drive_screen_consent,
    );
    screen.off = !s.drive_consent && !s.drive_screen_consent;
    b.end(panel);
}

fn shortcuts(b: &mut Body) {
    for (n, (id, name, hint)) in [
        (OPEN_KEY, "Open Casper", "Like Ctrl+Alt+Space"),
        (STOP_KEY, "Stop a task", "None"),
        (TALK_KEY, "Hold to talk", "Like Ctrl+Alt+T"),
    ]
    .into_iter()
    .enumerate()
    {
        if n > 0 {
            b.f.gap(12);
            b.cut();
        }
        b.field(id, name, hint);
    }
    b.f.gap(12);
    b.f.text(PLAIN, Font::Caption, Ink::Muted, "Write them like Ctrl+Alt+Space.");
}

fn general(b: &mut Body, s: &Settings, still: bool) {
    b.label("Look");
    b.segments(LOOK, LOOKS.iter().map(|(look, name)| (*name, *look == s.look)));
    b.f.gap(12);
    b.cut();
    let panel = b.panel();
    b.switch(
        LIGHT,
        "Moving light",
        if still {
            "Windows is set to show no animations, so Casper stays still."
        } else {
            "Light follows the pointer, and crosses the window when a task starts or ends."
        },
        s.wave,
    );
    b.end(panel);
    b.group();
    b.label("Starting");
    let panel = b.panel();
    b.switch(
        SIGN_IN,
        "Start Casper when I sign in",
        "It waits next to the clock. Nothing runs and nothing is sent until you ask for something.",
        s.launch_at_login,
    );
    b.between();
    b.switch(
        OWN_BRAIN,
        "Let Casper start its own brain",
        "When this is off, it uses a brain that you started yourself, on port 8765. That brain decides who receives \
         data, gets none of your saved keys, and can never drive.",
        s.auto_start_brain,
    );
    b.end(panel);
}

fn talking(b: &mut Body, view: &View) {
    let s = view.settings;
    let chosen = ENGINES.iter().position(|e| e.stt == s.voice.stt);
    let needs = chosen.map(|n| &ENGINES[n]).filter(|e| !view.has(e.key));
    let panel = b.panel();
    let means = format!(
        "Hold {}, speak, and let go. Or press the microphone in the box. A mark shows whenever the microphone is \
         open.",
        s.hotkey_talk
    );
    let ask = b.switch(VOICE, "Let me ask by voice", &means, view.speech.is_some());
    // Off can always be chosen.
    ask.off = view.speech.is_none() && needs.is_some();
    b.end(panel);
    b.group();
    b.label("Who turns speech into text");
    let engines = ENGINES.iter().enumerate();
    b.segments(ENGINE, engines.map(|(n, e)| (e.label, chosen == Some(n))));
    b.f.gap(16);
    b.cut();
    match (&view.speech, needs) {
        (_, Some(engine)) => {
            let text = format!("This needs your {} key. Add it under Keys first.", engine.label);
            b.f.text(PLAIN, Font::Sub, Ink::Stopped, &text);
        }
        (Some(Speech::To(name)), None) => {
            let text = format!("Your recordings go to {name}, which turns them into text.");
            b.f.strip(PLAIN, Icon::Globe, &text);
        }
        (Some(Speech::Here), None) => b.f.strip(PLAIN, Icon::Lock, "Your voice stays on this PC."),
        _ => {
            b.f.text(PLAIN, Font::Sub, Ink::Muted, "Off. The microphone stays closed.")
        }
    }
    if !s.auto_start_brain {
        b.f.gap(12);
        let text = "Talking works only with the brain that Casper starts itself: see General.";
        b.f.text(PLAIN, Font::Sub, Ink::Stopped, text);
    }
}

fn remembering(b: &mut Body, view: &View) {
    let (s, memory) = (view.settings, view.memory);
    let (planner, used) = (s.planner(), s.memory_to());
    let panel = b.panel();
    let means = match &used {
        Some(Goes::To(name)) => format!("A small part, picked to fit, goes to {name} with each request."),
        Some(_) => "A small part, picked to fit, goes with each request. It stays on this PC.".into(),
        None => "A small part, picked to fit, goes with each request.".into(),
    };
    let using = b.switch(MEMORY, "Use memory", &means, used.is_some());
    // Off can always be chosen.
    using.off = used.is_none() && (planner == Goes::Off || !s.auto_start_brain);
    b.between();
    b.switch(
        LEARN,
        "Learn new things",
        "From what you ask and how it went. Switch it off to pause learning.",
        s.memory.learn,
    );
    b.end(panel);
    if used.is_none() || !s.auto_start_brain {
        b.f.gap(16);
        b.cut();
    }
    let name = |goes: &Goes| match goes {
        Goes::To(name) => name.clone(),
        Goes::Here | Goes::Off => "this PC".into(),
    };
    match (&used, &s.memory.agreed) {
        _ if !s.auto_start_brain => {
            let text = "Memory is used only with the brain that Casper starts itself: see General.";
            b.f.text(PLAIN, Font::Sub, Ink::Stopped, text);
        }
        // The switch says it.
        (Some(_), _) => {}
        _ if planner == Goes::Off => {
            let text = "Pick who plans the steps first, under Models.";
            b.f.text(PLAIN, Font::Sub, Ink::Muted, text);
        }
        (None, Some(agreed)) if s.memory.on => {
            let text = format!(
                "You agreed to this for {}. The model is from {} now, so nothing is sent until you switch it on again.",
                name(agreed),
                name(&planner)
            );
            b.f.text(PLAIN, Font::Sub, Ink::Stopped, &text);
        }
        _ => {
            b.f.text(PLAIN, Font::Sub, Ink::Muted, "Off. Nothing from your memory is sent.")
        }
    }
    b.group();
    let panel = b.panel();
    let count = match memory.entries.len() {
        0 => "Nothing learned yet".to_string(),
        n => format!("It remembers {}", things(n)),
    };
    let means = match (&memory.problem, memory.outside()) {
        (Some(problem), _) => problem.clone(),
        (None, 0) => "To add one, say \"remember that ...\".".into(),
        (None, 1) => "Another program changed one of them. That one is not used.".into(),
        (None, n) => format!("Another program changed {n} of them. Those are not used."),
    };
    let (label, kind) = ("Show", Kind::QuietSmall(Some(Icon::Opens)));
    let wide = b.f.button_width(&kind, label);
    let middle = b.words(&count, &means, wide);
    let right = b.f.right - 16;
    let show = b.f.button(ENTRIES, kind.clone(), label, right, (middle - 16, 32));
    debug_assert!(show < right);
    let shown = b.f.parts.last_mut().expect("just put");
    shown.name = "Show what it remembers".into();
    shown.off = memory.problem.is_some();
    b.between();
    let means = match memory.sent {
        Some(_) => "The exact text that went with a request.",
        None => "Nothing since Casper started.",
    };
    let middle = b.words("Sent last time", means, wide);
    if memory.sent.is_some() {
        b.f.button(SENT, kind, label, b.f.right - 16, (middle - 16, 32));
        b.f.parts.last_mut().expect("just put").name = "Show what was sent last time".into();
    }
    b.between();
    let means = match s.memory.not_in.len() {
        0 => "None. Password managers always are.".into(),
        _ => s.memory.not_in.join(", "),
    };
    let kind = Kind::QuietSmall(Some(Icon::Opens));
    let wide = b.f.button_width(&kind, "Change");
    let middle = b.words("Apps left out", &means, wide);
    b.f.button(LEFT_OUT, kind, "Change", b.f.right - 16, (middle - 16, 32));
    b.f.parts.last_mut().expect("just put").name = "Change which apps are left out".into();
    b.end(panel);
}

/// How many things, in words.
fn things(n: usize) -> String {
    match n {
        1 => "1 thing".into(),
        n => format!("{n} things"),
    }
}

fn left_out(b: &mut Body, view: &View) {
    if view.apps.is_empty() {
        let text = "No app is open that can be shared. Open the one you mean, then come back here.";
        b.f.text(PLAIN, Font::Body, Ink::Text, text);
        return;
    }
    let panel = b.panel();
    b.f.y += EDGE;
    for (n, app) in view.apps.iter().take(APPS).enumerate() {
        if n > 0 {
            b.between();
        }
        let about = view.memory.about(app);
        if view.row == Some(Row::LeaveOut(n)) {
            // From the right. What changes nothing is where the switch was.
            let ask = [(OUT_NO, "Cancel"), (OUT_YES, "Leave out")];
            let kind = Kind::QuietSmall(None);
            let wide: i32 = ask.iter().map(|(_, label)| b.f.button_width(&kind, label) + 4).sum();
            let text = format!("{} about it will be deleted. It cannot be undone.", things(about));
            let middle = b.words(&format!("Leave {app} out?"), &text, wide);
            let (first, mut end) = (b.f.parts.len(), b.f.right - 16);
            for (id, label) in ask {
                end = b.f.button(id, kind.clone(), label, end, (middle - 16, 32)) - 4;
            }
            b.f.parts[first..].reverse();
            continue;
        }
        let out = view.settings.memory.left_out(app);
        let means = match (out, about) {
            (true, _) => "Left out".into(),
            (false, 0) => String::new(),
            (false, about) => format!("It remembers {} about it", things(about)),
        };
        let switch = b.switch(OUT_ROW + n as i32, app, &means, out);
        switch.name = format!("Leave {app} out of the memory");
    }
    b.f.y += EDGE;
    b.end(panel);
}

/// How long ago, in days.
fn ago(then: u64, now: u64) -> String {
    match now.saturating_sub(then) / (24 * 60 * 60) {
        0 => "today".into(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    }
}

/// Below an entry: where it is from, or why it is not used.
fn about(e: &Entry, now: u64) -> (Ink, String) {
    if e.outside {
        let text = "Another program changed this, so it is not used.";
        return (Ink::Stopped, text.into());
    }
    if let Some(why) = &e.paused {
        return (Ink::Stopped, format!("Not used now. {why}"));
    }
    let app = e.app.as_ref().map(|app| format!("{app} \u{b7} "));
    let how = match e.source {
        Source::User => "from you",
        Source::App => "learned",
    };
    let used = match e.uses {
        0 => "not used yet".into(),
        1 => "used once".into(),
        n => format!("used {n} times"),
    };
    let pinned = if e.pinned { "pinned \u{b7} " } else { "" };
    let app = app.unwrap_or_default();
    let text = format!("{pinned}{app}{how} {} \u{b7} {used}", ago(e.created, now));
    let mut letters = text.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    (Ink::Muted, first.chain(letters).collect())
}

fn words_field(hint: &str) -> layout::Field {
    layout::Field {
        large: false,
        secret: false,
        hint: hint.into(),
        room: 0,
    }
}

const WORDS_IDS: [i32; 3] = [WORDS, WORDS_SAVE, WORDS_LEAVE];

fn entries(b: &mut Body, view: &View) {
    let all = &view.memory.entries;
    let of = |n: usize| all.iter().filter(move |e| memory::group(e.class) == n);
    let chosen = view.group.filter(|n| of(*n).next().is_some());
    if view.row == Some(Row::New) {
        let panel = b.panel();
        let text = "Write it as you would say it. Passwords and keys are not kept.";
        b.typed(
            WORDS_IDS,
            text,
            words_field("Like: I use Edge, not Chrome"),
            "Something to remember",
        );
        b.end(panel);
        b.group();
    }
    if all.is_empty() {
        let text = "Nothing learned yet. With learning on, it notes what you ask, how you like things done, and what \
                    you tell it to remember.";
        b.f.text(PLAIN, Font::Body, Ink::Muted, text);
        return;
    }
    let mut chips = vec![(GROUP, format!("All {}", all.len()), chosen.is_none())];
    for (n, (name, _)) in GROUPS.iter().enumerate() {
        if of(n).next().is_some() {
            chips.push((GROUP + 1 + n as i32, name.to_string(), chosen == Some(n)));
        }
    }
    let mut x = b.f.left;
    for (id, name, on) in chips {
        let wide = b.f.button_width(&Kind::Filter, &name);
        if x > b.f.left && x + wide > b.f.right {
            (x, b.f.y) = (b.f.left, b.f.y + 34);
        }
        b.f.put(id, Kind::Filter, &name, [x, b.f.y, wide, 28]).on = on;
        x += wide + 6;
    }
    b.f.y += 28;
    for (n, (name, icon)) in GROUPS.iter().enumerate() {
        if chosen.is_some_and(|c| c != n) || of(n).next().is_none() {
            continue;
        }
        b.f.gap(20);
        b.cut();
        b.label(name);
        let panel = b.panel();
        b.f.y += EDGE;
        let rows = all.iter().enumerate().filter(|(_, e)| memory::group(e.class) == n);
        for (i, (at, e)) in rows.enumerate() {
            if i > 0 {
                b.between();
            }
            entry(b, (at as i32, e, *icon), view);
        }
        b.f.y += EDGE;
        b.end(panel);
    }
}

/// `at`: where it is among all of them.
fn entry(b: &mut Body, (at, e, icon): (i32, &Entry, Icon), view: &View) {
    if view.row == Some(Row::Edit(e.id)) {
        b.typed(
            WORDS_IDS,
            "Write it as you want it.",
            words_field(""),
            "What to remember",
        );
        return;
    }
    let (left, right, y) = (b.f.left + 16, b.f.right - 16, b.f.y);
    let sure = view.row == Some(Row::Delete(e.id));
    let again = (USE + at, Kind::QuietSmall(None), "Use it");
    // From the right. What keeps it is where the pointer already is.
    let mut ask = vec![
        (KEEP_ONE, Kind::QuietSmall(None), "Keep"),
        (FORGET_ONE, Kind::QuietSmall(None), "Delete"),
    ];
    if e.counts() {
        ask.push((PAUSE_ONE, Kind::QuietSmall(None), "Pause"));
    }
    let wide = |f: &Flow, (_, kind, label): &(i32, Kind, &str)| f.button_width(kind, label);
    let room = match (sure, e.counts()) {
        (true, _) => ask.iter().map(|b2| wide(&b.f, b2) + 4).sum(),
        (false, true) => 3 * 36,
        (false, false) => 2 * 36 + wide(&b.f, &again) + 4,
    };
    let words = right - room - 8 - (left + 44);
    let (ink, below) = match sure {
        true => (Ink::Stopped, "Delete this? It cannot be undone.".into()),
        false => about(e, view.memory.now),
    };
    let text = b.f.height(Font::Body, &e.text, words);
    let sub = b.f.height(Font::Caption, &below, words);
    let high = (text + 2 + sub + 2 * ROW_PAD).max(ROW_LEAST);
    let tone = if e.counts() { Tone::Good } else { Tone::Off };
    b.f.put(PLAIN, Kind::Tile(icon, tone), "", [left, y + (high - 32) / 2, 32, 32]);
    let top = y + (high - text - 2 - sub) / 2;
    b.f.put(
        PLAIN,
        Kind::Text(Font::Body, Ink::Text),
        &e.text,
        [left + 44, top, words, text],
    );
    let under = [left + 44, top + text + 2, words, sub];
    b.f.put(PLAIN, Kind::Text(Font::Caption, ink), &below, under);
    let line = (y + (high - 32) / 2, 32);
    let first = b.f.parts.len();
    if sure {
        let mut end = right;
        for (id, kind, label) in ask {
            end = b.f.button(id, kind, label, end, line) - 4;
        }
    } else {
        let icon_button = |b: &mut Body, id: i32, icon: Icon, name: &str, n: i32| {
            let place = [right - 32 - n * 36, line.0, 32, 32];
            b.f.put(id, Kind::IconButton(icon), &format!("{name}: {}", e.text), place);
        };
        icon_button(b, DELETE + at, Icon::Delete, "Delete", 0);
        icon_button(b, EDIT + at, Icon::Edit, "Change", 1);
        match (e.counts(), e.pinned) {
            (false, _) => {
                let (id, kind, label) = again;
                b.f.button(id, kind, label, right - 72, line);
                b.f.parts.last_mut().expect("just put").name = format!("Use it: {}", e.text);
            }
            (true, true) => icon_button(b, PIN + at, Icon::Pinned, "Do not pin any longer", 2),
            (true, false) => icon_button(b, PIN + at, Icon::Pin, "Pin", 2),
        }
    }
    // In the order they are read.
    b.f.parts[first..].reverse();
    b.f.y += high;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::layout::fake::{Letters, check};
    use crate::models::CHECKS;
    use crate::session::Memo;
    use freefall_client_core::memory::{Class, Memory, New};

    /// 1080p, 1366 x 768, 1080p at 200 %, 1024 x 768 at 150 % and at 200 %.
    pub(crate) const SCREENS: [(i32, i32); 5] = [(1920, 1040), (1366, 720), (960, 492), (682, 464), (640, 346)];

    /// No sentence comes in late, on any page: it may say who receives what.
    #[test]
    fn every_sentence_and_field_is_there_from_the_first_frame() {
        use crate::layout::{Font, steady};
        let mut seen = 0;
        for provider in &PROVIDERS {
            let mut case = Case::new(provider.vendor);
            for problem in [None, Some("The memory cannot be read.".to_string())] {
                case.memory.problem = problem;
                for (tab, ..) in TABS {
                    for work in SCREENS {
                        let page = page(&case.view(tab), &Letters, work).page;
                        for p in &page.parts {
                            let must = match p.kind {
                                Kind::Text(font, _) | Kind::Middle(font, _) => {
                                    !matches!(font, Font::Display | Font::Title)
                                }
                                Kind::Receiver | Kind::Field(_) | Kind::Area(_) => true,
                                _ => false,
                            };
                            seen += usize::from(must);
                            assert!(!must || steady(p, &page.parts), "{tab:?}: {p:?}");
                        }
                    }
                }
            }
        }
        assert!(seen > 100);
    }

    /// The light that greets a company keeps off the words about receivers.
    #[test]
    fn only_a_low_window_has_no_room_for_the_light() {
        let case = Case::new("openai");
        let near = |work| {
            let page = page(&case.view(Tab::Model), &Letters, work).page;
            crate::layout::under_light(&page, crate::aurora::REACH as i32)
        };
        assert!(!near(SCREENS[0]));
        assert!(near(SCREENS[4]));
    }

    pub(crate) struct Case {
        pub settings: Settings,
        pub form: Form,
        pub saved: Vec<Option<bool>>,
        screens: Vec<(Display, String)>,
        apps: Vec<String>,
        memory: Memories,
    }

    impl Case {
        pub(crate) fn new(vendor: &str) -> Case {
            let settings = Settings::default();
            let mut form = Form::new(&settings);
            if let Some(n) = PROVIDERS.iter().position(|p| p.vendor == vendor) {
                form.pick(n, &settings);
            }
            let screens = ["The screen I am working on", "Main screen", "Screen 2 (on the right)"];
            Case {
                settings,
                form,
                saved: vec![
                    Some(true),
                    Some(false),
                    None,
                    Some(true),
                    Some(false),
                    Some(false),
                    Some(true),
                ],
                screens: screens.map(|s| (Display::Path(s.into()), s.to_string())).into(),
                apps: (1..=14).map(|n| format!("Program {n}.exe")).collect(),
                memory: Memories {
                    there: true,
                    entries: remembered(),
                    now: NOW + 3 * 24 * 60 * 60,
                    sent: Some(Memo {
                        text: "Stated preferences:\nI use Edge".into(),
                        to: Goes::Here,
                    }),
                    problem: None,
                },
            }
        }

        pub(crate) fn view(&self, tab: Tab) -> View<'_> {
            View {
                tab,
                over: None,
                settings: &self.settings,
                form: &self.form,
                saved: &self.saved,
                entering: None,
                sure: None,
                screens: &self.screens,
                screen: 1,
                apps: &self.apps,
                speech: None,
                asked: Some(Speech::To("OpenAI".into())),
                memory: &self.memory,
                row: None,
                group: None,
                note: None,
                part: 0,
                find: None,
                still: false,
                busy: false,
                new_to: &[],
                typing: false,
                own: "",
                address_open: false,
                changing: None,
                back: None,
                done: Done::Nothing,
            }
        }
    }

    fn ids(page: &Page) -> Vec<i32> {
        page.parts.iter().map(|p| p.id).filter(|id| *id != PLAIN).collect()
    }

    const NOW: u64 = 1_798_200_000;

    /// Three of each class: a short one, a long one that is pinned, and one
    /// that is not used.
    fn remembered() -> Vec<Entry> {
        let mut m = Memory::default();
        for class in Class::ALL {
            let app = matches!(class, Class::App | Class::Shortcut | Class::Lesson).then(|| "Excel".to_string());
            let long = "Every Monday the numbers of the week go into the large table, one line for each shop, and the \
                        sum at the end is checked against the letter from the bank";
            for (n, text) in ["F2 changes a date", long, "Slides"].into_iter().enumerate() {
                let new = New {
                    class,
                    app: app.clone(),
                    text: format!("{class:?} {n}: {text}"),
                    source: if n == 0 { Source::User } else { Source::App },
                };
                let id = m.add(new, NOW).unwrap();
                m.pin(id, n == 1).unwrap();
                m.pause(id, n == 2).unwrap();
            }
        }
        let mut all = m.entries().to_vec();
        all.sort_by_key(|e| memory::group(e.class));
        all
    }

    #[test]
    fn nothing_moves_where_a_yes_is_asked_for() {
        let case = Case::new("anthropic");
        for over in &overs() {
            let view = View {
                over: Some(over),
                ..case.view(Tab::Model)
            };
            let asks = matches!(
                over,
                Over::Drive | Over::DriveScreen | Over::Microphone(_) | Over::Memory(_) | Over::Learning
            );
            assert_eq!(view.guarded(), asks, "{over:?}");
        }
        let guarded = |sure, row| {
            let view = View {
                sure,
                row,
                ..case.view(Tab::Memory)
            };
            view.guarded()
        };
        assert!(!guarded(None, None) && !guarded(None, Some(Row::New)));
        for sure in [Sure::AllKeys, Sure::Key(1), Sure::Memory, Sure::Group(0)] {
            assert!(guarded(Some(sure), None), "are you sure");
        }
        assert!(guarded(None, Some(Row::Delete(1))) && guarded(None, Some(Row::LeaveOut(0))));
    }

    fn overs() -> [Over; 11] {
        let microphone = Over::Microphone(ENGINES[0].stt.into());
        let memory = Over::Memory(Goes::To("Anthropic".into()));
        let (sent, learning) = (Over::Sent, Over::Learning);
        [
            Over::Providers,
            Over::Screens,
            Over::Apps,
            sent,
            Over::Entries,
            Over::LeftOut,
            Over::Drive,
            Over::DriveScreen,
            microphone,
            memory,
            learning,
        ]
    }

    /// Every part of every page, on every screen.
    fn all(case: &Case, each: impl Fn(&View, &[Page], &str, (i32, i32))) {
        let overs = overs();
        for work in SCREENS {
            let mut views: Vec<View> = TABS.iter().map(|t| case.view(t.0)).collect();
            views.extend(overs.iter().map(|over| View {
                over: Some(over),
                ..case.view(Tab::Model)
            }));
            let more = [
                (Tab::Keys, Some(Sure::AllKeys), None),
                (Tab::Keys, Some(Sure::Key(1)), None),
                (Tab::Keys, None, Some(6)),
                (Tab::Memory, Some(Sure::Memory), None),
            ];
            for (tab, sure, entering) in more {
                views.push(View {
                    sure,
                    entering,
                    ..case.view(tab)
                });
            }
            let new_to = ["OpenRouter (Anthropic model)".to_string(), "Google".to_string()];
            let missing = case.view(Tab::Model).missing().first().copied();
            // One that is saved, to be typed again.
            let used = case.form.picked().and_then(|p| p.key).and_then(models_page::row_of);
            let waits = Some((Said::Waiting, "What you picked is not in use yet."));
            for (busy, entering, typing) in [
                (false, missing, false),
                (false, used, false),
                (true, None, false),
                (false, None, true),
                (true, missing, true),
            ] {
                views.push(View {
                    busy,
                    entering,
                    typing,
                    new_to: &new_to,
                    address_open: typing,
                    back: Some("LM Studio"),
                    note: waits,
                    ..case.view(Tab::Model)
                });
            }
            let id = case.memory.entries.last().map_or(0, |e| e.id);
            for row in [Row::New, Row::Edit(id), Row::Delete(id)] {
                views.push(View {
                    over: Some(&Over::Entries),
                    row: Some(row),
                    group: Some(3),
                    ..case.view(Tab::Memory)
                });
            }
            for sure in [None, Some(Sure::Group(2))] {
                views.push(View {
                    over: Some(&Over::Entries),
                    group: Some(2),
                    sure,
                    ..case.view(Tab::Memory)
                });
            }
            views.push(View {
                over: Some(&Over::LeftOut),
                row: Some(Row::LeaveOut(0)),
                ..case.view(Tab::Memory)
            });
            for mut view in views {
                let name = format!("{:?} {:?} {:?} on {work:?}", view.tab, view.over, view.row);
                let parts = page(&view, &Letters, work).parts;
                let mut pages = Vec::new();
                for part in 0..parts {
                    view.part = part;
                    let made = page(&view, &Letters, work);
                    assert_eq!((made.part, made.parts), (part, parts), "{name}");
                    pages.push(made.page);
                }
                each(&view, &pages, &name, work);
            }
        }
    }

    #[test]
    fn everything_is_inside_and_nothing_covers_anything_on_any_screen() {
        for vendor in [""].into_iter().chain(PROVIDERS.iter().map(|p| p.vendor)) {
            all(&Case::new(vendor), |_, pages, name, (w, h)| {
                for (n, page) in pages.iter().enumerate() {
                    check(page, &format!("{name}, part {n}"));
                    assert!(page.size.0 <= w && page.size.1 <= h, "{name}: {:?}", page.size);
                }
            });
        }
    }

    #[test]
    fn the_list_and_the_strip_float_inside_the_card() {
        let within = |[x, y, w, h]: [i32; 4], [ox, oy, ow, oh]: [i32; 4], gap: i32| {
            x >= ox + gap && y >= oy + gap && x + w <= ox + ow - gap && y + h <= oy + oh - gap
        };
        for vendor in [""].into_iter().chain(PROVIDERS.iter().map(|p| p.vendor)) {
            all(&Case::new(vendor), |_, pages, name, _| {
                for page in pages {
                    let of = |is: fn(&Kind) -> bool| page.parts.iter().filter(move |p| is(&p.kind));
                    let side = of(|k| *k == Kind::Side).next().expect(name).at;
                    let entries = of(|k| matches!(k, Kind::Entry(_)));
                    assert_eq!(entries.clone().count(), TABS.len(), "{name}");
                    for p in entries {
                        assert!(within(p.at, side, 0), "{name}: {p:?} is not in {side:?}");
                    }
                    let card = [0, 0, page.size.0, page.size.1];
                    let strips: Vec<_> = of(|k| *k == Kind::Strip).map(|p| p.at).collect();
                    let who = page.parts.iter().find(|p| p.id == WHO);
                    assert!(strips.iter().all(|at| within(*at, card, 8)), "{name}: {strips:?}");
                    // Whoever receives data is named on solid ground.
                    let named = who.is_none_or(|p| strips.iter().any(|at| within(p.at, *at, 0)));
                    assert!(named, "{name}: {who:?} is not on {strips:?}");
                }
            });
        }
    }

    #[test]
    fn who_receives_data_is_said_in_three_lines_at_most() {
        for vendor in PROVIDERS.iter().map(|p| p.vendor) {
            let mut case = Case::new(vendor);
            case.saved = vec![Some(true); keys().len()];
            if case.form.model.trim().is_empty() {
                case.form.model = "a-model".into();
            }
            for work in [SCREENS[0], (640, 1040)] {
                let page = page(&case.view(Tab::Model), &Letters, work).page;
                let who = page.parts.iter().find(|p| p.id == WHO).expect(vendor);
                let Kind::Text(font, _) = who.kind else {
                    panic!("{who:?}")
                };
                let lines = who.at[3] / Letters.size(font, "One", 400).1;
                assert!(lines <= 3, "{vendor} on {work:?}: {lines} lines of {:?}", who.text);
            }
        }
    }

    #[test]
    fn a_page_in_parts_leaves_nothing_out() {
        all(&Case::new("ollama"), |_, pages, name, _| {
            let whole =
                |page: &Page| -> Vec<(i32, String)> { page.parts.iter().map(|p| (p.id, p.text.clone())).collect() };
            let seen: Vec<_> = pages.iter().flat_map(whole).collect();
            for (id, text) in seen.iter().filter(|(id, _)| *id != PLAIN) {
                // What moves on does not come twice.
                let fixed = PAGE..PROVIDER;
                let always = fixed.contains(id) || (EARLIER..=NOTE).contains(id) || [WHO, SAVE, SHORTCUTS].contains(id);
                let no = [
                    DRIVE_NO,
                    DRIVE_SCREEN_NO,
                    VOICE_NO,
                    MEMORY_NO,
                    LEARN_NO,
                    DELETE_ALL,
                    DELETE_NOT,
                    DELETE_SURE,
                    OPEN_FILE,
                    ERASE,
                    ERASE_NOT,
                    ERASE_SURE,
                    ADD,
                    CLEAR,
                    CLEAR_NOT,
                    CLEAR_SURE,
                    KEY_SURE,
                    KEY_NOT,
                    REVERT,
                ]
                .contains(id);
                let times = seen.iter().filter(|(other, _)| other == id).count();
                assert!(always || no || times == 1, "{name}: {id} {text} is there {times} times");
            }
        });
        // The same words and controls as on a large screen.
        let case = Case::new("ollama");
        for tab in TABS.map(|t| t.0) {
            let large = page(&case.view(tab), &Letters, SCREENS[0]);
            assert_eq!(large.parts, 1, "{tab:?} fits on a usual screen");
            let mut view = case.view(tab);
            let small = page(&view, &Letters, SCREENS[4]);
            let mut there = Vec::new();
            for part in 0..small.parts {
                view.part = part;
                there.extend(page(&view, &Letters, SCREENS[4]).page.parts.into_iter().map(|p| p.text));
            }
            for p in &large.page.parts {
                let version = p.text.starts_with("Casper 0") || p.text == "Settings";
                assert!(version || there.contains(&p.text), "{tab:?}: {:?} is gone", p.text);
            }
        }
    }

    /// Letters twice as high: then even a question does not fit.
    struct High;

    impl Measure for High {
        fn size(&self, font: Font, text: &str, width: i32) -> (i32, i32) {
            let (wide, high) = Letters.size(font, text, width);
            (wide, high * 2)
        }
    }

    #[test]
    fn a_yes_is_only_below_the_end_of_its_question() {
        let (case, [.., drive, screen, microphone, memory, learning]) = (Case::new("openai"), overs());
        for (over, no, yes) in [
            (drive, DRIVE_NO, DRIVE_YES),
            (screen, DRIVE_SCREEN_NO, DRIVE_SCREEN_YES),
            (microphone, VOICE_NO, VOICE_YES),
            (memory, MEMORY_NO, MEMORY_YES),
            (learning, LEARN_NO, LEARN_YES),
        ] {
            let mut view = View {
                over: Some(&over),
                ..case.view(Tab::Safety)
            };
            for work in SCREENS {
                assert_eq!(page(&view, &Letters, work).parts, 1, "{over:?} fits on {work:?}");
            }
            let parts = page(&view, &High, SCREENS[4]).parts;
            assert!(parts > 1, "{over:?}");
            for part in 0..parts {
                view.part = part;
                let (ids, last) = (ids(&page(&view, &High, SCREENS[4]).page), part + 1 == parts);
                assert!(ids.contains(&no), "{over:?}: a no is always there");
                assert_eq!(
                    (ids.contains(&yes), ids.contains(&MORE)),
                    (last, !last),
                    "{over:?} {part}"
                );
                assert_eq!(ids.contains(&EARLIER), part > 0, "{over:?} {part}");
            }
        }
        all(&case, |view, pages, name, _| {
            let yes = [DRIVE_YES, DRIVE_SCREEN_YES, VOICE_YES, MEMORY_YES, LEARN_YES];
            let there = pages.iter().any(|p| ids(p).iter().any(|id| yes.contains(id)));
            assert_eq!(there, view.asks().is_some(), "{name}");
        });
    }

    #[test]
    fn what_is_looked_for_is_on_the_part_that_is_shown() {
        let case = Case::new("openai");
        for work in SCREENS {
            for row in 0..keys().len() {
                let view = View {
                    entering: Some(row),
                    find: Some(ENTRY),
                    ..case.view(Tab::Keys)
                };
                let made = page(&view, &Letters, work).page;
                assert!(ids(&made).contains(&ENTRY), "row {row} on {work:?}");
            }
            // And under the models of a company, whichever is picked.
            for p in PROVIDERS.iter().filter(|p| p.key_needed) {
                let mut case = Case::new(p.vendor);
                case.saved.fill(Some(false));
                for row in models::rows(p.vendor, "") {
                    case.form.model = row.id;
                    let view = View {
                        entering: p.key.and_then(models_page::row_of),
                        find: Some(ENTRY),
                        ..case.view(Tab::Model)
                    };
                    let made = page(&view, &Letters, work).page;
                    assert!(ids(&made).contains(&ENTRY), "{} on {work:?}", p.vendor);
                }
            }
            let apps = Over::Apps;
            let last = APP_ROW + case.apps.len() as i32 - 1;
            let view = View {
                over: Some(&apps),
                find: Some(last),
                ..case.view(Tab::Sharing)
            };
            let made = page(&view, &Letters, work);
            assert!(ids(&made.page).contains(&last), "{work:?}");
            assert!(made.parts > 1, "14 apps are more than one part");
        }
    }

    #[test]
    fn a_key_field_is_secret_and_no_other_page_has_one() {
        all(&Case::new("ollama"), |view, pages, name, _| {
            for p in pages.iter().flat_map(|p| &p.parts) {
                let secret = matches!(&p.kind, Kind::Field(f) if f.secret);
                assert_eq!(secret, p.id == ENTRY, "{name}: {p:?}");
                assert!(!secret || view.entering.is_some(), "{name}");
            }
        });
    }

    #[test]
    fn the_foot_says_who_receives_data_with_what_is_in_the_form() {
        let mut case = Case::new("openai");
        let who = case.view(Tab::Model).who();
        assert!(
            who.contains("go to OpenAI") && who.contains("no OpenAI key yet"),
            "{who}"
        );
        case.saved = vec![Some(true); keys().len()];
        assert!(!case.view(Tab::Model).who().contains("no OpenAI key"));
        case.form.model.clear();
        let unknown = case.view(Tab::Model).who();
        assert_eq!(unknown, "Pick a model to see who would receive your screen.");
        let case = Case::new("ollama");
        assert_eq!(case.view(Tab::Model).who(), "Everything stays on this computer.");
    }

    #[test]
    fn the_time_to_answer_stays_between_one_and_ten_seconds() {
        assert_eq!((wait(3, 1), wait(3, -1)), (4, 2));
        assert_eq!((wait(10, 1), wait(1, -1)), (10, 1));
        let mut case = Case::new("");
        for (now, less, more) in [(1, true, false), (5, false, false), (10, false, true)] {
            case.settings.confirm_wait_s = now;
            let made = page(&case.view(Tab::Safety), &Letters, SCREENS[0]).page;
            let off = |id: i32| made.parts.iter().find(|p| p.id == id).unwrap().off;
            assert_eq!((off(WAIT_LESS), off(WAIT_MORE)), (less, more), "{now}");
        }
    }

    #[test]
    fn a_yes_can_be_taken_back_when_a_new_one_cannot_be_given() {
        let mut case = Case::new("");
        let off = |case: &Case, tab, speech: Option<Speech>, id: i32| {
            let view = View {
                speech,
                ..case.view(tab)
            };
            let made = page(&view, &Letters, SCREENS[0]).page;
            made.parts.iter().find(|p| p.id == id).unwrap().off
        };
        case.settings.auto_start_brain = false;
        assert!(off(&case, Tab::Safety, None, DRIVE) && off(&case, Tab::Safety, None, DRIVE_SCREEN));
        case.settings.drive_consent = true;
        assert!(!off(&case, Tab::Safety, None, DRIVE) && !off(&case, Tab::Safety, None, DRIVE_SCREEN));
        // There is no OpenAI key here.
        assert!(off(&case, Tab::Voice, None, VOICE));
        assert!(!off(&case, Tab::Voice, Some(Speech::To("OpenAI".into())), VOICE));
    }

    #[test]
    fn the_memory_page_says_who_gets_it_and_when_nobody_does() {
        let mut case = Case::new("");
        let shown = |case: &Case, sure: Option<Sure>| {
            let view = View {
                sure,
                ..case.view(Tab::Memory)
            };
            page(&view, &Letters, SCREENS[0]).page
        };
        let says = |case: &Case, text: &str| shown(case, None).parts.iter().any(|p| p.text.contains(text));
        let using = |case: &Case| {
            let part = shown(case, None).parts.into_iter().find(|p| p.id == MEMORY).unwrap();
            (part.on, part.off)
        };
        assert_eq!(using(&case), (false, true), "there is no model yet");
        assert!(says(&case, "under Model"));
        case.settings.provider = Some("anthropic:a-model".into());
        assert_eq!(using(&case), (false, false));
        assert!(says(&case, "Off. Nothing from your memory is sent."));
        case.settings.memory.on = true;
        case.settings.memory.agreed = Some(Goes::To("Anthropic".into()));
        assert_eq!(using(&case), (true, false));
        assert!(says(&case, "goes to Anthropic"));
        // Another company was not agreed to.
        case.settings.provider = Some("openai:a-model".into());
        assert_eq!(using(&case), (false, false));
        assert!(says(
            &case,
            "You agreed to this for Anthropic. The model is from OpenAI now"
        ));
        case.settings.provider = Some("anthropic:a-model".into());
        case.settings.auto_start_brain = false;
        assert_eq!(using(&case), (false, true));
        assert!(says(&case, "see General"));
        // Forgetting takes two presses, in two places of the foot.
        let there = |sure| ids(&shown(&case, sure));
        assert!(there(None).contains(&ERASE) && !there(None).contains(&ERASE_SURE));
        let asks = there(Some(Sure::Memory));
        assert!(asks.contains(&ERASE_SURE) && !asks.contains(&ERASE));
        let other = there(Some(Sure::AllKeys));
        assert!(!other.contains(&ERASE_SURE), "another question");
        // And there has to be something.
        case.memory = Memories::default();
        for id in [ERASE, OPEN_FILE, SENT] {
            assert!(!ids(&shown(&case, None)).contains(&id), "{id}");
        }
    }

    #[test]
    fn the_foot_of_the_model_page_says_when_the_memory_stays() {
        let mut case = Case::new("openai");
        let stays = |case: &Case| case.view(Tab::Model).who().contains("Nothing from your memory");
        assert!(!stays(&case));
        case.settings.memory.on = true;
        case.settings.memory.agreed = Some(Goes::To("Anthropic".into()));
        assert!(stays(&case));
        case.settings.memory.agreed = Some(Goes::To("OpenAI".into()));
        assert!(!stays(&case));
    }

    #[test]
    fn an_app_is_left_out_with_a_question_where_the_switch_was() {
        let mut case = Case::new("openai");
        case.settings.memory.leave_out(&case.apps[0].to_uppercase(), true);
        let of = |row| {
            page(
                &View {
                    over: Some(&Over::LeftOut),
                    row,
                    ..case.view(Tab::Memory)
                },
                &Letters,
                SCREENS[0],
            )
            .page
            .parts
        };
        let (parts, asked) = (of(None), of(Some(Row::LeaveOut(1))));
        let get = |parts: &[Part], id: i32| parts.iter().find(|p| p.id == id).cloned();
        assert!(get(&parts, OUT_ROW).unwrap().on && !get(&parts, OUT_ROW + 1).unwrap().on);
        let ([x, _, w, _], [nx, _, nw, _]) = (get(&parts, OUT_ROW + 1).unwrap().at, get(&asked, OUT_NO).unwrap().at);
        assert!(nx <= x && x + w <= nx + nw, "a double click changes nothing");
        assert!(get(&asked, OUT_YES).is_some() && get(&asked, OUT_ROW + 1).is_none());
    }

    #[test]
    fn the_list_has_each_entry_once_with_its_own_buttons() {
        let case = Case::new("openai");
        let of = |group, row| {
            let mut all = Vec::new();
            let mut view = View {
                over: Some(&Over::Entries),
                group,
                row,
                ..case.view(Tab::Memory)
            };
            for part in 0..page(&view, &Letters, SCREENS[0]).parts {
                view.part = part;
                all.extend(page(&view, &Letters, SCREENS[0]).page.parts);
            }
            all
        };
        let parts = of(None, None);
        for (n, e) in case.memory.entries.iter().enumerate() {
            let n = n as i32;
            let times = |id: i32| parts.iter().filter(|p| p.id == id).count();
            assert_eq!(parts.iter().filter(|p| p.text == e.text).count(), 1, "{}", e.text);
            assert_eq!((times(EDIT + n), times(DELETE + n)), (1, 1), "{}", e.text);
            // What is not used can be used again; the rest can be pinned.
            assert_eq!(
                (times(PIN + n), times(USE + n)),
                (e.counts().into(), (!e.counts()).into())
            );
            let button = |id: i32| parts.iter().find(|p| p.id == id).unwrap();
            assert!(button(DELETE + n).text.ends_with(&e.text), "it says what it deletes");
        }
        // One group: only what is in it.
        let some = of(Some(1), None);
        for e in &case.memory.entries {
            let shown = some.iter().any(|p| p.text == e.text);
            assert_eq!(shown, e.class == Class::App, "{}", e.text);
        }
        // A question in the row: what keeps the entry is where Delete was.
        let e = &case.memory.entries[0];
        let asked = of(None, Some(Row::Delete(e.id)));
        let at = |parts: &[Part], id: i32| parts.iter().find(|p| p.id == id).unwrap().at;
        let ([x, _, w, _], [kx, _, kw, _]) = (at(&parts, DELETE), at(&asked, KEEP_ONE));
        assert!(kx <= x && x + w <= kx + kw, "a double click keeps it");
        assert!(!asked.iter().any(|p| p.id == DELETE));
        // What is not used cannot be paused.
        for e in &case.memory.entries {
            let asked = of(None, Some(Row::Delete(e.id)));
            assert_eq!(asked.iter().any(|p| p.id == PAUSE_ONE), e.counts(), "{}", e.text);
        }
    }

    #[test]
    fn a_group_is_forgotten_only_where_it_is_shown_and_after_a_question() {
        let case = Case::new("openai");
        let of = |group, sure| {
            let view = View {
                over: Some(&Over::Entries),
                group,
                sure,
                ..case.view(Tab::Memory)
            };
            let made = foot(&view);
            (made.text, made.buttons.iter().map(|b| b.0).collect::<Vec<_>>())
        };
        assert_eq!(of(None, None).1, [ADD]);
        assert_eq!(of(None, Some(Sure::Group(0))).1, [ADD], "not all of them, from here");
        for (n, (name, _)) in GROUPS.iter().enumerate() {
            let these: Vec<_> = case
                .memory
                .entries
                .iter()
                .filter(|e| memory::group(e.class) == n)
                .collect();
            assert!(!these.is_empty(), "{name}");
            assert_eq!(of(Some(n), None).1, [CLEAR]);
            let other = Some(Sure::Group((n + 1) % GROUPS.len()));
            assert_eq!(of(Some(n), other).1, [CLEAR], "another group was asked about");
            let (text, buttons) = of(Some(n), Some(Sure::Group(n)));
            assert_eq!(buttons, [CLEAR_SURE, CLEAR_NOT]);
            assert_eq!(text.contains("pinned"), these.iter().any(|e| e.pinned), "{text}");
            assert!(these.len() == 1 || text.contains(name), "{text}");
        }
    }

    #[test]
    fn an_entry_says_where_it_is_from_or_why_it_is_not_used() {
        let mut e = remembered().remove(0);
        assert_eq!(about(&e, NOW).1, "From you today \u{b7} not used yet");
        (e.source, e.uses, e.app) = (Source::App, 5, Some("excel".into()));
        let later = NOW + 3 * 24 * 60 * 60;
        assert_eq!(
            about(&e, later).1,
            "Excel \u{b7} learned 3 days ago \u{b7} used 5 times"
        );
        e.pinned = true;
        assert!(about(&e, later).1.starts_with("Pinned \u{b7} excel \u{b7} learned"));
        e.paused = Some("Paused by you.".into());
        assert_eq!(about(&e, later), (Ink::Stopped, "Not used now. Paused by you.".into()));
        e.outside = true;
        assert!(about(&e, later).1.starts_with("Another program"));
    }

    #[test]
    fn a_cut_is_between_rows_and_a_row_too_high_is_still_shown() {
        assert_eq!(split(&[0, 40, 90], 120, 200), [(0, 120)]);
        assert_eq!(split(&[0, 40, 90], 120, 95), [(0, 90), (90, 120)]);
        assert_eq!(split(&[0, 40, 90], 120, 45), [(0, 40), (40, 90), (90, 120)]);
        assert_eq!(split(&[0], 120, 45), [(0, 120)]);
    }

    /// Every range of ids in the settings window. A press is known by its id
    /// alone.
    #[test]
    fn no_id_means_two_things() {
        let one = |id: i32| id..=id;
        let ranges = [
            PAGE..=PAGE + TABS.len() as i32 - 1,
            PROVIDER..=ADDRESS,
            SAVE..=WHO,
            PROVIDER_ROW..=PROVIDER_ROW + PROVIDERS.len() as i32 - 1,
            CHECK..=CHECK + CHECKS.len() as i32 - 1,
            EARLIER..=NOTE,
            MEMORY..=LEFT_OUT,
            one(OUT_YES),
            GROUP..=GROUP + GROUPS.len() as i32,
            OUT_NO..=CLEAR_NOT,
            KEY_SET..=KEY_SET + keys().len() as i32 - 1,
            KEY_DELETE..=KEY_DELETE_LAST,
            ENTRY..=KEY_NOT,
            SCREEN..=WHICH_SCREEN,
            CONFIRM..=WAIT_MORE,
            OPEN_KEY..=TALK_KEY,
            one(VOICE),
            VOICE_YES..=VOICE_NO,
            ENGINE..=ENGINE + ENGINES.len() as i32 - 1,
            LOOK..=LOOK + LOOKS.len() as i32 - 1,
            one(LIGHT),
            SCREEN_ROW..=APP_ROW - 1,
            APP_ROW..=OUT_ROW - 1,
            OUT_ROW..=PIN - 1,
            PIN..=EDIT - 1,
            EDIT..=DELETE - 1,
            DELETE..=USE - 1,
            USE..=USE_LAST,
            MODEL_OTHER..=ASK,
            KEY_HELP..=MODEL_CANCEL,
            MODEL_ROW..=MODEL_ROW + MODEL_ROWS as i32 - 1,
        ];
        for (n, a) in ranges.iter().enumerate() {
            // The message of a press has 16 bits for it.
            assert!(a.start() <= a.end() && *a.start() > 2 && *a.end() <= 0xFFFF, "{a:?}");
            for b in &ranges[n + 1..] {
                assert!(a.end() < b.start() || b.end() < a.start(), "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn a_key_is_deleted_only_after_its_own_question() {
        let mut case = Case::new("openai");
        case.settings.provider = Some("openai:a-model".into());
        let row = |name: &str| keys().iter().position(|(_, key)| *key == name).unwrap();
        let asks = |case: &Case, sure| {
            let made = foot(&View {
                sure,
                ..case.view(Tab::Keys)
            });
            (made.text, made.buttons.iter().map(|b| b.0).collect::<Vec<_>>())
        };
        let (text, buttons) = asks(&case, Some(Sure::Key(row("OPENAI_API_KEY"))));
        assert_eq!(buttons, [KEY_SURE, KEY_NOT]);
        assert!(
            text.contains("Delete the OpenAI key?") && text.contains("OpenAI stops working"),
            "{text}"
        );
        let (text, _) = asks(&case, Some(Sure::Key(row("GEMINI_API_KEY"))));
        assert!(!text.contains("stops working"), "{text}");
        case.settings.decider = CHECKS[2].1.into();
        let (text, _) = asks(&case, Some(Sure::Key(row("GEMINI_API_KEY"))));
        assert!(text.contains("checked only on this computer"), "{text}");
        for other in [None, Some(Sure::Memory), Some(Sure::Group(0)), Some(Sure::AllKeys)] {
            assert!(!asks(&case, other).1.contains(&KEY_SURE), "{other:?}");
        }
    }
}
