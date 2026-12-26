//! Casper's tray app for Windows.
//!
//! What it decides is OS-neutral and tested on any OS: the menu and its
//! commands ([`shell`]), shortcuts ([`hotkey`]), which messages never reach a
//! window ([`filter`]), the tooltip, the colours ([`theme`]). The `win` module
//! only calls Windows.
//!
//! Every top-level window is made by `win::window::create`, which keeps it out
//! of every capture, and every message goes through [`filter::drop_message`]:
//! Casper never shows itself to the model and never takes its input.

pub mod args;
pub mod ask_box;
pub mod aurora;
pub mod autostart;
pub mod brain_log;
pub mod consent;
pub mod consent_page;
pub mod filter;
pub mod first_run;
pub mod ghost;
pub mod glass;
pub mod hotkey;
pub mod ico;
pub mod layout;
pub mod memory;
pub mod models;
pub mod models_page;
pub mod motion;
pub mod overlay;
pub mod pill;
pub mod remember;
pub mod screens;
pub mod seal;
pub mod secrets;
pub mod self_test;
pub mod session;
pub mod settings;
pub mod settings_page;
pub mod shell;
pub mod stage;
pub mod supervisor;
pub mod theme;
pub mod tooltip;
pub mod voice;
pub mod wave;

#[cfg(windows)]
pub mod win;

pub const NAME: &str = "Casper";

/// The folder that holds the settings, what the user agreed to, the memory and
/// the logs. It keeps the name the app had before, so nothing is lost; the gate
/// guards it by this name too.
pub const FOLDER: &str = "Parachute";

/// The oldest Windows the app runs on (Windows 10 version 2004): before it, a
/// window cannot be left out of a capture.
pub const MIN_BUILD: u32 = 19041;

pub fn version_line() -> String {
    format!("{NAME} {}", env!("CARGO_PKG_VERSION"))
}

/// Why the app does not start here, or None.
pub fn unsupported(build: u32) -> Option<String> {
    (build < MIN_BUILD).then(|| {
        format!(
            "Casper needs Windows 10 version 2004 (build {MIN_BUILD}) or later. This is build {build}. \
             Older versions cannot keep Casper's own windows out of what it captures."
        )
    })
}

/// A window that Windows would put into a capture is not shown while one runs.
pub fn may_show(excluded: bool, capturing: bool) -> bool {
    excluded || !capturing
}

/// The exit status: 0 fine, 1 it could not run, 2 a wrong argument.
pub fn main() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run(args::parse(&args))
}

#[cfg(windows)]
fn run(start: Result<args::Start, String>) -> i32 {
    win::run(start)
}

#[cfg(not(windows))]
fn run(start: Result<args::Start, String>) -> i32 {
    match start {
        Ok(args::Start::Version) => {
            println!("{}", version_line());
            0
        }
        Ok(args::Start::SelfTest) => self_test::main(&mut |line| println!("{line}")),
        Ok(_) => {
            eprintln!("Casper's tray app runs on Windows only");
            1
        }
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_can_be_captured_waits_for_the_capture_to_end() {
        assert!(may_show(true, true));
        assert!(may_show(true, false));
        assert!(may_show(false, false));
        assert!(!may_show(false, true));
    }

    #[test]
    fn older_windows_is_refused_with_the_reason() {
        assert_eq!(unsupported(19041), None);
        assert_eq!(unsupported(26300), None);
        let why = unsupported(19040).unwrap();
        assert!(why.contains("build 19040") && why.contains("19041"), "{why}");
    }
}
