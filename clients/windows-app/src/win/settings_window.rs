//! The settings window: the model and the safety check, the saved keys, what
//! may be seen, when it asks, how it looks and starts, and the user's voice.
//! What is on it is in [`crate::settings_page`], and what it accepts in
//! [`crate::models`] and [`crate::voice`]; this shows it and hands the result
//! to the app.
//!
//! A key is only ever in the field it is pasted into, in a [`Secret`], and in
//! the store. The field shows dots, and is overwritten before it goes.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

use freefall_client_core::disclosure::{Speech, speech_to};
use freefall_client_core::memory::entry::app_name;
use freefall_client_core::protocol::Mode;
use freefall_windows::secret::wipe;
use freefall_windows::win::capture;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Controls::EM_EMPTYUNDOBUFFER;
use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, DefWindowProcW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, GetWindowRect, MSG, PostMessageW,
    SPI_SETCLIENTAREAANIMATION, SendMessageW, SetForegroundWindow, SetWindowTextW, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CLOSE, WM_COMMAND, WM_DPICHANGED, WM_MOUSEWHEEL, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_NOREDIRECTIONBITMAP,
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
use crate::models::{self, CHECKS, Form, Mark, PROVIDERS, keys};
use crate::models_page::{self, Next};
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
/// The user answered who may receive data; `WPARAM` 1: with a yes.
const ANSWERED: u32 = WM_APP + 2;
/// A task began or ended.
const LOOK_AGAIN: u32 = WM_APP + 3;
/// The user wants to type the key again that was not accepted.
const CHANGE_KEY: u32 = WM_APP + 4;

/// Names of companies, for settings.
pub type Pending = Box<dyn Fn(&Settings) -> Vec<String>>;

/// What the window needs of the app.
pub struct Host {
    pub settings: Box<dyn Fn() -> Settings>,
    /// Keep these; they count at once.
    pub save: Box<dyn Fn(Settings) -> Result<(), String>>,
    pub keys: Box<dyn SecretStore>,
    pub keys_changed: Box<dyn Fn()>,
    /// Who would receive data with these settings and was not agreed to.
    pub pending: Pending,
    /// A task runs.
    pub busy: Box<dyn Fn() -> bool>,
    /// Ask once more who may receive data.
    pub ask_again: Box<dyn Fn()>,
    /// Bring up the ask box.
    pub ask: Box<dyn Fn()>,
    /// Open a company's page for keys in the user's browser.
    pub browse: Box<dyn Fn(&'static str) -> Result<(), String>>,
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

/// What was set when everybody in it was agreed to last. Only this is put
/// back: never a yes.
struct Agreed {
    provider: String,
    decider: String,
    base_urls: BTreeMap<String, String>,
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
    /// What was pressed once and cannot be undone, and when.
    sure: Cell<Option<(Sure, Instant)>>,
    /// Whether each of [`keys`] is saved: asked again when a key changes.
    saved: RefCell<Vec<Option<bool>>>,
    /// The field for a model's name is open.
    typing: Cell<bool>,
    /// The company and the name the user typed for it: it stays in the list.
    own: RefCell<(&'static str, String)>,
    /// The list of companies closed: what is under the pointer is new.
    closed: Cell<Option<Instant>>,
    /// The field for the address of a program on this computer is open.
    address_open: Cell<bool>,
    /// The saved key that was refused: the page keeps a button for it.
    changing: Cell<Option<usize>>,
    agreed: RefCell<Option<Agreed>>,
    done: Cell<Done>,
    /// A task ran, and who was new, when it was drawn.
    seen: RefCell<(bool, Vec<String>)>,
    apps: RefCell<Vec<String>>,
    /// What is remembered, as it is on the page.
    memory: RefCell<Memories>,
    row: Cell<Option<Row>>,
    group: Cell<Option<usize>>,
    /// What the list of screens shows.
    screens: RefCell<Vec<(Display, String)>>,
    /// Which part of a long page is shown, of how many.
    part: Cell<(usize, usize)>,
    /// The page that was shown last. None: one that asks was over it.
    turned: Cell<Option<(Tab, usize)>>,
    /// What the last press led to.
    note: RefCell<Option<(Said, String)>>,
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
        title: w!("Casper settings"),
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
        saved: RefCell::default(),
        typing: Cell::new(false),
        own: RefCell::default(),
        closed: Cell::new(None),
        address_open: Cell::new(false),
        changing: Cell::new(None),
        agreed: RefCell::default(),
        done: Cell::default(),
        seen: RefCell::default(),
        memory: RefCell::default(),
        row: Cell::new(None),
        group: Cell::new(None),
        apps: RefCell::default(),
        screens: RefCell::default(),
        part: Cell::new((0, 1)),
        turned: Cell::new(None),
        note: RefCell::new(None),
        filling: Cell::new(false),
        drawn: Cell::new(0),
    });
    OPEN.set(Some(open.clone()));
    open.look_for_keys();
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
    open.sheet.controls.focus(models_page::chip_of(&open.form.borrow()));
    Ok(())
}

/// Turn to this page.
pub fn show(tab: Tab) {
    if let Some(open) = current() {
        open.post(tab.id());
    }
}

pub fn is_open() -> bool {
    current().is_some()
}

/// The user answered who may receive data, and the page for that is gone.
pub fn answered(yes: bool) {
    if let Some(open) = current() {
        open.tell(ANSWERED, usize::from(yes));
    }
}

/// The key of the company in use was not accepted: open the place for it.
pub fn change_key() {
    if let Some(open) = current() {
        open.tell(CHANGE_KEY, 0);
    }
}

/// Something happened in the app: what is drawn may be old.
pub fn look_again() {
    if let Some(open) = current()
        && open.tab.get() == Tab::Model
        && open.seen.borrow().0 != (open.host.busy)()
    {
        open.tell(LOOK_AGAIN, 0);
    }
}

/// Light runs round its edge; for the tests.
pub fn flowing() -> bool {
    // The slow light of a window at rest does not count.
    current().is_some_and(|open| open.sheet.flowing() && !open.sheet.resting())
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

/// Who plans the steps.
fn company(s: &Settings) -> Option<&str> {
    s.provider.as_deref()?.split(':').next()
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

    /// Whether a task runs, and who would be new with what is picked now.
    fn look(&self, s: &Settings) -> (bool, Vec<String>) {
        let new = self.form.borrow().apply(s);
        let new = new.map(|s| (self.host.pending)(&s)).unwrap_or_default();
        ((self.host.busy)(), new)
    }

    fn look_for_keys(&self) {
        let ask = |(_, name): &(&str, &str)| self.host.keys.has(name).ok();
        self.saved.replace(keys().iter().map(ask).collect());
    }

    /// A key was saved or deleted.
    fn keys_changed(&self) {
        self.look_for_keys();
        (self.host.keys_changed)();
    }

    /// Everything the page is made of, as it is now.
    fn with_view<T>(&self, s: &Settings, find: Option<i32>, use_it: impl FnOnce(&View) -> T) -> T {
        let (over, form, note) = (self.over.borrow(), self.form.borrow(), self.note.borrow());
        let (screens, apps, memory) = (self.screens.borrow(), self.apps.borrow(), self.memory.borrow());
        let (saved, seen, agreed) = (self.saved.borrow(), self.seen.borrow(), self.agreed.borrow());
        let back = agreed.as_ref().map(|agreed| {
            let provider = Some(agreed.provider.clone());
            let before = Form::new(&Settings {
                provider: provider.clone(),
                ..Settings::default()
            });
            // With the same model only the checker is another one.
            let other = provider != s.provider;
            before.picked().filter(|_| other).map_or("what it was", |p| p.chip())
        });
        let own = self.own.borrow();
        let vendor = form.picked().map_or("", |p| p.vendor);
        use_it(&View {
            tab: self.tab.get(),
            over: over.as_ref().map(|(over, _)| over),
            settings: s,
            form: &form,
            saved: &saved,
            entering: self.entering.get(),
            sure: self.sure.get().map(|(which, _)| which),
            screen: screens.iter().position(|(d, _)| *d == s.display).unwrap_or(0),
            screens: &screens,
            apps: &apps,
            speech: s.speech(),
            asked: self.asked_voice(),
            memory: &memory,
            row: self.row.get(),
            group: self.group.get(),
            note: note.as_ref().map(|(said, note)| (*said, note.as_str())),
            part: self.part.get().0,
            find,
            still: !glass::moves(),
            busy: seen.0,
            new_to: &seen.1,
            typing: self.typing.get(),
            own: if own.0 == vendor { &own.1 } else { "" },
            address_open: self.address_open.get(),
            changing: self.changing.get(),
            back,
            done: self.done.get(),
        })
    }

    /// The page for the screen `on`.
    fn made(&self, s: &Settings, find: Option<i32>, on: &Monitor) -> Made {
        self.with_view(s, find, |view| {
            let dpi = i64::from(self.sheet.dpi().max(1));
            let at_96 = |v: i32| (i64::from(v) * 96 / dpi) as i32;
            let work = on
                .sides()
                .map(|(_, [left, top, right, bottom])| (at_96(right - left), at_96(bottom - top)));
            self.sheet.guard(view.guarded());
            page(view, &self.sheet.sizes(), work.unwrap_or((i32::MAX, i32::MAX)))
        })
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
        self.seen.replace(self.look(&s));
        {
            let form = self.form.borrow();
            let vendor = form.picked().map_or("", |p| p.vendor);
            if models::is_own(vendor, form.model.trim()) {
                self.own.replace((vendor, form.model.trim().into()));
            }
        }
        // What is picked and does not count yet is said for as long as it shows.
        let quiet = self.over.borrow().is_none() && self.note.borrow().is_none();
        if quiet && self.tab.get() == Tab::Model && !self.say_who_waits() {
            self.wait();
        }
        // A key does not outlive its field: that one stays in sight, unless
        // another field is asked for.
        let mut find = how.find;
        if self.entering.get().is_some() && ![Some(MODEL), Some(ADDRESS)].contains(&find) {
            find = Some(ENTRY);
        }
        let mut made = self.made(&s, find, on);
        if self.entering.get().is_some() && made.page.parts.iter().all(|p| p.id != ENTRY) {
            self.leave_key();
            made = self.made(&s, how.find, on);
        }
        self.part.set((made.part, made.parts));
        let controls = &self.sheet.controls;
        let focused = controls.focused();
        let there = FIELDS.map(|id| controls.get(id).is_some());
        let size = self.sheet.size();
        let page = self.over.borrow().is_none().then(|| (self.tab.get(), made.part));
        if self.turned.replace(page) != page && page.is_some() {
            self.sheet.turns();
        }
        match how.saved.and_then(|id| self.sheet.middle_of(id)) {
            Some(from) => self.sheet.set_waving(made.page, None, Kind::Saved, from),
            None => {
                self.sheet.end_wave();
                self.sheet.set(made.page, None);
            }
        }
        self.filling.set(true);
        for (id, there) in FIELDS.into_iter().zip(there) {
            // A name that is being typed is in no form yet.
            let half = id == MODEL && self.typing.get();
            if !there || (how.refill && !half) {
                controls.set(id, &self.kept(id, &s));
            }
        }
        self.filling.set(false);
        if self.sheet.size() != size {
            self.stay(on);
        }
        self.drawn.set(self.drawn.get().wrapping_add(1));
        // What had the keyboard may be gone; then the open page's name has it.
        // Not while another window has it: this one would come forward.
        // SAFETY: no arguments; it only asks.
        let ours = unsafe { GetActiveWindow() } == self.sheet.hwnd();
        if ours && focused != crate::layout::PLAIN && controls.get(focused).is_none() {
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
            // A new name begins empty; the hint shows the one that is set.
            MODEL if self.typing.get() => String::new(),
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

    fn ask_if_sure(&self, which: Sure) {
        self.sure.set(Some((which, Instant::now())));
    }

    /// The second press, for this that cannot be undone. It is where the
    /// first one was, so the end of a double click does not count.
    fn is_sure(&self, which: Sure) -> bool {
        let asked = self.sure.get();
        let sure = asked.is_some_and(|(what, since)| what == which && since.elapsed() >= SETTLE);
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
            Ok(said) => (Said::Fine, said),
            Err(why) => (Said::Wrong, why),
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

    fn open_key(&self, row: usize) {
        self.leave_key();
        // First, so that no picture is under way when the field shows.
        (self.host.key_field)(true);
        self.entering.set(Some(row));
    }

    /// `refill`: the other fields show again what counts.
    fn enter_key(&self, row: usize, refill: bool) {
        self.open_key(row);
        self.layout(How {
            find: Some(ENTRY),
            refill,
            ..How::default()
        });
        self.sheet.controls.focus(ENTRY);
    }

    /// What was picked and does not count makes room: it is about the company
    /// that is in use.
    fn change_key(&self) {
        self.turn_to(Tab::Model);
        self.note.replace(None);
        self.form.replace(Form::new(&(self.host.settings)()));
        let key = self.form.borrow().picked().and_then(|p| p.key);
        match key.and_then(models_page::row_of) {
            Some(row) => {
                self.changing.set(Some(row));
                self.enter_key(row, true);
            }
            None => self.layout(How {
                refill: true,
                ..How::default()
            }),
        }
    }

    /// True when it is kept.
    fn save_key(&self) -> bool {
        let Some(row) = self.entering.get() else { return false };
        let (label, name) = keys()[row];
        let mut units = self.sheet.controls.units(ENTRY);
        if units.is_empty() {
            self.say(Err("Paste the key first.".into()));
            return false;
        }
        // The secret owns the only text made here, and wipes it.
        let key = Secret::new(String::from_utf16_lossy(&units));
        wipe_units(&mut units);
        let saved = key.and_then(|key| self.host.keys.save(name, &key));
        // Kept or not, it does not stay in the field.
        self.wipe_entry();
        let kept = saved.is_ok();
        if kept {
            self.leave_key();
            self.changing.set(None);
            self.keys_changed();
        }
        self.say(match saved {
            Ok(()) => Ok(format!("The {label} key is saved.")),
            Err(why) => Err(format!("Not saved: {why}.")),
        });
        kept
    }

    fn next(&self) -> Next {
        self.with_view(&(self.host.settings)(), None, |view| view.next())
    }

    /// The keys that what is picked does not work without.
    fn missing(&self) -> Vec<usize> {
        self.with_view(&(self.host.settings)(), None, |view| view.missing())
    }

    /// Say what does not count yet.
    fn wait(&self) {
        let waits = self.with_view(&(self.host.settings)(), None, |view| view.waits());
        self.note.replace(waits.map(|waits| (Said::Waiting, waits)));
    }

    /// Before somebody new comes: what was agreed to can be put back.
    fn remember_agreed(&self) {
        let s = (self.host.settings)();
        if let Some(provider) = s.provider.clone()
            && (self.host.pending)(&s).is_empty()
        {
            self.agreed.replace(Some(Agreed {
                provider,
                decider: s.decider,
                base_urls: s.base_urls,
            }));
        }
    }

    /// Keep what is picked, and use it. True when it is kept and nobody has
    /// to be asked about.
    fn save_model(&self) -> bool {
        self.remember_agreed();
        let before = (self.host.settings)();
        let result = self.form.borrow().apply(&before);
        let result = result.and_then(|s| (self.host.save)(s));
        let kept = result.is_ok();
        self.say(result.map(|()| "Saved.".into()));
        if !kept {
            return false;
        }
        let now = (self.host.settings)();
        self.form.replace(Form::new(&now));
        // The page that asks is on its way.
        let used = !self.say_who_waits();
        if used && company(&now) != company(&before) {
            self.sheet.once();
        }
        used
    }

    /// Somebody in the settings was not agreed to: say so.
    fn say_who_waits(&self) -> bool {
        let new = (self.host.pending)(&(self.host.settings)());
        if !new.is_empty() {
            let note = format!("Nothing goes to {} until you agree.", new.join(" and "));
            self.note.replace(Some((Said::Waiting, note)));
        }
        !new.is_empty()
    }

    /// Something was picked: it counts at once, or the page says what it
    /// waits for. What gets the keyboard, unless it stays where it is.
    fn picked(&self, how: &mut How) -> Option<i32> {
        how.refill = true;
        self.seen.replace(self.look(&(self.host.settings)()));
        match self.next() {
            Next::Same => {
                self.say_who_waits();
            }
            Next::Use { at_once: true, .. } => {
                self.save_model();
            }
            _ => self.wait(),
        }
        None
    }

    /// A company or a checker that needs `key` was picked. Without it the
    /// place for one opens, but never while a task runs: that would stop it.
    fn picked_company(&self, how: &mut How, key: Option<&str>) -> Option<i32> {
        self.changing.set(None);
        let focus = self.picked(how);
        let row = key.and_then(models_page::row_of);
        if let Some(row) = row.filter(|row| !self.seen.borrow().0 && self.missing().contains(row)) {
            self.open_key(row);
            return Some(ENTRY);
        }
        focus
    }

    /// The button in the foot of the Models page. What gets the keyboard.
    fn save_pressed(&self, how: &mut How) -> Option<i32> {
        // A name that is being typed is what the user means.
        if self.typing.get() && !self.sheet.controls.typed(MODEL).trim().is_empty() {
            let before = self.look(&(self.host.settings)()).1;
            let focus = self.save_name(how);
            // The button did not say who is new now, or what failed.
            let told = !self.typing.get() && self.seen.borrow().1 == before && !self.failed();
            if !told || self.entering.get().is_none() {
                return focus;
            }
        }
        if let Some(row) = self.entering.get() {
            let use_it = self.with_view(&(self.host.settings)(), None, |view| view.used_with_its_key());
            if !self.save_key() {
                return Some(ENTRY);
            }
            self.seen.replace(self.look(&(self.host.settings)()));
            // One key is enough: who was picked and has none makes room.
            let mut use_it = use_it;
            if let Some(other) = self.missing().first().copied().filter(|_| !self.seen.borrow().0) {
                let settings = (self.host.settings)();
                self.form
                    .borrow_mut()
                    .on_one_key(keys()[row].1, keys()[other].1, &settings);
                self.seen.replace(self.look(&settings));
                use_it = self.missing().is_empty() && !self.failed();
                how.refill = true;
            }
            let chip = models_page::chip_of(&self.form.borrow());
            if use_it && matches!(self.next(), Next::Use { .. }) {
                if !self.save_model()
                    && let Some((Said::Wrong, why)) = &mut *self.note.borrow_mut()
                {
                    *why = format!("The key was saved, but not the rest: {why}");
                }
            } else if let Some(other) = self.missing().first() {
                let label = keys()[*other].0;
                let note = format!("The key is saved. The {label} key is still missing.");
                self.note.replace(Some((Said::Waiting, note)));
            } else if let Next::Not(_) = self.next() {
                self.note
                    .replace(Some((Said::Waiting, "The key is saved. Now pick a model.".into())));
            }
            return Some(chip);
        }
        match self.next() {
            Next::Use { .. } => {
                if self.save_model() {
                    self.done.set(Done::Saved);
                    how.saved = Some(SAVE);
                }
                how.refill = true;
                None
            }
            // Enter in a field: it would stop the task, and no button said so.
            Next::Key(_) if self.seen.borrow().0 => {
                self.wait();
                None
            }
            Next::Key(row) => {
                self.open_key(row);
                Some(ENTRY)
            }
            Next::Not(why) => {
                self.say(Err(why));
                None
            }
            Next::Same => None,
        }
    }

    /// The name the user typed becomes the picked one.
    fn save_name(&self, how: &mut How) -> Option<i32> {
        let typed = self.sheet.controls.typed(MODEL).trim().to_string();
        let vendor = self.form.borrow().picked()?.vendor;
        if let Err(why) = models::check_name(vendor, &typed) {
            self.say(Err(why));
            return Some(MODEL);
        }
        self.typing.set(false);
        self.form.borrow_mut().model = typed.clone();
        self.picked(how);
        // The press on "Save" was for this name; one that failed a safety
        // check is told about first.
        let ready = self.seen.borrow().1.is_empty() && !self.seen.borrow().0;
        if ready && !self.failed() && matches!(self.next(), Next::Use { .. }) {
            self.save_model();
        }
        self.chosen_row()
    }

    /// The picked model failed a safety check of ours.
    fn failed(&self) -> bool {
        let form = self.form.borrow();
        let vendor = form.picked().map_or("", |p| p.vendor);
        models::mark(vendor, form.model.trim()) == Mark::Failed
    }

    /// The models as they are listed now.
    fn rows(&self) -> Vec<models::Row> {
        self.with_view(&(self.host.settings)(), None, |view| view.models())
    }

    fn chosen_row(&self) -> Option<i32> {
        let rows = self.rows();
        rows.iter().position(|row| row.chosen).map(|n| MODEL_ROW + n as i32)
    }

    /// Put back what was agreed to last: the company with its model, the
    /// checker and the addresses, and nothing else.
    fn go_back(&self) {
        self.typing.set(false);
        let Some(agreed) = self.agreed.take() else { return };
        self.change(|s| {
            s.provider = Some(agreed.provider);
            s.decider = agreed.decider;
            s.base_urls = agreed.base_urls;
        });
        self.form.replace(Form::new(&(self.host.settings)()));
        if self.note.borrow().is_none() && !self.say_who_waits() {
            let name = self.form.borrow().picked().map_or("It", |p| p.chip());
            self.say(Ok(format!("{name} is in use again.")));
        }
    }

    /// The page that asked is closed.
    fn answered(&self, yes: bool) {
        self.turn_to(Tab::Model);
        self.form.replace(Form::new(&(self.host.settings)()));
        self.note.take();
        let name = self.form.borrow().picked().map(|p| p.chip());
        if !self.say_who_waits()
            && yes
            && let Some(name) = name
        {
            self.done.set(Done::Agreed);
            self.say(Ok(format!("Ready. {name} is in use.")));
            self.sheet.once();
        }
        self.front();
        let focus = match self.next() {
            Next::Same if !yes => AGAIN,
            _ => self
                .chosen_row()
                .unwrap_or_else(|| models_page::chip_of(&self.form.borrow())),
        };
        self.show(
            How {
                refill: true,
                ..How::default()
            },
            Some(focus),
        );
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
        self.changing.set(None);
        self.sure.set(None);
        self.over.take();
        self.row.take();
        self.group.take();
        self.part.set((0, 1));
        self.tab.set(tab);
        // What is picked and does not count yet stays until the window closes.
        self.typing.set(false);
        self.done.set(Done::Nothing);
        // Another program can have changed one.
        self.look_for_keys();
        let name = TABS.iter().find(|t| t.0 == tab).map_or("", |t| t.2);
        // SAFETY: our own window and a string that outlives the call.
        unsafe {
            let title = HSTRING::from(format!("Casper settings: {name}"));
            let _ = SetWindowTextW(self.sheet.hwnd(), &title);
        }
    }

    fn pressed(&self, id: i32) {
        let mut how = How::default();
        // What was drawn under an old state decides nothing. The place for a
        // key already stopped what ran.
        if self.tab.get() == Tab::Model && counts(id) {
            let (now, seen) = (self.look(&(self.host.settings)()), self.seen.borrow().clone());
            // The second press of a double click was for the list that closed.
            let new = self.closed.get().is_some_and(|since| since.elapsed() < SETTLE);
            if new || now.1 != seen.1 || (now.0 != seen.0 && self.entering.get().is_none()) {
                let old = matches!(*self.note.borrow(), Some((Said::Waiting, _)));
                if old {
                    self.note.take();
                }
                return self.show(how, None);
            }
        }
        // What a switch led to is still to be read.
        if id != NOTHING {
            self.note.replace(None);
        }
        // The key that is asked about.
        let asked = match self.sure.get() {
            Some((Sure::Key(row), _)) => Some(row),
            _ => None,
        };
        // Whatever else is pressed is no answer to a question in the foot.
        if ![NOTHING, DELETE_SURE, ERASE_SURE, CLEAR_SURE, KEY_SURE].contains(&id) {
            self.sure.set(None);
        }
        if id != NOTHING {
            self.done.set(Done::Nothing);
        }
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
            MORE | EARLIER if self.entering.get().is_some() => {
                // A key does not outlive its field, and without the field the
                // page is cut elsewhere: go to what was to come next.
                let typed = !self.sheet.controls.units(ENTRY).is_empty();
                let (part, parts) = self.part.get();
                let next = if id == MORE { part + 1 } else { part.saturating_sub(1) };
                self.part.set((next.min(parts - 1), parts));
                let on = Monitor::of(self.sheet.hwnd());
                let made = self.made(&(self.host.settings)(), None, &on);
                let new = |p: &&crate::layout::Part| p.kind.is_used() && self.sheet.controls.get(p.id).is_none();
                let all = &made.page.parts;
                focus = all
                    .iter()
                    .find(|p| new(p) && ![MORE, EARLIER].contains(&p.id))
                    .map(|p| p.id);
                self.leave_key();
                self.row.take();
                if typed {
                    self.say(Err("The key was not saved.".into()));
                }
            }
            MORE | EARLIER => {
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
                self.leave_key();
                self.typing.set(false);
                self.show_over(Over::Providers);
                let row = self.form.borrow().provider.unwrap_or(0) as i32;
                focus = Some(PROVIDER_ROW + row);
            }
            PROVIDER_ROW..CHECK => {
                self.leave_key();
                self.typing.set(false);
                self.address_open.set(false);
                if row(PROVIDER_ROW) < PROVIDERS.len() {
                    let s = (self.host.settings)();
                    self.form.borrow_mut().choose(row(PROVIDER_ROW), &s);
                }
                if self.over.take().is_some() {
                    self.closed.set(Some(Instant::now()));
                }
                let chip = models_page::chip_of(&self.form.borrow());
                let key = self.form.borrow().picked().and_then(|p| p.key);
                focus = self.picked_company(&mut how, key).or(Some(chip));
            }
            MODEL_ROW..MODEL_ROW_END => {
                let rows = self.rows();
                let Some(one) = rows.get(row(MODEL_ROW)) else { return };
                self.typing.set(false);
                self.form.borrow_mut().model = one.id.clone();
                self.picked(&mut how);
                focus = self.chosen_row();
            }
            MODEL_OTHER => {
                self.typing.set(true);
                how.refill = true;
                focus = Some(MODEL);
            }
            MODEL_SAVE => focus = self.save_name(&mut how),
            MODEL_CANCEL => {
                self.typing.set(false);
                focus = Some(MODEL_OTHER);
            }
            ADDRESS_OPEN => {
                self.address_open.set(true);
                focus = Some(ADDRESS);
            }
            CHECK..EARLIER => {
                if row(CHECK) >= CHECKS.len() {
                    return;
                }
                self.leave_key();
                self.form.borrow_mut().check = Some(row(CHECK));
                let key = models::check_key(row(CHECK));
                focus = self.picked_company(&mut how, key).or(Some(id));
            }
            SAVE => focus = self.save_pressed(&mut how),
            KEY_OPEN => {
                let Some(row) = self.missing().first().copied().or(self.changing.get()) else {
                    return;
                };
                self.open_key(row);
                focus = Some(ENTRY);
            }
            KEY_HELP => {
                let name = self.entering.get().map(|row| keys()[row].1);
                let whose = PROVIDERS.iter().find(|p| p.key.is_some() && p.key == name);
                if let Some(page) = whose.and_then(|p| p.key_page())
                    && let Err(why) = (self.host.browse)(page)
                {
                    self.say(Err(why));
                }
            }
            AGAIN => return (self.host.ask_again)(),
            ASK => return (self.host.ask)(),
            REVERT => {
                self.go_back();
                how.refill = true;
                focus = Some(models_page::chip_of(&self.form.borrow()));
            }
            KEY_SET..KEY_DELETE => return self.enter_key(row(KEY_SET), false),
            KEY_DELETE..=KEY_DELETE_LAST => {
                self.leave_key();
                self.ask_if_sure(Sure::Key(row(KEY_DELETE)));
                focus = Some(KEY_NOT);
            }
            KEY_NOT => focus = asked.map(|row| KEY_DELETE + row as i32),
            KEY_SURE => {
                let Some(at) = asked.filter(|row| self.is_sure(Sure::Key(*row))) else {
                    return;
                };
                let (label, name) = keys()[at];
                let result = self.host.keys.delete(name);
                self.keys_changed();
                self.say(result.map(|()| format!("The {label} key is deleted.")));
                focus = Some(KEY_SET + at as i32);
            }
            ENTRY_SAVE => {
                let at = self.entering.get();
                self.save_key();
                // Where the field was, or in it once more.
                focus = Some(self.entering.get().map_or(KEY_SET + at.unwrap_or(0) as i32, |_| ENTRY));
            }
            ENTRY_LEAVE if self.tab.get() == Tab::Model => {
                // Out of what has no key, back to what is in use. What else is
                // picked stays.
                let left = self.entering.get();
                self.leave_key();
                self.typing.set(false);
                let set = Form::new(&(self.host.settings)());
                let mut form = self.form.borrow_mut();
                let company = form.picked().and_then(|p| p.key).and_then(models_page::row_of);
                focus = Some(if left == company {
                    *form = set;
                    models_page::chip_of(&form)
                } else {
                    form.check = set.check;
                    set.check.map_or(PROVIDER, |n| CHECK + n as i32)
                });
                how.refill = true;
            }
            ENTRY_LEAVE => {
                focus = self.entering.get().map(|row| KEY_SET + row as i32);
                self.leave_key();
            }
            DELETE_ALL => {
                self.leave_key();
                self.ask_if_sure(Sure::AllKeys);
                focus = Some(DELETE_NOT);
            }
            DELETE_NOT => {
                self.sure.set(None);
                focus = Some(DELETE_ALL);
            }
            DELETE_SURE => {
                if !self.is_sure(Sure::AllKeys) {
                    return;
                }
                // No key is left to talk with.
                self.change(Self::voice_off);
                let result = self.host.keys.delete_all();
                self.keys_changed();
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
                self.say(result.map(|()| "Forgotten. Casper asks again before anything is sent.".into()));
            }
            WAIT_LESS => self.change(|s| s.confirm_wait_s = wait(s.confirm_wait_s, -1)),
            WAIT_MORE => self.change(|s| s.confirm_wait_s = wait(s.confirm_wait_s, 1)),
            DRIVE if (self.host.settings)().drive_consent => self.change(|s| {
                (s.drive_consent, s.drive_screen_consent) = (false, false);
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
            DRIVE_SCREEN if (self.host.settings)().drive_screen_consent => self.change(|s| {
                s.drive_screen_consent = false;
                if s.mode == Mode::Drive && s.capture == Capture::Screen {
                    s.mode = Mode::DryRun;
                }
            }),
            DRIVE_SCREEN if !(self.host.settings)().drive_consent => {}
            DRIVE_SCREEN => {
                self.show_over(Over::DriveScreen);
                focus = Some(DRIVE_SCREEN_NO);
            }
            DRIVE_SCREEN_NO => {
                self.over.take();
                focus = Some(DRIVE_SCREEN);
            }
            DRIVE_SCREEN_YES => {
                if !self.settled() || !self.is_over(&Over::DriveScreen) {
                    return;
                }
                self.over.take();
                // On top of the first yes, never in place of it.
                self.change(|s| s.drive_screen_consent = s.drive_consent);
                focus = Some(DRIVE_SCREEN);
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
                        self.say(result.map(|()| "Casper remembers that.".into()));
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
                let Some(group) = self.group.get() else { return };
                self.ask_if_sure(Sure::Group(group));
                focus = Some(CLEAR_NOT);
            }
            CLEAR_NOT => focus = Some(CLEAR),
            CLEAR_SURE => {
                let Some(group) = self.group.get().filter(|n| self.is_sure(Sure::Group(*n))) else {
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
                self.ask_if_sure(Sure::Memory);
                focus = Some(ERASE_NOT);
            }
            ERASE_NOT => {
                self.sure.set(None);
                focus = Some(ERASE);
            }
            ERASE_SURE => {
                if !self.is_sure(Sure::Memory) {
                    return;
                }
                let result = (self.host.erase)();
                self.say(result.map(|()| "Everything Casper learned is forgotten.".into()));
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
            None if self.typing.get() => self.post(MODEL_CANCEL),
            Some(Over::Entries) if self.row.get().is_some() => self.post(WORDS_LEAVE),
            Some(Over::LeftOut) if self.row.get().is_some() => self.post(OUT_NO),
            Some(Over::Drive) => self.post(DRIVE_NO),
            Some(Over::DriveScreen) => self.post(DRIVE_SCREEN_NO),
            Some(Over::Microphone(_)) => self.post(VOICE_NO),
            Some(Over::Memory(_)) => self.post(MEMORY_NO),
            Some(Over::Learning) => self.post(LEARN_NO),
            Some(_) => self.post(BACK),
            None => close(),
        }
    }

    fn post(&self, id: i32) {
        self.tell(PRESSED, id as usize | usize::from(self.drawn.get()) << 16);
    }

    fn tell(&self, msg: u32, what: usize) {
        // SAFETY: our own window; no pointers.
        unsafe {
            let _ = PostMessageW(Some(self.sheet.hwnd()), msg, WPARAM(what), LPARAM(0));
        }
    }

    /// A control other than a button says something.
    fn other(&self, id: i32, code: u32) {
        match (id, code) {
            // Enter in a field.
            (MODEL, 0) if self.typing.get() => self.post(MODEL_SAVE),
            (MODEL | ADDRESS, 0) => self.post(SAVE),
            (ENTRY, 0) if self.tab.get() == Tab::Model => self.post(SAVE),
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
                let form = matches!(id, MODEL | ADDRESS) && !self.typing.get();
                self.done.set(Done::Nothing);
                if form {
                    let text = self.sheet.controls.typed(id);
                    let mut form = self.form.borrow_mut();
                    match id {
                        MODEL => form.model = text,
                        _ => {
                            form.address = text;
                            // The usual one: the field stays all the same.
                            self.address_open.set(true);
                        }
                    }
                }
                // Who receives data may be another one.
                if form {
                    self.wait();
                }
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
const MODEL_ROW_END: i32 = MODEL_ROW + MODEL_ROWS as i32;

/// A press that may change who receives data, or stop what runs.
fn counts(id: i32) -> bool {
    let picks = [PROVIDER_ROW..CHECK, CHECK..EARLIER, MODEL_ROW..MODEL_ROW_END];
    picks.iter().any(|ids| ids.contains(&id)) || [SAVE, KEY_OPEN, MODEL_SAVE, REVERT].contains(&id)
}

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
        ANSWERED => open.answered(wparam.0 == 1),
        LOOK_AGAIN => open.layout(How::default()),
        CHANGE_KEY => open.change_key(),
        // A key does not stay open behind another window: nothing runs while
        // it is.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            if open.tab.get() == Tab::Model && open.entering.get().is_some() {
                open.leave_key();
                open.tell(LOOK_AGAIN, 0);
            }
            // SAFETY: default handling.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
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
