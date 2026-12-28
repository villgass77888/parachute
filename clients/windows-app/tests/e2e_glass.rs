//! A frosted card with its light, as real windows on the real desktop.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows a card
//! for a few seconds, clicks only on a window of its own, and looks at frames
//! held in memory; nothing is saved or sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;
#[path = "common/frame.rs"]
mod frame;

use std::cell::Cell;
use std::time::Duration;

use freefall_client_core::backend::Backends;
use freefall_client_core::privacy::{self, CaptureScope};
use freefall_windows::win;
use freefall_windows_app::theme::Theme;
use freefall_windows_app::win::glass::{Card, Devices, Glowing, Halo, REACH, Shape, Surface, grain};
use freefall_windows_app::win::window::{self, Spec, Window};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetForegroundWindow, GetWindowRect, HWND_TOPMOST, IsWindowVisible, MSG,
    PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    ShowWindow, WM_LBUTTONDOWN, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

/// Left, top, width, height in pixels of the main display.
const CARD: [i32; 4] = [340, 300, 340, 220];

thread_local! {
    static CLICKED: Cell<usize> = const { Cell::new(0) };
}

extern "system" fn behind(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_LBUTTONDOWN {
        CLICKED.set(CLICKED.get() + 1);
        return LRESULT(0);
    }
    // SAFETY: default handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn show(hwnd: HWND) {
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
    }
    for _ in 0..25 {
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn place(hwnd: HWND) -> [i32; 4] {
    let mut r = RECT::default();
    // SAFETY: a window of this thread and a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    [r.left, r.top, r.right - r.left, r.bottom - r.top]
}

/// All of this place on the main display is magenta.
fn magenta(b: &mut Backends, at: [i32; 4]) -> bool {
    let display = b.capture.display_bounds(1).unwrap();
    let plan = privacy::plan_capture(&CaptureScope::FullScreen { display: 1 }, display, &[]).unwrap();
    let _ = b.capture.grab(1, &plan).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let shot = b.capture.grab(1, &plan).unwrap();
    let (rows, stride) = frame::pixels(&shot);
    let scale = f64::from(shot.width) / display[2];
    let edge = |v: i32| (f64::from(v) * scale) as usize;
    let (mut hits, mut all) = (0, 0);
    for y in edge(at[1] + 3)..edge(at[1] + at[3] - 3) {
        for x in edge(at[0] + 3)..edge(at[0] + at[2] - 3) {
            let p = &rows[y * stride + x * 3..][..3];
            all += 1;
            hits += i32::from(p[2] > 200 && p[1] < 60 && p[0] > 200);
        }
    }
    println!("{hits} of {all} are magenta");
    // The pointer may be there.
    hits > all * 98 / 100
}

fn plain(class: windows::core::PCWSTR, rect: [i32; 4], glass: bool) -> Window {
    let own = if glass {
        WS_EX_NOREDIRECTIONBITMAP
    } else {
        Default::default()
    };
    window::create(&Spec {
        class,
        title: w!("glass test"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | own,
        rect,
        owner: None,
    })
    .unwrap()
}

#[test]
fn a_card_and_its_light_are_in_no_frame_and_the_light_takes_nothing() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    let mut screen = runtime.backends(None, false).unwrap();
    // SAFETY: static names; the brush lives as long as the process.
    unsafe {
        for (name, colour) in [(w!("GlassTestBehind"), 0x00FF_00FF), (w!("GlassTestCard"), 0)] {
            let class = WNDCLASSW {
                lpfnWndProc: Some(behind),
                hInstance: window::instance(),
                lpszClassName: name,
                hbrBackground: CreateSolidBrush(COLORREF(colour)),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
        }
    }
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    let before = front();
    let around = |by: i32| [CARD[0] - by, CARD[1] - by, CARD[2] + 2 * by, CARD[3] + 2 * by];

    // What a capture shows here is this block, and nothing over it.
    let block = plain(w!("GlassTestBehind"), around(REACH), false);
    // SAFETY: a window of this process.
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_NONE};
        SetWindowDisplayAffinity(block.hwnd, WDA_NONE).unwrap();
    }
    show(block.hwnd);

    let devices = Devices::new().unwrap();
    let card = plain(w!("GlassTestCard"), CARD, true);
    let mut surface = Surface::new(&devices, card.hwnd, (10, 10), 96).unwrap();
    surface.resize((CARD[2], CARD[3]), 96).unwrap();
    assert_eq!(surface.size(), (CARD[2] as f32, CARD[3] as f32));
    let frost = Card {
        shape: Shape([0.0, 0.0, CARD[2] as f32, CARD[3] as f32], 28.0),
        theme: Theme::Dark,
        calm: false,
        alone: false,
        tint: 1000,
    };
    surface.frame(|dc| frost.paint(dc, &grain(dc)?)).unwrap();
    show(card.hwnd);
    let mut halo = Halo::new(&devices, card.hwnd).unwrap();
    let glow = Glowing {
        card: (0.0, 0.0),
        radius: 28.0,
        theme: Theme::Dark,
        more: false,
        half: false,
    };
    halo.follow(CARD, 96, glow).unwrap();
    halo.live(true, false, false).unwrap();
    halo.show(true);
    show(card.hwnd);
    // SAFETY: a window of this thread.
    assert!(unsafe { IsWindowVisible(halo.hwnd()) }.as_bool());
    assert_eq!(place(halo.hwnd()), around(REACH));
    assert!(magenta(&mut screen, around(REACH)), "nothing of it is in a frame");

    // A click on the light is a click on what is under it.
    let at = POINT {
        x: CARD[0] + 30,
        y: CARD[1] - 20,
    };
    click::click(block.hwnd, at, 0, &mut pump);
    assert_eq!(CLICKED.get(), 1);
    assert_eq!(front(), before, "nothing took the keyboard");

    // It goes where the card goes, at another scale too, and away.
    let moved = [CARD[0] - 40, CARD[1] - 20, 300, 180];
    halo.follow(moved, 144, glow).unwrap();
    let far = REACH * 3 / 2;
    assert_eq!(
        place(halo.hwnd()),
        [moved[0] - far, moved[1] - far, moved[2] + 2 * far, moved[3] + 2 * far]
    );
    halo.show(false);
    // SAFETY: as above.
    assert!(!unsafe { IsWindowVisible(halo.hwnd()) }.as_bool());
}
