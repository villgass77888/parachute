//! The settings window: the model and the safety check, the saved keys, what
//! may be seen, when it asks, how it starts, and the user's voice. What it
//! offers and accepts is decided in [`crate::models`] and [`crate::voice`];
//! this shows it and hands the result to the app.
//!
//! A key is only ever in the field it is pasted into, in a [`Secret`], and in
//! the store. The field shows dots, and is overwritten before it goes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use freefall_client_core::disclosure::{Speech, speech_to};
use freefall_client_core::protocol::Mode;
use freefall_windows::secret::wipe;
use freefall_windows::win::capture;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Controls::EM_EMPTYUNDOBUFFER;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CBN_SELENDCANCEL, CBN_SELENDOK, DefWindowProcW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, MSG,
    PostMessageW, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowPos, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_PAINT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_CAPTION, WS_CLIPCHILDREN, WS_POPUP, WS_SYSMENU,
};
use windows::core::{PCWSTR, w};

use super::app::window_icons;
use super::controls::{Controls, Told, told};
use super::paint::{self, Button, Look};
use super::tray::Icon;
use super::window::{self, Spec, Window};
use crate::consent;
use crate::first_run::SETTLE;
use crate::hotkey;
use crate::models::{CHECKS, Form, PROVIDERS, keys};
use crate::screens;
use crate::secrets::{Secret, SecretStore};
use crate::session::DRIVE_READY;
use crate::settings::{CONFIRM_WAIT_S, Capture, Display, Settings};
use crate::theme::Style;
use crate::voice::{self, ENGINES, Voice};

pub const SETTINGS_CLASS: PCWSTR = w!("ParachuteSettings");

const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_CLIPCHILDREN.0);
/// The inside at 96 DPI.
const WIDTH: i32 = 560;
const HEIGHT: i32 = 500;

pub const PAGE: i32 = 200;
pub const PROVIDER: i32 = 210;
pub const MODEL: i32 = 211;
const ADDRESS: i32 = 212;
const CHECK: i32 = 213;
pub const SAVE: i32 = 214;
const WHO: i32 = 215;
/// Plus the row.
pub const KEY_SET: i32 = 300;
const KEY_DELETE: i32 = 320;
const KEY_DELETE_LAST: i32 = 339;
pub const ENTRY: i32 = 340;
pub const ENTRY_SAVE: i32 = 341;
const ENTRY_LEAVE: i32 = 342;
pub const DELETE_ALL: i32 = 343;
pub const DELETE_SURE: i32 = 344;
pub const DELETE_NOT: i32 = 345;
const SCREEN: i32 = 400;
pub const ONE_APP: i32 = 401;
const APP: i32 = 402;
const HIDE: i32 = 403;
const FORGET: i32 = 404;
pub const WHICH_SCREEN: i32 = 405;
pub const CONFIRM: i32 = 410;
pub const WAIT: i32 = 411;
pub const DRIVE: i32 = 412;
pub const DRAW: i32 = 413;
pub const DRIVE_YES: i32 = 414;
pub const DRIVE_NO: i32 = 415;
pub const OPEN_KEY: i32 = 420;
pub const STOP_KEY: i32 = 421;
pub const SHORTCUTS: i32 = 422;
pub const TALK_KEY: i32 = 425;
const OWN_BRAIN: i32 = 423;
const SIGN_IN: i32 = 424;
pub const VOICE: i32 = 430;
pub const ENGINE: i32 = 431;
pub const VOICE_YES: i32 = 432;
pub const VOICE_NO: i32 = 433;

/// A button was pressed: its id, and which drawing it was in. It is posted,
/// because the answer destroys the very button that sent it.
const PRESSED: u32 = WM_APP + 1;
/// Only draw again.
const NOTHING: i32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Model,
    Keys,
    Sharing,
    Safety,
    General,
    Voice,
}

const PAGES: [(Page, &str); 6] = [
    (Page::Model, "Model"),
    (Page::Keys, "Keys"),
    (Page::Sharing, "Sharing"),
    (Page::Safety, "Safety"),
    (Page::General, "General"),
    (Page::Voice, "Voice"),
];

/// What the window needs of the app.
pub struct Host {
    pub settings: Box<dyn Fn() -> Settings>,
    /// Keep these; they count at once.
    pub save: Box<dyn Fn(Settings) -> Result<(), String>>,
    pub keys: Box<dyn SecretStore>,
    pub keys_changed: Box<dyn Fn()>,
    /// The field for a key is on screen, or no longer.
    pub key_field: Box<dyn Fn(bool)>,
    /// Take back every yes.
    pub forget: Box<dyn Fn() -> Result<(), String>>,
}

struct Open {
    window: Window,
    controls: Controls,
    look: RefCell<Look>,
    icons: RefCell<Option<[Icon; 2]>>,
    host: Host,
    page: Cell<Page>,
    form: RefCell<Form>,
    /// The key row whose field is open.
    entering: Cell<Option<usize>>,
    /// "Delete all" was pressed once.
    sure: Cell<bool>,
    /// Since when the question before Drive is there.
    asks_drive: Cell<Option<Instant>>,
    /// The same before the microphone, and which speech-to-text it is about.
    asks_voice: RefCell<Option<(Instant, String)>>,
    apps: RefCell<Vec<String>>,
    /// What the list of screens shows.
    screens: RefCell<Vec<(Display, String)>>,
    /// Shortcuts that were not taken, as they were typed.
    retyped: RefCell<Option<[String; 3]>>,
    /// What the last press led to; false: it went wrong.
    note: RefCell<Option<(bool, String)>>,
    drawn: Cell<u16>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    OPEN.try_with(|o| o.borrow().clone()).ok().flatten()
}

pub fn register() -> Result<(), String> {
    window::register(SETTINGS_CLASS, Some(settings_proc))
}

pub fn open(host: Host) -> Result<(), String> {
    if let Some(open) = current() {
        open.front();
        return Ok(());
    }
    let window = window::create(&Spec {
        class: SETTINGS_CLASS,
        title: w!("Parachute settings"),
        style: STYLE,
        ex_style: WINDOW_EX_STYLE(0),
        rect: [0; 4],
        owner: None,
    })?;
    let at = window::pointer_monitor();
    let form = Form::new(&(host.settings)());
    let open = Rc::new(Open {
        controls: Controls::new(window.hwnd),
        look: RefCell::new(Look::new(at.dpi)),
        icons: RefCell::new(window_icons(window.hwnd)),
        host,
        page: Cell::new(Page::Model),
        form: RefCell::new(form),
        entering: Cell::new(None),
        sure: Cell::new(false),
        asks_drive: Cell::new(None),
        asks_voice: RefCell::default(),
        apps: RefCell::default(),
        screens: RefCell::default(),
        retyped: RefCell::default(),
        note: RefCell::new(None),
        drawn: Cell::new(0),
        window,
    });
    OPEN.set(Some(open.clone()));
    open.layout();
    let (width, height) = (open.look.borrow().px(WIDTH), open.look.borrow().px(HEIGHT));
    at.centre(open.window.hwnd, STYLE, width, height);
    // A session captures nothing while a key is typed, and Windows keeps this
    // window out of every frame; if it cannot, the window does not show.
    if !open.window.show(true) {
        close();
        return Err(
            "Windows cannot keep the settings window out of pictures of the screen, so it stays closed.".into(),
        );
    }
    open.front();
    open.controls.focus(PROVIDER);
    Ok(())
}

/// Turn to where the user's voice is.
pub fn show_voice() {
    if let Some(open) = current() {
        open.post(
            PAGE + PAGES
                .iter()
                .position(|(page, _)| *page == Page::Voice)
                .unwrap_or_default() as i32,
        );
    }
}

pub fn close() {
    if let Some(open) = OPEN.take() {
        open.leave_key();
    }
}

/// Tab, Enter and Esc in this window. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.controls.takes(msg))
}

/// Rows from the top of a page.
struct Rows<'a> {
    open: &'a Open,
    look: &'a Look,
    left: i32,
    right: i32,
    y: i32,
}

impl Rows<'_> {
    fn space(&mut self, size: i32) {
        self.y += self.look.px(size);
    }

    fn rect(&self, left: i32, width: i32, height: i32) -> RECT {
        RECT {
            left: self.left + self.look.px(left),
            top: self.y,
            right: (self.left + self.look.px(left + width)).min(self.right),
            bottom: self.y + self.look.px(height),
        }
    }

    fn text(&mut self, style: Style, text: &str) {
        let r = self.rect(0, WIDTH, 0);
        self.y += self.open.controls.text(self.look, style, text, r);
    }

    /// A name at the left of the next control, on the same line.
    fn label(&self, text: &str) {
        let mut r = self.rect(0, 128, 32);
        r.top += self.look.px(7);
        self.open.controls.text(self.look, Style::Body, text, r);
    }
}

impl Open {
    fn front(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = SetForegroundWindow(self.window.hwnd);
        }
    }

    /// Make the controls of the open page.
    fn layout(&self) {
        let focused = self.controls.focused();
        self.wipe_entry();
        self.controls.clear();
        let look = self.look.borrow();
        let margin = look.px(24);
        let mut rows = Rows {
            open: self,
            look: &look,
            left: margin,
            right: look.px(WIDTH) - margin,
            y: look.px(16),
        };
        for (n, (page, name)) in PAGES.into_iter().enumerate() {
            let r = rows.rect(n as i32 * 86, 80, 32);
            let kind = Button::Page(page == self.page.get());
            self.controls.button(&look, kind, name, PAGE + n as i32, r);
        }
        rows.space(32 + 20);
        match self.page.get() {
            Page::Model => self.model_page(&mut rows),
            Page::Keys => self.keys_page(&mut rows),
            Page::Sharing => self.sharing_page(&mut rows),
            Page::Safety if self.asks_drive.get().is_some() => self.drive_page(&mut rows),
            Page::Safety => self.safety_page(&mut rows),
            Page::General => self.general_page(&mut rows),
            Page::Voice if self.asks_voice.borrow().is_some() => self.microphone_page(&mut rows),
            Page::Voice => self.voice_page(&mut rows),
        }
        if let Some((fine, note)) = &*self.note.borrow() {
            rows.space(12);
            rows.text(if *fine { Style::Body } else { Style::Problem }, note);
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(self.window.hwnd), None, true);
        }
        // What had the keyboard may be gone; then the open page's name has it.
        let page = PAGES.iter().position(|(page, _)| *page == self.page.get());
        let page = PAGE + page.unwrap_or_default() as i32;
        let there = self.controls.get(focused).is_some();
        self.controls.focus(if there { focused } else { page });
    }

    fn model_page(&self, rows: &mut Rows) {
        let form = self.form.borrow();
        let look = rows.look;
        let row = |rows: &mut Rows, name: &str| {
            rows.label(name);
            rows.rect(132, WIDTH, 32)
        };
        let r = row(rows, "Provider");
        let names: Vec<String> = PROVIDERS.iter().map(|p| p.label.to_string()).collect();
        self.controls.list(look, &names, form.provider, PROVIDER, r);
        rows.space(42);
        let r = row(rows, "Model");
        self.controls.field(look, &form.model, MODEL, r, false);
        rows.space(42);
        if form.picked().is_some_and(|p| p.address.is_some()) {
            let r = row(rows, "Address");
            self.controls.field(look, &form.address, ADDRESS, r, false);
            rows.space(42);
        }
        let r = row(rows, "Safety check");
        let names: Vec<String> = CHECKS.iter().map(|(name, _)| name.to_string()).collect();
        self.controls.list(look, &names, form.check, CHECK, r);
        rows.space(38);
        let below = rows.rect(132, WIDTH, 0);
        rows.y += self.controls.text(
            look,
            Style::Muted,
            "It looks at each step before the step happens. The rules on this computer always apply too.",
            below,
        );
        rows.space(24);
        // Changes while the user types, so it has room for the longest answer.
        let r = rows.rect(0, WIDTH, 56);
        self.controls.text_with_id(look, Style::Body, &self.who(&form), r, WHO);
        rows.space(64);
        let mut r = rows.rect(0, 104, 34);
        let width = r.right - r.left;
        (r.left, r.right) = (rows.right - width, rows.right);
        self.controls.button(look, Button::Main, "Save", SAVE, r);
        rows.space(34);
    }

    /// Who would receive data with what the form says now.
    fn who(&self, form: &Form) -> String {
        let settings = match form.apply(&(self.host.settings)()) {
            Ok(settings) => settings,
            Err(_) => return String::new(),
        };
        let names = consent::recipients(&settings);
        let mut said = match names.is_empty() {
            true => "Everything stays on this computer.".to_string(),
            false => format!(
                "Your screen and what you type go to {}. Parachute asks you before the first time.",
                names.join(" and ")
            ),
        };
        if let Some(p) = form.picked().filter(|p| p.key_needed)
            && let Some(name) = p.key
            && !self.host.keys.has(name).unwrap_or(false)
        {
            said += &format!(" There is no {} key yet: add it under Keys.", p.label);
        }
        said
    }

    fn keys_page(&self, rows: &mut Rows) {
        let look = rows.look;
        rows.text(
            Style::Body,
            "Keys are kept in Windows Credential Manager, on this computer only. A saved key is never shown again, and \
             the model gets it only when it is the one you picked.",
        );
        rows.space(12);
        let mut any = false;
        for (n, (label, name)) in keys().into_iter().enumerate() {
            let id = n as i32;
            if self.entering.get() == Some(n) {
                rows.label(label);
                let r = rows.rect(132, 236, 32);
                self.controls.field(look, "", ENTRY, r, true);
                let r = rows.rect(376, 64, 32);
                self.controls.button(look, Button::Main, "Save", ENTRY_SAVE, r);
                let r = rows.rect(446, 66, 32);
                self.controls.button(look, Button::Plain, "Cancel", ENTRY_LEAVE, r);
            } else {
                let mut r = rows.rect(0, 220, 32);
                r.top += look.px(7);
                self.controls.text(look, Style::Body, label, r);
                let (state, saved) = match self.host.keys.has(name) {
                    Ok(true) => ("Saved", true),
                    Ok(false) => ("Not set", false),
                    Err(_) => ("Cannot be read", true),
                };
                any |= saved;
                let mut r = rows.rect(232, 110, 32);
                r.top += look.px(8);
                let style = if saved { Style::Body } else { Style::Muted };
                self.controls.text(look, style, state, r);
                let r = rows.rect(346, 80, 32);
                let set = if saved { "Replace" } else { "Add" };
                self.controls.button(look, Button::Plain, set, KEY_SET + id, r);
                if saved {
                    let r = rows.rect(432, 80, 32);
                    self.controls.button(look, Button::Plain, "Delete", KEY_DELETE + id, r);
                }
            }
            rows.space(38);
        }
        rows.space(6);
        if self.sure.get() {
            let mut r = rows.rect(0, 260, 32);
            r.top += look.px(7);
            self.controls
                .text(look, Style::Problem, "Delete every key Parachute saved?", r);
            let r = rows.rect(270, 116, 32);
            self.controls.button(look, Button::Plain, "Delete them", DELETE_SURE, r);
            let r = rows.rect(396, 116, 32);
            self.controls.button(look, Button::Plain, "Keep them", DELETE_NOT, r);
            rows.space(32);
        } else if any {
            let r = rows.rect(0, 170, 32);
            self.controls
                .button(look, Button::Plain, "Delete all saved keys", DELETE_ALL, r);
            rows.space(32);
        }
    }

    fn sharing_page(&self, rows: &mut Rows) {
        let look = rows.look;
        let s = (self.host.settings)();
        let one = s.capture == Capture::App;
        rows.text(Style::Heading, "What Parachute may see while it works");
        rows.space(10);
        let r = rows.rect(0, 160, 26);
        self.controls.check(look, "A full screen:", !one, SCREEN, r, true);
        let (screens, chosen) = screens::choices(&capture::displays(), &s.display);
        let labels: Vec<String> = screens.iter().map(|(_, label)| label.clone()).collect();
        let r = rows.rect(166, 240, 32);
        self.controls.list(look, &labels, Some(chosen), WHICH_SCREEN, r);
        self.screens.replace(screens);
        rows.space(40);
        let r = rows.rect(0, 160, 26);
        self.controls.check(look, "Only this app:", one, ONE_APP, r, true);
        let mut apps = freefall_windows::win::shareable_apps();
        let more = s.private_app.iter().chain(&s.recent_private_apps);
        for app in more {
            if !apps.iter().any(|a| a.eq_ignore_ascii_case(app)) {
                apps.push(app.clone());
            }
        }
        let is = |app: &String| s.private_app.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(app));
        let chosen = apps.iter().position(is);
        let r = rows.rect(166, 240, 32);
        self.controls.list(look, &apps, chosen, APP, r);
        self.apps.replace(apps);
        rows.space(40);
        rows.text(
            Style::Muted,
            "The list has the apps that are open now and those you picked before. Windows Terminal is left out: its tabs \
             can hold other programs.",
        );
        rows.space(18);
        let r = rows.rect(0, WIDTH, 26);
        self.controls.check(
            look,
            "Black out password managers in every picture",
            s.hide_password_managers,
            HIDE,
            r,
            false,
        );
        rows.space(26 + 22);
        rows.text(Style::Heading, "Who may receive it");
        rows.space(6);
        rows.text(
            Style::Body,
            "Parachute remembers the companies you agreed to. If you take that back, nothing is sent until you agree \
             again.",
        );
        rows.space(10);
        let r = rows.rect(0, 190, 32);
        self.controls
            .button(look, Button::Plain, "Forget what I agreed to", FORGET, r);
        rows.space(32);
    }

    /// A box to tick, and below it what that means.
    fn choice(&self, rows: &mut Rows, label: &str, on: bool, id: i32, means: &str) {
        let r = rows.rect(0, WIDTH, 26);
        self.controls.check(rows.look, label, on, id, r, false);
        rows.space(28);
        let below = rows.rect(20, WIDTH, 0);
        rows.y += self.controls.text(rows.look, Style::Muted, means, below);
    }

    fn safety_page(&self, rows: &mut Rows) {
        let s = (self.host.settings)();
        rows.text(Style::Heading, "Before a risky step");
        rows.space(8);
        self.choice(
            rows,
            "Ask me before risky steps",
            s.confirm_risky,
            CONFIRM,
            "Such as sending, buying or deleting. When this is off, Parachute asks less often, but it still asks before \
             the most serious ones.",
        );
        rows.space(16);
        rows.label("Wait for my answer");
        let waits: Vec<String> = CONFIRM_WAIT_S
            .map(|n| {
                if n == 1 {
                    "1 second".into()
                } else {
                    format!("{n} seconds")
                }
            })
            .collect();
        let chosen = (s.confirm_wait_s - CONFIRM_WAIT_S.start()) as usize;
        let r = rows.rect(148, 150, 32);
        self.controls.list(rows.look, &waits, Some(chosen), WAIT, r);
        rows.space(38);
        rows.text(
            Style::Muted,
            "No answer in that time is a no. The countdown stops while your pointer is on the question.",
        );
        rows.space(26);
        rows.text(Style::Heading, "On my screen");
        rows.space(8);
        self.choice(
            rows,
            "Let Parachute point and draw",
            s.draw,
            DRAW,
            "It draws only over the app you share. Your own pointer never moves, and one Esc clears it all. With the full \
             screen shared, it only points.",
        );
        rows.space(16);
        rows.text(Style::Heading, "Drive");
        rows.space(8);
        self.choice(
            rows,
            "Let Parachute use my mouse and keyboard",
            s.drive_consent,
            DRIVE,
            if !s.auto_start_brain {
                "Only with the brain that Parachute starts itself: see General."
            } else if DRIVE_READY {
                "For apps that do not work in the background. Pressing Esc twice stops it."
            } else {
                "You can decide this now, but Drive itself is not part of this version yet."
            },
        );
        // A yes can always be taken back.
        if !s.auto_start_brain && !s.drive_consent {
            self.controls.disable(DRIVE);
        }
        rows.space(4);
    }

    /// The question before Drive. Only its yes gives the consent.
    fn drive_page(&self, rows: &mut Rows) {
        rows.text(Style::Heading, "Let Parachute use your mouse and keyboard?");
        rows.space(12);
        for text in [
            "In Drive, Parachute moves your own mouse pointer and types with your own keyboard, in the app you share. \
             You cannot use them for something else while it works.",
            "To stop it, press Esc twice, or just use your mouse or keyboard. Parachute lets go at once.",
            "Esc may not reach Parachute while a program that runs as administrator is in front. Switch to another \
             window first, then press Esc twice.",
            "Its questions stay: it still asks you before risky steps.",
        ] {
            rows.text(Style::Body, text);
            rows.space(12);
        }
        rows.text(
            Style::Muted,
            "It is off until you say yes, and you can switch it off here at any time.",
        );
        rows.space(20);
        let r = rows.rect(0, 120, 34);
        self.controls.button(rows.look, Button::Plain, "Not now", DRIVE_NO, r);
        let r = rows.rect(132, 200, 34);
        self.controls
            .button(rows.look, Button::Main, "Yes, allow Drive", DRIVE_YES, r);
        rows.space(34);
    }

    fn general_page(&self, rows: &mut Rows) {
        let look = rows.look;
        let s = (self.host.settings)();
        rows.text(Style::Heading, "Shortcuts");
        rows.space(8);
        let stop = s.hotkey_stop.map(|k| k.to_string()).unwrap_or_default();
        let kept = [s.hotkey_open.to_string(), stop, s.hotkey_talk.to_string()];
        let [open, stop, talk] = self.retyped.take().unwrap_or(kept);
        for (name, key, id) in [
            ("Open Parachute", open, OPEN_KEY),
            ("Stop a task", stop, STOP_KEY),
            ("Hold to talk", talk, TALK_KEY),
        ] {
            rows.label(name);
            let r = rows.rect(148, 220, 32);
            self.controls.field(look, &key, id, r, false);
            if id == TALK_KEY {
                let mut r = rows.rect(0, 104, 32);
                let width = r.right - r.left;
                (r.left, r.right) = (rows.right - width, rows.right);
                self.controls.button(look, Button::Main, "Save", SHORTCUTS, r);
            }
            rows.space(40);
        }
        rows.text(
            Style::Muted,
            "Write them like Ctrl+Alt+Space. \"Stop a task\" may stay empty: pressing Esc twice always stops.",
        );
        rows.space(22);
        rows.text(Style::Heading, "Starting");
        rows.space(8);
        self.choice(
            rows,
            "Start Parachute when I sign in",
            s.launch_at_login,
            SIGN_IN,
            "It waits next to the clock. Nothing runs and nothing is sent until you ask for something.",
        );
        rows.space(14);
        self.choice(
            rows,
            "Let Parachute start its own brain",
            s.auto_start_brain,
            OWN_BRAIN,
            "When this is off, it uses a brain that you started yourself, on port 8765. That brain decides who receives \
             data, gets none of your saved keys, and can never drive.",
        );
        rows.space(4);
    }

    fn voice_page(&self, rows: &mut Rows) {
        let look = rows.look;
        let s = (self.host.settings)();
        let speech = s.speech();
        let usable: Vec<bool> = ENGINES
            .iter()
            .map(|e| self.host.keys.has(e.key).unwrap_or(false))
            .collect();
        rows.text(Style::Heading, "Talk to Parachute");
        rows.space(8);
        self.choice(
            rows,
            "Let me ask by voice",
            speech.is_some(),
            VOICE,
            &format!(
                "Hold {}, speak, and let go. Or press Talk in the box. A mark on the screen shows whenever the \
                 microphone is open.",
                s.hotkey_talk
            ),
        );
        rows.space(18);
        rows.label("Speech to text");
        let names: Vec<String> = ENGINES.iter().map(|e| e.label.to_string()).collect();
        let chosen = ENGINES.iter().position(|e| e.stt == s.voice.stt);
        let r = rows.rect(148, 220, 32);
        self.controls.list(look, &names, chosen, ENGINE, r);
        rows.space(42);
        let needs = chosen.filter(|n| !usable[*n]).map(|n| ENGINES[n].label);
        if let Some(label) = needs {
            let text = format!("This needs your {label} key. Add it under Keys first.");
            rows.text(Style::Problem, &text);
        } else if let Some(Speech::To(name)) = &speech {
            rows.text(
                Style::Body,
                &format!("Your recordings go to {name}, which turns them into text."),
            );
        } else {
            rows.text(Style::Muted, "Off. The microphone stays closed.");
        }
        rows.space(10);
        if !s.auto_start_brain {
            rows.text(
                Style::Problem,
                "Talking works only with the brain that Parachute starts itself: see General.",
            );
            rows.space(10);
        }
        // Off can always be chosen.
        if speech.is_none() && needs.is_some() {
            self.controls.disable(VOICE);
        }
    }

    /// The question before the microphone. Only its yes gives the consent.
    fn microphone_page(&self, rows: &mut Rows) {
        let Some(to) = self.asked_voice() else { return };
        let (title, texts) = voice::question(&to);
        rows.text(Style::Heading, title);
        rows.space(12);
        for text in &texts {
            rows.text(Style::Body, text);
            rows.space(12);
        }
        rows.text(
            Style::Muted,
            "It is off until you say yes, and you can switch it off here at any time.",
        );
        rows.space(20);
        let r = rows.rect(0, 120, 34);
        self.controls.button(rows.look, Button::Plain, "Not now", VOICE_NO, r);
        let r = rows.rect(132, 220, 34);
        self.controls
            .button(rows.look, Button::Main, "Yes, use my microphone", VOICE_YES, r);
        rows.space(34);
    }

    /// Where the voice would go that the question is about.
    fn asked_voice(&self) -> Option<Speech> {
        let s = (self.host.settings)();
        let asked = self.asks_voice.borrow();
        let (_, stt) = asked.as_ref()?;
        Some(speech_to(stt, &|vendor| s.base_urls.get(vendor).cloned()))
    }

    /// The microphone stays closed until the user is asked again.
    fn voice_off(s: &mut Settings) {
        s.voice = Voice {
            on: false,
            agreed: None,
            ..s.voice.clone()
        };
    }

    fn pick_engine(&self) {
        let Some(engine) = self.controls.chosen(ENGINE).and_then(|n| ENGINES.get(n)) else {
            return;
        };
        let s = (self.host.settings)();
        if engine.stt == s.voice.stt {
            return;
        }
        // The yes was for another company. This one is asked about first, when
        // it could be used at all.
        if s.speech().is_some() && self.host.keys.has(engine.key).unwrap_or(false) {
            self.asks_voice.replace(Some((Instant::now(), engine.stt.into())));
            return;
        }
        self.change(|s| {
            Self::voice_off(s);
            s.voice.stt = engine.stt.into();
        });
    }

    fn save_shortcuts(&self) {
        let typed = [OPEN_KEY, STOP_KEY, TALK_KEY].map(|id| self.controls.typed(id));
        let mut s = (self.host.settings)();
        let result = hotkey::all(&typed[0], &typed[1], &typed[2]).and_then(|(open, stop, talk)| {
            (s.hotkey_open, s.hotkey_stop, s.hotkey_talk) = (open, stop, talk);
            (self.host.save)(s)
        });
        self.say(result.map(|()| "Saved.".into()));
        if let Some((false, _)) = *self.note.borrow() {
            // What was typed stays there to be put right.
            self.retyped.replace(Some(typed));
        }
    }

    fn say(&self, result: Result<String, String>) {
        self.note.replace(Some(match result {
            Ok(said) => (true, said),
            Err(why) => (false, why),
        }));
    }

    /// Close the field for a key, whatever is in it.
    fn leave_key(&self) {
        if self.entering.take().is_none() {
            return;
        }
        self.wipe_entry();
        (self.host.key_field)(false);
    }

    /// Overwrite what is in the field for a key.
    fn wipe_entry(&self) {
        let Some(field) = self.controls.get(ENTRY) else { return };
        let mut units = self.controls.units(ENTRY);
        self.controls.set(ENTRY, &"x".repeat(units.len()));
        self.controls.set(ENTRY, "");
        // SAFETY: our own control; no pointers.
        unsafe {
            SendMessageW(field, EM_EMPTYUNDOBUFFER, None, None);
        }
        wipe_units(&mut units);
    }

    fn enter_key(&self, row: usize) {
        self.leave_key();
        // First, so that no picture is under way when the field shows.
        (self.host.key_field)(true);
        self.entering.set(Some(row));
        self.layout();
        self.controls.focus(ENTRY);
    }

    fn save_key(&self) {
        let Some(row) = self.entering.get() else { return };
        let (label, name) = keys()[row];
        let mut units = self.controls.units(ENTRY);
        // The secret owns the only text made here, and wipes it.
        let key = Secret::new(String::from_utf16_lossy(&units));
        wipe_units(&mut units);
        let saved = key.and_then(|key| self.host.keys.save(name, &key));
        if saved.is_ok() {
            self.leave_key();
            (self.host.keys_changed)();
        }
        self.say(match saved {
            Ok(()) => Ok(format!("The {label} key is saved.")),
            Err(why) => Err(format!("Not saved: {why}.")),
        });
    }

    fn save_model(&self) {
        let before = (self.host.settings)();
        let result = self.form.borrow().apply(&before);
        let result = result.and_then(|s| (self.host.save)(s)).map(|()| "Saved.".to_string());
        self.say(result);
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) {
        let mut s = (self.host.settings)();
        change(&mut s);
        self.note.replace(None);
        if let Err(why) = (self.host.save)(s) {
            self.say(Err(why));
        }
    }

    /// The app chosen in the list is the one that is shared.
    fn one_app(&self) {
        let chosen = self.controls.chosen(APP);
        let app = chosen.and_then(|n| self.apps.borrow().get(n).cloned());
        self.change(|s| {
            s.capture = Capture::App;
            if let Some(app) = app {
                s.remember_app(&app);
                s.private_app = Some(app);
            }
        });
        if (self.host.settings)().private_app.is_none() {
            self.say(Ok("Now pick the app. Until then no request can start.".into()));
        }
    }

    fn pressed(&self, id: i32) {
        // What a tick led to is still to be read.
        if id != NOTHING {
            self.note.replace(None);
        }
        match id {
            PROVIDER => {
                if let Some(n) = self.controls.chosen(PROVIDER) {
                    self.form.borrow_mut().pick(n, &(self.host.settings)());
                }
            }
            CHECK => self.form.borrow_mut().check = self.controls.chosen(CHECK),
            APP => self.one_app(),
            WHICH_SCREEN => {
                let chosen = self.controls.chosen(WHICH_SCREEN);
                let screen = chosen.and_then(|n| self.screens.borrow().get(n).cloned());
                if let Some((screen, _)) = screen {
                    self.change(|s| {
                        s.capture = Capture::Screen;
                        s.display = screen;
                    });
                }
            }
            PAGE..PROVIDER => {
                self.leave_key();
                self.sure.set(false);
                self.asks_drive.set(None);
                self.asks_voice.take();
                if let Some((page, _)) = PAGES.get((id - PAGE) as usize) {
                    self.page.set(*page);
                }
                self.form.replace(Form::new(&(self.host.settings)()));
            }
            SAVE => self.save_model(),
            KEY_SET..KEY_DELETE => return self.enter_key((id - KEY_SET) as usize),
            KEY_DELETE..=KEY_DELETE_LAST => {
                let (label, name) = keys()[(id - KEY_DELETE) as usize];
                self.leave_key();
                let result = self.host.keys.delete(name);
                (self.host.keys_changed)();
                self.say(result.map(|()| format!("The {label} key is deleted.")));
            }
            ENTRY_SAVE => self.save_key(),
            ENTRY_LEAVE => self.leave_key(),
            DELETE_ALL => {
                self.leave_key();
                self.sure.set(true);
            }
            DELETE_NOT => self.sure.set(false),
            DELETE_SURE => {
                self.sure.set(false);
                // The seal of the voice settings goes too, and no key is left
                // to talk with.
                self.change(Self::voice_off);
                let result = self.host.keys.delete_all();
                (self.host.keys_changed)();
                self.say(result.map(|()| "All saved keys are deleted.".into()));
            }
            WAIT => {
                if let Some(n) = self.controls.chosen(WAIT) {
                    self.change(|s| s.confirm_wait_s = CONFIRM_WAIT_S.start() + n as u64);
                }
            }
            SHORTCUTS => self.save_shortcuts(),
            DRIVE_NO => self.asks_drive.set(None),
            DRIVE_YES => {
                // The second click of a double click is no yes.
                if self.asks_drive.get().is_none_or(|since| since.elapsed() < SETTLE) {
                    return;
                }
                self.asks_drive.set(None);
                self.change(|s| s.drive_consent = true);
            }
            ENGINE => self.pick_engine(),
            VOICE_NO => drop(self.asks_voice.take()),
            VOICE_YES => {
                // The second click of a double click is no yes.
                let settled = |(since, _): &(Instant, String)| since.elapsed() >= SETTLE;
                if !self.asks_voice.borrow().as_ref().is_some_and(settled) {
                    return;
                }
                let to = self.asked_voice();
                if let Some((_, stt)) = self.asks_voice.take() {
                    self.change(|s| {
                        s.voice = Voice {
                            on: true,
                            stt,
                            agreed: to,
                        }
                    });
                }
            }
            FORGET => {
                let mut s = (self.host.settings)();
                Self::voice_off(&mut s);
                let result = (self.host.save)(s).and_then(|()| (self.host.forget)());
                self.say(result.map(|()| "Forgotten. Parachute asks again before anything is sent.".into()));
            }
            _ => {}
        }
        self.layout();
        if id == DRIVE && self.asks_drive.get().is_some() {
            self.controls.focus(DRIVE_NO);
        }
        if [VOICE, ENGINE].contains(&id) && self.asks_voice.borrow().is_some() {
            self.controls.focus(VOICE_NO);
        }
    }

    fn post(&self, id: i32) {
        let which = id as usize | usize::from(self.drawn.get()) << 16;
        // SAFETY: our own window; no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.window.hwnd), PRESSED, WPARAM(which), LPARAM(0));
        }
    }

    /// A control other than a button says something.
    fn other(&self, id: i32, code: u32) {
        match (id, code) {
            // Enter in a field.
            (MODEL | ADDRESS, 0) => self.post(SAVE),
            (ENTRY, 0) => self.post(ENTRY_SAVE),
            (OPEN_KEY | STOP_KEY | TALK_KEY, 0) => self.post(SHORTCUTS),
            (MODEL | ADDRESS | ENTRY | OPEN_KEY | STOP_KEY | TALK_KEY, EN_SETFOCUS | EN_KILLFOCUS) => {
                // The frame around it changes.
                // SAFETY: our own window.
                unsafe {
                    let _ = InvalidateRect(Some(self.window.hwnd), None, false);
                }
            }
            (MODEL | ADDRESS, EN_CHANGE) => {
                let text = self.controls.typed(id);
                // Also sent while the page is being made.
                let Ok(mut form) = self.form.try_borrow_mut() else {
                    return;
                };
                match id {
                    MODEL => form.model = text,
                    _ => form.address = text,
                }
                self.controls.set(WHO, &self.who(&form));
            }
            // Not while the user walks through an open list: when they chose.
            (PROVIDER | CHECK | APP | WHICH_SCREEN | WAIT | ENGINE, CBN_SELENDOK) => self.post(id),
            (PROVIDER | CHECK | APP | WHICH_SCREEN | WAIT | ENGINE, CBN_SELENDCANCEL) => self.post(NOTHING),
            (SCREEN, BN_CLICKED) => {
                self.change(|s| s.capture = Capture::Screen);
                self.post(NOTHING);
            }
            (ONE_APP, BN_CLICKED) => self.post(APP),
            (DRIVE, BN_CLICKED) => {
                if self.controls.checked(DRIVE) {
                    // Nothing is kept yet: the question comes first.
                    self.asks_drive.set(Some(Instant::now()));
                } else {
                    self.change(|s| {
                        s.drive_consent = false;
                        if s.mode == Mode::Drive {
                            s.mode = Mode::DryRun;
                        }
                    });
                }
                self.post(DRIVE);
            }
            (VOICE, BN_CLICKED) => {
                if self.controls.checked(VOICE) {
                    // Nothing is kept yet: the question comes first.
                    let stt = (self.host.settings)().voice.stt;
                    self.asks_voice.replace(Some((Instant::now(), stt)));
                } else {
                    self.change(Self::voice_off);
                }
                self.post(VOICE);
            }
            (HIDE | CONFIRM | DRAW | OWN_BRAIN | SIGN_IN, BN_CLICKED) => {
                let on = self.controls.checked(id);
                self.change(|s| match id {
                    HIDE => s.hide_password_managers = on,
                    CONFIRM => s.confirm_risky = on,
                    DRAW => s.draw = on,
                    OWN_BRAIN => s.auto_start_brain = on,
                    _ => s.launch_at_login = on,
                });
                self.post(NOTHING);
            }
            _ => {}
        }
    }

    fn restyle(&self, dpi: u32) {
        // The field for a key does not outlive its fonts.
        self.leave_key();
        let old = self.look.replace(Look::new(dpi));
        self.layout();
        drop(old);
    }
}

/// Overwrite what a field gave us.
fn wipe_units(units: &mut [u16]) {
    // SAFETY: the same memory as bytes: any bit pattern is a valid u8.
    let bytes = unsafe { std::slice::from_raw_parts_mut(units.as_mut_ptr().cast::<u8>(), units.len() * 2) };
    wipe(bytes);
}

extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.window.hwnd == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_PAINT => paint::paint(hwnd, &open.look.borrow(), |c| open.controls.frames(c)),
        // WM_PAINT covers all of it.
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => return open.controls.colors(&open.look.borrow(), wparam, lparam),
        WM_DRAWITEM => open.controls.draw(&open.look.borrow(), lparam),
        WM_COMMAND => match told(wparam, &open.controls) {
            Told::Pressed(id) => open.post(id),
            Told::Escape if open.entering.get().is_some() => open.post(ENTRY_LEAVE),
            Told::Escape if open.asks_drive.get().is_some() => open.post(DRIVE_NO),
            Told::Escape if open.asks_voice.borrow().is_some() => open.post(VOICE_NO),
            Told::Escape => close(),
            Told::Other(id, code) => open.other(id, code),
        },
        WM_CLOSE => close(),
        PRESSED if wparam.0 >> 16 == usize::from(open.drawn.get()) => open.pressed((wparam.0 & 0xFFFF) as i32),
        PRESSED => {}
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests; our own window.
            unsafe {
                let r = *(lparam.0 as *const RECT);
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
            }
            open.icons.replace(window_icons(hwnd));
            open.restyle((wparam.0 & 0xFFFF) as u32);
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let dpi = open.look.borrow().dpi;
            open.restyle(dpi);
        }
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
