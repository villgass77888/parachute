//! The settings window: the model and the safety check, the saved keys, what
//! may be seen, when it asks, how it looks and starts, and the user's voice.
//! What is on it is in [`crate::settings_page`], and what it accepts in
//! [`crate::models`] and [`crate::voice`]; this shows it and hands the result
//! to the app.
//!
//! A key is only ever in the field it is pasted into, in a [`Secret`], and in
//! the store. The field shows dots, and is overwritten before it goes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use freefall_client_core::disclosure::{Speech, speech_to};
use freefall_client_core::memory::entry::app_name;
use freefall_client_core::protocol::Mode;
use freefall_windows::secret::wipe;
use freefall_windows::win::capture;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Controls::EM_EMPTYUNDOBUFFER;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, GetWindowRect, MSG, PostMessageW,
    SPI_SETCLIENTAREAANIMATION, SendMessageW, SetForegroundWindow, SetWindowTextW, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_DPICHANGED, WM_MOUSEWHEEL, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOREDIRECTIONBITMAP,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::app::window_icons;
use super::controls::{Told, told};
use super::glass;
use super::sheet::{Form as SheetForm, STYLE, Sheet};
use super::tray::Icon;
use super::window::{self, Monitor, Spec};
use crate::ask_box::keep_inside;
use crate::first_run::SETTLE;
use crate::hotkey;
use crate::memory::{self, Act, Do, Memories};
use crate::models::{CHECKS, Form, PROVIDERS, keys};
use crate::screens;
use crate::secrets::{Secret, SecretStore};
use crate::settings::{Capture, Display, Settings};
pub use crate::settings_page::*;
use crate::voice::{ENGINES, Voice};
use crate::wave::Kind;

pub const SETTINGS_CLASS: PCWSTR = w!("ParachuteSettings");

const FORM: SheetForm = SheetForm {
    radius: 28,
    header: HEADER,
    half: false,
    // The only wave here is light, and nothing under it moves.
    at_once: &[],
    with: &[],
};

/// A button was pressed: its id, and which drawing it was in. It is posted,
/// because the answer may destroy the very button that sent it.
const PRESSED: u32 = WM_APP + 1;
/// Only draw again.
const NOTHING: i32 = 0;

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
    pub memory: Box<dyn Fn() -> Memories>,
    /// Forget what was learned, in the file and in a brain that runs.
    pub erase: Box<dyn Fn() -> Result<(), String>>,
    /// Do this with one thing that is remembered.
    pub act: Box<dyn Fn(Act) -> Result<(), String>>,
    /// Show the user the memory file.
    pub open_file: Box<dyn Fn() -> Result<(), String>>,
}

struct Open {
    sheet: Sheet,
    icons: RefCell<Option<[Icon; 2]>>,
    host: Host,
    tab: Cell<Tab>,
    /// What is there in place of the page, and since when.
    over: RefCell<Option<(Over, Instant)>>,
    form: RefCell<Form>,
    /// The key row whose field is open.
    entering: Cell<Option<usize>>,
    /// "Delete all" or "Forget everything" was pressed once, and when.
    sure: Cell<Option<Instant>>,
    apps: RefCell<Vec<String>>,
    /// What is remembered, as it is on the page.
    memory: RefCell<Memories>,
    row: Cell<Option<Row>>,
    group: Cell<Option<usize>>,
    /// What the list of screens shows.
    screens: RefCell<Vec<(Display, String)>>,
    /// Which part of a long page is shown, of how many.
    part: Cell<(usize, usize)>,
    /// What the last press led to; false: it went wrong.
    note: RefCell<Option<(bool, String)>>,
    /// The fields get their text, and nobody types it.
    filling: Cell<bool>,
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
        ex_style: WS_EX_NOREDIRECTIONBITMAP,
        rect: [0; 4],
        owner: None,
    })?;
    let at = window::pointer_monitor();
    let form = Form::new(&(host.settings)());
    let open = Rc::new(Open {
        icons: RefCell::new(window_icons(window.hwnd)),
        sheet: Sheet::new(window, at.dpi, FORM)?,
        host,
        tab: Cell::new(Tab::Model),
        over: RefCell::default(),
        form: RefCell::new(form),
        entering: Cell::new(None),
        sure: Cell::new(None),
        memory: RefCell::default(),
        row: Cell::new(None),
        group: Cell::new(None),
        apps: RefCell::default(),
        screens: RefCell::default(),
        part: Cell::new((0, 1)),
        note: RefCell::new(None),
        filling: Cell::new(false),
        drawn: Cell::new(0),
    });
    OPEN.set(Some(open.clone()));
    open.layout_on(&at, How::default());
    open.centre(&at);
    // A session captures nothing while a key is typed, and Windows keeps this
    // window out of every frame; if it cannot, the window does not show.
    if !open.sheet.window.show(true) {
        close();
        return Err(
            "Windows cannot keep the settings window out of pictures of the screen, so it stays closed.".into(),
        );
    }
    open.sheet.appear();
    open.front();
    open.sheet.controls.focus(PROVIDER);
    Ok(())
}

/// Turn to where the user's voice is.
pub fn show_voice() {
    if let Some(open) = current() {
        open.post(Tab::Voice.id());
    }
}

pub fn close() {
    if let Some(open) = OPEN.take() {
        open.leave_key();
    }
}

/// Light crosses the window now. For tests.
pub fn waving() -> bool {
    current().is_some_and(|open| open.sheet.waving())
}

/// Tab, Enter and Esc in this window. True when `msg` is done with.
pub fn takes(msg: &MSG) -> bool {
    current().is_some_and(|open| open.sheet.takes(msg))
}

/// How the window is drawn again.
#[derive(Default)]
struct How {
    /// This part has to be in sight.
    find: Option<i32>,
    /// The fields show what is kept, not what was typed.
    refill: bool,
    /// Something was saved with this button.
    saved: Option<i32>,
}

impl Open {
    fn front(&self) {
        // SAFETY: our own window.
        unsafe {
            let _ = SetForegroundWindow(self.sheet.hwnd());
        }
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

    fn layout(&self, how: How) {
        self.layout_on(&Monitor::of(self.sheet.hwnd()), how);
    }

    /// Show what is open now. What stays on the page keeps what is typed in
    /// it, and the keyboard.
    fn layout_on(&self, on: &Monitor, how: How) {
        let s = (self.host.settings)();
        if self.tab.get() == Tab::Sharing {
            self.screens
                .replace(screens::choices(&capture::displays(), &s.display).0);
        }
        self.memory.replace(match self.tab.get() {
            Tab::Memory => (self.host.memory)(),
            _ => Memories::default(),
        });
        let saved: Vec<Option<bool>> = keys().iter().map(|(_, name)| self.host.keys.has(name).ok()).collect();
        let made = {
            let (over, form, note) = (self.over.borrow(), self.form.borrow(), self.note.borrow());
            let (screens, apps, memory) = (self.screens.borrow(), self.apps.borrow(), self.memory.borrow());
            let dpi = i64::from(self.sheet.dpi().max(1));
            let at_96 = |v: i32| (i64::from(v) * 96 / dpi) as i32;
            let work = on
                .sides()
                .map(|(_, [left, top, right, bottom])| (at_96(right - left), at_96(bottom - top)));
            let view = View {
                tab: self.tab.get(),
                over: over.as_ref().map(|(over, _)| over),
                settings: &s,
                form: &form,
                saved: &saved,
                entering: self.entering.get(),
                sure: self.sure.get().is_some(),
                screen: screens.iter().position(|(d, _)| *d == s.display).unwrap_or(0),
                screens: &screens,
                apps: &apps,
                speech: s.speech(),
                asked: self.asked_voice(),
                memory: &memory,
                row: self.row.get(),
                group: self.group.get(),
                note: note.as_ref().map(|(fine, note)| (*fine, note.as_str())),
                part: self.part.get().0,
                find: how.find,
                still: !glass::moves(),
            };
            self.sheet.guard(view.guarded());
            page(&view, &self.sheet.sizes(), work.unwrap_or((i32::MAX, i32::MAX)))
        };
        self.part.set((made.part, made.parts));
        let controls = &self.sheet.controls;
        let focused = controls.focused();
        let there = FIELDS.map(|id| controls.get(id).is_some());
        let size = self.sheet.size();
        match how.saved.and_then(|id| self.sheet.middle_of(id)) {
            Some(from) => self.sheet.set_waving(made.page, false, Kind::Saved, from),
            None => {
                self.sheet.end_wave();
                self.sheet.set(made.page, false);
            }
        }
        self.filling.set(true);
        for (id, there) in FIELDS.into_iter().zip(there) {
            if !there || how.refill {
                controls.set(id, &self.kept(id, &s));
            }
        }
        self.filling.set(false);
        if self.sheet.size() != size {
            self.stay(on);
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        // What had the keyboard may be gone; then the open page's name has it.
        if focused != crate::layout::PLAIN && controls.get(focused).is_none() {
            controls.focus(self.tab.get().id());
        }
    }

    /// The window has another size: all of it stays on the screen.
    fn stay(&self, on: &Monitor) {
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe {
            let _ = GetWindowRect(self.sheet.hwnd(), &mut r);
        }
        let there = (r.left, r.top);
        let at = on.sides().map(|(_, work)| keep_inside(there, work, self.sheet.size()));
        self.sheet.place(at.unwrap_or(there));
    }

    /// What a field shows before anybody types in it.
    fn kept(&self, id: i32, s: &Settings) -> String {
        match id {
            MODEL => self.form.borrow().model.clone(),
            ADDRESS => self.form.borrow().address.clone(),
            OPEN_KEY => s.hotkey_open.to_string(),
            STOP_KEY => s.hotkey_stop.map(|k| k.to_string()).unwrap_or_default(),
            WORDS => match self.row.get() {
                Some(Row::Edit(id)) => {
                    let memory = self.memory.borrow();
                    let one = memory.entries.iter().find(|e| e.id == id);
                    one.map(|e| e.text.clone()).unwrap_or_default()
                }
                _ => String::new(),
            },
            _ => s.hotkey_talk.to_string(),
        }
    }

    /// Where the voice would go that the question is about.
    fn asked_voice(&self) -> Option<Speech> {
        let over = self.over.borrow();
        let Some((Over::Microphone(stt), _)) = over.as_ref() else {
            return None;
        };
        let s = (self.host.settings)();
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

    /// Nothing of the memory is sent until the user is asked again.
    fn memory_off(s: &mut Settings) {
        s.memory.on = false;
        s.memory.agreed = None;
    }

    /// Put this in place of the page.
    fn show_over(&self, over: Over) {
        self.over.replace(Some((over, Instant::now())));
        self.part.set((0, 1));
    }

    /// A yes that comes as fast as the second click of a double click is none.
    fn settled(&self) -> bool {
        let over = self.over.borrow();
        over.as_ref().is_some_and(|(_, since)| since.elapsed() >= SETTLE)
    }

    /// The second press, for what cannot be undone. It is where the first
    /// one was, so the end of a double click does not count.
    fn is_sure(&self) -> bool {
        let sure = self.sure.get().is_some_and(|since| since.elapsed() >= SETTLE);
        if sure {
            self.sure.set(None);
        }
        sure
    }

    fn pick_engine(&self, n: usize) {
        let Some(engine) = ENGINES.get(n) else { return };
        let s = (self.host.settings)();
        if engine.stt == s.voice.stt {
            return;
        }
        // The yes was for another company. This one is asked about first, when
        // it could be used at all.
        if s.speech().is_some() && self.host.keys.has(engine.key).unwrap_or(false) {
            self.show_over(Over::Microphone(engine.stt.into()));
            return;
        }
        self.change(|s| {
            Self::voice_off(s);
            s.voice.stt = engine.stt.into();
        });
    }

    /// True when they are kept.
    fn save_shortcuts(&self) -> bool {
        let typed = [OPEN_KEY, STOP_KEY, TALK_KEY].map(|id| self.sheet.controls.typed(id));
        let mut s = (self.host.settings)();
        let result = hotkey::all(&typed[0], &typed[1], &typed[2]).and_then(|(open, stop, talk)| {
            (s.hotkey_open, s.hotkey_stop, s.hotkey_talk) = (open, stop, talk);
            (self.host.save)(s)
        });
        let kept = result.is_ok();
        self.say(result.map(|()| "Saved. They work at once.".into()));
        kept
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
        let Some(field) = self.sheet.controls.get(ENTRY) else {
            return;
        };
        let mut units = self.sheet.controls.units(ENTRY);
        self.sheet.controls.set(ENTRY, &"x".repeat(units.len()));
        self.sheet.controls.set(ENTRY, "");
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
        self.layout(How {
            find: Some(ENTRY),
            ..How::default()
        });
        self.sheet.controls.focus(ENTRY);
    }

    fn save_key(&self) {
        let Some(row) = self.entering.get() else { return };
        let (label, name) = keys()[row];
        let mut units = self.sheet.controls.units(ENTRY);
        // The secret owns the only text made here, and wipes it.
        let key = Secret::new(String::from_utf16_lossy(&units));
        wipe_units(&mut units);
        let saved = key.and_then(|key| self.host.keys.save(name, &key));
        // Kept or not, it does not stay in the field.
        self.wipe_entry();
        if saved.is_ok() {
            self.leave_key();
            (self.host.keys_changed)();
        }
        self.say(match saved {
            Ok(()) => Ok(format!("The {label} key is saved.")),
            Err(why) => Err(format!("Not saved: {why}.")),
        });
    }

    /// True when it is kept.
    fn save_model(&self) -> bool {
        let before = (self.host.settings)();
        let result = self.form.borrow().apply(&before);
        let result = result.and_then(|s| (self.host.save)(s));
        let kept = result.is_ok();
        self.say(result.map(|()| "Saved.".into()));
        kept
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) {
        let mut s = (self.host.settings)();
        change(&mut s);
        self.note.replace(None);
        if let Err(why) = (self.host.save)(s) {
            self.say(Err(why));
        }
    }

    /// Share only one app: this one, or the one that was picked before.
    fn one_app(&self, app: Option<String>) {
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

    /// The apps that can be shared, and those that were picked before.
    fn list_apps(&self) {
        let s = (self.host.settings)();
        let mut apps = freefall_windows::win::shareable_apps();
        for app in s.private_app.iter().chain(&s.recent_private_apps) {
            if !apps.iter().any(|a| a.eq_ignore_ascii_case(app)) {
                apps.push(app.clone());
            }
        }
        self.apps.replace(apps);
    }

    fn turn_to(&self, tab: Tab) {
        self.leave_key();
        self.sure.set(None);
        self.over.take();
        self.row.take();
        self.group.take();
        self.part.set((0, 1));
        self.tab.set(tab);
        self.form.replace(Form::new(&(self.host.settings)()));
        let name = TABS.iter().find(|t| t.0 == tab).map_or("", |t| t.2);
        // SAFETY: our own window and a string that outlives the call.
        unsafe {
            let title = HSTRING::from(format!("Parachute settings: {name}"));
            let _ = SetWindowTextW(self.sheet.hwnd(), &title);
        }
    }

    fn pressed(&self, id: i32) {
        // What a switch led to is still to be read.
        if id != NOTHING {
            self.note.replace(None);
        }
        // Whatever else is pressed is no answer to a question in the foot.
        if ![NOTHING, DELETE_SURE, ERASE_SURE, CLEAR_SURE].contains(&id) {
            self.sure.set(None);
        }
        let mut how = How::default();
        // This gets the keyboard afterwards.
        let mut focus = None;
        let row = |first: i32| (id - first) as usize;
        match id {
            CLOSE => return close(),
            BACK => {
                focus = match self.over.take() {
                    Some((Over::Providers, _)) => Some(PROVIDER),
                    Some((Over::Screens, _)) => Some(WHICH_SCREEN),
                    Some((Over::Apps, _)) => Some(APP),
                    Some((Over::Sent, _)) => Some(SENT),
                    Some((Over::Entries, _)) => Some(ENTRIES),
                    Some((Over::LeftOut, _)) => Some(LEFT_OUT),
                    _ => None,
                };
                self.row.take();
                self.group.take();
                self.part.set((0, 1));
            }
            MORE | EARLIER => {
                // A key does not outlive its field.
                self.leave_key();
                self.row.take();
                let (part, parts) = self.part.get();
                let next = if id == MORE { part + 1 } else { part.saturating_sub(1) };
                self.part.set((next.min(parts - 1), parts));
                let left = if next + 1 >= parts { EARLIER } else { MORE };
                focus = Some(if next == 0 { MORE } else { left });
            }
            PAGE..PROVIDER => {
                if let Some((tab, ..)) = TABS.get(row(PAGE)) {
                    self.turn_to(*tab);
                }
                how.refill = true;
            }
            PROVIDER => {
                self.show_over(Over::Providers);
                let row = self.form.borrow().provider.unwrap_or(0) as i32;
                focus = Some(PROVIDER_ROW + row);
            }
            PROVIDER_ROW..CHECK => {
                if row(PROVIDER_ROW) < PROVIDERS.len() {
                    self.form.borrow_mut().pick(row(PROVIDER_ROW), &(self.host.settings)());
                }
                self.over.take();
                how.refill = true;
                focus = Some(PROVIDER);
            }
            CHECK..EARLIER => {
                if row(CHECK) < CHECKS.len() {
                    self.form.borrow_mut().check = Some(row(CHECK));
                }
            }
            SAVE => {
                if self.save_model() {
                    how.saved = Some(SAVE);
                }
            }
            KEY_SET..KEY_DELETE => return self.enter_key(row(KEY_SET)),
            KEY_DELETE..=KEY_DELETE_LAST => {
                let (label, name) = keys()[row(KEY_DELETE)];
                self.leave_key();
                let result = self.host.keys.delete(name);
                (self.host.keys_changed)();
                self.say(result.map(|()| format!("The {label} key is deleted.")));
            }
            ENTRY_SAVE => {
                let at = self.entering.get();
                self.save_key();
                // Where the field was, or in it once more.
                focus = Some(self.entering.get().map_or(KEY_SET + at.unwrap_or(0) as i32, |_| ENTRY));
            }
            ENTRY_LEAVE => {
                focus = self.entering.get().map(|row| KEY_SET + row as i32);
                self.leave_key();
            }
            DELETE_ALL => {
                self.leave_key();
                self.sure.set(Some(Instant::now()));
                focus = Some(DELETE_NOT);
            }
            DELETE_NOT => {
                self.sure.set(None);
                focus = Some(DELETE_ALL);
            }
            DELETE_SURE => {
                if !self.is_sure() {
                    return;
                }
                // No key is left to talk with.
                self.change(Self::voice_off);
                let result = self.host.keys.delete_all();
                (self.host.keys_changed)();
                self.say(result.map(|()| "All saved keys are deleted.".into()));
            }
            SCREEN => self.change(|s| s.capture = Capture::Screen),
            ONE_APP => {
                self.one_app(None);
                if (self.host.settings)().private_app.is_none() {
                    focus = Some(APP);
                }
            }
            WHICH_SCREEN => {
                self.show_over(Over::Screens);
                let display = (self.host.settings)().display;
                let at = self.screens.borrow().iter().position(|(d, _)| *d == display);
                focus = Some(SCREEN_ROW + at.unwrap_or(0) as i32);
            }
            APP => {
                self.list_apps();
                self.show_over(Over::Apps);
                let own = (self.host.settings)().private_app.unwrap_or_default();
                let at = self.apps.borrow().iter().position(|a| a.eq_ignore_ascii_case(&own));
                let there = !self.apps.borrow().is_empty();
                focus = Some(if there { APP_ROW + at.unwrap_or(0) as i32 } else { BACK });
            }
            SCREEN_ROW..APP_ROW => {
                let screen = self.screens.borrow().get(row(SCREEN_ROW)).cloned();
                if let Some((screen, _)) = screen {
                    self.change(|s| {
                        s.capture = Capture::Screen;
                        s.display = screen;
                    });
                }
                self.over.take();
                focus = Some(WHICH_SCREEN);
            }
            APP_ROW..OUT_ROW => {
                let app = self.apps.borrow().get(row(APP_ROW)).cloned();
                self.over.take();
                if app.is_some() {
                    self.one_app(app);
                }
                focus = Some(APP);
            }
            FORGET => {
                let mut s = (self.host.settings)();
                Self::voice_off(&mut s);
                Self::memory_off(&mut s);
                let result = (self.host.save)(s).and_then(|()| (self.host.forget)());
                self.say(result.map(|()| "Forgotten. Parachute asks again before anything is sent.".into()));
            }
            WAIT_LESS => self.change(|s| s.confirm_wait_s = wait(s.confirm_wait_s, -1)),
            WAIT_MORE => self.change(|s| s.confirm_wait_s = wait(s.confirm_wait_s, 1)),
            DRIVE if (self.host.settings)().drive_consent => self.change(|s| {
                s.drive_consent = false;
                if s.mode == Mode::Drive {
                    s.mode = Mode::DryRun;
                }
            }),
            DRIVE => {
                // Nothing is kept yet: the question comes first.
                self.show_over(Over::Drive);
                focus = Some(DRIVE_NO);
            }
            DRIVE_NO => {
                self.over.take();
                focus = Some(DRIVE);
            }
            DRIVE_YES => {
                if !self.settled() || !self.is_over(&Over::Drive) {
                    return;
                }
                self.over.take();
                self.change(|s| s.drive_consent = true);
                focus = Some(DRIVE);
            }
            SHORTCUTS => {
                if self.save_shortcuts() {
                    (how.saved, how.refill) = (Some(SHORTCUTS), true);
                }
            }
            LOOK..LIGHT => {
                if let Some((look, _)) = LOOKS.get(row(LOOK)) {
                    self.change(|s| s.look = *look);
                }
            }
            HIDE | CONFIRM | DRAW | LIGHT | OWN_BRAIN | SIGN_IN => self.change(|s| {
                let switch = match id {
                    HIDE => &mut s.hide_password_managers,
                    CONFIRM => &mut s.confirm_risky,
                    DRAW => &mut s.draw,
                    LIGHT => &mut s.wave,
                    OWN_BRAIN => &mut s.auto_start_brain,
                    _ => &mut s.launch_at_login,
                };
                *switch = !*switch;
            }),
            VOICE if (self.host.settings)().speech().is_some() => self.change(Self::voice_off),
            VOICE => {
                // Nothing is kept yet: the question comes first.
                self.show_over(Over::Microphone((self.host.settings)().voice.stt));
                focus = Some(VOICE_NO);
            }
            ENGINE..LOOK => {
                self.pick_engine(row(ENGINE));
                if self.over.borrow().is_some() {
                    focus = Some(VOICE_NO);
                }
            }
            VOICE_NO => {
                self.over.take();
                focus = Some(VOICE);
            }
            VOICE_YES => {
                let to = self.asked_voice();
                if !self.settled() || to.is_none() {
                    return;
                }
                if let Some((Over::Microphone(stt), _)) = self.over.take() {
                    self.change(|s| {
                        s.voice = Voice {
                            on: true,
                            stt,
                            agreed: to,
                        }
                    });
                }
                focus = Some(VOICE);
            }
            MEMORY if (self.host.settings)().memory_to().is_some() => self.change(Self::memory_off),
            MEMORY => {
                // Nothing is kept yet: the question comes first.
                self.show_over(Over::Memory((self.host.settings)().planner()));
                focus = Some(MEMORY_NO);
            }
            MEMORY_NO => {
                self.over.take();
                focus = Some(MEMORY);
            }
            MEMORY_YES => {
                if !self.settled() || !matches!(&*self.over.borrow(), Some((Over::Memory(_), _))) {
                    return;
                }
                // The company that the page named, whatever is set by now.
                if let Some((Over::Memory(to), _)) = self.over.take() {
                    self.change(|s| {
                        s.memory.on = true;
                        s.memory.agreed = Some(to);
                    });
                }
                focus = Some(MEMORY);
            }
            LEARN if (self.host.settings)().memory.learn => self.change(|s| s.memory.learn = false),
            LEARN => {
                self.show_over(Over::Learning);
                focus = Some(LEARN_NO);
            }
            LEARN_NO => {
                self.over.take();
                focus = Some(LEARN);
            }
            LEARN_YES => {
                if !self.settled() || !self.is_over(&Over::Learning) {
                    return;
                }
                self.over.take();
                self.change(|s| s.memory.learn = true);
                focus = Some(LEARN);
            }
            SENT => {
                self.show_over(Over::Sent);
                focus = Some(BACK);
            }
            ENTRIES => {
                self.show_over(Over::Entries);
                focus = Some(BACK);
            }
            LEFT_OUT => {
                self.list_apps();
                let left_out = (self.host.settings)().memory.not_in;
                let mut apps = self.apps.borrow_mut();
                let more = left_out
                    .into_iter()
                    .filter(|app| !apps.contains(app))
                    .collect::<Vec<_>>();
                apps.extend(more);
                // One program is there once, however it is written.
                let mut seen = Vec::new();
                apps.retain(|app| {
                    let name = app_name(app);
                    let new = !seen.contains(&name);
                    seen.push(name);
                    new
                });
                drop(apps);
                self.show_over(Over::LeftOut);
                focus = Some(BACK);
            }
            OUT_ROW..PIN => {
                let at = row(OUT_ROW);
                let Some(app) = self.apps.borrow().get(at).cloned() else {
                    return;
                };
                self.row.take();
                let out = (self.host.settings)().memory.left_out(&app);
                focus = Some(id);
                if !out && self.memory.borrow().about(&app) > 0 {
                    self.row.set(Some(Row::LeaveOut(at)));
                    focus = Some(OUT_NO);
                } else {
                    self.change(|s| s.memory.leave_out(&app, !out));
                }
            }
            OUT_NO => {
                if let Some(Row::LeaveOut(at)) = self.row.take() {
                    focus = Some(OUT_ROW + at as i32);
                }
            }
            OUT_YES => {
                let Some(Row::LeaveOut(at)) = self.row.take() else {
                    return;
                };
                let Some(app) = self.apps.borrow().get(at).cloned() else {
                    return;
                };
                // Nothing new comes before the old is gone.
                self.change(|s| s.memory.leave_out(&app, true));
                if (self.host.settings)().memory.left_out(&app) {
                    let result = (self.host.act)(Act::ForgetApp(app.clone()));
                    self.say(result.map(|()| format!("{app} is left out, and what was about it is deleted.")));
                }
                focus = Some(OUT_ROW + at as i32);
            }
            GROUP..=GROUP_LAST => {
                self.row.take();
                self.group.set((row(GROUP)).checked_sub(1));
                self.part.set((0, 1));
                focus = Some(id);
            }
            ADD => {
                self.row.set(Some(Row::New));
                how.refill = true;
                focus = Some(WORDS);
            }
            PIN..=USE_LAST => {
                let at = row(PIN) % 1000;
                let Some(e) = self.memory.borrow().entries.get(at).cloned() else {
                    return;
                };
                let what = match id {
                    PIN..EDIT => Do::Pin(!e.pinned),
                    EDIT..DELETE => {
                        self.row.set(Some(Row::Edit(e.id)));
                        // Not what was typed for another one.
                        how.refill = true;
                        focus = Some(WORDS);
                        return self.show(how, focus);
                    }
                    DELETE..USE => {
                        self.row.set(Some(Row::Delete(e.id)));
                        focus = Some(KEEP_ONE);
                        return self.show(how, focus);
                    }
                    _ => Do::Use,
                };
                self.row.take();
                self.act(e.id, &e.text, what);
                focus = self.place_of(e.id, PIN);
            }
            WORDS_LEAVE | KEEP_ONE => {
                focus = match self.row.take() {
                    Some(Row::Edit(id)) => self.place_of(id, EDIT),
                    Some(Row::Delete(id)) => self.place_of(id, DELETE),
                    _ => Some(ADD),
                };
            }
            WORDS_SAVE => {
                let typed = self.sheet.controls.typed(WORDS);
                let (done, then) = match self.row.get() {
                    Some(Row::New) => {
                        let result = (self.host.act)(Act::Add(typed));
                        let done = result.is_ok();
                        self.say(result.map(|()| "Parachute remembers that.".into()));
                        (done, Some(ADD))
                    }
                    Some(Row::Edit(id)) => {
                        let seen = self.kept(WORDS, &(self.host.settings)());
                        (self.act(id, &seen, Do::Edit(typed)), self.place_of(id, EDIT))
                    }
                    _ => return,
                };
                // What was refused stays in the field.
                focus = if done { then } else { Some(WORDS) };
                if done {
                    self.row.take();
                }
            }
            PAUSE_ONE => {
                let Some(Row::Delete(id)) = self.row.take() else {
                    return;
                };
                let one = self.memory.borrow().entries.iter().find(|e| e.id == id).cloned();
                if let Some(e) = one
                    && self.act(id, &e.text, Do::Pause)
                {
                    self.say(Ok("Paused. It stays here, and is not used.".into()));
                }
                focus = self.place_of(id, USE);
            }
            CLEAR => {
                self.sure.set(Some(Instant::now()));
                focus = Some(CLEAR_NOT);
            }
            CLEAR_NOT => focus = Some(CLEAR),
            CLEAR_SURE => {
                let Some(group) = self.group.get().filter(|_| self.is_sure()) else {
                    return;
                };
                let memory = self.memory.borrow().clone();
                let these = memory.entries.iter().filter(|e| memory::group(e.class) == group);
                let result = (self.host.act)(Act::ForgetThese(these.map(|e| (e.id, e.text.clone())).collect()));
                if result.is_ok() {
                    self.group.take();
                    self.part.set((0, 1));
                }
                self.say(result.map(|()| "Forgotten.".into()));
                focus = Some(BACK);
            }
            FORGET_ONE => {
                let Some(Row::Delete(id)) = self.row.take() else {
                    return;
                };
                let one = self.memory.borrow().entries.iter().find(|e| e.id == id).cloned();
                if let Some(e) = one
                    && self.act(id, &e.text, Do::Delete)
                {
                    self.say(Ok("Deleted.".into()));
                }
                focus = Some(BACK);
            }
            OPEN_FILE => {
                if let Err(why) = (self.host.open_file)() {
                    self.say(Err(why));
                }
            }
            ERASE => {
                self.sure.set(Some(Instant::now()));
                focus = Some(ERASE_NOT);
            }
            ERASE_NOT => {
                self.sure.set(None);
                focus = Some(ERASE);
            }
            ERASE_SURE => {
                if !self.is_sure() {
                    return;
                }
                let result = (self.host.erase)();
                self.say(result.map(|()| "Everything Parachute learned is forgotten.".into()));
            }
            _ => {}
        }
        self.show(how, focus);
    }

    /// Do this with an entry; true when it is done.
    fn act(&self, id: u64, seen: &str, what: Do) -> bool {
        let seen = seen.to_string();
        let result = (self.host.act)(Act::On { id, seen, what });
        let done = result.is_ok();
        if let Err(why) = result {
            self.say(Err(why));
        }
        done
    }

    /// The button of entry `id` as it is listed now: the one that begins with
    /// `first`.
    fn place_of(&self, id: u64, first: i32) -> Option<i32> {
        let at = (self.host.memory)().entries.iter().position(|e| e.id == id);
        at.map(|at| first + at as i32)
    }

    /// Draw it, and give `focus` the keyboard.
    fn show(&self, mut how: How, focus: Option<i32>) {
        how.find = focus;
        self.layout(how);
        if let Some(id) = focus.filter(|id| self.sheet.controls.get(*id).is_some()) {
            self.sheet.controls.focus(id);
        }
    }

    fn is_over(&self, what: &Over) -> bool {
        self.over.borrow().as_ref().is_some_and(|(over, _)| over == what)
    }

    /// Esc: out of what is open, one at a time.
    fn escape(&self) {
        let over = self.over.borrow().as_ref().map(|(over, _)| over.clone());
        match over {
            _ if self.entering.get().is_some() => self.post(ENTRY_LEAVE),
            Some(Over::Entries) if self.row.get().is_some() => self.post(WORDS_LEAVE),
            Some(Over::LeftOut) if self.row.get().is_some() => self.post(OUT_NO),
            Some(Over::Drive) => self.post(DRIVE_NO),
            Some(Over::Microphone(_)) => self.post(VOICE_NO),
            Some(Over::Memory(_)) => self.post(MEMORY_NO),
            Some(Over::Learning) => self.post(LEARN_NO),
            Some(_) => self.post(BACK),
            None => close(),
        }
    }

    fn post(&self, id: i32) {
        let which = id as usize | usize::from(self.drawn.get()) << 16;
        // SAFETY: our own window; no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.sheet.hwnd()), PRESSED, WPARAM(which), LPARAM(0));
        }
    }

    /// A control other than a button says something.
    fn other(&self, id: i32, code: u32) {
        match (id, code) {
            // Enter in a field.
            (MODEL | ADDRESS, 0) => self.post(SAVE),
            (ENTRY, 0) => self.post(ENTRY_SAVE),
            (WORDS, 0) => self.post(WORDS_SAVE),
            (OPEN_KEY | STOP_KEY | TALK_KEY, 0) => self.post(SHORTCUTS),
            (MODEL | ADDRESS | ENTRY | WORDS | OPEN_KEY | STOP_KEY | TALK_KEY, EN_SETFOCUS | EN_KILLFOCUS) => {
                // The frame around it changes.
                self.sheet.repaint();
            }
            (MODEL | ADDRESS | OPEN_KEY | STOP_KEY | TALK_KEY, EN_CHANGE) if !self.filling.get() => {
                // What was saved is not what is there now.
                let said = self.note.take().is_some();
                let form = matches!(id, MODEL | ADDRESS);
                if form {
                    let text = self.sheet.controls.typed(id);
                    let mut form = self.form.borrow_mut();
                    match id {
                        MODEL => form.model = text,
                        _ => form.address = text,
                    }
                }
                // Who receives data may be another one.
                if said || form {
                    self.layout(How::default());
                }
            }
            // A switch or a choice was pressed, or has the keyboard at Enter.
            (_, BN_CLICKED) if !FIELDS.contains(&id) => self.post(id),
            _ => {}
        }
    }

    fn restyle(&self, dpi: u32) {
        // The field for a key does not outlive its letters.
        self.leave_key();
        if let Err(e) = self.sheet.restyle(dpi) {
            eprintln!("settings: {e}");
        }
        self.layout(How::default());
    }
}

/// These keep what the user types until it is saved.
const FIELDS: [i32; 6] = [MODEL, ADDRESS, OPEN_KEY, STOP_KEY, TALK_KEY, WORDS];
const GROUP_LAST: i32 = GROUP + GROUPS.len() as i32;

/// Overwrite what a field gave us.
fn wipe_units(units: &mut [u16]) {
    // SAFETY: the same memory as bytes: any bit pattern is a valid u8.
    let bytes = unsafe { std::slice::from_raw_parts_mut(units.as_mut_ptr().cast::<u8>(), units.len() * 2) };
    wipe(bytes);
}

extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(open) = current().filter(|o| o.sheet.hwnd() == hwnd) else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_COMMAND => match told(wparam, &open.sheet.controls) {
            Told::Pressed(id) => open.post(id),
            Told::Escape => open.escape(),
            Told::Other(id, code) => open.other(id, code),
        },
        WM_CLOSE => close(),
        PRESSED if wparam.0 >> 16 == usize::from(open.drawn.get()) => open.pressed((wparam.0 & 0xFFFF) as i32),
        PRESSED => {}
        WM_MOUSEWHEEL => {
            let up = (wparam.0 >> 16) as u16 as i16 > 0;
            let (part, parts) = open.part.get();
            if if up { part > 0 } else { part + 1 < parts } {
                open.post(if up { EARLIER } else { MORE });
            }
        }
        WM_DPICHANGED => {
            // SAFETY: Windows passes the rectangle it suggests.
            let r = unsafe { *(lparam.0 as *const RECT) };
            open.icons.replace(window_icons(hwnd));
            open.restyle((wparam.0 & 0xFFFF) as u32);
            open.sheet.place((r.left, r.top));
        }
        // Only how much moves: a key that is being typed stays.
        WM_SETTINGCHANGE if wparam.0 as u32 == SPI_SETCLIENTAREAANIMATION.0 => {
            open.sheet.ask_calm();
            open.layout(How::default());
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
