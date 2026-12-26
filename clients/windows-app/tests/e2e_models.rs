//! The Models page in its real window: what a press saves, and what it only
//! shows.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. It shows our own
//! windows for a few seconds and clicks only on them; its keys are messages to
//! its own controls. The settings and the keys are in memory, the keys are made
//! up here, and nothing is sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;
#[path = "common/top.rs"]
mod top;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_windows_app::models::{CHECKS, PROVIDERS, keys};
use freefall_windows_app::secrets::{self, Secret, SecretStore};
use freefall_windows_app::settings::Settings;
use freefall_windows_app::settings_page::Tab;
use freefall_windows_app::win::settings_window::{
    self, ADDRESS, ADDRESS_OPEN, AGAIN, CHECK, ENTRY, Host, KEY_DELETE, KEY_HELP, KEY_OPEN, KEY_SURE, MODEL,
    MODEL_OTHER, MODEL_ROW, MODEL_SAVE, MORE, NOTE, PROVIDER, PROVIDER_ROW, REVERT, SAVE,
};
use freefall_windows_app::win::{SETTINGS_CLASS, glass};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, GetDlgCtrlID, GetDlgItem, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, MSG,
    PM_REMOVE, PeekMessageW, PostMessageW, SendMessageW, TranslateMessage, WM_CHAR, WM_KEYDOWN, WindowFromPoint,
};

/// What the window did to the app.
#[derive(Default)]
struct Told {
    settings: RefCell<Settings>,
    saved: Cell<u32>,
    /// Who was agreed to.
    agreed: RefCell<Vec<String>>,
    busy: Cell<bool>,
    key_field: RefCell<Vec<bool>>,
    asked: Cell<u32>,
    pages: RefCell<Vec<&'static str>>,
}

struct Shared(Rc<secrets::Fake>);
impl SecretStore for Shared {
    fn save(&self, name: &str, key: &Secret) -> Result<(), String> {
        self.0.save(name, key)
    }
    fn read(&self, name: &str) -> Result<Option<Secret>, String> {
        self.0.read(name)
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0.delete(name)
    }
    fn names(&self) -> Result<Vec<String>, String> {
        self.0.names()
    }
}

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if !settings_window::takes(&msg) {
                let _ = TranslateMessage(&msg);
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

fn made_up(word: &str) -> String {
    [word, "made", "up"].join("-")
}

struct Page {
    hwnd: HWND,
    told: Rc<Told>,
    keys: Rc<secrets::Fake>,
}

impl Page {
    /// OpenAI plans and was agreed to; its key is there, and those `with`.
    fn new(with: &[&str]) -> Page {
        Page::planned_by("openai:gpt-6-luna", with)
    }

    fn planned_by(provider: &str, with: &[&str]) -> Page {
        glass::want_wave(false);
        settings_window::register().unwrap();
        let (told, keys) = (Rc::new(Told::default()), Rc::new(secrets::Fake::default()));
        told.settings.borrow_mut().provider = Some(provider.into());
        told.agreed.borrow_mut().push("OpenAI".into());
        for name in ["OPENAI_API_KEY"].iter().chain(with) {
            keys.save(name, &Secret::new(made_up("old")).unwrap()).unwrap();
        }
        let of = || told.clone();
        let (a, b, c, d, e, f, g) = (of(), of(), of(), of(), of(), of(), of());
        settings_window::open(Host {
            settings: Box::new(move || a.settings.borrow().clone()),
            save: Box::new(move |s| {
                b.settings.replace(s);
                b.saved.set(b.saved.get() + 1);
                Ok(())
            }),
            keys: Box::new(Shared(keys.clone())),
            keys_changed: Box::new(|| ()),
            pending: Box::new(move |s| {
                let mut names = freefall_windows_app::consent::recipients(s);
                names.retain(|name| !c.agreed.borrow().contains(name));
                names
            }),
            busy: Box::new(move || d.busy.get()),
            ask_again: Box::new(move || e.asked.set(e.asked.get() + 1)),
            ask: Box::new(|| ()),
            browse: Box::new(move |page| {
                f.pages.borrow_mut().push(page);
                Ok(())
            }),
            key_field: Box::new(move |open| g.key_field.borrow_mut().push(open)),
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
        wait(300);
        Page { hwnd, told, keys }
    }

    fn control(&self, id: i32) -> Option<HWND> {
        // SAFETY: our own window.
        unsafe { GetDlgItem(Some(self.hwnd), id) }.ok()
    }

    fn click(&self, id: i32) {
        let on = self.control(id).unwrap_or_else(|| panic!("{id} is not on the page"));
        click_on(on);
        // Longer than two presses of one double click.
        wait(600);
    }

    /// Two presses where the pointer is, as fast as they come.
    fn double_click(&self, id: i32) {
        let on = self.control(id).unwrap_or_else(|| panic!("{id} is not on the page"));
        let mut r = RECT::default();
        // SAFETY: our own window and a valid out pointer.
        unsafe { GetWindowRect(on, &mut r) }.unwrap();
        let at = POINT {
            x: (r.left + r.right) / 2,
            y: (r.top + r.bottom) / 2,
        };
        click::click(on, at, 0, &mut pump);
        wait(30);
        // What is there now.
        // SAFETY: a point; any handle may come back.
        let there = unsafe { WindowFromPoint(at) };
        click::click(there, at, 0, &mut pump);
        wait(900);
    }

    fn company(&self, vendor: &str) -> i32 {
        PROVIDER_ROW + PROVIDERS.iter().position(|p| p.vendor == vendor).unwrap() as i32
    }

    /// A key, to what has the keyboard, on its way through the app's loop.
    fn key(&self, key: u16) {
        // SAFETY: no pointers.
        unsafe { PostMessageW(Some(GetFocus()), WM_KEYDOWN, WPARAM(key.into()), LPARAM(0)) }.unwrap();
        wait(60);
    }

    fn typed(&self, id: i32, text: &str) {
        for unit in text.encode_utf16() {
            // SAFETY: a control of this thread; no pointers.
            unsafe { SendMessageW(self.control(id).unwrap(), WM_CHAR, Some(WPARAM(unit.into())), None) };
        }
        pump();
    }

    fn text(&self, id: i32) -> String {
        let mut text = [0; 300];
        let Some(on) = self.control(id) else {
            return String::new();
        };
        // SAFETY: a buffer that outlives the call.
        let length = unsafe { GetWindowTextW(on, &mut text) } as usize;
        String::from_utf16_lossy(&text[..length])
    }

    fn focus(&self) -> i32 {
        // SAFETY: no pointers.
        unsafe { GetDlgCtrlID(GetFocus()) }
    }

    fn provider(&self) -> String {
        self.told.settings.borrow().provider.clone().unwrap_or_default()
    }

    fn fields(&self) -> Vec<bool> {
        self.told.key_field.borrow().clone()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        settings_window::close();
    }
}

/// The checker that needs this key.
fn check_with(key: &str) -> i32 {
    let with = |(_, spec): &(&str, &str)| freefall_windows::brain::key_names(spec).contains(&key);
    CHECKS.iter().position(with).unwrap() as i32
}

fn click_on(on: HWND) {
    let mut r = RECT::default();
    // SAFETY: our own window and a valid out pointer.
    unsafe { GetWindowRect(on, &mut r) }.unwrap();
    let middle = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    click::click(on, middle, 0, &mut pump);
}

#[test]
fn a_company_shows_its_models_and_a_model_counts_at_once() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&["ANTHROPIC_API_KEY"]);
    assert!(page.control(MODEL).is_none(), "a list, no field");
    // The same company, and everybody was agreed to.
    page.click(MODEL_ROW + 1);
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("openai:gpt-6.1-terra", 1)
    );
    page.click(MODEL_ROW);
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("openai:gpt-6-luna", 2)
    );
    assert!(!settings_window::flowing(), "the same company");

    // Somebody new gets nothing from a press on their name.
    page.click(page.company("anthropic"));
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("openai:gpt-6-luna", 2)
    );
    assert_eq!(page.text(NOTE), "Anthropic is not in use yet.");
    assert_eq!(page.fields(), [] as [bool; 0], "its key is there");
    page.click(MODEL_ROW + 1);
    assert_eq!(page.told.saved.get(), 2);
    page.click(SAVE);
    assert_eq!(page.told.saved.get(), 3);
    assert_eq!(page.provider(), "anthropic:claude-sonnet-5-6");
    assert_eq!(page.text(NOTE), "Nothing goes to Anthropic until you agree.");

    // No: it can be asked again, or everything goes back.
    settings_window::answered(false);
    wait(200);
    page.click(AGAIN);
    assert_eq!(page.told.asked.get(), 1);
    page.click(REVERT);
    assert_eq!(page.provider(), "openai:gpt-6-luna");
    assert!(page.control(AGAIN).is_none());
}

#[test]
fn light_runs_round_once_when_a_company_is_really_in_use() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&["ANTHROPIC_API_KEY"]);
    glass::want_wave(true);
    page.click(page.company("anthropic"));
    assert!(!settings_window::flowing(), "only picked");
    page.click(SAVE);
    assert_eq!(page.provider(), "anthropic:claude-haiku-5-5");
    assert!(!settings_window::flowing(), "nobody has agreed yet");
    page.told.agreed.borrow_mut().push("Anthropic".into());
    settings_window::answered(true);
    wait(100);
    assert!(settings_window::flowing());
    let since = Instant::now();
    while settings_window::flowing() {
        assert!(since.elapsed() < Duration::from_secs(6), "it never ends");
        wait(20);
    }
    assert!(since.elapsed() > Duration::from_secs(1));
}

#[test]
fn a_key_is_typed_where_it_is_missing() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&[]);
    page.click(page.company("anthropic"));
    assert_eq!(page.fields(), [true]);
    assert_eq!(page.focus(), ENTRY, "one can paste at once");
    page.click(KEY_HELP);
    assert_eq!(page.told.pages.borrow().len(), 1);
    assert!(page.told.pages.borrow()[0].starts_with("https://"));

    // Nothing in it: nothing is saved, and the field stays.
    page.click(SAVE);
    assert_eq!((page.told.saved.get(), page.fields()), (0, vec![true]));
    page.typed(ENTRY, &made_up("new"));
    page.click(SAVE);
    assert_eq!(page.fields(), [true, false]);
    assert!(page.control(ENTRY).is_none());
    let kept = page.keys.read("ANTHROPIC_API_KEY").unwrap();
    assert!(kept == Some(Secret::new(made_up("new")).unwrap()));
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("anthropic:claude-haiku-5-5", 1)
    );
}

#[test]
fn a_key_that_is_typed_is_gone_when_the_user_goes_elsewhere() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&[]);
    let other = top::elsewhere();
    page.click(page.company("anthropic"));
    page.typed(ENTRY, &made_up("new"));
    // SAFETY: a control of this thread.
    assert!(unsafe { GetWindowTextLengthW(page.control(ENTRY).unwrap()) } > 0);
    click_on(other.hwnd);
    wait(300);
    assert_eq!(page.fields(), [true, false]);
    assert!(page.control(ENTRY).is_none());
    assert_eq!((page.told.saved.get(), page.keys.names().unwrap().len()), (0, 1));

    // Back, the page has a button for it, and the field is empty.
    page.click(KEY_OPEN);
    assert_eq!(page.fields(), [true, false, true]);
    assert_eq!(page.text(ENTRY), "");

    // Another company takes it away as well.
    page.typed(ENTRY, &made_up("new"));
    page.click(page.company("openai"));
    assert_eq!(page.fields(), [true, false, true, false]);
    assert_eq!((page.told.saved.get(), page.keys.names().unwrap().len()), (0, 1));

    // While a task runs no field opens by itself: it would stop the task.
    page.told.busy.set(true);
    // A press on a page from before the task only shows how it is now.
    page.click(page.company("anthropic"));
    assert!(page.control(KEY_OPEN).is_none());
    // Told that something changed, it shows that without a press.
    for busy in [false, true] {
        page.told.busy.set(busy);
        settings_window::look_again();
        wait(100);
    }
    page.click(page.company("anthropic"));
    assert_eq!(page.fields().len(), 4);
    assert!(page.control(KEY_OPEN).is_some());
}

#[test]
fn arrow_keys_only_look() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&[]);
    let on = |id: i32| {
        // SAFETY: a control of this thread.
        unsafe { SetFocus(page.control(id)) }.unwrap();
        wait(60);
    };
    let first = page.company("openai");
    on(first);
    let mut seen = vec![page.focus()];
    for _ in 0..5 {
        page.key(VK_RIGHT.0);
        seen.push(page.focus());
    }
    seen.dedup();
    assert_eq!(seen.len(), 5, "over every company: {seen:?}");
    for _ in 0..5 {
        page.key(VK_LEFT.0);
    }
    assert_eq!(page.focus(), first);
    on(MODEL_ROW);
    page.key(VK_RIGHT.0);
    assert_eq!(page.focus(), MODEL_ROW + 1);
    assert_eq!((page.told.saved.get(), page.fields().len()), (0, 0));
    assert_eq!(page.provider(), "openai:gpt-6-luna");

    // Enter picks it.
    page.key(VK_RETURN.0);
    wait(300);
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("openai:gpt-6.1-terra", 1)
    );

    // The same in the long list, where each has a row.
    page.click(PROVIDER);
    page.key(VK_DOWN.0);
    page.key(VK_DOWN.0);
    assert_eq!(page.focus(), first + 2, "two rows down");
    assert_eq!((page.told.saved.get(), page.fields().len()), (1, 0));
    page.key(VK_ESCAPE.0);
    wait(200);
    assert!(page.control(MODEL_ROW).is_some());

    // A name of one's own; Esc leaves the field and nothing else.
    page.click(MODEL_OTHER);
    assert_eq!(page.focus(), MODEL);
    page.key(VK_ESCAPE.0);
    wait(200);
    assert!(page.control(MODEL).is_none() && settings_window::is_open());
    page.click(MODEL_OTHER);
    page.typed(MODEL, "x");
    page.click(MODEL_SAVE);
    assert_eq!((page.provider().as_str(), page.told.saved.get()), ("openai:x", 2));
}

#[test]
fn a_double_click_picks_one_thing() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    // The first row is a name the list does not have.
    let page = Page::planned_by("openai:gpt-7-nova", &["ANTHROPIC_API_KEY"]);
    page.told.agreed.borrow_mut().push("Anthropic".into());
    page.double_click(MODEL_ROW + 1);
    assert_eq!(page.provider(), "openai:gpt-6-luna");
    assert!(page.text(MODEL_ROW).starts_with("gpt-7-nova"), "it can be taken back");
    // The list closes under the pointer.
    page.click(PROVIDER);
    let before = page.told.saved.get();
    page.double_click(page.company("anthropic"));
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("anthropic:claude-haiku-5-5", before + 1)
    );
}

#[test]
fn the_place_for_a_key_stays_while_a_model_is_picked() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&[]);
    page.click(page.company("gemini"));
    page.typed(ENTRY, &made_up("new"));
    let mut rows = 0;
    while page.control(MODEL_ROW + rows).is_some() {
        page.click(MODEL_ROW + rows);
        // SAFETY: a control of this thread.
        assert!(
            unsafe { GetWindowTextLengthW(page.control(ENTRY).unwrap()) } > 0,
            "{rows}"
        );
        rows += 1;
    }
    assert!(rows > 2, "{rows}");
    // The exact name is another field: only one of them is open.
    if page.control(MODEL_OTHER).is_some() {
        page.click(MODEL_OTHER);
        assert_eq!(page.control(ENTRY).is_some(), page.fields() == [true]);
    }
    assert_eq!(page.told.saved.get(), 0);
}

#[test]
fn enter_in_a_field_stops_no_task() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::planned_by("ollama:qwen3-vl:8b", &[]);
    page.keys.delete("OPENAI_API_KEY").unwrap();
    page.told.busy.set(true);
    // It looks again, for keys as well.
    settings_window::show(Tab::Model);
    wait(300);
    // OpenAI is to check, and its key is missing.
    page.click(CHECK + check_with("OPENAI_API_KEY"));
    assert!(page.control(KEY_OPEN).is_some());
    // SAFETY: a control of this thread.
    unsafe { SetFocus(page.control(MODEL)) }.unwrap();
    page.key(VK_RETURN.0);
    wait(200);
    assert_eq!((page.fields(), page.told.saved.get()), (vec![], 0));
    page.click(KEY_OPEN);
    assert_eq!(page.fields(), [true]);
}

#[test]
fn a_pick_waits_on_other_pages_and_one_key_is_deleted_after_a_question() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&["ANTHROPIC_API_KEY", "GEMINI_API_KEY"]);
    page.click(page.company("anthropic"));
    settings_window::show(Tab::Keys);
    wait(300);
    let row = keys().iter().position(|(_, name)| *name == "GEMINI_API_KEY").unwrap() as i32;
    // Twice at once is one press.
    page.double_click(KEY_DELETE + row);
    assert_eq!(page.keys.names().unwrap().len(), 3);
    page.click(KEY_SURE);
    let mut left = page.keys.names().unwrap();
    left.sort();
    assert_eq!(left, ["ANTHROPIC_API_KEY", "OPENAI_API_KEY"]);
    settings_window::show(Tab::Model);
    wait(300);
    assert!(page.control(SAVE).is_some());
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("openai:gpt-6-luna", 0)
    );
    page.click(SAVE);
    assert_eq!(page.provider(), "anthropic:claude-haiku-5-5");
}

#[test]
fn what_is_typed_or_picked_is_not_lost_on_the_way() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::new(&["ANTHROPIC_API_KEY"]);
    let none = CHECK;
    let google = CHECK + check_with("GEMINI_API_KEY");

    // Another company waits, and the page says so for as long as it shows.
    page.click(page.company("anthropic"));
    page.click(MODEL_ROW + 1);
    settings_window::show(Tab::Keys);
    wait(300);
    settings_window::show(Tab::Model);
    wait(300);
    assert_eq!(page.text(NOTE), "Anthropic is not in use yet.");

    // Esc in the field for the checker's key takes back only the checker.
    page.click(google);
    assert_eq!(page.focus(), ENTRY);
    page.typed(ENTRY, &made_up("new"));
    page.key(VK_ESCAPE.0);
    wait(200);
    assert_eq!(page.fields(), [true, false]);
    assert_eq!(page.text(NOTE), "Anthropic is not in use yet.");

    // A name that is being typed outlives a press on a checker, and the big
    // button takes it.
    page.click(MODEL_OTHER);
    page.typed(MODEL, "claude-new");
    page.click(none);
    assert_eq!(page.text(MODEL), "claude-new");
    page.click(SAVE);
    assert_eq!(page.told.saved.get(), 0, "first it says what would be used");
    assert!(page.text(MODEL_ROW).starts_with("claude-new"));
    page.click(SAVE);
    assert_eq!(
        (page.provider().as_str(), page.told.saved.get()),
        ("anthropic:claude-new", 1)
    );
}

#[test]
fn a_server_keeps_its_fields_and_waits_for_the_button() {
    if !real_desktop() {
        return;
    }
    let _runtime = freefall_windows::win::Runtime::new().unwrap();
    let page = Page::planned_by("ollama:qwen3-vl:8b", &[]);
    page.click(ADDRESS_OPEN);
    page.typed(ADDRESS, "x");
    page.click(CHECK);
    assert_eq!(page.told.saved.get(), 0, "it may be half typed");
    // Back to the usual one, letter by letter: the field is still there.
    // SAFETY: a control of this thread; no pointers.
    unsafe { SendMessageW(page.control(ADDRESS).unwrap(), WM_CHAR, Some(WPARAM(8)), None) };
    wait(100);
    assert!(page.control(ADDRESS).is_some());
    // A key that is left by turning the page is not kept, and it says so.
    page.click(page.company("anthropic"));
    page.typed(ENTRY, &made_up("new"));
    if page.control(MORE).is_some() {
        page.click(MORE);
        assert_eq!(page.fields(), [true, false]);
        assert_eq!(page.text(NOTE), "The key was not saved.");
        assert_eq!(page.keys.names().unwrap(), ["OPENAI_API_KEY"]);
    }
}
