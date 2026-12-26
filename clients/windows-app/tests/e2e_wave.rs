//! The wave on the real desktop: it is only a picture. Everything is there
//! at once behind it, and no button counts before it can be seen.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows our own
//! windows for a few seconds and clicks only on them. Nothing is saved or
//! sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;
#[path = "common/top.rs"]
mod top;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_client_core::consent::Request;
use freefall_windows::keys::EXTRA_INFO;
use freefall_windows_app::ask_box::{ANSWER, CLOSE, COPY, FIELD, SEND, STOP, View};
use freefall_windows_app::hotkey;
use freefall_windows_app::pill::Question;
use freefall_windows_app::secrets;
use freefall_windows_app::settings::Settings;
use freefall_windows_app::shell::{Event, MODES};
use freefall_windows_app::win::{SETTINGS_CLASS, ask_box, glass, pages, pill, settings_window};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, GetDlgItem, GetLayeredWindowAttributes, GetWindowDisplayAffinity, GetWindowRect,
    GetWindowTextW, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, PostMessageW, SendMessageW, WDA_EXCLUDEFROMCAPTURE,
    WM_APP, WM_CHAR, WM_KEYDOWN,
};

/// Longer than every wave.
const OVER: u64 = 2600;

/// As the app's own loop does it.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if !ask_box::takes(&msg) && !pages::takes(&msg) && !settings_window::takes(&msg) {
                DispatchMessageW(&msg);
            }
        }
    }
}

fn wait(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

struct Opened {
    hwnd: HWND,
    view: Rc<RefCell<View>>,
    told: Rc<RefCell<Vec<Event>>>,
}

impl Opened {
    fn new() -> Opened {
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
        ask_box::create(ask_box::Host {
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
        ask_box::show_quietly(false);
        wait(300);
        told.take();
        Opened { hwnd, view, told }
    }

    fn control(&self, id: i32) -> Option<HWND> {
        // SAFETY: our own window.
        unsafe { GetDlgItem(Some(self.hwnd), id) }.ok()
    }

    fn click(&self, id: i32, extra: usize) -> Vec<Event> {
        let (control, mut r) = (self.control(id).unwrap(), RECT::default());
        // SAFETY: our own control and a valid out pointer.
        unsafe { GetWindowRect(control, &mut r) }.unwrap();
        let at = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        click::click(control, at, extra, &mut pump);
        self.told()
    }

    fn told(&self) -> Vec<Event> {
        pump();
        let mut told = self.told.take();
        told.retain(|e| *e != Event::TurnedAway);
        told
    }

    /// To the field, as the keyboard does it.
    fn key(&self, msg: u32, key: usize) {
        // SAFETY: a control of this thread; no pointers.
        unsafe { PostMessageW(self.control(FIELD), msg, WPARAM(key), LPARAM(0)) }.unwrap();
        pump();
    }

    /// How solid a field is, to 255.
    fn solid(&self, id: i32) -> u8 {
        let (mut key, mut alpha, mut flags) = (COLORREF(0), 0, Default::default());
        let control = self.control(id).unwrap();
        // SAFETY: a layered control of this thread and valid out pointers.
        unsafe { GetLayeredWindowAttributes(control, Some(&mut key), Some(&mut alpha), Some(&mut flags)) }.unwrap();
        alpha
    }

    fn typed(&self) -> String {
        let mut text = [0; 100];
        // SAFETY: a buffer that outlives the call.
        let length = unsafe { GetWindowTextW(self.control(FIELD).unwrap(), &mut text) } as usize;
        String::from_utf16_lossy(&text[..length])
    }

    fn works(&self) {
        {
            let mut v = self.view.borrow_mut();
            (v.busy, v.chip) = (true, "Working");
            v.state = "Working on your request".into();
            v.asked = Some("open the notes".into());
        }
        ask_box::refresh();
    }

    fn done(&self) {
        {
            let mut v = self.view.borrow_mut();
            (v.busy, v.chip, v.asked) = (false, "Done", None);
            v.answer = "It is open.".into();
        }
        ask_box::refresh();
    }
}

fn ask(text: &str, by_agent: bool) -> Vec<Event> {
    let text = text.into();
    vec![Event::Ask { text, by_agent }]
}

#[test]
fn it_is_only_a_picture_and_what_cannot_be_seen_does_not_count() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    let b = Opened::new();
    for letter in "hello".encode_utf16() {
        b.key(WM_CHAR, letter.into());
    }
    assert_eq!((b.typed().as_str(), b.solid(FIELD)), ("hello", 255));
    assert_eq!(b.click(SEND, 0), ask("hello", false));

    // It runs. The page is the new one already, and a stop counts at once.
    b.works();
    assert!(ask_box::waving(), "are animations off in Windows?");
    assert_eq!(b.solid(FIELD), 1, "the picture has its words");
    assert!(b.control(SEND).is_none() && b.control(STOP).is_some());
    let mut affinity = 0;
    // SAFETY: our own window and a valid out pointer.
    unsafe { GetWindowDisplayAffinity(b.hwnd, &mut affinity) }.unwrap();
    assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0, "it is in no frame");
    assert_eq!(b.click(STOP, EXTRA_INFO), [Event::StopPressed]);
    assert!(ask_box::waving());
    // Letters are not lost, and can be seen. What was there is selected when
    // the field gets the keyboard back, so they replace it.
    b.key(WM_CHAR, 'x' as usize);
    assert_eq!((b.typed().as_str(), b.solid(FIELD)), ("x", 255));
    wait(OVER);
    assert!(!ask_box::waving());

    // Nothing is sent before one can see who receives it.
    b.done();
    assert!(ask_box::waving());
    b.key(WM_KEYDOWN, VK_RETURN.0.into());
    assert_eq!(b.told(), []);
    assert_eq!(b.click(SEND, 0), [], "neither with the pointer");
    assert_eq!(b.click(SEND, EXTRA_INFO), []);
    assert!(ask_box::waving());
    wait(OVER);
    assert_eq!((b.solid(FIELD), b.solid(ANSWER)), (255, 255));
    assert!(b.control(COPY).is_some());
    let text = b.typed();
    assert_eq!(b.click(SEND, 0), ask(&text, false));
    b.key(WM_KEYDOWN, VK_RETURN.0.into());
    assert_eq!(b.told(), ask(&text, false));

    // It closes at once, and comes back without it.
    b.works();
    assert!(ask_box::waving());
    b.click(CLOSE, 0);
    // SAFETY: our own window.
    assert!(!unsafe { IsWindowVisible(b.hwnd) }.as_bool() && !ask_box::waving());
    ask_box::show_quietly(false);
    wait(300);
    assert_eq!(b.solid(FIELD), 255);

    // The question before a risky step has the eyes for itself.
    pill::register().unwrap();
    pill::create(Box::new(|_| {})).unwrap();
    b.done();
    wait(100);
    assert!(ask_box::waving());
    let question = Question {
        id: "k".into(),
        summary: "press return (send)".into(),
        wait: Duration::from_secs(60),
    };
    assert!(pill::ask(question, true));
    wait(60);
    assert!(!ask_box::waving());
    assert_eq!(b.solid(FIELD), 255);
    b.works();
    assert!(!ask_box::waving(), "nor does one start");
    pill::hide();
    pill::close();

    // Switched off, there is none.
    glass::want_wave(false);
    b.done();
    assert!(!ask_box::waving());
    assert_eq!(b.solid(FIELD), 255);
    assert_eq!(b.click(SEND, 0), ask(&text, false));
    ask_box::close();
}

#[test]
fn the_settings_send_it_when_they_are_saved() {
    use settings_window::{DRIVE, DRIVE_NO, OPEN_KEY, PAGE, SHORTCUTS};
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    settings_window::register().unwrap();
    let kept = Rc::new(RefCell::new(Settings::default()));
    let saved = Rc::new(RefCell::new(0));
    settings_window::open(settings_window::Host {
        settings: Box::new({
            let kept = kept.clone();
            move || kept.borrow().clone()
        }),
        save: Box::new({
            let (kept, saved) = (kept.clone(), saved.clone());
            move |new| {
                kept.replace(new);
                *saved.borrow_mut() += 1;
                Ok(())
            }
        }),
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
    top::bring(hwnd, &mut pump);
    // SAFETY: our own window.
    let control = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) }.unwrap();
    let click = |id: i32| {
        let mut r = RECT::default();
        // SAFETY: our own control and a valid out pointer.
        unsafe { GetWindowRect(control(id), &mut r) }.unwrap();
        let at = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        click::click(control(id), at, 0, &mut pump);
        pump();
    };
    wait(300);
    // Shortcuts: there everything on the page is saved with one button.
    click(PAGE + 4);
    wait(300);
    click(SHORTCUTS);
    assert_eq!(*saved.borrow(), 1);
    assert!(settings_window::waving());
    click(SHORTCUTS);
    assert_eq!(*saved.borrow(), 1, "once, however fast one presses");

    // What is typed meanwhile can be seen: it is over at once.
    let typed = |unit: char| {
        // SAFETY: a control of this thread; no pointers.
        unsafe { SendMessageW(control(OPEN_KEY), WM_CHAR, Some(WPARAM(unit as usize)), Some(LPARAM(0))) };
    };
    typed('C');
    assert!(!settings_window::waving());
    // SAFETY: a control of this thread; no pointers.
    unsafe { SendMessageW(control(OPEN_KEY), EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
    "Ctrl+Alt+K".chars().for_each(typed);
    click(SHORTCUTS);
    assert_eq!(*saved.borrow(), 2);
    assert_eq!(kept.borrow().hotkey_open, hotkey::Hotkey::parse("Ctrl+Alt+K").unwrap());
    wait(OVER);
    assert!(!settings_window::waving());

    // None on the way to a question, and none for its answer.
    for id in [PAGE + 3, DRIVE, DRIVE_NO] {
        click(id);
        assert!(!settings_window::waving(), "{id}");
        wait(200);
    }
    assert_eq!(*saved.borrow(), 2);
    settings_window::close();
}

#[test]
fn none_is_where_a_yes_is_given() {
    if !real_desktop() {
        return;
    }
    const MAIN: usize = 100;
    const BACK: usize = 101;
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    glass::want_wave(true);
    pages::register().unwrap();
    let names = vec!["Anthropic".to_string()];
    let request = Request {
        recipients: names.clone(),
        new: names,
        first_time: true,
    };
    pages::open(request, false, Box::new(|_| Ok(())), Box::new(|_| ())).unwrap();
    // SAFETY: a static name.
    let hwnd = unsafe { FindWindowW(pages::PAGES_CLASS, None) }.unwrap();
    let mut drawn = 0;
    let mut press = |id: usize| {
        drawn += 1;
        // SAFETY: our own window; no pointers.
        unsafe { SendMessageW(hwnd, WM_APP + 1, Some(WPARAM(id | drawn << 16)), Some(LPARAM(5000))) };
        pages::waving()
    };
    wait(300);
    assert!(!press(MAIN), "to the companies");
    assert!(!press(MAIN), "from them");
    wait(300);
    println!("stopping, back to the companies: {}", press(BACK));
    assert!(!pages::waving());
    assert!(!press(MAIN));
    wait(300);
    assert!(press(MAIN), "a yes was stored: to the checks");
    pages::close();
}
