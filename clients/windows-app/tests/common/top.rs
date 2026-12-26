//! Brings a window of ours to the first display and above everything there,
//! so that no window of the user's is in the way of a click.

use freefall_windows_app::win::window::{self, Spec};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GWL_EXSTYLE, GetWindowLongW, HWND_TOPMOST, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE,
    SetForegroundWindow, SetWindowPos, ShowWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

use super::click::click;

extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: default handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A small window of ours at the top left corner, to click on.
pub fn elsewhere() -> window::Window {
    let class = w!("ParachuteElsewhere");
    let _ = window::register(class, Some(procedure));
    let own = window::create(&Spec {
        class,
        title: w!("somewhere else"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        rect: [4, 4, 60, 60],
        owner: None,
    })
    .unwrap();
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(own.hwnd, SW_SHOWNOACTIVATE);
    }
    own
}

/// While the user is in another program Windows may say yes and do nothing;
/// after a click on a window of ours it does it.
pub fn bring(hwnd: HWND, pump: &mut dyn FnMut()) {
    let other = elsewhere();
    pump();
    click(other.hwnd, POINT { x: 30, y: 30 }, 0, pump);
    // SAFETY: a window of this thread.
    unsafe {
        let flags = SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(hwnd, Some(HWND_TOPMOST), 120, 96, 0, 0, flags).unwrap();
        let _ = SetForegroundWindow(hwnd);
        pump();
        assert!(
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0,
            "in front"
        );
    }
}
