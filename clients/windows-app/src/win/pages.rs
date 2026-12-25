//! The window that shows [`crate::first_run`]: the pages before the first
//! request, and the question when someone new would receive data.
//!
//! Text and buttons are Windows' own controls, so Tab, Enter, Esc and a screen
//! reader work. Only their colours are ours.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use freefall_client_core::consent::Request;
use freefall_windows::capability::Capability;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, MSG, PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_DPICHANGED,
    WM_DRAWITEM, WM_ERASEBKGND, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_POPUP,
    WS_SYSMENU,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::app::window_icons;
use super::controls::{Controls, Told, told};
use super::paint::{self, Button, Look};
use super::tray::Icon;
use super::window::{self, Spec, Window};
use crate::first_run::{Outcome, Page, Pages, Press};
use crate::theme::{Style, Tokens};

pub const PAGES_CLASS: PCWSTR = w!("ParachutePages");

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
/// The inside at 96 DPI. It grows when a page needs more.
const WIDTH: i32 = 480;
const HEIGHT: i32 = 440;
const BUTTON: (i32, i32) = (104, 34);

const MAIN: i32 = 100;
const BACK: i32 = 101;
const LEAVE: i32 = 102;
/// A button was pressed: its id and page, and how long the page was there. It
/// is posted, because the answer destroys the very button that sent it.
const PRESSED: u32 = WM_APP + 1;
/// The checks are done.
const CHECKED: u32 = WM_APP + 2;

type Store = Box<dyn Fn(&[String]) -> Result<(), String>>;
type Closed = Box<dyn Fn(bool)>;

struct Open {
    window: Window,
    pages: RefCell<Pages>,
    look: RefCell<Look>,
    icons: RefCell<Option<[Icon; 2]>>,
    controls: Controls,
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
        ex_style: WINDOW_EX_STYLE(0),
        rect: [0; 4],
        owner: None,
    })?;
    let at = window::pointer_monitor();
    let open = Rc::new(Open {
        pages: RefCell::new(Pages::new(request)),
        look: RefCell::new(Look::new(at.dpi)),
        icons: RefCell::new(window_icons(window.hwnd)),
        controls: Controls::new(window.hwnd),
        drawn: Cell::new(0),
        shown: Cell::new(Instant::now()),
        checks: RefCell::new(None),
        store,
        closed,
        window,
    });
    OPEN.set(Some(open.clone()));
    let (width, height) = open.layout();
    at.centre(open.window.hwnd, STYLE, width, height);
    if !open.window.show(capturing) {
        OPEN.set(None);
        return Err("The question cannot be shown while a task runs. Try again.".into());
    }
    open.front();
    Ok(())
}

/// The app is leaving: no answer.
pub fn close() {
    OPEN.set(None);
}

/// Tab, Enter and Esc in this window. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.controls.takes(msg))
}

impl Open {
    fn front(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = SetForegroundWindow(self.window.hwnd);
        }
        self.focus();
    }

    fn focus(&self) {
        let leave = self.pages.borrow().view().focus_leave;
        self.controls.focus(if leave { LEAVE } else { MAIN });
    }

    /// Make the page's controls; the size of the inside they need.
    fn layout(&self) -> (i32, i32) {
        self.controls.clear();
        let view = self.pages.borrow().view();
        let look = self.look.borrow();
        let [tight, small, gap, _, margin] = Tokens::get().space.map(|s| look.px(s));
        let width = look.px(WIDTH);
        let mut y = margin;
        let mut after_title = false;
        for block in &view.blocks {
            y += match block.style {
                Style::Body if after_title => gap,
                Style::Title => 0,
                Style::Heading => gap,
                Style::Body => tight,
                Style::Muted | Style::Problem => small,
            };
            let r = RECT {
                left: margin,
                top: y,
                right: width - margin,
                bottom: y,
            };
            y += self.controls.text(&look, block.style, &block.text, r);
            after_title = block.style == Style::Title;
        }

        let (across, high) = (look.px(BUTTON.0), look.px(BUTTON.1));
        let height = (y + margin + high + margin).max(look.px(HEIGHT));
        let top = height - margin - high;
        // From the left as Tab goes: Not now; then Back and the main one at the right.
        let right = width - margin - across;
        let wanted = [
            (view.leave, LEAVE, margin),
            (view.back.then_some("Back"), BACK, right - small - across),
            (Some(view.main), MAIN, right),
        ];
        for (label, id, left) in wanted {
            let Some(label) = label else { continue };
            let r = RECT {
                left,
                top,
                right: left + across,
                bottom: top + high,
            };
            let kind = if id == MAIN { Button::Main } else { Button::Plain };
            self.controls.button(&look, kind, label, id, r);
        }
        // A screen reader says the title when the page changes.
        if let Some(title) = view.blocks.first() {
            // SAFETY: our own window and a string that outlives the call.
            unsafe {
                let _ = SetWindowTextW(self.window.hwnd, &HSTRING::from(format!("Parachute: {}", title.text)));
            }
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        self.shown.set(Instant::now());
        (width, height)
    }

    /// The page changed: its controls, and the height it needs.
    fn redraw(&self) {
        let (width, height) = self.layout();
        let (width, height) = window::outer(STYLE, width, height, self.look.borrow().dpi);
        // SAFETY: our own window.
        unsafe {
            let _ = SetWindowPos(
                self.window.hwnd,
                None,
                0,
                0,
                width,
                height,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(self.window.hwnd), None, true);
        }
        self.focus();
    }

    fn post_press(&self, id: i32) {
        let after = self.shown.get().elapsed().as_millis().min(60_000) as isize;
        let which = id as usize | usize::from(self.drawn.get()) << 16;
        // SAFETY: our own window; no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.window.hwnd), PRESSED, WPARAM(which), LPARAM(after));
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
                self.redraw();
            }
        }
    }

    /// Look on a thread of its own: it can take a moment, and it joins COM in
    /// a way a thread with windows must not.
    fn check(&self) {
        let (tell, heard) = channel();
        self.checks.replace(Some(heard));
        let to = self.window.hwnd.0 as isize;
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
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_PAINT => paint::paint(hwnd, &open.look.borrow(), |_| ()),
        // WM_PAINT covers all of it.
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLORSTATIC => return open.controls.colors(&open.look.borrow(), wparam, lparam),
        WM_DRAWITEM => open.controls.draw(&open.look.borrow(), lparam),
        WM_COMMAND => match told(wparam, &open.controls) {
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
                open.redraw();
            }
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests.
            let r = unsafe { *(lparam.0 as *const RECT) };
            // SAFETY: our own window.
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            let old = open.look.replace(Look::new((wparam.0 & 0xFFFF) as u32));
            open.icons.replace(window_icons(hwnd));
            open.redraw();
            // The controls that used its fonts are gone.
            drop(old);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let dpi = open.look.borrow().dpi;
            let old = open.look.replace(Look::new(dpi));
            open.redraw();
            drop(old);
        }
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
