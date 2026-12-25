//! Lines that name Parachute's own state: the files that hold the user's yes,
//! what it remembers, the notes a model follows, and the saved keys. Port of
//! `names_own_state` in `freefall/safety/gate.py`. No pattern is used, so
//! there is no engine error to handle.

use crate::deny::marks_re;

pub const OWN_STATE_REASON: &str = "names Parachute's own settings, consent, memory, notes or saved keys";

const ANCHORS: &[&str] = &[
    "%appdata%",
    "%localappdata%",
    "!appdata!",
    "!localappdata!",
    "$env:appdata",
    "$env:localappdata",
    "${env:appdata}",
    "${env:localappdata}",
    "shell:appdata",
    "shell:local appdata",
];
const APPDATA_SUBS: &[&str] = &["roaming", "local", "locallow"];
/// A name that ends in `~` is an 8.3 short name: one digit follows.
const APP_DIRS: &[&str] = &["parachute", "parach~"];
const APP_NAMES: &[&str] = &["memory", "settings.json", "consent.json", "settin~", "consen~"];
const DATA_DIRS: &[&str] = &[".freefall", "freefa~"];
const DATA_NAMES: &[&str] = &["app-notes.json", "client-consent.json", "app-no~", "client~"];
/// The `/` of a credential name is a `\` after folding.
const KEYS: &str = r"ai.parachute.app\";

/// A character a file name goes on with.
fn goes_on(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.~".contains(c)
}

/// `seg`, without the trailing blanks and dots Windows drops, ends in `name`
/// as a whole name.
fn ends(seg: &str, name: &str) -> bool {
    let mut s = seg.trim_end_matches([' ', '.']);
    if name.ends_with('~') {
        match s.strip_suffix(|c: char| c.is_ascii_digit()) {
            Some(rest) => s = rest,
            None => return false,
        }
    }
    s.strip_suffix(name)
        .is_some_and(|before| !before.chars().next_back().is_some_and(goes_on))
}

/// `seg` starts with `name` as a whole name: `memory`, `memory.`, `memory x`
/// and `memory::$DATA`, not `memory.json`.
fn starts(seg: &str, name: &str) -> bool {
    let Some(mut rest) = seg.strip_prefix(name) else {
        return false;
    };
    if name.ends_with('~') {
        match rest.strip_prefix(|c: char| c.is_ascii_digit()) {
            Some(after) => rest = after.strip_prefix(".jso").unwrap_or(after),
            None => return false,
        }
    }
    rest.trim_matches([' ', '.']).is_empty() || !rest.chars().next().is_some_and(goes_on)
}

/// The text names a file, a folder or a saved key that is Parachute's own.
pub fn names_own_state(text: &str) -> bool {
    let folded: String = marks_re()
        .replace_all(text, "")
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | '^' | '`'))
        .map(|c| if c == '/' { '\\' } else { c.to_ascii_lowercase() })
        .collect();
    if folded.contains(KEYS) {
        return true;
    }
    if !folded.contains("parach") && !folded.contains("freefa") {
        return false;
    }
    // A doubled separator and a `.` segment fold away.
    let segs: Vec<&str> = folded
        .split('\\')
        .enumerate()
        .filter(|(i, s)| *i == 0 || !matches!(s.trim_matches(' '), "" | "."))
        .map(|(_, s)| s)
        .collect();
    (1..segs.len()).any(|i| {
        let (prev, seg) = (segs[i - 1], segs[i]);
        let inside =
            |dirs: &[&str], names: &[&str]| dirs.iter().any(|d| ends(prev, d)) && names.iter().any(|n| starts(seg, n));
        // The whole Parachute folder, under AppData.
        let folder = || {
            let p = prev.trim_end_matches([' ', '.']);
            APP_DIRS.iter().any(|d| starts(seg, d))
                && (ANCHORS.iter().any(|a| p.ends_with(a))
                    || (APPDATA_SUBS.contains(&p) && i >= 2 && ends(segs[i - 2], "appdata")))
        };
        inside(APP_DIRS, APP_NAMES) || inside(DATA_DIRS, DATA_NAMES) || folder()
    })
}
