//! Casper is picked up and let go on the real desktop. Only with
//! `FREEFALL_WINDOWS_E2E=1`: the pointer moves for about three seconds. No
//! button is pressed; his own window is told that one is.
#![cfg(windows)]

use std::time::{Duration, Instant};

use freefall_windows::win::Runtime;
use freefall_windows_app::win::ghost::{self, GHOST_CLASS};
use freefall_windows_app::win::window::Monitor;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumThreadWindows, GetClassNameW, GetCursorPos, GetWindowRect, MSG, PM_REMOVE, PeekMessageW,
    SendMessageW, SetCursorPos, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};
use windows::core::BOOL;

extern "system" fn is_it(hwnd: HWND, found: LPARAM) -> BOOL {
    let mut name = [0u16; 64];
    // SAFETY: a window of this thread, and the caller's own variable.
    unsafe {
        let n = GetClassNameW(hwnd, &mut name) as usize;
        if name[..n] == *GHOST_CLASS.as_wide() {
            *(found.0 as *mut HWND) = hwnd;
        }
    }
    true.into()
}

fn run(seconds: f32) {
    let begins = Instant::now();
    while begins.elapsed().as_secs_f32() < seconds {
        let mut msg = MSG::default();
        // SAFETY: messages of this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The place that takes the clicks: left, top, right, bottom.
fn place(hwnd: HWND) -> [i32; 4] {
    let mut r = RECT::default();
    // SAFETY: a window of this thread and a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    [r.left, r.top, r.right, r.bottom]
}

#[test]
fn picked_up_it_follows_the_hand_and_let_go_it_glides_to_the_nearer_side() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let _rt = Runtime::new().unwrap();
    ghost::register().unwrap();
    ghost::create(ghost::Host {
        open: Box::new(|| panic!("a drag is not a click")),
        menu: Box::new(|_| {}),
    })
    .unwrap();
    ghost::appear(None);
    run(0.3);
    let mut hwnd = HWND::default();
    // SAFETY: the callback writes to this variable, during the call only.
    unsafe {
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(is_it), LPARAM(&raw mut hwnd as isize));
    }
    assert!(!hwnd.is_invalid());
    let tell = |msg: u32| {
        // SAFETY: a window of this thread.
        unsafe { SendMessageW(hwnd, msg, Some(WPARAM(0)), Some(LPARAM(0))) };
    };
    let to = |x: i32, y: i32| {
        // SAFETY: no pointers.
        unsafe { SetCursorPos(x, y) }.unwrap();
        tell(WM_MOUSEMOVE);
    };
    let (_, work) = Monitor::main().sides().unwrap();
    let home = place(hwnd);
    assert_eq!(home[2], work[2], "it peeks in at the right side");
    let mut before = POINT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetCursorPos(&mut before) }.unwrap();

    let from = ((home[0] + home[2]) / 2, (home[1] + home[3]) / 2);
    let hand = (work[0] + (work[2] - work[0]) / 4, work[1] + (work[3] - work[1]) / 2);
    to(from.0, from.1);
    tell(WM_LBUTTONDOWN);
    for n in 1..=40 {
        let part = |a: i32, b: i32| a + (b - a) * n / 40;
        to(part(from.0, hand.0), part(from.1, hand.1));
        run(0.02);
    }
    run(0.5);
    let [left, top, right, foot] = place(hwnd);
    let off = ((left + right) / 2 - hand.0)
        .abs()
        .max(((top + foot) / 2 - hand.1).abs());
    tell(WM_LBUTTONUP);
    // SAFETY: no pointers.
    unsafe { SetCursorPos(before.x, before.y) }.unwrap();
    assert!(off < 30, "it hangs from the hand: {off} away");
    assert!(left > work[0] + 100, "in the middle of the screen");
    run(0.15);
    let goes = place(hwnd)[0];
    assert!(goes > work[0] && goes < left, "it glides: {left}, then {goes}");
    run(1.6);
    let end = place(hwnd);
    assert_eq!(end[0], work[0], "at the nearer side: {end:?}");
    assert!((end[1] - top).abs() < 120, "about as high as it was let go");
    ghost::close();
}
