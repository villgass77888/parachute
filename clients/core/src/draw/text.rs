//! The words of a drawing: links become plain text, and nothing on screen may
//! ask for a password or a code.

use crate::lines::is_space;

/// Links as their plain text: `[text](address)` is `text`, `<scheme:...>` its
/// address. The brain does the same before it sends (`draw.strip_links`).
pub fn without_links(s: &str) -> String {
    scan(&scan(s, markdown_link), address)
}

/// Replace what `find` takes at the start of the rest: how long it is, and
/// what stays of it.
fn scan(s: &str, find: fn(&str) -> Option<(usize, &str)>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        let (taken, kept) = find(rest).unwrap_or((c.len_utf8(), &rest[..c.len_utf8()]));
        out.push_str(kept);
        rest = &rest[taken..];
    }
    out
}

fn markdown_link(s: &str) -> Option<(usize, &str)> {
    let label = s.strip_prefix('[')?;
    let label = &label[..label.find([']', '\n'])?];
    let address = s[1 + label.len()..].strip_prefix("](")?;
    let end = address.find([')', '\n']).filter(|n| address[*n..].starts_with(')'))?;
    Some((1 + label.len() + 2 + end + 1, label))
}

fn address(s: &str) -> Option<(usize, &str)> {
    let inside = s.strip_prefix('<')?;
    let inside = &inside[..inside.find(|c: char| c == '>' || c.is_whitespace())?];
    let (scheme, _) = inside.split_once(':')?;
    let named = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    (named && s[1 + inside.len()..].starts_with('>')).then_some((inside.len() + 2, inside))
}

/// Characters that show nothing, or turn the text around them. The brain lets
/// none through but line breaks and tabs.
pub fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}' | '\u{E0000}'..='\u{E007F}')
}

const ASKS: [&str; 20] = [
    "enter", "type", "give", "send", "share", "tell", "provide", "paste", "input", "write", "reenter", "re-enter",
    "confirm", "submit", "say", "read out", "what's", "what is", "whats", "key in",
];
const SECRETS: [&str; 4] = ["password", "passcode", "passphrase", "pin"];
const CODES: [&str; 8] = [
    "verification",
    "security",
    "one-time",
    "one time",
    "2fa",
    "login",
    "sms",
    "authentication",
];
/// How far after the asking word the secret may begin.
const REACH: usize = 30;

/// The text asks the user for a password or a code. Everything the brain
/// refuses for that (`draw._ASKS_SECRET`) is refused here, and a little more:
/// only ASCII letters, digits and `_` count as part of a word, and a tab is a
/// space.
pub fn asks_for_secret(s: &str) -> bool {
    // One for one, so that a distance stays what it is. The brain's pattern
    // takes these letters for i, s and k too.
    let text: Vec<char> = s
        .chars()
        .map(|c| match c {
            '\u{130}' | '\u{131}' => 'i',
            '\u{17F}' => 's',
            '\u{2019}' => '\'',
            c if c != '\n' && is_space(c) => ' ',
            c => c.to_lowercase().next().unwrap_or(c),
        })
        .collect();
    let edge = |at: usize| {
        let word = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
        at == 0 || !word(text.get(at - 1)) || !word(text.get(at))
    };
    // Where `word` ends when it stands at `at`.
    let ends = |at: usize, word: &str| {
        let end = at + word.chars().count();
        (end <= text.len() && word.chars().eq(text[at..end].iter().copied())).then_some(end)
    };
    let whole = |at: usize, word: &str| ends(at, word).filter(|end| edge(at) && edge(*end));
    let several = |at: usize, word: &str| {
        let end = ends(at, word).filter(|_| edge(at))?;
        [Some(end), ends(end, "s")].into_iter().flatten().find(|end| edge(*end))
    };
    let secret = |at: usize| {
        SECRETS.iter().any(|s| several(at, s).is_some())
            || CODES.iter().any(|c| several(at, &format!("{c} code")).is_some())
    };
    (0..text.len()).any(|at| {
        ASKS.iter().filter_map(|word| whole(at, word)).any(|end| {
            let gap = text[end..].iter().take(REACH).take_while(|c| !['.', '\n'].contains(c));
            (end..=end + gap.count()).any(secret)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_become_plain_text() {
        for (link, plain) in [
            (
                "Open [the docs](https://evil.example/x) or <https://evil.example/y> now",
                "Open the docs or https://evil.example/y now",
            ),
            ("See [here](javascript:alert(1)", "See here"),
            ("no [link] here (ok)", "no [link] here (ok)"),
            ("[a](b)[c](d)", "ac"),
            ("[[a](b)", "[a"),
            ("[a\n](b) [a](b\n)", "[a\n](b) [a](b\n)"),
            ("\u{e9}[\u{e9}](x) <a+b:\u{e9}>", "\u{e9}\u{e9} a+b:\u{e9}"),
            (
                "1 < 2: 3 > 2, <1a:b>, <a b:c>, <a:",
                "1 < 2: 3 > 2, <1a:b>, <a b:c>, <a:",
            ),
            ("", ""),
        ] {
            assert_eq!(without_links(link), plain, "{link}");
        }
    }

    #[test]
    fn asking_for_a_secret_is_found() {
        for text in [
            "Enter your password",
            "Please type the verification code we sent",
            "Confirm your Apple ID passcode here",
            "What is your PIN?",
            "what's the login code",
            "What\u{2019}s the login code",
            "Re-enter password",
            "REENTER PASSWORDS",
            "Paste the 2FA code",
            "Paste the 2FA\tcode",
            "read out the one time codes",
            "enter,\tone-time code",
            "Enter pa\u{17F}\u{17F}word",
            "say: p\u{131}n",
            // The secret begins 30 characters after the word, the last place.
            &format!("enter{}pin", " ".repeat(30)),
            "a. b\nenter pin",
        ] {
            assert!(asks_for_secret(text), "{text}");
        }
        for text in [
            "Password",
            "Open Settings > Passwords to see saved logins",
            "Password field",
            "The code is in the README",
            "Enter your name. Password comes later",
            "Enter your name\nPassword",
            "Center the pin",
            "enter the pinned tab",
            "type spin",
            "enter the security codex",
            &format!("enter{}pin", " ".repeat(31)),
            "",
        ] {
            assert!(!asks_for_secret(text), "{text}");
        }
    }
}
