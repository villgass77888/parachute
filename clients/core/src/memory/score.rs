//! Which entries are worth keeping and sending, and which are the same.

use super::entry::{Class, Entry, Source};

/// In seconds.
pub const DAY: u64 = 86_400;
/// So many failures, and more than successes, pause an entry.
const TOO_MANY: u32 = 3;
/// Of a hundred words, so many are the same in one that was said before.
const SAME: usize = 80;

impl Entry {
    pub fn score(&self, now: u64) -> f64 {
        let days = now.saturating_sub(self.last_used) as f64 / DAY as f64;
        let pinned = if self.pinned { 2.0 } else { 0.0 };
        self.class.weight() + pinned + f64::from(self.wins.min(10)) / 5.0 - f64::from(self.losses) / 2.0 - days / 30.0
    }

    pub(super) fn demote(&mut self) {
        // What the user said about themselves is not wrong because a task was
        // stopped.
        let stated = matches!(self.class, Class::About | Class::Preference);
        let fails = self.losses >= TOO_MANY && self.losses > self.wins;
        if fails && !stated && self.source == Source::App && self.paused.is_none() {
            let (losses, uses) = (self.losses, self.wins.saturating_add(self.losses));
            self.paused = Some(format!(
                "{losses} of {uses} requests it was sent with did not end well."
            ));
        }
    }
}

pub(super) fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let words = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    words.map(str::to_string).collect()
}

/// The same for texts that differ only in case, spaces and marks.
pub(super) fn key(text: &str) -> String {
    words(text).join(" ")
}

/// Nearly the same words. A number or a single letter that differs is
/// another thing: F2 is not F3, and invoice 7 is not invoice 8.
pub(super) fn near(a: &str, b: &str) -> bool {
    let (mut only_a, mut only_b) = (words(a), words(b));
    let most = only_a.len().max(only_b.len());
    only_a.retain(|w| {
        let at = only_b.iter().position(|l| l == w);
        at.map(|at| only_b.swap_remove(at)).is_none()
    });
    let shared = most - only_a.len().max(only_b.len());
    let exact = |w: &String| w.chars().count() == 1 || w.chars().any(char::is_numeric);
    shared * 100 >= most * SAME && most > 0 && !only_a.iter().chain(&only_b).any(exact)
}

#[cfg(test)]
mod tests {
    use super::super::Memory;
    use super::super::tests::{NOW, new};
    use super::*;

    #[test]
    fn the_score_goes_up_with_success_and_down_with_time() {
        let mut m = Memory::default();
        m.add(new(Class::Shortcut, Some("excel"), "ctrl+h"), NOW).unwrap();
        let mut e = m.entries()[0].clone();
        assert_eq!(e.score(NOW), 2.0);
        assert_eq!(e.score(NOW + 30 * DAY), 1.0);
        assert_eq!(e.score(NOW - 5), 2.0, "a clock that was set back");
        (e.wins, e.pinned) = (50, true);
        assert_eq!(e.score(NOW), 6.0);
        e.losses = 4;
        assert_eq!(e.score(NOW), 4.0);
    }

    #[test]
    fn four_of_five_words_are_nearly_the_same() {
        assert!(near("open the big red box", "Open, the big red bag"));
        assert!(!near("open the red box", "open the red bag"));
        assert!(!near("go go go go go", "go to the big box"), "each word counts once");
        assert!(!near("", ""));
        // More of the same words, but one that matters.
        assert!(!near(
            "F2 changes the date of an entry",
            "F3 changes the date of an entry"
        ));
        assert!(!near("pay invoice 7 to the bakery", "pay invoice 8 to the bakery"));
        assert!(!near("press ctrl and h to find it", "press ctrl and g to find it"));
    }
}
