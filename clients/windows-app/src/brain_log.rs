//! The brain's own output, kept in `%LOCALAPPDATA%\Parachute\logs\brain.log`
//! with three older files. Key values and the owner token never get there.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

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

    #[test]
    fn no_secret_stays_and_the_longest_goes_first() {
        let (short, long) = (["made", "up"].join("-"), ["made", "up", "longer"].join("-"));
        let line = format!("401 for {long} and {short}, abc");
        let clean = scrub(line, &[&short, &long, "abc", ""]);
        assert_eq!(clean, "401 for [redacted] and [redacted], abc");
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
