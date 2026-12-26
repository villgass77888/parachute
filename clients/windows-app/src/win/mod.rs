//! The Windows side of the tray app. It asks [`crate::shell`] what to do and
//! does it.

mod app;
pub mod ask_box;
pub mod aurora;
pub mod autostart;
pub mod controls;
pub mod cred_manager;
pub mod engine;
pub mod frost;
pub mod ghost;
pub mod glass;
pub mod letters;
pub mod mark;
pub mod overlay;
pub mod pages;
mod paint;
pub mod parts;
pub mod pill;
pub mod settings_window;
pub mod sheet;
pub mod tray;
pub mod wave;
pub mod window;

use std::io::Write;

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
use windows::core::{HSTRING, w};

use crate::args::Start;

/// The class of the hidden window that owns the tray icon: a second launch
/// and the tests find a running app by it.
pub use app::TRAY_CLASS;
pub use ask_box::WINDOW_CLASS;
pub use overlay::OVERLAY_CLASS;
pub use pages::PAGES_CLASS;
pub use pill::PILL_CLASS;
pub use settings_window::SETTINGS_CLASS;

pub fn run(start: Result<Start, String>) -> i32 {
    let start = match start {
        Ok(Start::Version) => {
            say(&crate::version_line());
            return 0;
        }
        Ok(Start::SelfTest) => return crate::self_test::main(&mut say),
        Err(e) => {
            say(&e);
            return 2;
        }
        Ok(start) => start,
    };
    match check().and_then(|()| app::run(start == Start::Open)) {
        Ok(()) => 0,
        Err(e) => {
            // No session is open, so nothing captures this box.
            // SAFETY: strings that outlive the call.
            unsafe {
                MessageBoxW(
                    None,
                    &HSTRING::from(e),
                    w!("Casper"),
                    MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
                );
            }
            1
        }
    }
}

/// Print to the terminal this was started from: a tray app has none itself.
fn say(line: &str) {
    // SAFETY: no arguments to get wrong; it fails when there is no terminal.
    let attached = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok();
    if writeln!(std::io::stdout(), "{line}").is_ok() && !attached {
        return;
    }
    let _ = std::io::stdout().flush();
}

/// Windows' own number for itself.
fn build() -> Result<u32, String> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // The manifest names Windows 10 and 11, so the answer is the real one.
    // SAFETY: a sized out structure.
    unsafe { GetVersionExW(&mut version) }.map_err(|e| format!("Windows version: {e}"))?;
    Ok(version.dwBuildNumber)
}

/// Can the app run here at all?
fn check() -> Result<(), String> {
    if let Some(why) = crate::unsupported(build()?) {
        return Err(why);
    }
    freefall_windows::win::require_physical_pixels()
}
