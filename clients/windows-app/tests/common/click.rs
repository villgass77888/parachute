//! A left click for a test, only where the test means it.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetWindowThreadProcessId, SetCursorPos, WindowFromPoint,
};

/// Click `on` at `at` as the user (`extra` 0) or as the agent, then put the
/// pointer back. Never clicks when something else is there. `pump` runs after
/// each half, for a window of this thread.
pub fn click(on: HWND, at: POINT, extra: usize, pump: &mut dyn FnMut()) {
    let button = |flags: MOUSE_EVENT_FLAGS| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                dwExtraInfo: extra,
                ..Default::default()
            },
        },
    };
    // SAFETY: input records that outlive the call.
    unsafe {
        let mut before = POINT::default();
        GetCursorPos(&mut before).unwrap();
        SetCursorPos(at.x, at.y).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let mut now = POINT::default();
        GetCursorPos(&mut now).unwrap();
        assert_eq!(now, at, "something else moves the pointer");
        let there = WindowFromPoint(at);
        let mut class = [0; 64];
        let length = GetClassNameW(there, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        let (mut whose, mut own) = (0, 0);
        GetWindowThreadProcessId(there, Some(&mut whose));
        GetWindowThreadProcessId(on, Some(&mut own));
        let whose = if whose == own {
            "its own program"
        } else {
            "another program"
        };
        assert_eq!(there, on, "another window is in the way: {class} of {whose}");
        for flags in [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP] {
            assert_eq!(SendInput(&[button(flags)], size_of::<INPUT>() as i32), 1);
            std::thread::sleep(Duration::from_millis(50));
            pump();
        }
        let _ = SetCursorPos(before.x, before.y);
    }
}
