//! A provider key in memory. It is never printed, and its bytes are
//! overwritten when it is dropped.

use std::fmt;
use std::sync::atomic::{Ordering, compiler_fence};

pub struct Secret(Vec<u8>);

/// Overwrite `bytes` for real: the compiler may not leave it out.
pub fn wipe(bytes: &mut [u8]) {
    for b in bytes {
        // SAFETY: a valid, exclusive reference to one byte.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    compiler_fence(Ordering::SeqCst);
}

impl Secret {
    /// A key as pasted: outer spaces and line ends go. The error never
    /// repeats the text.
    pub fn new(text: String) -> Result<Secret, String> {
        // Holds the only copy, so what is refused is overwritten too.
        let whole = Secret(text.into_bytes());
        let key = whole.expose().trim();
        if key.is_empty() {
            return Err("the key is empty".into());
        }
        if !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("the key has a space, a line break or a letter no key has; copy it again".into());
        }
        Ok(Secret(key.as_bytes().to_vec()))
    }

    /// Only where the key is handed on: a child's environment, the store.
    pub fn expose(&self) -> &str {
        // Made from a string, and `new` cuts it at character bounds only.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl Clone for Secret {
    fn clone(&self) -> Self {
        Secret(self.0.clone())
    }
}

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(hidden)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_prints_and_a_refusal_never_repeats_it() {
        let word = ["not", "a", "key"].join("-");
        let s = Secret::new(format!("  {word}\r\n")).unwrap();
        assert_eq!(s.expose(), word);
        assert_eq!(
            format!("{s:?} {:?}", Some(s.clone())),
            "Secret(hidden) Some(Secret(hidden))"
        );
        for bad in [
            format!("{word} {word}"),
            format!("{word}\n{word}"),
            format!("{word}é"),
            "  ".into(),
            String::new(),
        ] {
            let e = Secret::new(bad).unwrap_err();
            assert!(!e.contains(&word), "{e}");
        }
    }

    #[test]
    fn wiping_leaves_only_zeros() {
        let mut bytes = *b"secret";
        wipe(&mut bytes);
        assert_eq!(bytes, [0; 6]);
    }
}
