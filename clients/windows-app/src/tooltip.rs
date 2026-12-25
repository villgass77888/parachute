//! The tray tooltip, pure. Windows shows 127 UTF-16 units and cuts the rest.

/// `NOTIFYICONDATAW::szTip` without its closing zero.
pub const MAX_UNITS: usize = 127;

/// `text` in at most `max` UTF-16 units: whole when it fits, else cut after a
/// word where one ends in the last third, with "…".
pub fn shorten(text: &str, max: usize) -> String {
    if text.encode_utf16().count() <= max {
        return text.to_string();
    }
    let mut units = 0;
    let mut end = 0;
    for (at, c) in text.char_indices() {
        units += c.len_utf16();
        if units >= max {
            break;
        }
        end = at + c.len_utf8();
    }
    let mut cut = &text[..end];
    if let Some(space) = cut.rfind(char::is_whitespace)
        && space * 3 >= cut.len() * 2
    {
        cut = &cut[..space];
    }
    if max == 0 {
        return String::new();
    }
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> usize {
        s.encode_utf16().count()
    }

    #[test]
    fn a_text_that_fits_stays_whole() {
        let full = "x".repeat(MAX_UNITS);
        assert_eq!(shorten(&full, MAX_UNITS), full);
        assert_eq!(shorten("", MAX_UNITS), "");
    }

    #[test]
    fn a_long_text_is_cut_after_a_word_and_always_fits() {
        assert_eq!(shorten("Sharing the screen with Example", 24), "Sharing the screen…");
        // No word end near the cut: inside the word.
        assert_eq!(shorten("a bbbbbbbbbbbbbbbb", 10), "a bbbbbbb…");
        // Two-unit characters are never split.
        let parachutes = "🪂".repeat(100);
        for max in 0..140 {
            let s = shorten(&parachutes, max);
            assert!(units(&s) <= max, "{max}: {}", units(&s));
            assert!(!s.contains('\u{FFFD}'));
        }
        for max in 0..60 {
            assert!(units(&shorten("Dry-run. Nothing is clicked or typed. Esc twice stops.", max)) <= max);
        }
    }
}
