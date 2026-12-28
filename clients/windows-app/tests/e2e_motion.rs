//! What moves when it is touched, in real windows: it answers, it comes to
//! rest by itself, and nothing that can be clicked goes anywhere.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows our own
//! windows for a few seconds, moves the pointer and clicks only on them; its
//! keys are messages to its own controls. Nothing is saved or sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_windows_app::aurora::Mode;
use freefall_windows_app::glass::Icon;
use freefall_windows_app::layout::{Field, Flow, Font, Ink, Kind, Page};
use freefall_windows_app::pill::Question;
use freefall_windows_app::secrets;
use freefall_windows_app::settings::Settings;
use freefall_windows_app::wave;
use freefall_windows_app::win::controls::{self, Told};
use freefall_windows_app::win::sheet::{self, Form, STYLE, Sheet};
use freefall_windows_app::win::window::{self, Spec};
use freefall_windows_app::win::{SETTINGS_CLASS, glass, pill, settings_window};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BM_CLICK, DefWindowProcW, DispatchMessageW, FindWindowW, GetCursorPos, GetDlgItem, GetWindowRect,
    GetWindowTextLengthW, IDOK, KillTimer, MSG, PM_REMOVE, PeekMessageW, SPI_SETCLIENTAREAANIMATION, SendMessageW,
    SetCursorPos, SetTimer, TranslateMessage, WM_CHAR, WM_PAINT, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use windows::core::w;

const FIELD: i32 = 101;
const SAVE: i32 = 102;
const LATER: i32 = 103;
const MODE: i32 = 104;
const SWITCH: i32 = 107;
/// A timer of ours, as the one that looks whether the talk keys are let go.
const OWN: usize = 77;

thread_local! {
    static SHEETS: RefCell<Vec<Rc<Sheet>>> = const { RefCell::new(Vec::new()) };
    static PAINTS: Cell<u32> = const { Cell::new(0) };
    static TICKS: Cell<u32> = const { Cell::new(0) };
    /// Whose pointer was asked for.
    static ASKED: Cell<isize> = const { Cell::new(0) };
}

extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => PAINTS.set(PAINTS.get() + 1),
        WM_SETCURSOR => ASKED.set(wparam.0 as isize),
        WM_TIMER if wparam.0 == OWN => TICKS.set(TICKS.get() + 1),
        _ => {}
    }
    let of = |all: &RefCell<Vec<Rc<Sheet>>>| all.borrow().iter().find(|s| s.hwnd() == hwnd).cloned();
    let sheet = SHEETS.try_with(of).ok().flatten();
    let answer = sheet.and_then(|s| s.message(msg, wparam, lparam));
    // SAFETY: default handling.
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn wait(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        pump();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

/// Puts the user's pointer back.
struct Pointer(POINT);

impl Pointer {
    fn new() -> Pointer {
        let mut at = POINT::default();
        // SAFETY: a valid out pointer.
        unsafe { GetCursorPos(&mut at) }.unwrap();
        Pointer(at)
    }

    fn to(&self, x: i32, y: i32) {
        // SAFETY: no pointers.
        unsafe { SetCursorPos(x, y) }.unwrap();
        // A few frames.
        wait(60);
        let mut now = POINT::default();
        // SAFETY: a valid out pointer.
        unsafe { GetCursorPos(&mut now) }.unwrap();
        assert_eq!((now.x, now.y), (x, y), "something else moves the pointer");
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        // SAFETY: no pointers.
        let _ = unsafe { SetCursorPos(self.0.x, self.0.y) };
    }
}

fn rect(hwnd: HWND) -> [i32; 4] {
    let mut r = RECT::default();
    // SAFETY: a window of this thread and a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    [r.left, r.top, r.right, r.bottom]
}

fn middle(hwnd: HWND) -> (i32, i32) {
    let [l, t, r, b] = rect(hwnd);
    ((l + r) / 2, (t + b) / 2)
}

fn page(sheet: &Sheet) -> Page {
    let m = sheet.sizes();
    let mut f = Flow::new(&m, false, (24, 376), 64);
    f.text(20, Font::Title, Ink::Text, "It answers");
    f.gap(12);
    let field = Field {
        large: false,
        secret: false,
        hint: "Type here".into(),
        room: 0,
    };
    f.put(FIELD, Kind::Field(field), "What to do", [24, f.y, 352, 40]);
    f.gap(56);
    f.segments(&[
        (MODE, "First", true, false),
        (MODE + 1, "Second", false, false),
        (MODE + 2, "Third", false, false),
    ]);
    f.gap(16);
    f.put(SWITCH, Kind::Switch, "Remember things", [24, f.y, 44, 24]);
    f.gap(60);
    f.put(SAVE, Kind::Main(Some(Icon::Send)), "Save", [256, f.y, 120, 40]);
    f.put(LATER, Kind::Quiet(None), "Later", [120, f.y, 120, 40]);
    f.gap(40);
    f.page(400, 24)
}

fn open() -> Rc<Sheet> {
    // The second time it is there already.
    let _ = window::register(w!("MotionTest"), Some(procedure));
    let window = window::create(&Spec {
        class: w!("MotionTest"),
        title: w!("motion test"),
        style: STYLE,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: [0, 0, 1, 1],
        owner: None,
    })
    .unwrap();
    let form = Form {
        radius: 28,
        header: 56,
        half: false,
        at_once: &[],
        with: &[],
    };
    let sheet = Rc::new(Sheet::new(window, 96, form).unwrap());
    SHEETS.with_borrow_mut(|all| all.push(sheet.clone()));
    sheet.set(page(&sheet), None);
    sheet.place((300, 200));
    assert!(sheet.window.show_as(true, true));
    wait(300);
    sheet
}

#[test]
fn it_answers_the_pointer_and_comes_to_rest() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let (pointer, sheet) = (Pointer::new(), open());
    let control = |id: i32| sheet.controls.get(id).unwrap();
    let every = || [FIELD, SAVE, LATER, MODE, MODE + 1, SWITCH].map(|id| rect(control(id)));
    let [left, top, right, bottom] = rect(sheet.hwnd());
    let beside = (right + 60, bottom + 60);
    pointer.to(beside.0, beside.1);
    wait(1000);
    assert!(!sheet.moving() && !sheet.lit());

    // The window hears of the pointer over each of its controls.
    let places = every();
    for id in [SAVE, FIELD, LATER, SWITCH, MODE + 1] {
        let (x, y) = middle(control(id));
        pointer.to(x, y);
        assert_eq!(ASKED.get(), control(id).0 as isize, "{id}");
        assert!(sheet.moving() && sheet.lit(), "{id}: are animations off in Windows?");
        assert_eq!(every(), places, "what can be clicked stays where it is");
    }

    // Letters typed meanwhile are all there.
    let (x, y) = middle(control(SAVE));
    for (n, letter) in "hello there".encode_utf16().enumerate() {
        // SAFETY: a control of this thread, no pointers.
        unsafe {
            SetCursorPos(x - 30 + 5 * n as i32, y).unwrap();
            SendMessageW(control(FIELD), WM_CHAR, Some(WPARAM(letter.into())), None);
        }
        wait(15);
    }
    assert!(sheet.moving());
    assert_eq!(sheet.controls.typed(FIELD), "hello there");

    // A press, and what it leads to, at once.
    let at = |id| {
        let (x, y) = middle(control(id));
        POINT { x, y }
    };
    click::click(control(SWITCH), at(SWITCH), 0, &mut || {
        pump();
        assert_eq!(every(), places);
    });
    assert!(sheet.controls.checked(SWITCH) && sheet.moving());
    click::click(control(MODE + 1), at(MODE + 1), 0, &mut pump);
    assert!(sheet.controls.checked(MODE + 1) && sheet.moving());
    assert_eq!(every(), places);

    // It rests, with the pointer on it and with the pointer gone.
    for (x, y) in [middle(control(SAVE)), beside] {
        pointer.to(x, y);
        wait(1500);
        assert!(!sheet.moving());
        let before = PAINTS.get();
        wait(2000);
        // Only the slow light of a window at rest, as in `e2e_aurora`.
        let rests = (PAINTS.get() - before) / 2;
        assert!(sheet.resting() && rests < 40, "{rests} pictures a second at rest");
    }
    assert!(!sheet.lit());

    // Hidden while it moves: no timer is left.
    let (x, y) = middle(control(SAVE));
    pointer.to(x, y);
    assert!(sheet.moving());
    sheet.window.hide();
    wait(50);
    assert!(!sheet.moving());
    let before = PAINTS.get();
    wait(300);
    assert_eq!(PAINTS.get(), before);
    assert!(top < bottom && left < right);
}

#[test]
fn it_is_still_where_it_has_to_be() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let (pointer, sheet) = (Pointer::new(), open());
    let [left, top, right, bottom] = rect(sheet.hwnd());
    let control = |id: i32| sheet.controls.get(id).unwrap();
    let away = || {
        pointer.to(right + 60, bottom + 60);
        wait(1200);
        assert!(!sheet.moving() && !sheet.lit());
    };
    let bare = (left + 200, top + 40);
    let (x, y) = middle(control(SAVE));

    // A task runs, and the agent may move the pointer: no light follows it. A
    // button still answers.
    away();
    sheet::task(true);
    pointer.to(bare.0, bare.1);
    assert!(!sheet.moving() && !sheet.lit());
    pointer.to(x, y);
    assert!(sheet.moving() && !sheet.lit());
    sheet::task(false);

    // "Moving light" is off: the same.
    away();
    glass::want_wave(false);
    pointer.to(bare.0, bare.1);
    assert!(!sheet.moving() && !sheet.lit());
    pointer.to(x, y);
    assert!(sheet.moving() && !sheet.lit());
    glass::want_wave(true);

    // The page asks for a yes.
    away();
    sheet.guard(true);
    sheet.set(page(&sheet), None);
    for (x, y) in [bare, (x, y)] {
        pointer.to(x, y);
        assert!(!sheet.moving() && !sheet.lit());
    }
    sheet.guard(false);

    // The question comes while everything moves: it has the eyes for itself.
    away();
    pill::register().unwrap();
    pill::create(Box::new(|_| {})).unwrap();
    pointer.to(x, y);
    assert!(sheet.moving() && sheet.lit());
    let question = Question {
        id: "k".into(),
        summary: "press return (send)".into(),
        wait: Duration::from_secs(60),
    };
    assert!(pill::ask(question, true));
    wait(150);
    assert!(!sheet.moving() && !sheet.lit());
    for (x, y) in [bare, (x, y)] {
        pointer.to(x, y);
        assert!(!sheet.moving() && !sheet.lit());
    }
    pill::hide();
    pill::close();
    pointer.to(bare.0, bare.1);
    assert!(sheet.lit(), "and after it");
}

#[test]
fn only_the_window_touched_last_moves_and_other_timers_keep_time() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let (pointer, first) = (Pointer::new(), open());
    let ticks = |moving: bool| {
        let (x, y) = middle(first.controls.get(SAVE).unwrap());
        // SAFETY: a window of this thread.
        unsafe { SetTimer(Some(first.hwnd()), OWN, 30, None) };
        TICKS.set(0);
        let start = Instant::now();
        let mut n = 0;
        while start.elapsed() < Duration::from_millis(1500) {
            if moving {
                // SAFETY: no pointers.
                unsafe { SetCursorPos(x - 40 + n % 80, y) }.unwrap();
                n += 7;
            }
            wait(8);
        }
        // SAFETY: a window of this thread.
        unsafe { KillTimer(Some(first.hwnd()), OWN) }.unwrap();
        TICKS.get()
    };
    let [_, _, right, bottom] = rect(first.hwnd());
    pointer.to(right + 60, bottom + 60);
    wait(1000);
    let paints = PAINTS.get();
    let calm = ticks(false);
    let rests = (PAINTS.get() - paints) * 2 / 3;
    assert!(first.resting() && rests < 40, "{rests} pictures a second at rest");
    let paints = PAINTS.get();
    let busy = ticks(true);
    let frames = PAINTS.get() - paints;
    println!("{calm} ticks at rest, {busy} while it moves, with {frames} frames in 1.5 s");
    assert!(frames > 45, "it moved");
    assert!(busy * 10 >= calm * 9, "{busy} ticks instead of {calm}");

    // Another one is touched: this one is done at once.
    let second = open();
    second.place((760, 200));
    wait(100);
    let (x, y) = middle(second.controls.get(SAVE).unwrap());
    pointer.to(x, y);
    assert!(second.moving() && !first.moving());
}

#[test]
fn enter_shows_and_no_light_runs_where_windows_wants_none() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let (pointer, sheet) = (Pointer::new(), open());
    let [_, _, right, bottom] = rect(sheet.hwnd());
    pointer.to(right + 60, bottom + 60);
    wait(1000);
    assert!(!sheet.moving());

    // Enter presses what has the keyboard, and it shows.
    // SAFETY: a control of this thread.
    unsafe { SetFocus(Some(sheet.controls.get(SAVE).unwrap())) }.unwrap();
    wait(1000);
    assert!(!sheet.moving());
    let told = controls::told(WPARAM(IDOK.0 as usize), &sheet.controls);
    assert!(matches!(told, Told::Pressed(SAVE)));
    wait(60);
    assert!(sheet.moving(), "Enter");
    wait(1500);
    assert!(!sheet.moving());

    // Windows' "no animations", switched on and off while the window is there.
    let wave = || sheet.set_waving(page(&sheet), Some(Mode::Working), wave::Kind::Send, (300, 40));
    sheet.set(page(&sheet), Some(Mode::Working));
    assert!(sheet.running(), "something works");
    sheet.set_lively(false);
    assert!(!sheet.running());
    wave();
    assert!(!sheet.running());
    sheet.set_lively(true);
    assert!(sheet.running());
    sheet.set(page(&sheet), None);
    // The light on the edge goes first.
    wait(600);
    assert!(!sheet.running());
}

#[test]
fn a_window_that_goes_while_it_moves_leaves_nothing_behind() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let (pointer, first) = (Pointer::new(), open());
    let (x, y) = middle(first.controls.get(SAVE).unwrap());
    pointer.to(x, y);
    assert!(first.moving());
    SHEETS.with_borrow_mut(Vec::clear);
    drop(first);
    wait(50);
    let before = PAINTS.get();
    wait(300);
    assert_eq!(PAINTS.get(), before);
    // The next one moves as if it were the first.
    let second = open();
    let (x, y) = middle(second.controls.get(LATER).unwrap());
    pointer.to(x, y);
    assert!(second.moving());
}

#[test]
fn a_key_being_typed_outlives_a_change_of_how_much_moves() {
    use settings_window::{ENTRY, KEY_SET};
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    settings_window::register().unwrap();
    settings_window::open(settings_window::Host {
        settings: Box::new(Settings::default),
        save: Box::new(|_| Ok(())),
        keys: Box::new(secrets::Fake::default()),
        keys_changed: Box::new(|| ()),
        pending: Box::new(|_| Vec::new()),
        busy: Box::new(|| false),
        ask_again: Box::new(|| ()),
        ask: Box::new(|| ()),
        browse: Box::new(|_| Ok(())),
        key_field: Box::new(|_| ()),
        forget: Box::new(|| Ok(())),
        memory: Box::new(Default::default),
        erase: Box::new(|| Ok(())),
        act: Box::new(|_| Ok(())),
        open_file: Box::new(|| Ok(())),
    })
    .unwrap();
    // SAFETY: a static name.
    let hwnd = unsafe { FindWindowW(SETTINGS_CLASS, None) }.unwrap();
    let control = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) };
    let click = |id: i32| {
        // SAFETY: a control of this thread; no pointers.
        unsafe { SendMessageW(control(id).unwrap(), BM_CLICK, None, None) };
        wait(100);
    };
    wait(300);
    click(settings_window::PAGE + 1);
    click(KEY_SET);
    let field = control(ENTRY).expect("the field for a key");
    // SAFETY: controls of this thread; no pointers.
    unsafe {
        for letter in "abc".encode_utf16() {
            SendMessageW(field, WM_CHAR, Some(WPARAM(letter.into())), None);
        }
        SendMessageW(
            hwnd,
            WM_SETTINGCHANGE,
            Some(WPARAM(SPI_SETCLIENTAREAANIMATION.0 as usize)),
            None,
        );
        wait(100);
        assert_eq!((control(ENTRY).ok(), GetWindowTextLengthW(field)), (Some(field), 3));
    }
    settings_window::close();
}
