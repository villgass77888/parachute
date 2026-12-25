//! The user's own Run key, where Windows looks at sign-in. Only the one value
//! named Parachute is ever read, written or removed.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const VALUE: PCWSTR = w!("Parachute");

/// A key below HKEY_CURRENT_USER; the tests use another one.
pub struct RunKey(HSTRING);

impl Default for RunKey {
    fn default() -> Self {
        RunKey::at(r"Software\Microsoft\Windows\CurrentVersion\Run")
    }
}

fn check(what: &str, code: WIN32_ERROR) -> Result<(), String> {
    match code {
        ERROR_SUCCESS => Ok(()),
        code => Err(format!(
            "starting at sign-in could not be {what} (Windows error {})",
            code.0
        )),
    }
}

impl RunKey {
    pub fn at(key: &str) -> RunKey {
        RunKey(HSTRING::from(key))
    }

    /// None: there is no such line, or it is no text.
    pub fn line(&self) -> Option<String> {
        let mut units = [0u16; 1024];
        let mut bytes = size_of_val(&units) as u32;
        // SAFETY: strings that outlive the call and a buffer with its size.
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &self.0,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                Some(units.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        let text = units[..(bytes as usize / 2).min(units.len())]
            .split(|u| *u == 0)
            .next()?;
        (code == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text))
    }

    pub fn write(&self, line: &str) -> Result<(), String> {
        let units: Vec<u16> = line.encode_utf16().chain([0]).collect();
        // SAFETY: strings that outlive the call and a buffer with its size.
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &self.0,
                VALUE,
                REG_SZ.0,
                Some(units.as_ptr().cast()),
                size_of_val(&*units) as u32,
            )
        };
        check("turned on", code)
    }

    pub fn remove(&self) -> Result<(), String> {
        // SAFETY: strings that outlive the call.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &self.0, VALUE) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            code => check("turned off", code),
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::Registry::RegDeleteKeyW;

    use super::*;

    /// A key of its own below HKEY_CURRENT_USER, removed at the end.
    struct Own(HSTRING);

    impl Drop for Own {
        fn drop(&mut self) {
            // SAFETY: a string that outlives the call.
            unsafe {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, &self.0);
            }
        }
    }

    #[test]
    fn the_line_is_written_replaced_and_removed() {
        let key = format!(r"Software\Parachute-test-{}", std::process::id());
        let _own = Own(HSTRING::from(&key));
        let run = RunKey::at(&key);
        assert_eq!(run.line(), None);
        assert_eq!(run.remove(), Ok(()), "nothing to remove is fine");
        for line in [r#""C:\a b\p.exe" --tray"#, "\"C:\\\u{e4}\\p.exe\" --tray"] {
            run.write(line).unwrap();
            assert_eq!(run.line().as_deref(), Some(line));
        }
        run.remove().unwrap();
        assert_eq!(run.line(), None);
    }

    #[test]
    fn it_is_the_users_own_run_key() {
        assert_eq!(RunKey::default().0, r"Software\Microsoft\Windows\CurrentVersion\Run");
    }
}
