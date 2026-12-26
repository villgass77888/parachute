//! One of each part of the glass look in a real window: the real controls
//! under the picture, used with the keyboard and the pointer.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows a small
//! window for a few seconds and clicks only on it; its keys are messages to
//! its own controls. Nothing is saved or sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use freefall_windows_app::glass::Icon;
use freefall_windows_app::layout::{Dot, Field, Flow, Font, Ink, Kind, Page};
use freefall_windows_app::win::controls::{Told, told};
use freefall_windows_app::win::sheet::{Form, STYLE, Sheet};
use freefall_windows_app::win::window::{self, Spec};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID, UIA_CheckBoxControlTypeId,
    UIA_EditControlTypeId, UIA_RadioButtonControlTypeId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, GetCursorPos, GetWindowRect, MSG, PM_REMOVE, PeekMessageW, SendMessageW,
    SetForegroundWindow, TranslateMessage, WM_CHAR, WM_COMMAND, WM_KEYDOWN, WM_KEYUP, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WindowFromPoint,
};
use windows::core::w;

// Not from 1: Windows sends 1 and 2 for Enter and Esc.
const FIELD: i32 = 100 + 1;
const SEND: i32 = 100 + 2;
const MODE: i32 = 100 + 3;
const SWITCH: i32 = 100 + 6;
const LINES: i32 = 100 + 7;
const CLOSE: i32 = 100 + 8;
const SAVE: i32 = 100 + 9;
const LATER: i32 = 100 + 10;
const NEVER: i32 = 100 + 11;

thread_local! {
    static SHEET: RefCell<Option<Rc<Sheet>>> = const { RefCell::new(None) };
    static PRESSED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static OTHER: RefCell<Vec<(i32, u32)>> = const { RefCell::new(Vec::new()) };
}

fn sheet() -> Option<Rc<Sheet>> {
    SHEET.try_with(|s| s.borrow().clone()).ok().flatten()
}

extern "system" fn procedure(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(sheet) = sheet().filter(|s| s.hwnd() == hwnd) {
        if let Some(answer) = sheet.message(msg, wparam, lparam) {
            return answer;
        }
        if msg == WM_COMMAND {
            match told(wparam, &sheet.controls) {
                Told::Pressed(id) => PRESSED.with_borrow_mut(|p| p.push(id)),
                Told::Escape => PRESSED.with_borrow_mut(|p| p.push(-1)),
                Told::Other(id, code) => OTHER.with_borrow_mut(|o| o.push((id, code))),
            }
            return LRESULT(0);
        }
    }
    // SAFETY: default handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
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

/// The window that the pointer is over.
fn under() -> Option<HWND> {
    let mut at = POINT::default();
    // SAFETY: a valid out pointer; any place may be asked for its window.
    unsafe {
        GetCursorPos(&mut at).ok()?;
        Some(WindowFromPoint(at))
    }
}

fn wait() {
    for _ in 0..20 {
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `more`: another button in front, and another word on the last one.
fn page(sheet: &Sheet, more: bool) -> Page {
    let m = sheet.sizes();
    let mut f = Flow::new(&m, false, (24, 376), 64);
    f.text(20, Font::Title, Ink::Text, "One of each part");
    f.gap(12);
    let field = Field {
        large: true,
        secret: false,
        hint: "Type here".into(),
        room: 60,
    };
    f.put(FIELD, Kind::Field(field), "What to do", [24, f.y, 352, 56]);
    f.put(SEND, Kind::Round(Icon::Send), "Send", [328, f.y + 8, 40, 40]);
    f.y += 56 + 16;
    f.segments(&[
        (MODE, "First", true, false),
        (MODE + 1, "Second", false, false),
        (MODE + 2, "Third", false, true),
    ]);
    f.gap(16);
    f.put(SWITCH, Kind::Switch, "Remember things", [24, f.y, 44, 24]);
    f.put(21, Kind::Chip(Dot::Live), "Working", [280, f.y, 90, 24]);
    f.gap(40);
    f.put(
        LINES,
        Kind::Area("Lines"),
        &"A line to read.\n".repeat(20),
        [24, f.y, 352, 100],
    );
    f.y += 112;
    f.put(CLOSE, Kind::IconButton(Icon::Close), "Close", [340, 16, 36, 36]);
    let left = f.button(
        SAVE,
        Kind::Main(None),
        if more { "Saved" } else { "Save" },
        376,
        (f.y, 40),
    );
    f.button(LATER, Kind::Quiet(Some(Icon::Next)), "Later", left - 8, (f.y, 40));
    f.put(NEVER, Kind::QuietSmall(None), "Never", [24, f.y, 90, 32]).off = true;
    f.y += 40;
    let mut page = f.page(400, 24);
    if more {
        // The first in the order of Tab too.
        let last = page.parts.iter().position(|p| p.id == CLOSE).unwrap();
        let close = page.parts.remove(last);
        page.parts.insert(0, close);
    }
    page
}

fn key(sheet: &Sheet, key: VIRTUAL_KEY) {
    let on = sheet.controls.get(sheet.controls.focused()).unwrap_or(sheet.hwnd());
    for (message, how) in [(WM_KEYDOWN, 1), (WM_KEYUP, 0xC000_0001_u32)] {
        let msg = MSG {
            hwnd: on,
            message,
            wParam: WPARAM(key.0.into()),
            lParam: LPARAM(how as i32 as isize),
            ..Default::default()
        };
        if !sheet.controls.takes(&msg) {
            // SAFETY: a message for a control of this thread.
            unsafe { DispatchMessageW(&msg) };
        }
        pump();
    }
}

fn pressed() -> Vec<i32> {
    PRESSED.take()
}

#[test]
fn every_part_is_a_real_control_that_the_keyboard_and_the_pointer_use() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    window::register(w!("PartsTest"), Some(procedure)).unwrap();
    let window = window::create(&Spec {
        class: w!("PartsTest"),
        title: w!("parts test"),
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
    let new = Rc::new(Sheet::new(window, 96, form).unwrap());
    SHEET.set(Some(new.clone()));
    let sheet = new;
    sheet.set(page(&sheet, false), Some(freefall_windows_app::aurora::Mode::Working));
    sheet.place((300, 200));
    assert!(sheet.window.show_as(true, true));
    wait();
    // SAFETY: our own window; it fails when Windows gives the front to nobody.
    unsafe {
        let _ = SetForegroundWindow(sheet.hwnd());
    }
    let c = &sheet.controls;

    // Tab goes through what can be used, in order; one of the choices.
    c.focus(FIELD);
    let mut order = vec![c.focused()];
    for _ in 0..8 {
        key(&sheet, VK_TAB);
        order.push(c.focused());
    }
    assert_eq!(
        order,
        [FIELD, SEND, MODE, SWITCH, LINES, CLOSE, SAVE, LATER, FIELD],
        "not the one that is off"
    );
    // The arrow keys choose, and jump over what cannot be chosen.
    c.focus(MODE);
    assert!(pressed().is_empty(), "coming to it chooses nothing");
    key(&sheet, VK_RIGHT);
    assert_eq!(
        (c.focused(), c.checked(MODE + 1), c.checked(MODE)),
        (MODE + 1, true, false)
    );
    key(&sheet, VK_RIGHT);
    assert_eq!((c.focused(), c.checked(MODE)), (MODE, true), "around");
    // The window is told, so that it can act on it.
    let other = OTHER.take();
    assert!(
        other.contains(&(MODE + 1, 0)) && other.contains(&(MODE, 0)),
        "{other:?}"
    );
    // Space and Enter press the one that has the keyboard.
    c.focus(LATER);
    key(&sheet, VK_SPACE);
    assert_eq!(pressed(), [LATER], "Space");
    key(&sheet, VK_RETURN);
    assert_eq!(pressed(), [LATER], "Enter");
    c.focus(SWITCH);
    key(&sheet, VK_SPACE);
    assert!(c.checked(SWITCH));

    // The pointer.
    let middle = |id: i32| {
        let mut r = RECT::default();
        let hwnd = c.get(id).unwrap();
        // SAFETY: a control of this thread and a valid out pointer.
        unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
        let at = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        (hwnd, at)
    };
    for id in [SAVE, SEND, CLOSE] {
        let (hwnd, at) = middle(id);
        click::click(hwnd, at, 0, &mut pump);
        assert_eq!(pressed(), [id]);
    }
    let (hwnd, at) = middle(MODE + 1);
    click::click(hwnd, at, 0, &mut pump);
    assert!(c.checked(MODE + 1) && !c.checked(MODE));

    // Beside the lines: one page down.
    let state = |id: i32| {
        let page = page(&sheet, false);
        let n = page.parts.iter().position(|p| p.id == id).unwrap();
        c.states(&page, under())[n].clone()
    };
    let (from, _) = state(LINES).seen.expect("more lines than fit");
    let mut r = RECT::default();
    // SAFETY: our own window and a valid out pointer.
    unsafe { GetWindowRect(c.get(LINES).unwrap(), &mut r) }.unwrap();
    let strip = POINT {
        x: r.right + 8,
        y: r.bottom - 4,
    };
    click::click(sheet.hwnd(), strip, 0, &mut pump);
    assert!(state(LINES).seen.unwrap().0 > from, "it went down");

    // What screen readers are told.
    // SAFETY: COM is ready on this thread (`Runtime`); live objects.
    let said = |id: i32| unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let e = uia.ElementFromHandle(c.get(id).unwrap()).unwrap();
        (e.CurrentName().unwrap().to_string(), e.CurrentControlType().unwrap())
    };
    let kinds: [(i32, &str, UIA_CONTROLTYPE_ID); 6] = [
        (SEND, "Send", UIA_ButtonControlTypeId),
        (CLOSE, "Close", UIA_ButtonControlTypeId),
        (MODE, "First", UIA_RadioButtonControlTypeId),
        (SWITCH, "Remember things", UIA_CheckBoxControlTypeId),
        (FIELD, "What to do", UIA_EditControlTypeId),
        (LINES, "Lines", UIA_EditControlTypeId),
    ];
    for (id, name, kind) in kinds {
        assert_eq!(said(id), (name.to_string(), kind));
    }

    // Another page: what stays keeps its words, its state and the keyboard.
    c.focus(FIELD);
    for letter in "hello".encode_utf16() {
        // SAFETY: a control of this thread; no pointers.
        unsafe { SendMessageW(c.get(FIELD).unwrap(), WM_CHAR, Some(WPARAM(letter.into())), None) };
    }
    let field = c.get(FIELD);
    sheet.set(page(&sheet, true), None);
    wait();
    assert_eq!(
        (c.typed(FIELD).as_str(), c.get(FIELD), c.focused()),
        ("hello", field, FIELD)
    );
    assert_eq!(said(SAVE).0, "Saved");
    c.focus(CLOSE);
    key(&sheet, VK_TAB);
    assert_eq!(c.focused(), FIELD, "the new order");
    drop(sheet);
    SHEET.take();
}
