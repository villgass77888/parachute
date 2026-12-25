//! What a request says about the user: "remember that I use Edge".

use super::entry::Class;

/// These are not part of what is remembered.
const REMEMBER: &[&str] = &[
    "please remember that ",
    "please remember ",
    "remember that ",
    "remember: ",
    "remember ",
];
/// Such a sentence is about the user, or what they like. The Mac app's list
/// (`app/Sources/FreefallCore/Memory.swift`), and two more.
const OPENERS: &[(&str, Class)] = &[
    ("call me ", Class::About),
    ("my name is ", Class::About),
    ("i work ", Class::About),
    ("i use ", Class::Preference),
    ("i prefer ", Class::Preference),
    ("i like ", Class::Preference),
    ("i always ", Class::Preference),
    ("i never ", Class::Preference),
    ("always ", Class::Preference),
    ("never ", Class::Preference),
    ("from now on ", Class::Preference),
    ("from now on, ", Class::Preference),
];

/// `text` without `start`, in whatever case it is written.
fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (head, rest) = text.split_at_checked(start.len())?;
    head.eq_ignore_ascii_case(start).then_some(rest)
}

/// What `request` states, if it does. `app`: the one app it was made in.
pub fn stated(request: &str, app: Option<&str>) -> Option<(Class, String)> {
    let request = request.trim();
    if after(request, "never mind").is_some() {
        return None;
    }
    let told = REMEMBER.iter().find_map(|start| after(request, start)).map(str::trim);
    let what = told.unwrap_or(request);
    let class = OPENERS.iter().find(|(start, _)| after(what, start).is_some());
    let class = match (class, told, app) {
        (Some((_, class)), ..) => *class,
        // "Remember that F2 changes the date", said in one app.
        (None, Some(_), Some(_)) => Class::App,
        (None, Some(_), None) => Class::About,
        (None, None, _) => return None,
    };
    (!what.is_empty()).then(|| (class, what.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sentence_about_the_user_is_told_from_a_request() {
        let of = |text: &str, app| stated(text, app);
        for (text, app, class, kept) in [
            ("Call me boss", None, Class::About, "Call me boss"),
            (
                "remember that I use Edge",
                Some("excel"),
                Class::Preference,
                "I use Edge",
            ),
            (
                " Remember that my office is in Pune ",
                None,
                Class::About,
                "my office is in Pune",
            ),
            (
                "REMEMBER: F2 changes the date",
                Some("tally"),
                Class::App,
                "F2 changes the date",
            ),
            (
                "From now on, answer in Hindi",
                None,
                Class::Preference,
                "From now on, answer in Hindi",
            ),
        ] {
            assert_eq!(of(text, app), Some((class, kept.into())), "{text}");
        }
        for request in [
            "open the budget",
            "never mind",
            "remember",
            "remember ",
            "callme maybe",
            "write: always use Edge",
            "",
            "\u{915}\u{949}\u{932} \u{915}\u{930}\u{94b}",
        ] {
            assert_eq!(of(request, Some("excel")), None, "{request}");
        }
    }
}
