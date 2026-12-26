//! The brain's own output, kept in `%LOCALAPPDATA%\Parachute\logs\brain.log`
//! with three older files. Key values and the owner token never get there.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::secrets::{Secret, SecretStore};

/// A file this long becomes `brain.1.log`.
const MAX_BYTES: u64 = 1 << 20;
const OLDER: u32 = 3;
/// Shorter than any key; replacing less would eat ordinary words.
const SHORTEST: usize = 4;

/// `text` without any of `secrets`. The longest goes first, so that a key that
/// starts with a shorter one never leaves its end behind.
pub fn scrub(mut text: String, secrets: &[&str]) -> String {
    let mut secrets: Vec<&str> = secrets.iter().copied().filter(|s| s.len() >= SHORTEST).collect();
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    for secret in secrets {
        if text.contains(secret) {
            text = text.replace(secret, "[redacted]");
        }
    }
    text
}

/// `words` of the brain for the screen, without any key that is saved here.
/// When a key cannot be read it cannot be looked for: nothing is shown.
pub fn without_keys(words: String, keys: &impl SecretStore) -> String {
    let all = keys.names().and_then(|names| {
        let read = names.iter().map(|name| keys.read(name));
        read.filter_map(Result::transpose)
            .collect::<Result<Vec<Secret>, String>>()
    });
    match all {
        Ok(all) => scrub(words, &all.iter().map(Secret::expose).collect::<Vec<_>>()),
        Err(_) => "Something went wrong. The log of Parachute's brain says more.".into(),
    }
}

pub struct Log {
    folder: PathBuf,
    file: Option<File>,
    size: u64,
}

impl Log {
    pub fn new(folder: PathBuf) -> Log {
        Log {
            folder,
            file: None,
            size: 0,
        }
    }

    fn path(folder: &Path, age: u32) -> PathBuf {
        match age {
            0 => folder.join("brain.log"),
            n => folder.join(format!("brain.{n}.log")),
        }
    }

    /// Add a line. A disk that cannot take it never stops the brain.
    pub fn line(&mut self, text: &str) {
        if self.file.is_none() && fs::create_dir_all(&self.folder).is_ok() {
            self.open();
        }
        if self.size >= MAX_BYTES {
            self.file = None;
            for age in (0..OLDER).rev() {
                let _ = fs::rename(Self::path(&self.folder, age), Self::path(&self.folder, age + 1));
            }
            self.open();
        }
        if let Some(file) = &mut self.file
            && writeln!(file, "{text}").is_ok()
        {
            self.size += text.len() as u64 + 1;
        }
    }

    fn open(&mut self) {
        let path = Self::path(&self.folder, 0);
        self.file = OpenOptions::new().create(true).append(true).open(path).ok();
        self.size = self
            .file
            .as_ref()
            .and_then(|f| f.metadata().ok())
            .map_or(0, |m| m.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;

    #[test]
    fn no_secret_stays_and_the_longest_goes_first() {
        let (short, long) = (["made", "up"].join("-"), ["made", "up", "longer"].join("-"));
        let line = format!("401 for {long} and {short}, abc");
        let clean = scrub(line, &[&short, &long, "abc", ""]);
        assert_eq!(clean, "401 for [redacted] and [redacted], abc");
    }

    #[test]
    fn no_saved_key_reaches_the_screen() {
        struct Locked;
        impl SecretStore for Locked {
            fn save(&self, _: &str, _: &Secret) -> Result<(), String> {
                Err("locked".into())
            }
            fn read(&self, _: &str) -> Result<Option<Secret>, String> {
                Err("locked".into())
            }
            fn delete(&self, _: &str) -> Result<(), String> {
                Err("locked".into())
            }
            fn names(&self) -> Result<Vec<String>, String> {
                Ok(vec!["OPENAI_API_KEY".into()])
            }
        }
        let store = Fake::default();
        let words = |key: &str| format!("Model call failed: {key} is wrong");
        assert_eq!(without_keys(words("it"), &store), words("it"), "nothing is saved");
        let key = ["made", "up", "key"].join("-");
        store
            .save("OPENAI_API_KEY", &Secret::new(key.clone()).unwrap())
            .unwrap();
        assert_eq!(without_keys(words(&key), &store), words("[redacted]"));
        assert!(!without_keys(words(&key), &Locked).contains(&key));
    }

    #[test]
    fn three_older_files_are_kept() {
        let folder = std::env::temp_dir().join(format!("parachute-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let mut log = Log::new(folder.join("logs"));
        let long = "x".repeat(MAX_BYTES as usize);
        for n in 0..6 {
            log.line(&format!("{n}{long}"));
        }
        log.line("last");
        drop(log);
        // The next start goes on in the same file.
        Log::new(folder.join("logs")).line("after a restart");
        let read = |name: &str| fs::read_to_string(folder.join("logs").join(name)).unwrap();
        assert_eq!(read("brain.log"), "last\nafter a restart\n");
        for (age, first) in [(1, '5'), (2, '4'), (3, '3')] {
            assert!(read(&format!("brain.{age}.log")).starts_with(first), "{age}");
        }
        assert_eq!(fs::read_dir(folder.join("logs")).unwrap().count(), 4);
        fs::remove_dir_all(&folder).unwrap();
    }
}
