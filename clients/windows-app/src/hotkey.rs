//! Global shortcuts as text ("Ctrl+Alt+Space"), pure. Windows takes the parts
//! in `RegisterHotKey`; `win::app` registers them.

use std::fmt;

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

/// In the order they are written.
const MODIFIERS: [(&str, u32); 4] = [
    ("Ctrl", MOD_CONTROL),
    ("Alt", MOD_ALT),
    ("Shift", MOD_SHIFT),
    ("Win", MOD_WIN),
];

const NAMED: [(&str, u16); 12] = [
    ("Space", 0x20),
    ("PageUp", 0x21),
    ("PageDown", 0x22),
    ("End", 0x23),
    ("Home", 0x24),
    ("Left", 0x25),
    ("Up", 0x26),
    ("Right", 0x27),
    ("Down", 0x28),
    ("Insert", 0x2D),
    ("Delete", 0x2E),
    ("Pause", 0x13),
];

/// Shortcuts Windows or nearly every app needs, so Parachute never takes them.
const RESERVED: [&str; 17] = [
    "Ctrl+Alt+Delete",
    "Alt+F4",
    "Alt+Space",
    "Win+L",
    "Win+D",
    "Win+E",
    "Win+R",
    "Win+Space",
    "Ctrl+A",
    "Ctrl+C",
    "Ctrl+F",
    "Ctrl+P",
    "Ctrl+S",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+Y",
    "Ctrl+Z",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub vk: u16,
}

/// Opens the ask box.
pub const DEFAULT_OPEN: Hotkey = Hotkey {
    modifiers: MOD_CONTROL | MOD_ALT,
    vk: 0x20,
};

/// Held while the user talks.
pub const DEFAULT_TALK: Hotkey = Hotkey {
    modifiers: MOD_CONTROL | MOD_SHIFT,
    vk: 0x20,
};
/// For when the others are taken by Parachute itself.
pub const SPARE_TALK: Hotkey = Hotkey {
    modifiers: MOD_ALT | MOD_SHIFT,
    vk: 0x20,
};

/// The shortcuts as the settings take them. The second may be left out.
pub fn all(open: &str, stop: &str, talk: &str) -> Result<(Hotkey, Option<Hotkey>, Hotkey), String> {
    let wrong = |name: &str, why: String| format!("{name}: {why}.");
    let open = Hotkey::parse(open).map_err(|why| wrong("Open Parachute", why))?;
    let stop = match stop.trim() {
        "" => None,
        stop => Some(Hotkey::parse(stop).map_err(|why| wrong("Stop a task", why))?),
    };
    if stop == Some(open) {
        return Err(wrong("Stop a task", format!("{open} opens Parachute already")));
    }
    let talk = Hotkey::parse(talk).map_err(|why| wrong("Hold to talk", why))?;
    if talk == open || stop == Some(talk) {
        return Err(wrong("Hold to talk", format!("{talk} does something else already")));
    }
    Ok((open, stop, talk))
}

impl Hotkey {
    /// Read "Ctrl+Alt+Space", in any case. The error says what to change.
    pub fn parse(text: &str) -> Result<Hotkey, String> {
        let hotkey = Self::read(text)?;
        if hotkey.modifiers & !MOD_SHIFT == 0 {
            return Err("a shortcut needs Ctrl, Alt or Win, so it cannot be typed by accident".into());
        }
        if RESERVED.iter().any(|r| Self::read(r) == Ok(hotkey)) {
            return Err(format!("{hotkey} is used by Windows or by most apps; pick another one"));
        }
        Ok(hotkey)
    }

    fn read(text: &str) -> Result<Hotkey, String> {
        let mut modifiers = 0;
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            if let Some((_, bit)) = MODIFIERS.iter().find(|(name, _)| name.eq_ignore_ascii_case(part)) {
                if modifiers & bit != 0 {
                    return Err(format!("{part} is there twice"));
                }
                modifiers |= bit;
            } else if part.eq_ignore_ascii_case("esc") || part.eq_ignore_ascii_case("escape") {
                return Err("Esc is the stop key and cannot be part of a shortcut".into());
            } else if key.is_some() {
                return Err("a shortcut has one key besides Ctrl, Alt, Shift and Win".into());
            } else {
                key = Some(vk(part).ok_or_else(|| format!("unknown key {part:?}"))?);
            }
        }
        let vk = key.ok_or("a shortcut needs a key besides Ctrl, Alt, Shift and Win")?;
        Ok(Hotkey { modifiers, vk })
    }
}

fn vk(name: &str) -> Option<u16> {
    if let Some((_, vk)) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
        return Some(*vk);
    }
    if let [c] = name.as_bytes() {
        return c.is_ascii_alphanumeric().then(|| c.to_ascii_uppercase() as u16);
    }
    let number: u16 = name.strip_prefix(['F', 'f'])?.parse().ok()?;
    (1..=24).contains(&number).then(|| 0x6F + number)
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (name, bit) in MODIFIERS {
            if self.modifiers & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        if let Some((name, _)) = NAMED.iter().find(|(_, vk)| *vk == self.vk) {
            return f.write_str(name);
        }
        match self.vk {
            0x70..=0x87 => write!(f, "F{}", self.vk - 0x6F),
            vk => write!(f, "{}", char::from(vk as u8)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_reads_back_as_it_was_written() {
        for text in [
            "Ctrl+Alt+Space",
            "Ctrl+Shift+F12",
            "Shift+Win+7",
            "Alt+Q",
            "Ctrl+Alt+Shift+Win+PageDown",
        ] {
            let h = Hotkey::parse(text).unwrap();
            assert_eq!(h.to_string(), text);
            assert_eq!(Hotkey::parse(&text.to_lowercase()), Ok(h), "case does not matter");
        }
        assert_eq!(
            Hotkey::parse(" alt + ctrl + space "),
            Ok(DEFAULT_OPEN),
            "nor order and spaces"
        );
        assert_eq!(DEFAULT_OPEN.to_string(), "Ctrl+Alt+Space");
        assert_eq!(Hotkey::parse("Ctrl+F1").unwrap().vk, 0x70);
        assert_eq!(Hotkey::parse("Ctrl+F24").unwrap().vk, 0x87);
    }

    #[test]
    fn esc_a_bare_key_and_typing_keys_are_refused() {
        for (text, why) in [
            ("Esc", "stop key"),
            ("Ctrl+Escape", "stop key"),
            ("Space", "needs Ctrl, Alt or Win"),
            ("F5", "needs Ctrl, Alt or Win"),
            ("Shift+A", "needs Ctrl, Alt or Win"),
            ("Ctrl+Alt", "needs a key"),
            ("Ctrl+A+B", "one key"),
            ("Ctrl+Ctrl+Q", "twice"),
            ("Ctrl+F25", "unknown key"),
            ("Ctrl+ä", "unknown key"),
            ("Ctrl+", "unknown key"),
            ("", "unknown key"),
        ] {
            let e = Hotkey::parse(text).unwrap_err();
            assert!(e.contains(why), "{text}: {e}");
        }
    }

    #[test]
    fn the_shortcuts_are_read_together() {
        let stop = Hotkey::parse("Ctrl+Alt+S").unwrap();
        let talk = "ctrl+shift+space";
        assert_eq!(all("ctrl+alt+space", " ", talk), Ok((DEFAULT_OPEN, None, DEFAULT_TALK)));
        assert_eq!(
            all("Ctrl+Alt+Space", "ctrl+alt+s", talk),
            Ok((DEFAULT_OPEN, Some(stop), DEFAULT_TALK))
        );
        for taken in ["alt+ctrl+space", "Ctrl+Alt+S", ""] {
            let e = all("Ctrl+Alt+Space", "ctrl+alt+s", taken).unwrap_err();
            assert!(e.contains("Hold to talk"), "{e}");
        }
        for (open, stop, why) in [
            ("", "", "Open Parachute"),
            ("Ctrl+Alt+Space", "Esc", "Stop a task: Esc is the stop key"),
            ("Ctrl+Alt+Space", "alt+ctrl+space", "opens Parachute already"),
        ] {
            let e = all(open, stop, talk).unwrap_err();
            assert!(e.contains(why), "{e}");
        }
    }

    #[test]
    fn shortcuts_everyone_needs_are_refused_in_any_order() {
        for text in RESERVED {
            assert!(Hotkey::parse(text).unwrap_err().contains("pick another"), "{text}");
        }
        assert!(Hotkey::parse("alt+ctrl+delete").is_err());
        assert!(Hotkey::parse("Ctrl+Shift+C").is_ok(), "only the exact combination");
    }
}
