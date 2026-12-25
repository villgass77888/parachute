// A tray app has no console window.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

fn main() {
    std::process::exit(freefall_windows_app::main());
}
