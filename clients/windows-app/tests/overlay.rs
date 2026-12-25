//! The overlay on the real screen, with real drawings: what it shows is where
//! it should be, is in no capture, takes no click and no focus, and goes.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. Each captures the
//! main display in memory for a few seconds. Nothing is saved or sent, unless
//! `PARACHUTE_GALLERY` names a file for a picture of `every_shape`.
#![cfg(windows)]

#[path = "common/frame.rs"]
mod frame;

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Backends, Frame, Overlay, Pointed};
use freefall_client_core::draw::board::Item;
use freefall_client_core::draw::place::{draw_time, place};
use freefall_client_core::draw::{DrawLine, parse};
use freefall_client_core::lines::Button;
use freefall_client_core::plan::{Mapping, PlannedEvent};
use freefall_client_core::privacy::{self, CaptureScope, TargetBinding};
use freefall_client_core::protocol::Mode;
use freefall_windows::win::{self, Runtime, capture::screens};
use freefall_windows_app::win::OVERLAY_CLASS;
use freefall_windows_app::win::overlay::ScreenOverlay;
use freefall_windows_app::win::window::{self, Spec, Window};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GetCursorPos, GetForegroundWindow, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW,
    SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SetWindowDisplayAffinity, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WINDOW_EX_STYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// Where the fixture is, and the middle of its button: see
/// clients/windows/src/bin/fixture.rs.
const FIXTURE: (i32, i32) = (300, 300);
const MIDDLE: (f64, f64) = (471.0, 428.0);

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

fn settle(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let mut msg = MSG::default();
        // SAFETY: this thread's own messages.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The overlay's windows, one on each monitor.
fn sheets() -> Vec<HWND> {
    let mut found = Vec::new();
    let mut last = None;
    // SAFETY: a static class name.
    while let Ok(h) = unsafe { FindWindowExW(None, last, OVERLAY_CLASS, PCWSTR::null()) } {
        if win::probe::pid_of(h) == std::process::id() {
            found.push(h);
        }
        last = Some(h);
    }
    found
}

fn visible() -> usize {
    // SAFETY: a plain query.
    sheets()
        .iter()
        .filter(|h| unsafe { IsWindowVisible(**h) }.as_bool())
        .count()
}

fn in_captures(yes: bool) {
    for h in sheets() {
        // SAFETY: a window of this process.
        unsafe { SetWindowDisplayAffinity(h, if yes { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE }) }.unwrap();
    }
    settle(150);
}

/// `line` placed on the main display, whose pixels are its frame's.
fn item(key: u64, line: &str, overlay: &ScreenOverlay) -> Item {
    let screen = screens()[0];
    let map = Mapping {
        frame: [screen.bounds[2] as u32, screen.bounds[3] as u32],
        region: screen.bounds,
    };
    let Ok(DrawLine::Draw(drawing)) = parse(line, (map.frame[0].into(), map.frame[1].into())) else {
        panic!("{line}");
    };
    let placed = place(&drawing, &map, None, &[screen], overlay.words()).unwrap();
    Item {
        key,
        draw_time: draw_time(&drawing, &placed),
        drawing,
        placed,
        region: map.region,
        start: Instant::now(),
    }
}

fn main_display(b: &mut Backends) -> Picture {
    let display = b.capture.display_bounds(1).unwrap();
    let plan = privacy::plan_capture(&CaptureScope::FullScreen { display: 1 }, display, &[]).unwrap();
    // The first frame of a stream may be older than the drawing.
    let _ = b.capture.grab(1, &plan).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    picture(&b.capture.grab(1, &plan).unwrap(), display)
}

/// The main display.
struct Picture {
    /// Three bytes each: blue, green, red.
    rows: Vec<u8>,
    stride: usize,
    /// Pixels of the frame for one of the display.
    scale: f64,
}

fn picture(frame: &Frame, display: [f64; 4]) -> Picture {
    let (rows, stride) = frame::pixels(frame);
    Picture {
        rows,
        stride,
        scale: f64::from(frame.width) / display[2],
    }
}

impl Picture {
    /// About this colour (red, green, blue), up to `by` pixels from `at`. Not
    /// asked close to the pointer: frames show it.
    fn near(&self, at: (f64, f64), by: i32, [r, g, b]: [u8; 3]) -> bool {
        let mut pointer = POINT::default();
        // SAFETY: a plain out structure.
        unsafe { GetCursorPos(&mut pointer) }.unwrap();
        let (dx, dy) = (at.0 - f64::from(pointer.x), at.1 - f64::from(pointer.y));
        assert!(dx.hypot(dy) > 40.0, "the pointer rests on {at:?}: move it away");
        let close = |a: u8, b: u8| a.abs_diff(b) < 50;
        (-by..=by).any(|dx| {
            (-by..=by).any(|dy| {
                let edge = |v: f64, d: i32| ((v + f64::from(d)) * self.scale).max(0.0) as usize;
                let i = edge(at.1, dy) * self.stride + edge(at.0, dx) * 3;
                let p = self.rows.get(i..i + 3);
                p.is_some_and(|p| close(p[0], b) && close(p[1], g) && close(p[2], r))
            })
        })
    }
}

struct Fixture {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn fixture() -> Fixture {
    let exe = Path::new(env!("CARGO_BIN_EXE_parachute-app")).with_file_name("freefall-fixture.exe");
    assert!(exe.is_file(), "build it first: cargo build -p freefall-windows");
    let mut child = Command::new(exe)
        .args(["--topmost", "--at", &format!("{},{}", FIXTURE.0, FIXTURE.1)])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.starts_with("ready"), "{line}");
    Fixture { child, out }
}

fn this() -> TargetBinding {
    let pid = std::process::id();
    let start_time = win::probe::start_time(pid).unwrap();
    TargetBinding { pid, start_time }
}

/// Only the windows of this program, so it also works on a locked PC.
fn only_this() -> CaptureScope {
    CaptureScope::Private {
        display: 1,
        binding: this(),
        name: "test".into(),
    }
}

/// A plain window of this program that captures may show.
fn light_app(rect: [i32; 4]) -> Window {
    let app = window::create(&Spec {
        class: w!("STATIC"),
        title: w!("a light app"),
        style: WS_POPUP,
        ex_style: WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        rect,
        owner: None,
    })
    .unwrap();
    // SAFETY: a window of this thread.
    unsafe {
        SetWindowDisplayAffinity(app.hwnd, WDA_NONE).unwrap();
        let _ = ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
    }
    app
}

const MAGENTA: [u8; 3] = [255, 0, 255];

#[test]
fn a_box_is_on_the_button_in_no_frame_and_takes_no_click() {
    if !real_desktop() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let mut screen = runtime.backends(None, false).unwrap();
    let mut under = fixture();
    let target = win::find_target("freefall-fixture").unwrap();
    assert_eq!(target.pid, under.child.id());
    let mut app = runtime.backends(Some(target), true).unwrap();
    // The button as UI Automation gives it, the way `#N` finds it.
    let display = screens()[0].bounds;
    let size = [display[2] as u32, display[3] as u32];
    let tree = app.ax.tree(target, display, size).unwrap();
    let button = tree
        .iter()
        .flat_map(|n| std::iter::once(n).chain(&n.children))
        .find(|n| n.role == "button")
        .unwrap_or_else(|| panic!("{tree:?}"));
    let [x, y, w, h] = button.rect;

    let mut overlay = ScreenOverlay::start(|why| println!("{why}")).unwrap();
    assert!(sheets().is_empty(), "no window before the first drawing");
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    let before = front();
    let line = format!("box {x} {y} {w} {h} color=#FF00FF width=4 keep");
    overlay.show(&item(1, &line, &overlay));
    settle(900);
    assert_eq!(overlay.problem(), None);
    assert_eq!(front(), before, "3: it takes no focus");
    assert_eq!(sheets().len(), screens().len(), "one on each monitor");
    assert_eq!(visible(), 1, "and only the one with a drawing is shown");

    let hidden = main_display(&mut screen);
    in_captures(true);
    let shown = main_display(&mut screen);
    in_captures(false);
    let (x, y, w, h) = (x as f64, y as f64, w as f64, h as f64);
    // The middle of each side of the button.
    for at in [
        (x, y + h / 2.0),
        (x + w, y + h / 2.0),
        (x + w / 2.0, y),
        (x + w / 2.0, y + h),
    ] {
        let (seen, captured) = (shown.near(at, 3, MAGENTA), hidden.near(at, 3, MAGENTA));
        println!("side at {at:?}: on screen {seen}, in a frame {captured}");
        assert!(seen, "the box is on the button's edge at {at:?}");
        assert!(!captured, "1: in no frame");
    }
    assert!(!shown.near((x + w / 2.0, y - 20.0), 3, MAGENTA), "and nowhere else");

    // 2: clicks and the question who is there go through it.
    assert!(overlay.over_target(target, [x, y, w, h]));
    assert!(!overlay.over_target(target, [x, y, 3000.0, h]), "past the window");
    let click = [
        PlannedEvent::MouseMove {
            x: MIDDLE.0,
            y: MIDDLE.1,
        },
        PlannedEvent::MouseDown { button: Button::Left },
        PlannedEvent::MouseUp { button: Button::Left },
    ];
    app.input.post(&click, Mode::Background, Some(target)).unwrap();
    let mut pressed = String::new();
    under.out.read_line(&mut pressed).unwrap();
    assert!(
        pressed.starts_with("pressed"),
        "2: a click under the drawing: {pressed}"
    );

    // 5: above a maximised window, which then covers the app.
    let large = window::create(&Spec {
        class: w!("STATIC"),
        title: w!("maximised probe"),
        style: WS_OVERLAPPEDWINDOW,
        ex_style: WINDOW_EX_STYLE(0),
        rect: [100, 100, 600, 400],
        owner: None,
    })
    .unwrap();
    drop(under);
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(large.hwnd, SW_SHOWMAXIMIZED);
    }
    settle(300);
    assert!(
        !overlay.over_target(target, [x, y, w, h]),
        "covered, and the app is gone"
    );
    in_captures(true);
    assert!(
        main_display(&mut screen).near((x, y + h / 2.0), 3, MAGENTA),
        "5: seen above it"
    );

    let asked = Instant::now();
    overlay.clear();
    while visible() > 0 {
        assert!(asked.elapsed() < Duration::from_secs(1), "still shown");
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("cleared after {:?}", asked.elapsed());
    settle(100);
    assert!(!main_display(&mut screen).near((x, y + h / 2.0), 3, MAGENTA));
    assert_eq!(sheets().len(), screens().len(), "the windows wait for a next drawing");
    settle(10_500);
    assert!(sheets().is_empty(), "and go after ten seconds");
    // They come back.
    overlay.show(&item(2, &line, &overlay));
    settle(400);
    assert_eq!(visible(), 1);
    drop(overlay);
    settle(300);
    assert!(sheets().is_empty(), "they go with the session");
}

#[test]
fn every_shape() {
    if !real_desktop() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let mut screen = runtime.backends(Some(this()), false).unwrap();
    // A light app under it. All of it fits GitHub's screen, 1024 x 768.
    let _app = light_app([0, 0, 1020, 740]);
    // Some versions of Windows refuse to capture some windows one by one, as
    // Private mode does. Said here, not judged.
    let mut alone = |what: &str| {
        let display = screen.capture.display_bounds(1).unwrap();
        let plan = privacy::plan_capture(&only_this(), display, &screen.capture.windows()).unwrap();
        let shot = screen.capture.grab(1, &plan).map(|shot| shot.jpeg);
        println!("{what}, captured by itself: {:?}", shot.as_ref().map(Vec::len));
        shot
    };
    let _ = alone("the light app");
    let mut overlay = ScreenOverlay::start(|why| println!("{why}")).unwrap();
    let lines = [
        "box 100 100 180 60 \"Click here\" keep",
        "highlight 420 100 180 60 color=#FFC400 keep",
        "circle 780 140 50 \"This one\" keep",
        "ellipse 100 220 220 80 keep color=#C2410C",
        "line 420 220 640 300 keep",
        "arrow 760 240 1000 330 \"Drag it over there\" keep",
        "arrow 640 690 840 600 straight width=8 keep color=#1D4ED8",
        "stroke 100 380 180 440 260 370 340 430 keep",
        "step 1 460 400 \"First this\" keep",
        "step 2 460 440 \"Then that\" keep color=#FFE600",
        "label 800 400 \"A tag\" keep",
        "card 100 600 \"Your invoice is in this list. Open it and choose Send, then check the name at the top.\" keep",
        "text 100 520 \"Only words, on the app itself\" keep",
        "pen 420 520 60 40 60 -50 60 40 keep color=#C2410C",
        "marker 700 540 220 0 keep color=#FFE600",
    ];
    // More than the board would take: this is the overlay alone.
    for (n, line) in lines.iter().enumerate() {
        overlay.show(&item(n as u64, line, &overlay));
    }
    overlay.point(Pointed {
        at: (960.0, 480.0),
        scale: 1.0,
        start: Instant::now(),
    });
    settle(1700);
    assert_eq!(overlay.problem(), None);
    in_captures(true);
    let _ = alone("with the drawing");
    settle(150);
    // The gallery shows this program's windows and nothing else of the screen.
    let gallery = alone("with the drawing, again");
    let seen = main_display(&mut screen);
    in_captures(false);
    if let Some(file) = std::env::var_os("PARACHUTE_GALLERY") {
        std::fs::write(file, gallery.unwrap()).unwrap();
    }
    assert!(seen.near((100.0, 130.0), 3, [4, 120, 87]), "the box, in emerald");
    assert!(
        seen.near((840.0, 600.0), 8, [29, 78, 216]),
        "the head of the blue arrow"
    );
}

/// Windows' own close hangs now and then when the window has just gone: an
/// app that is closed while a task looks at it. The session must go on.
#[test]
fn a_capture_ends_although_its_window_has_just_gone() {
    if !real_desktop() {
        return;
    }
    let runtime = Runtime::new().unwrap();
    let mut slowest = Duration::ZERO;
    for _ in 0..80 {
        let mut screen = runtime.backends(Some(this()), false).unwrap();
        let app = light_app([0, 0, 500, 300]);
        settle(30);
        let display = screen.capture.display_bounds(1).unwrap();
        let windows = screen.capture.windows();
        let plan = privacy::plan_capture(&only_this(), display, &windows).unwrap();
        let _ = screen.capture.grab(1, &plan);
        drop(app);
        let start = Instant::now();
        drop(screen);
        slowest = slowest.max(start.elapsed());
    }
    println!("the slowest end took {slowest:?}");
    assert!(slowest < Duration::from_secs(3), "{slowest:?}");
}
