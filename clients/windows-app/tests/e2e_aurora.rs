//! The light on the edge of a real window: when it flows, when it stands
//! still, how it ends, and what it costs. Needs FREEFALL_WINDOWS_E2E=1; it
//! neither moves the pointer nor presses a key.
#![cfg(windows)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_windows_app::aurora::Mode;
use freefall_windows_app::glass::Icon;
use freefall_windows_app::layout::{Flow, Font, Ink, Kind, Page};
use freefall_windows_app::pill::Question;
use freefall_windows_app::win::sheet::{Form, STYLE, Sheet};
use freefall_windows_app::win::window::{self, Spec};
use freefall_windows_app::win::{glass, pill};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow,
    TranslateMessage, WM_PAINT, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::w;

thread_local! {
    static PAINTS: Cell<u32> = const { Cell::new(0) };
    static SHEET: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
}

extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_PAINT {
        PAINTS.set(PAINTS.get() + 1);
    }
    let sheet = SHEET
        .try_with(|s| s.borrow().clone())
        .ok()
        .flatten()
        .filter(|s| s.hwnd() == hwnd);
    let answer = sheet.and_then(|s| s.message(msg, wparam, lparam));
    // SAFETY: default handling.
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn wait(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        let mut msg = MSG::default();
        // SAFETY: the usual loop, on this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn page(sheet: &Sheet) -> Page {
    let m = sheet.sizes();
    let mut f = Flow::new(&m, false, (24, 376), 64);
    f.text(20, Font::Title, Ink::Text, "It flows");
    f.gap(60);
    f.put(100, Kind::Main(Some(Icon::Send)), "Send", [256, f.y, 120, 40]);
    f.gap(40);
    f.page(400, 24)
}

fn open(radius: i32) -> Rc<Sheet> {
    window::register(w!("AuroraTest"), Some(procedure)).unwrap();
    let window = window::create(&Spec {
        class: w!("AuroraTest"),
        title: w!("aurora test"),
        style: STYLE,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0, 0, 1, 1],
        owner: None,
    })
    .unwrap();
    let form = Form {
        radius,
        header: 56,
        half: false,
        at_once: &[],
        with: &[],
    };
    let sheet = Rc::new(Sheet::new(window, 96, form).unwrap());
    SHEET.replace(Some(sheet.clone()));
    sheet.set(page(&sheet), None);
    sheet.place((300, 200));
    assert!(sheet.window.show_as(true, true));
    wait(300);
    sheet
}

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

/// Milliseconds until only the slow light of a window at rest is left.
#[track_caller]
fn ends(sheet: &Sheet) -> u128 {
    let since = Instant::now();
    while !sheet.resting() {
        assert!(
            since.elapsed() < Duration::from_secs(5),
            "it never ends: {} {}",
            sheet.flowing(),
            sheet.running()
        );
        wait(10);
    }
    since.elapsed().as_millis()
}

#[test]
fn it_flows_while_something_goes_on_and_ends_as_that_ended() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let sheet = open(28);
    assert!(sheet.resting(), "at rest it drifts");
    let halo = || sheet.halo_lit().expect("a graphics card").0;
    assert_eq!(halo(), 0.0);
    let painted = |ms: u64| {
        let before = PAINTS.get();
        wait(ms);
        u64::from(PAINTS.get() - before) * 1000 / ms
    };
    let rests = painted(1500);
    println!("pictures a second at rest: {rests}");
    assert!(
        (1..40).contains(&rests),
        "slow, and not for every picture of the screen: {rests}"
    );

    sheet.set(page(&sheet), Some(Mode::Working));
    wait(600);
    assert!(
        sheet.flowing() && sheet.running() && halo() > 0.9,
        "{:?}",
        sheet.halo_lit()
    );
    assert!(sheet.halo_lit().unwrap().1, "it breathes");
    assert!(!sheet.resting());
    let fresh = painted(1500);
    wait(3000);
    let tired = painted(1500);
    println!("pictures a second: {fresh}, and {tired} when nothing happens");
    assert!(fresh > tired && tired < 40, "{fresh} {tired}");
    // Stopped: it goes at once.
    sheet.set(page(&sheet), None);
    let stopped = ends(&sheet);
    assert!(stopped < 600, "{stopped} ms");
    // Done: it turns emerald first.
    sheet.set(page(&sheet), Some(Mode::Working));
    wait(600);
    sheet.is_done();
    sheet.set(page(&sheet), None);
    let done = ends(&sheet);
    assert!((900..2500).contains(&done), "{done} ms");
    wait(400);
    assert_eq!(halo(), 0.0);
    // Something came into use: once round, and over.
    sheet.once();
    wait(200);
    assert!(sheet.flowing() && !sheet.resting());
    let once = ends(&sheet);
    assert!((1500..4000).contains(&once), "{once} ms");
    // It ends while nobody sees the window: nothing of it comes back with it.
    sheet.set(page(&sheet), Some(Mode::Working));
    wait(600);
    assert!(halo() > 0.9);
    let show = |how| {
        // SAFETY: our own window.
        let _ = unsafe { ShowWindow(sheet.hwnd(), how) };
    };
    show(SW_HIDE);
    wait(50);
    assert!(!sheet.running() && sheet.halo_lit() == Some((0.0, false)));
    sheet.set(page(&sheet), None);
    show(SW_SHOWNOACTIVATE);
    wait(5);
    assert!(!sheet.flowing() || sheet.resting(), "only the light at rest");
    assert_eq!(sheet.halo_lit(), Some((0.0, false)));
    // What goes on lights up again.
    show(SW_HIDE);
    sheet.set(page(&sheet), Some(Mode::Working));
    show(SW_SHOWNOACTIVATE);
    wait(600);
    assert!(sheet.flowing() && halo() > 0.9);
}

#[test]
fn nothing_flows_where_a_yes_is_asked_for() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let sheet = open(28);
    let works = || {
        sheet.set(page(&sheet), Some(Mode::Working));
        wait(400);
    };
    works();
    assert!(sheet.flowing());

    // This page asks for a yes.
    sheet.guard(true);
    works();
    assert!(!sheet.flowing());
    sheet.once();
    wait(100);
    assert!(!sheet.flowing());
    sheet.guard(false);
    works();
    assert!(sheet.flowing());

    // The question before a risky step, in a window of its own.
    pill::register().unwrap();
    pill::create(Box::new(|_| {})).unwrap();
    let question = Question {
        id: "k".into(),
        summary: "press return (send)".into(),
        wait: Duration::from_secs(60),
    };
    assert!(pill::ask(question, true));
    wait(300);
    assert!(!sheet.flowing(), "all others are still");
    pill::hide();
    pill::close();
    works();
    assert!(sheet.flowing(), "and after it");

    // "Moving light" is off.
    glass::want_wave(false);
    works();
    assert!(!sheet.flowing());
    glass::want_wave(true);
    // Windows shows no animations.
    sheet.set_lively(false);
    works();
    assert!(!sheet.flowing() && !sheet.running());
    sheet.set_lively(true);
    works();
    assert!(sheet.flowing());

    // Nobody sees it.
    // SAFETY: our own window.
    let _ = unsafe { ShowWindow(sheet.hwnd(), SW_HIDE) };
    sheet.set(page(&sheet), Some(Mode::Working));
    wait(100);
    assert!(!sheet.flowing() && !sheet.running(), "no clock for a hidden window");
}
