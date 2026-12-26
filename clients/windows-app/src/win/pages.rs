//! The window that shows [`crate::first_run`]: the pages before the first
//! request, and the question when someone new would receive data.
//!
//! Text and buttons are Windows' own controls, so Tab, Enter, Esc and a screen
//! reader work. [`crate::consent_page`] says where they are.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use freefall_client_core::consent::Request;
use freefall_windows::capability::Capability;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowRect, MSG, PostMessageW, SetForegroundWindow, SetWindowTextW, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_DPICHANGED, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOREDIRECTIONBITMAP,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::app::window_icons;
use super::controls::{Told, told};
use super::sheet::{Form, STYLE, Sheet};
use super::tray::Icon;
use super::window::{self, Monitor, Spec};
use crate::ask_box::keep_inside;
use crate::consent_page::{self, BACK, HEADER, LEAVE, MAIN};
use crate::first_run::{Outcome, Page, Pages, Press};
use crate::wave::{self, Kind};

pub const PAGES_CLASS: PCWSTR = w!("ParachutePages");

const FORM: Form = Form {
    radius: 28,
    header: HEADER,
    half: false,
    at_once: &[LEAVE],
    with: &[],
};

/// A button was pressed: its id and page, and how long the page was there. It
/// is posted, because the answer destroys the very button that sent it.
const PRESSED: u32 = WM_APP + 1;
/// The checks are done.
const CHECKED: u32 = WM_APP + 2;

type Store = Box<dyn Fn(&[String]) -> Result<(), String>>;
type Closed = Box<dyn Fn(bool)>;

struct Open {
    sheet: Sheet,
    pages: RefCell<Pages>,
    /// All pages come, not only the one that names the companies.
    first_time: bool,
    icons: RefCell<Option<[Icon; 2]>>,
    /// Counts the pages drawn: a press for an earlier one is dropped.
    drawn: Cell<u16>,
    shown: Cell<Instant>,
    checks: RefCell<Option<Receiver<Capability>>>,
    store: Store,
    closed: Closed,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(PAGES_CLASS, Some(pages_proc))
}

/// Ask `request`. `store` keeps a yes; `closed` is told whether one was kept.
/// When the question is on screen already, it only comes to the front.
/// `capturing`: a task may still be on its way out.
pub fn open(request: Request, capturing: bool, store: Store, closed: Closed) -> Result<(), String> {
    if let Some(open) = current() {
        open.front();
        return Ok(());
    }
    let window = window::create(&Spec {
        class: PAGES_CLASS,
        title: w!("Parachute"),
        style: STYLE,
        ex_style: WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    let at = window::pointer_monitor();
    let open = Rc::new(Open {
        first_time: request.first_time,
        pages: RefCell::new(Pages::new(request)),
        icons: RefCell::new(window_icons(window.hwnd)),
        sheet: Sheet::new(window, at.dpi, FORM)?,
        drawn: Cell::new(0),
        shown: Cell::new(Instant::now()),
        checks: RefCell::new(None),
        store,
        closed,
    });
    OPEN.set(Some(open.clone()));
    open.layout(&at, None);
    open.centre(&at);
    if !open.sheet.window.show(capturing) {
        OPEN.take();
        return Err("The question cannot be shown while a task runs. Try again.".into());
    }
    open.sheet.appear();
    // A press is too soon counted from now, when the page can be read.
    open.shown.set(Instant::now());
    open.front();
    Ok(())
}

/// The app is leaving: no answer.
pub fn close() {
    // Not `set(None)`: that drops the window while its place is still in use,
    // and the window's last messages look there.
    OPEN.take();
}

/// For the tests.
pub fn waving() -> bool {
    current().is_some_and(|open| open.sheet.waving())
}

/// Tab, Enter and Esc in this window. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.sheet.takes(msg))
}

impl Open {
    fn front(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = SetForegroundWindow(self.sheet.hwnd());
        }
        self.focus();
    }

    fn focus(&self) {
        let leave = self.pages.borrow().view().focus_leave;
        self.sheet.controls.focus(if leave { LEAVE } else { MAIN });
    }

    /// In the middle of the screen `on`.
    fn centre(&self, on: &Monitor) {
        let (w, h) = self.sheet.size();
        if let Some((_, [left, top, right, bottom])) = on.sides() {
            // Its top can always be reached.
            let y = (top + bottom - h) / 2;
            self.sheet.place(((left + right - w) / 2, y.max(top)));
        }
    }

    /// Make the page and its controls, for the screen `on`.
    /// `wave`: light brings it, from the button that was pressed.
    fn layout(&self, on: &Monitor, wave: Option<(Kind, (i32, i32))>) {
        let pages = self.pages.borrow();
        let view = pages.view();
        let work = on.sides().map_or(i32::MAX, |(_, work)| {
            let high = i64::from(work[3] - work[1]) * 96 / i64::from(self.sheet.dpi().max(1));
            high as i32
        });
        let page = consent_page::page(&view, pages.page(), self.first_time, &self.sheet.sizes(), work);
        self.sheet.guard(pages.page() == Page::Shares);
        match wave {
            Some((kind, from)) => self.sheet.set_waving(page, false, kind, from),
            None => self.sheet.set(page, false),
        }
        // A screen reader says the title when the page changes.
        if let Some(title) = view.blocks.first() {
            // SAFETY: our own window and a string that outlives the call.
            unsafe {
                let _ = SetWindowTextW(self.sheet.hwnd(), &HSTRING::from(format!("Parachute: {}", title.text)));
            }
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        self.shown.set(Instant::now());
    }

    /// The page changed. The window stays where it is, all of it on screen.
    fn redraw(&self, wave: Option<(Kind, (i32, i32))>) {
        let on = Monitor::of(self.sheet.hwnd());
        self.layout(&on, wave);
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe {
            let _ = GetWindowRect(self.sheet.hwnd(), &mut r);
        }
        let there = (r.left, r.top);
        let at = on.sides().map(|(_, work)| keep_inside(there, work, self.sheet.size()));
        self.sheet.place(at.unwrap_or(there));
        self.sheet.repaint();
        self.focus();
    }

    fn post_press(&self, id: i32) {
        let after = self.shown.get().elapsed().as_millis().min(60_000) as isize;
        let which = id as usize | usize::from(self.drawn.get()) << 16;
        // SAFETY: our own window; no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.sheet.hwnd()), PRESSED, WPARAM(which), LPARAM(after));
        }
    }

    fn pressed(&self, id: i32, after: Duration) {
        let press = match id {
            MAIN => Press::Main(after),
            BACK => Press::Back,
            _ => Press::Leave,
        };
        let before = self.pages.borrow().page();
        let mut outcome = self.pages.borrow_mut().press(press);
        if let Outcome::Store(names) = &outcome {
            let kept = (self.store)(names);
            outcome = self.pages.borrow_mut().stored(kept);
        }
        match outcome {
            Outcome::Done | Outcome::Declined | Outcome::Store(_) => {
                close();
                (self.closed)(self.pages.borrow().may_send());
            }
            Outcome::Show => {
                let page = self.pages.borrow().page();
                if page == Page::Checks && before != page {
                    self.check();
                }
                let wave = wave::first_run(before, page).zip(self.sheet.middle_of(id));
                if wave.is_none() {
                    // None from an earlier page may run on where a yes is given.
                    self.sheet.end_wave();
                }
                self.redraw(wave);
            }
        }
    }

    /// Other sizes or colours.
    fn restyle(&self, dpi: u32) {
        if let Err(e) = self.sheet.restyle(dpi) {
            eprintln!("pages: {e}");
        }
        self.redraw(None);
    }

    /// Look on a thread of its own: it can take a moment, and it joins COM in
    /// a way a thread with windows must not.
    fn check(&self) {
        let (tell, heard) = channel();
        self.checks.replace(Some(heard));
        let to = self.sheet.hwnd().0 as isize;
        std::thread::spawn(move || {
            let _ = tell.send(freefall_windows::win::capability::look());
            // SAFETY: if the window is gone, this only fails.
            unsafe {
                let _ = PostMessageW(Some(HWND(to as *mut _)), CHECKED, WPARAM(0), LPARAM(0));
            }
        });
    }
}

extern "system" fn pages_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.sheet.hwnd() == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_COMMAND => match told(wparam, &open.sheet.controls) {
            Told::Pressed(id) => open.post_press(id),
            Told::Escape => open.post_press(LEAVE),
            Told::Other(..) => {}
        },
        WM_CLOSE => open.post_press(LEAVE),
        PRESSED if wparam.0 >> 16 == usize::from(open.drawn.get()) => {
            open.pressed((wparam.0 & 0xFFFF) as i32, Duration::from_millis(lparam.0 as u64));
        }
        PRESSED => {}
        CHECKED => {
            let found = open.checks.borrow().as_ref().and_then(|c| c.try_recv().ok());
            if let Some(found) = found {
                open.pages.borrow_mut().checked(found);
                open.redraw(None);
            }
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests.
            let r = unsafe { *(lparam.0 as *const RECT) };
            open.icons.replace(window_icons(hwnd));
            open.restyle((wparam.0 & 0xFFFF) as u32);
            open.sheet.place((r.left, r.top));
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => open.restyle(open.sheet.dpi()),
        _ => {
            let answer = open.sheet.message(msg, wparam, lparam);
            // SAFETY: default handling for everything else.
            return answer.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) });
        }
    }
    LRESULT(0)
}
