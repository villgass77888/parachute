//! The small part of the memory that goes with a request.

use std::collections::HashSet;

use super::entry::{Class, Entry};
use super::score::words;
use super::{Memory, filter};

/// In characters; the brain takes 2,000.
pub const LONGEST: usize = 1_500;
/// Of these, for what the user is and likes.
const ABOUT: usize = 500;

/// Words that say nothing about what a request is for.
const COMMON: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "do", "for", "from", "i", "in", "is", "it", "me", "my",
    "of", "on", "or", "please", "that", "the", "then", "this", "to", "up", "was", "with", "you", "your",
];

/// In the order they are sent.
const GROUPS: [(Class, &str); 6] = [
    (Class::About, "About the user:"),
    (Class::Preference, "Stated preferences:"),
    (Class::App, "This app:"),
    (Class::Shortcut, "Shortcuts that worked:"),
    (Class::Lesson, "Lessons:"),
    (Class::Task, "Recent tasks (newest first):"),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chosen {
    /// What is sent; empty when nothing fits.
    pub text: String,
    /// The entries in it.
    pub ids: Vec<u64>,
}

impl Memory {
    /// For `request`, in a session that shares only `bound`, or the screen.
    pub fn select(&self, request: &str, bound: Option<&str>, now: u64) -> Chosen {
        let asked: HashSet<String> = words(request)
            .into_iter()
            .filter(|w| !COMMON.contains(&w.as_str()))
            .collect();
        let bound = bound.map(super::entry::app_name);
        // The name of an app that is not shared never leaves this computer,
        // unless the user names it.
        let fits = |e: &&Entry| match (&e.app, &bound) {
            (None, _) => true,
            (Some(app), Some(bound)) => app == bound,
            (Some(app), None) => {
                let name = words(app);
                !name.is_empty() && name.iter().all(|w| asked.contains(w))
            }
        };
        let mut ranked: Vec<(u8, f64, &Entry)> = Vec::new();
        for e in self.entries().iter().filter(|e| e.counts()).filter(fits) {
            let shared = words(&e.text).iter().filter(|w| asked.contains(*w)).count() as f64;
            let score = e.score(now);
            let rank = match e.class {
                Class::About | Class::Preference => (0, score),
                // A request made before helps only when it is like this one.
                Class::Task if shared == 0.0 => continue,
                _ if e.app.is_some() && bound.is_some() => (1, score + shared),
                _ if shared > 0.0 || e.app.is_some() => (2, shared.max(1.0) * score),
                _ => continue,
            };
            ranked.push((rank.0, rank.1, e));
        }
        ranked.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));

        let mut chosen: Vec<&Entry> = Vec::new();
        let (mut length, mut about) = (0, 0);
        for (step, _, e) in ranked {
            let heading = |c: Class| GROUPS.iter().find(|g| g.0 == c).map_or(0, |g| g.1.chars().count() + 1);
            let first = !chosen.iter().any(|c| c.class == e.class);
            let more = e.text.chars().count() + 1 + if first { heading(e.class) } else { 0 };
            if length + more > LONGEST || (step == 0 && about + more > ABOUT) || filter::secret(&e.text) {
                continue;
            }
            length += more;
            if step == 0 {
                about += more;
            }
            chosen.push(e);
        }
        write(chosen)
    }
}

fn write(mut chosen: Vec<&Entry>) -> Chosen {
    let mut lines: Vec<&str> = Vec::new();
    let mut ids = Vec::new();
    // For the tasks; the others keep their order.
    chosen.sort_by_key(|e| (e.class == Class::Task).then_some(std::cmp::Reverse(e.last_used)));
    for (class, heading) in GROUPS {
        let of: Vec<&&Entry> = chosen.iter().filter(|e| e.class == class).collect();
        if !of.is_empty() {
            lines.push(heading);
            lines.extend(of.iter().map(|e| e.text.as_str()));
            ids.extend(of.iter().map(|e| e.id));
        }
    }
    let text = lines.join("\n");
    // Whatever two harmless lines may be together.
    match filter::secret(&text) {
        true => Chosen::default(),
        false => Chosen { text, ids },
    }
}

#[cfg(test)]
mod tests {
    use super::super::New;
    use super::super::tests::{NOW, new};
    use super::*;

    fn memory(all: &[(Class, Option<&str>, &str)]) -> Memory {
        let mut m = Memory::default();
        for (n, (class, app, text)) in all.iter().enumerate() {
            m.add(new(*class, *app, text), NOW + n as u64).unwrap();
        }
        m
    }

    fn some() -> Memory {
        memory(&[
            (Class::Task, None, "open the march budget"),
            (Class::Task, None, "send the budget to the team"),
            (Class::Task, None, "play some music"),
            (
                Class::Lesson,
                None,
                "After \"open it\" the user said: \"no, the budget\"",
            ),
            (Class::Shortcut, Some("excel.exe"), "In excel: ctrl+h (worked 3 times)"),
            (Class::Shortcut, Some("notepad"), "In notepad: ctrl+g (worked 2 times)"),
            (Class::About, None, "call me boss"),
            (Class::Preference, None, "I prefer dark mode"),
        ])
    }

    #[test]
    fn a_request_gets_its_part_under_fixed_headings() {
        let got = some().select("Open the budget for April", Some("EXCEL.EXE"), NOW + 100);
        assert_eq!(
            got.text,
            "About the user:\ncall me boss\nStated preferences:\nI prefer dark mode\nShortcuts that worked:\nIn \
             excel: ctrl+h (worked 3 times)\nLessons:\nAfter \"open it\" the user said: \"no, the budget\"\nRecent \
             tasks (newest first):\nsend the budget to the team\nopen the march budget"
        );
        assert_eq!(got.ids, [7, 8, 5, 4, 2, 1]);
        assert_eq!(Memory::default().select("open it", None, NOW), Chosen::default());
    }

    #[test]
    fn another_apps_name_stays_here_unless_the_user_names_it() {
        let m = some();
        let of = |request: &str, app| m.select(request, app, NOW).text;
        assert!(!of("open the budget", None).contains("excel"));
        assert!(of("open the budget in Excel", None).contains("ctrl+h"));
        assert!(!of("copy it from excel", Some("notepad")).contains("excel"));
    }

    #[test]
    fn paused_and_changed_entries_and_secrets_are_never_sent() {
        let mut m = memory(&[(Class::About, None, "call me boss")]);
        m.pause(1, true).unwrap();
        assert_eq!(m.select("hi", None, NOW).text, "");
        m.pause(1, false).unwrap();
        m.entries[0].outside = true;
        assert_eq!(m.select("hi", None, NOW).text, "");
        m.approve(1).unwrap();
        assert_ne!(m.select("hi", None, NOW).text, "");
        // However it got there.
        m.entries[0].text = "my password is hunter".into();
        assert_eq!(m.select("hi", None, NOW), Chosen::default());
    }

    #[test]
    fn a_full_memory_is_quick_and_short() {
        let mut m = Memory::default();
        for class in Class::ALL {
            for n in 0..class.limit() {
                let text = format!("budget {n}a {n}b {n}c {}", "word ".repeat(30));
                let app = (class == Class::Shortcut).then(|| "excel".to_string());
                let new = New {
                    app,
                    ..new(class, None, &text)
                };
                m.add(new, NOW).unwrap();
            }
        }
        let quickest = (0..5)
            .map(|_| {
                let start = std::time::Instant::now();
                let got = m.select("open the budget word", Some("excel"), NOW);
                let took = start.elapsed();
                let length = got.text.chars().count();
                assert!(length <= LONGEST && length > 1_000, "{length}");
                assert!(got.text.contains("Shortcuts"), "{}", got.text);
                took
            })
            .min()
            .unwrap();
        // The quickest of five: other tests run beside it. A build without
        // optimisation is slower than what users get.
        let most = if cfg!(debug_assertions) { 40 } else { 5 };
        assert!(quickest.as_millis() < most, "{quickest:?}");
    }
}
