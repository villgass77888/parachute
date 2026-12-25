//! What is never remembered: passwords, keys, card and other private numbers.
//! It would rather refuse too much. It runs when something is remembered,
//! when the file is read, and on what is about to be sent.

/// Words that speak of a secret.
const WORDS: &[&str] = &[
    "pin",
    "pins",
    "otp",
    "cvv",
    "cvc",
    "ssn",
    "pwd",
    "secret",
    "secrets",
    "token",
    "tokens",
    "passport",
    "credential",
    "credentials",
    "iban",
    "aadhaar",
    "pan",
];
/// The same, wherever they stand, also inside another word.
const PARTS: &[&str] = &[
    "password",
    "passcode",
    "passphrase",
    "passwd",
    "apikey",
    "privatekey",
    "seedphrase",
];
/// Words that do it together.
const PAIRS: &[(&str, &str)] = &[
    ("api", "key"),
    ("access", "key"),
    ("private", "key"),
    ("secret", "key"),
    ("recovery", "key"),
    ("recovery", "code"),
    ("security", "code"),
    ("verification", "code"),
    ("login", "code"),
    ("seed", "phrase"),
    ("card", "number"),
    ("account", "number"),
    ("licence", "number"),
    ("license", "number"),
    ("social", "security"),
];
/// How keys of known services begin.
const KEYS: &[&str] = &[
    "sk-",
    "sk_",
    "pk_",
    "xox",
    "AIza",
    "vck_",
    "eyJ",
    "ghp_",
    "gho_",
    "ghs_",
    "github_pat_",
    "AKIA",
];
/// So many letters and digits together are no word.
const LONG: usize = 20;
/// So many digits together are no year and no amount.
const DIGITS: usize = 9;

pub fn secret(text: &str) -> bool {
    speaks_of_one(text) || known_key(text) || long_mix(text) || digits(text)
}

fn speaks_of_one(text: &str) -> bool {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let folded: String = words.concat();
    let singular = |w: &str| w.strip_suffix('s').unwrap_or(w).to_string();
    let pair = |w: &[&str]| PAIRS.iter().any(|(a, b)| w[0] == *a && singular(w[1]) == *b);
    PARTS.iter().any(|p| folded.contains(p)) || words.iter().any(|w| WORDS.contains(w)) || words.windows(2).any(pair)
}

fn known_key(text: &str) -> bool {
    KEYS.iter().any(|key| {
        text.match_indices(key).any(|(at, _)| {
            let starts = !text[..at].ends_with(|c: char| c.is_alphanumeric());
            let rest = text[at + key.len()..].chars();
            starts
                && rest
                    .take_while(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
                    .count()
                    >= 4
        })
    })
}

fn long_mix(text: &str) -> bool {
    let part = |c: char| !(c.is_alphanumeric() || "-_+/=.".contains(c));
    text.split(part).any(|run| {
        let count = |is: fn(char) -> bool| run.chars().filter(|c| is(*c)).count();
        run.chars().count() >= LONG && count(char::is_alphabetic) > 0 && count(char::is_numeric) > 0
    })
}

/// Also written in groups, as card and telephone numbers often are.
fn digits(text: &str) -> bool {
    let mut run = 0;
    for c in text.chars() {
        match c {
            _ if c.is_numeric() => run += 1,
            ' ' | '-' | '.' => {}
            _ => run = 0,
        }
        if run >= DIGITS {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_seen() {
        // Made here, from pieces: no key is written in this file.
        let made = |start: &str| format!("use {start}{}", "aB3dE".repeat(2));
        for key in KEYS {
            assert!(secret(&made(key)), "{key}");
        }
        let card = ["4111", "1111", "1111", "1111"];
        for text in [
            "my password is hunter".to_string(),
            "MyPassWord1".into(),
            "the pass word: hunter".into(),
            "my PIN is 1234".into(),
            "the wifi API keys".into(),
            "api-key abc".into(),
            "my card number".into(),
            format!("it is {}", card.concat()),
            format!("it is {}", card.join(" ")),
            format!("it is {}", card.join("-")),
            "call 9876543210".into(),
            "call 98765 43210".into(),
            "it is 123 - 45 - 6789".into(),
            "a1b2c3d4e5f6g7h8i9j0k1l2".into(),
            "Ab3/".repeat(6),
            "\u{ff11}".repeat(9),
        ] {
            assert!(secret(&text), "{text}");
        }
    }

    #[test]
    fn ordinary_sentences_are_not() {
        for text in [
            "call me boss",
            "I prefer dark mode",
            "always use Edge",
            "open the 2026 budget and add 1,250.00 for March",
            "open the task-list and the desk-plan",
            "the meeting on 2026-12-25 at 17 30",
            "In excel: ctrl+shift+l (worked 3 times)",
            "spin the pinned tab to the front",
            "internationalisation-and-localisation",
            "",
        ] {
            assert!(!secret(text), "{text}");
        }
    }
}
