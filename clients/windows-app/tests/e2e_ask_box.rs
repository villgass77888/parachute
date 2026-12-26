//! The ask box in its own window, used by the user and by the agent.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows the box
//! for a few seconds, clicks only on it and moves it once. Nothing is saved
//! or sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_client_core::protocol::Mode;
use freefall_windows::keys::EXTRA_INFO;
use freefall_windows_app::ask_box::{Hears, View};
use freefall_windows_app::shell::{Command, Event, MODES};
use freefall_windows_app::win::ask_box::{self, CANCEL, CLOSE, FIELD, Host, MODE_FIRST, SEND, STOP, TALK};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, INPUT, INPUT_0, INPUT_MOUSE, IsWindowEnabled, MOUSE_EVENT_FLAGS, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, DispatchMessageW, FindWindowW, GetCursorPos, GetDlgItem, GetForegroundWindow, GetWindowRect,
    GetWindowTextW, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, SendMessageW, SetCursorPos, WM_CHAR,
    WindowFromPoint,
};

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn wait(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn place(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    r
}

struct Opened {
    hwnd: HWND,
    view: Rc<RefCell<View>>,
    told: Rc<RefCell<Vec<Event>>>,
}

impl Opened {
    fn control(&self, id: i32) -> Option<HWND> {
        // SAFETY: our own window.
        unsafe { GetDlgItem(Some(self.hwnd), id) }.ok()
    }

    fn click(&self, id: i32, extra: usize) -> Vec<Event> {
        let control = self.control(id).unwrap();
        let r = place(control);
        // Windows gives a click on what is off to the window behind it.
        // SAFETY: any handle may be asked.
        let on = match unsafe { IsWindowEnabled(control) }.as_bool() {
            true => control,
            false => self.hwnd,
        };
        let at = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        click::click(on, at, extra, &mut pump);
        wait(50);
        let mut told = self.told.take();
        told.retain(|e| *e != Event::TurnedAway);
        told
    }

    fn typed(&self) -> String {
        let mut text = [0; 100];
        // SAFETY: a buffer that outlives the call.
        let length = unsafe { GetWindowTextW(self.control(FIELD).unwrap(), &mut text) } as usize;
        String::from_utf16_lossy(&text[..length])
    }

    /// There is more than one colour in the field.
    fn says_something(&self) -> bool {
        let field = self.control(FIELD).unwrap();
        // SAFETY: a control of this thread; its device context goes back.
        unsafe {
            let dc = GetDC(Some(field));
            let first = GetPixel(dc, 0, 0);
            let other = (0..150).any(|x| (0..20).any(|y| GetPixel(dc, x, y) != first));
            ReleaseDC(Some(field), dc);
            other
        }
    }

    fn chosen(&self) -> Vec<bool> {
        let on = |n: usize| {
            let button = self.control(MODE_FIRST + n as i32).unwrap();
            // SAFETY: a control of this thread; no pointers.
            unsafe { SendMessageW(button, BM_GETCHECK, None, None) }.0 == 1
        };
        (0..MODES.len()).map(on).collect()
    }

    fn visible(&self) -> bool {
        // SAFETY: our own window.
        unsafe { IsWindowVisible(self.hwnd) }.as_bool()
    }
}

/// Take it by its top and move it, as a hand would. From another thread:
/// Windows keeps this one busy until the button is up.
fn drag(on: HWND, from: POINT, by: (i32, i32)) {
    let on = on.0 as isize;
    let hand = std::thread::spawn(move || {
        let button = |flags: MOUSE_EVENT_FLAGS| {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: flags,
                        ..Default::default()
                    },
                },
            };
            // SAFETY: an input record that outlives the call.
            assert_eq!(unsafe { SendInput(&[input], size_of::<INPUT>() as i32) }, 1);
            std::thread::sleep(Duration::from_millis(60));
        };
        // SAFETY: valid out pointers and plain numbers.
        unsafe {
            let (mut before, mut now) = (POINT::default(), POINT::default());
            GetCursorPos(&mut before).unwrap();
            SetCursorPos(from.x, from.y).unwrap();
            std::thread::sleep(Duration::from_millis(60));
            GetCursorPos(&mut now).unwrap();
            assert_eq!(now, from, "something else moves the pointer");
            assert_eq!(WindowFromPoint(from).0 as isize, on, "another window is in the way");
            button(MOUSEEVENTF_LEFTDOWN);
            for step in 1..=10 {
                let _ = SetCursorPos(from.x + by.0 * step / 10, from.y + by.1 * step / 10);
                std::thread::sleep(Duration::from_millis(15));
            }
            button(MOUSEEVENTF_LEFTUP);
            let _ = SetCursorPos(before.x, before.y);
        }
    });
    while !hand.is_finished() {
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    hand.join().unwrap();
    wait(50);
}

/// The box as the app makes it, hidden.
fn created() -> Opened {
    let view = Rc::new(RefCell::new(View {
        mode: MODES[0],
        meaning: "Nothing is clicked or typed.",
        who: "Everything stays on this computer.".into(),
        state: "Ready. Nothing is running.".into(),
        busy: false,
        answer: String::new(),
        problem: None,
        help: None,
        hears: None,
        shortcut: "Ctrl+Alt+Space opens this box".into(),
        chip: "Ready",
        asked: None,
        no_model: false,
        drive: false,
    }));
    let told = Rc::new(RefCell::new(Vec::new()));
    ask_box::register().unwrap();
    ask_box::create(Host {
        view: Box::new({
            let view = view.clone();
            move || view.borrow().clone()
        }),
        tell: Box::new({
            let told = told.clone();
            move |event| told.borrow_mut().push(event)
        }),
    })
    .unwrap();
    // SAFETY: a static name.
    let hwnd = unsafe { FindWindowW(ask_box::WINDOW_CLASS, None) }.unwrap();
    Opened { hwnd, view, told }
}

#[test]
fn what_is_typed_stays_moving_is_remembered_and_the_agent_changes_nothing() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let b = created();
    ask_box::show_quietly(false);
    wait(200);
    assert!(b.visible());
    b.told.take();
    assert!(b.says_something(), "what the field is for");

    // What is typed stays while a task starts and ends.
    let field = b.control(FIELD).unwrap();
    for letter in "hello".encode_utf16() {
        // SAFETY: a control of this thread; no pointers.
        unsafe { SendMessageW(field, WM_CHAR, Some(WPARAM(letter.into())), Some(LPARAM(0))) };
    }
    {
        let mut v = b.view.borrow_mut();
        (v.busy, v.chip) = (true, "Working");
        v.state = "Working on your request".into();
        v.asked = Some("open the notes".into());
    }
    ask_box::refresh();
    wait(100);
    assert!(b.control(SEND).is_none() && b.control(STOP).is_some());
    assert!(b.control(MODE_FIRST).is_none(), "the mode stays as it is");
    assert_eq!((b.typed().as_str(), b.control(FIELD)), ("hello", Some(field)));
    let stop = [Event::StopPressed];
    assert_eq!(b.click(STOP, EXTRA_INFO), stop, "a stop counts from everyone");
    {
        let mut v = b.view.borrow_mut();
        (v.busy, v.chip, v.asked) = (false, "Done", None);
        v.answer = "It is open.".into();
    }
    ask_box::refresh();
    wait(100);
    assert_eq!((b.typed().as_str(), b.control(FIELD)), ("hello", Some(field)));

    // The agent chooses no mode, closes nothing, and says that it asks.
    let first: Vec<bool> = (0..MODES.len()).map(|n| n == 0).collect();
    assert_eq!(b.chosen(), first);
    assert_eq!(b.click(MODE_FIRST + 1, EXTRA_INFO), []);
    assert_eq!(b.chosen(), first, "and the box does not say otherwise");
    assert_eq!(b.click(CLOSE, EXTRA_INFO), []);
    assert!(b.visible());
    let ask = |by_agent| Event::Ask {
        text: "hello".into(),
        by_agent,
    };
    assert_eq!(b.click(SEND, EXTRA_INFO), [ask(true)]);
    assert_eq!(b.click(SEND, 0), [ask(false)]);

    // The user chooses; until the app agrees the old one is shown.
    let chose = b.click(MODE_FIRST + 1, 0);
    assert_eq!(chose, [Event::Menu(Command::Mode(MODES[1]))]);
    assert_eq!(b.chosen(), first);
    b.view.borrow_mut().mode = MODES[1];
    ask_box::refresh();
    assert!(b.chosen()[1] && !b.chosen()[0]);
    let drive = MODES.iter().position(|m| *m == Mode::Drive).unwrap() as i32;
    assert_eq!(b.click(MODE_FIRST + drive, 0), [], "it cannot be chosen here");
    assert!(b.chosen()[1]);

    // Moved by its top it stays there, whatever it says next.
    let corner = place(b.hwnd);
    let top = POINT {
        x: corner.left + 170,
        y: corner.top + 28,
    };
    drag(b.hwnd, top, (-240, -120));
    let moved = place(b.hwnd);
    let by = (moved.left - corner.left, moved.top - corner.top);
    assert!((by.0 + 240).abs() < 8 && (by.1 + 120).abs() < 8, "{by:?}");
    b.view.borrow_mut().answer = "It is open.\n".repeat(6);
    ask_box::refresh();
    wait(50);
    let now = place(b.hwnd);
    assert!(now.bottom - now.top > moved.bottom - moved.top, "it is higher");
    assert_eq!((now.left, now.top), (moved.left, moved.top));

    // Closed and opened again it is back in its corner.
    b.click(CLOSE, 0);
    assert!(!b.visible());
    ask_box::show_quietly(false);
    wait(50);
    let back = place(b.hwnd);
    assert_eq!((back.right, back.bottom), (corner.right, corner.bottom));
    ask_box::close();
}

/// No microphone is opened here: the test says how loud it is.
#[test]
fn while_the_user_speaks_the_field_gives_way_and_comes_back_as_it_was() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let b = created();
    ask_box::open(false);
    wait(300);
    let field = b.control(FIELD).unwrap();
    for letter in "hello".encode_utf16() {
        // SAFETY: a control of this thread; no pointers.
        unsafe { SendMessageW(field, WM_CHAR, Some(WPARAM(letter.into())), Some(LPARAM(0))) };
    }
    let hears = |by_key: Option<bool>| {
        b.view.borrow_mut().hears = by_key.map(|by_key| Hears { open: true, by_key });
        ask_box::refresh();
        for n in 0..20 {
            ask_box::level(n as f32 / 20.0);
            wait(15);
        }
    };
    // SAFETY: no arguments; the focus of this thread.
    let (in_front, focus) = (|| unsafe { GetForegroundWindow() } == b.hwnd, || unsafe { GetFocus() });
    // Windows gives the front to what the user clicks.
    b.click(FIELD, 0);
    assert!(in_front() && Some(focus()) == b.control(FIELD));

    hears(Some(false));
    assert!(b.control(FIELD).is_none() && b.control(SEND).is_none());
    assert_eq!(Some(focus()), b.control(TALK), "Enter ends it");
    assert_eq!(b.click(TALK, EXTRA_INFO), [], "not from the agent");
    assert_eq!(b.click(TALK, 0), [Event::TalkClicked]);
    assert_eq!(b.click(CANCEL, 0), [Event::TalkCancelled]);

    hears(None);
    assert_eq!(b.typed(), "hello");
    assert_eq!(Some(focus()), b.control(FIELD));

    // The keys are held down: a Space must find no button.
    hears(Some(true));
    assert!(b.control(TALK).is_none() && b.control(CANCEL).is_some());
    assert_eq!(focus(), b.hwnd);
    hears(None);
    assert_eq!(b.typed(), "hello");
    ask_box::close();
}
