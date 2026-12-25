//! One thing Parachute remembers.

use serde::{Deserialize, Serialize};

/// In characters.
pub const LONGEST: usize = 200;
const LONGEST_APP: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    /// About the user.
    About,
    Preference,
    /// About one app, in the user's words.
    App,
    /// Keys that worked in an app.
    Shortcut,
    /// A request, and how it ended.
    Task,
    /// Something that failed, or that the user corrected.
    Lesson,
}

impl Class {
    pub const ALL: [Class; 6] = [
        Class::About,
        Class::Preference,
        Class::App,
        Class::Shortcut,
        Class::Task,
        Class::Lesson,
    ];

    pub fn limit(self) -> usize {
        match self {
            Class::About => 24,
            Class::Preference => 48,
            Class::App | Class::Task => 60,
            Class::Shortcut => 80,
            Class::Lesson => 40,
        }
    }

    /// Forgotten after so many days without use. None: never.
    pub fn days(self) -> Option<u32> {
        match self {
            Class::About | Class::Preference => None,
            Class::App => Some(180),
            Class::Shortcut => Some(120),
            Class::Task => Some(90),
            Class::Lesson => Some(60),
        }
    }

    pub(super) fn weight(self) -> f64 {
        match self {
            Class::About | Class::Preference => 3.0,
            Class::Lesson => 2.5,
            Class::App | Class::Shortcut => 2.0,
            Class::Task => 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Typed on the Memory page.
    User,
    /// Learned from a request.
    App,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Stopped,
    Failed,
}

/// Something to remember.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct New {
    pub class: Class,
    pub app: Option<String>,
    pub text: String,
    pub source: Source,
}

/// The fields are in the order the file has them. Times are seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub class: Class,
    pub app: Option<String>,
    pub text: String,
    pub source: Source,
    pub pinned: bool,
    /// Not used, and why.
    pub paused: Option<String>,
    /// How often the user said it, or it happened.
    pub runs: u32,
    /// Sent with a request, and how those ended.
    pub uses: u32,
    pub wins: u32,
    pub losses: u32,
    pub created: u64,
    pub last_used: u64,
    /// Of a request.
    pub result: Option<Outcome>,
    pub steps: u32,
    pub seconds: u32,
    /// Added or changed by something else than Parachute: not used until the
    /// user approves it.
    #[serde(skip)]
    pub outside: bool,
}

impl Entry {
    /// It may be sent with a request.
    pub fn counts(&self) -> bool {
        !self.outside && self.paused.is_none()
    }
}

/// One line of at most [`LONGEST`] characters, without the marks that the
/// brain puts around memory.
pub fn clean(text: &str) -> String {
    // Nothing that is not seen, or that turns the writing around.
    let hidden = |c: char| matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{AD}');
    let mut text: String = text
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() || c.is_whitespace() { ' ' } else { c })
        .collect();
    while text.contains("<<<") || text.contains(">>>") {
        text = text.replace("<<<", " ").replace(">>>", " ");
    }
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(LONGEST).collect();
    cut.trim_end().into()
}

/// A program's name as it is kept: no path, no ".exe", only plain characters.
pub fn app_name(name: &str) -> String {
    let name = name.rsplit(['\\', '/']).next().unwrap_or_default().trim();
    let bare = match name.len().checked_sub(4).and_then(|at| name.split_at_checked(at)) {
        Some((bare, end)) if end.eq_ignore_ascii_case(".exe") => bare,
        _ => name,
    };
    let plain = |c: &char| c.is_alphanumeric() || " .-_".contains(*c);
    let kept: String = bare.chars().filter(plain).take(LONGEST_APP).collect();
    kept.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_one_short_line() {
        assert_eq!(clean(" a\tb\r\n\r\nc\u{7}d\u{200B}\u{202E}e "), "a b c de");
        assert_eq!(clean("<<<<x>>>>>"), "<x >>");
        assert_eq!(clean(&"\u{e9}".repeat(500)).chars().count(), LONGEST);
        // Taking marks out does not make new ones.
        assert!(!clean("<<\u{200B}<END").contains("<<<"));
    }

    #[test]
    fn an_app_is_only_its_name() {
        assert_eq!(app_name("C:\\Program Files\\Tally\\Tally.EXE"), "tally");
        assert_eq!(app_name("Visual Studio Code"), "visual studio code");
        assert_eq!(app_name("x\n<<<y>>>: \"z\""), "xy z");
        assert_eq!(app_name("\u{e9}exe"), "\u{e9}exe");
        assert_eq!((app_name(".exe"), app_name("")), (String::new(), String::new()));
    }
}
