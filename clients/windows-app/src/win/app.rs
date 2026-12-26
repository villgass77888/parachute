//! The UI thread: the hidden window that owns the tray icon, the shortcuts and
//! the message loop.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use freefall_client_core::consent::Request;
use freefall_windows::hooks::{Pumped, pumped};
use freefall_windows::win::mic::{Heard, Mic};
use freefall_windows::win::{capture, input};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_ESCAPE,
};
use windows::Win32::UI::Shell::{NIN_SELECT, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, DefWindowProcW, DispatchMessageW, FindWindowExW, FindWindowW,
    GetCursorPos, GetMessageExtraInfo, GetMessageW, GetWindowThreadProcessId, HHOOK, ICON_BIG, ICON_SMALL, KillTimer,
    MSG, MSGF_MENU, PBT_APMSUSPEND, PostMessageW, PostQuitMessage, RegisterWindowMessageW, SM_CXICON, SM_CXSMICON,
    SW_SHOWNORMAL, SendMessageW, SetTimer, SetWindowDisplayAffinity, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WDA_EXCLUDEFROMCAPTURE, WH_MSGFILTER, WM_APP, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_ENTERIDLE, WM_HOTKEY, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETICON, WM_SETTINGCHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WS_EX_TOOLWINDOW, WS_POPUP, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::ask_box;
use super::autostart::RunKey;
use super::cred_manager::CredManager;
use super::engine::{self, Engine};
use super::mark;
use super::pages;
use super::pill;
use super::settings_window::{self, Host, Tab};
use super::sheet;
use super::tray::{self, Icon};
use super::window::{self, Spec, Window};
use super::{ghost, glass};
use crate::autostart::{self, Fix};
use crate::brain_log;
use crate::consent::{self, Consent};
use crate::filter;
use crate::ghost::Act;
use crate::hotkey::Hotkey;
use crate::memory::{self, Keeper};
use crate::models;
use crate::pill::How;
use crate::screens;
use crate::session::{Failure, Job, Msg, Plan, Report, Told, What};
use crate::settings::{self, Settings, Store};
use crate::shell::{self, Effect, Event, Shell};
use crate::supervisor::{self, Change, Setup};

/// The class of the hidden window that owns the tray icon. A second launch
/// finds the first by it.
pub const TRAY_CLASS: PCWSTR = w!("ParachuteTray");
/// Posted by a second launch.
const SHOW_MESSAGE: PCWSTR = w!("ai.parachute.app.show");
const MUTEX: PCWSTR = w!("Local\\ai.parachute.app.single");

/// What the tray icon sends its window.
const TRAY_MESSAGE: u32 = WM_APP + 1;
/// The session thread said something.
const SESSION_MESSAGE: u32 = WM_APP + 2;
/// The microphone said something.
const MIC_MESSAGE: u32 = WM_APP + 3;
/// The icon chosen with the keyboard (NIN_SELECT | NINF_KEY in shellapi.h).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const HOTKEY_OPEN: i32 = 1;
const HOTKEY_STOP: i32 = 2;
const HOTKEY_TALK: i32 = 3;
/// Explorer did not take the icon: ask again every two seconds.
const RETRY_ICON: usize = 1;
const RETRY_MS: u32 = 2000;
/// While the microphone is open: Windows tells when a shortcut goes down, but
/// not when it is let go.
const TALK: usize = 2;
const TALK_MS: u32 = 30;

const APP_ICON: &[u8] = include_bytes!("../../../../assets/parachute/parachute.ico");
const TRAY_IDLE: &[u8] = include_bytes!("../../../../assets/parachute/tray-idle.ico");
const TRAY_ACTIVE: &[u8] = include_bytes!("../../../../assets/parachute/tray-active.ico");

/// Only one Casper runs for a user; the handle says so while it lives.
struct Single(HANDLE);

impl Drop for Single {
    fn drop(&mut self) {
        // SAFETY: made in `single`, closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// None when another Casper is running.
fn single() -> Result<Option<Single>, String> {
    // SAFETY: a static name.
    unsafe {
        let handle = CreateMutexW(None, false, MUTEX).map_err(|e| format!("single instance: {e}"))?;
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        let single = Single(handle);
        Ok((!taken).then_some(single))
    }
}

/// Ask the Casper that runs to come to the front.
fn call_the_first() {
    // It may still be starting.
    for _ in 0..20 {
        // SAFETY: static names; the window belongs to the other process and may go away, which only fails.
        unsafe {
            if let Ok(first) = FindWindowW(TRAY_CLASS, None) {
                let mut pid = 0;
                GetWindowThreadProcessId(first, Some(&mut pid));
                // This process was started by the user, so it may pass the foreground on.
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(Some(first), RegisterWindowMessageW(SHOW_MESSAGE), WPARAM(0), LPARAM(0));
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The microphone, and what it said. Its thread fills the box.
#[derive(Default)]
struct Voice {
    mic: RefCell<Option<Mic>>,
    said: Arc<Mutex<VecDeque<Heard>>>,
    /// It is open while the keys are held; else until the next click.
    by_key: Cell<bool>,
    /// How often in a row the key was seen up.
    up: Cell<u8>,
}

struct App {
    shell: RefCell<Shell>,
    store: RefCell<Store>,
    consent: Consent,
    consent_file: PathBuf,
    /// The brain's own folder.
    brain_folder: PathBuf,
    memory: RefCell<Keeper>,
    engine: Arc<Engine>,
    /// What the last request ran with; None: nothing runs that a change could
    /// make wrong.
    setup: RefCell<Option<Setup>>,
    voice: Voice,
    tray: Window,
    menu_open: Cell<bool>,
    taskbar_created: u32,
    show: u32,
}

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// None while the windows are being made, and again while they go away.
fn app() -> Option<Rc<App>> {
    APP.try_with(|a| a.borrow().clone()).ok().flatten()
}

fn dropped(msg: &MSG) -> bool {
    // SAFETY: no arguments; the extra value of the message this thread took last.
    let extra = unsafe { GetMessageExtraInfo() };
    filter::drop_message(msg.message, extra.0 as usize, input::since_posted())
}

/// Keep the menus this thread shows out of every capture. A field's own menu
/// tells only the field that it is open.
fn exclude_menus() {
    let mut after = None;
    // SAFETY: a static name; a window that goes away ends the search.
    unsafe {
        while let Ok(menu) = FindWindowExW(None, after, w!("#32768"), None) {
            if GetWindowThreadProcessId(menu, None) == GetCurrentThreadId() {
                let _ = SetWindowDisplayAffinity(menu, WDA_EXCLUDEFROMCAPTURE);
            }
            after = Some(menu);
        }
    }
}

/// Menus and message boxes run their own loop, which `run`'s does not see.
extern "system" fn modal_filter(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == MSGF_MENU as i32 {
        exclude_menus();
    }
    // SAFETY: for a code of 0 or more, Windows passes the message being handled.
    unsafe {
        if code >= 0 && dropped(&*(lparam.0 as *const MSG)) {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

struct Hook(HHOOK);

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: set in `run`, removed once.
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
    }
}

/// Run until Quit. `open` shows the window at the start.
pub fn run(open: bool) -> Result<(), String> {
    let Some(_single) = single()? else {
        if open {
            call_the_first();
        }
        return Ok(());
    };
    // SAFETY: this thread's own message filter, removed when `_hook` drops.
    let _hook = Hook(
        unsafe { SetWindowsHookExW(WH_MSGFILTER, Some(modal_filter), None, GetCurrentThreadId()) }
            .map_err(|e| format!("message filter: {e}"))?,
    );
    window::register(TRAY_CLASS, Some(tray_proc))?;
    ask_box::register()?;
    pill::register()?;
    mark::register()?;
    ghost::register()?;
    pages::register()?;
    settings_window::register()?;
    // Hidden, but top-level: a message-only window never hears that Explorer
    // started again or that Windows is closing.
    let tray = window::create(&Spec {
        class: TRAY_CLASS,
        title: w!("Casper"),
        style: WS_POPUP,
        ex_style: WS_EX_TOOLWINDOW,
        rect: [0; 4],
        owner: None,
    })?;
    // SAFETY: static names.
    let (taskbar_created, show) = unsafe {
        (
            RegisterWindowMessageW(w!("TaskbarCreated")),
            RegisterWindowMessageW(SHOW_MESSAGE),
        )
    };
    let app_data = std::env::var_os("APPDATA").ok_or("Windows names no folder for settings (APPDATA)")?;
    let (mut store, mut settings, problem) =
        Store::open(settings::path(Path::new(&app_data)), Box::new(CredManager::default()));
    mend_sign_in(&mut settings, &mut store);
    let key_set = hotkey(tray.hwnd, HOTKEY_OPEN, settings.hotkey_open);
    let stop_taken = settings
        .hotkey_stop
        .filter(|stop| !hotkey(tray.hwnd, HOTKEY_STOP, *stop))
        .map(|stop| format!("{stop} is in use by another app, so it stops nothing. Esc twice does."));
    let talk = keys(&settings).2;
    let talk_set = talk.is_none_or(|talk| hotkey(tray.hwnd, HOTKEY_TALK, talk));
    glass::want(settings.look);
    glass::want_wave(settings.wave);
    let mut shell = Shell::new(settings);
    shell.open_key_registered(key_set);
    shell.talk_key_registered(talk_set);
    // What was changed behind the user's back comes first.
    if let Some(problem) = problem.or(stop_taken) {
        shell.problem(problem);
    }
    let consent_file = consent::path(Path::new(&app_data));
    let local = std::env::var_os("LOCALAPPDATA").ok_or("Windows names no folder for logs (LOCALAPPDATA)")?;
    let folder = Path::new(&local).join(crate::FOLDER);
    let engine = Arc::new(Engine::start(tray.hwnd, SESSION_MESSAGE, &folder, consent_file.clone()));
    let _guard = engine::guard(engine.clone());
    // SAFETY: our own window. Without it a lock goes unnoticed; Windows then
    // still ends the capture, which stops the task.
    unsafe {
        let _ = WTSRegisterSessionNotification(tray.hwnd, NOTIFY_FOR_THIS_SESSION);
    }
    let app = Rc::new(App {
        shell: RefCell::new(shell),
        store: RefCell::new(store),
        consent: Consent::new(consent_file.clone()),
        consent_file,
        brain_folder: folder.join("brain"),
        memory: RefCell::new(Keeper::new(
            memory::folder(Path::new(&local)),
            Box::new(CredManager::default()),
        )),
        engine,
        setup: RefCell::new(None),
        voice: Voice::default(),
        tray,
        menu_open: Cell::new(false),
        taskbar_created,
        show,
    });
    APP.set(Some(app.clone()));
    ask_box::create(ask_box::Host {
        view: Box::new({
            let app = app.clone();
            move || {
                let mut shell = app.shell.borrow_mut();
                look_for_screen(&mut shell);
                shell.view()
            }
        }),
        tell: Box::new({
            let app = app.clone();
            move |event| app.on(event)
        }),
    })?;
    pill::create(Box::new({
        let app = app.clone();
        move |event| app.on(event)
    }))?;
    mark::create(Box::new({
        let app = app.clone();
        move |event| app.on(event)
    }))?;
    // The box works without it.
    if let Err(e) = ghost::create(ghost::Host {
        open: Box::new({
            let app = app.clone();
            move || app.on(Event::Activated)
        }),
        menu: Box::new({
            let app = app.clone();
            move |at| app.menu(at)
        }),
    }) {
        eprintln!("{e}");
    }
    app.on(Event::Started { open });
    // Not before the user has set it up: nothing opens before the first yes.
    if app.shell.borrow().settings().provider.is_some() && !ask_box::visible() {
        ghost::appear(None);
    }

    let mut msg = MSG::default();
    // SAFETY: the message loop of this thread.
    unsafe {
        while pumped(GetMessageW(&mut msg, None, 0, 0).0) == Pumped::Message {
            if dropped(&msg) || pages::takes(&msg) || settings_window::takes(&msg) || ask_box::takes(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        release_shortcuts(app.tray.hwnd);
        let _ = WTSUnRegisterSessionNotification(app.tray.hwnd);
    }
    tray::remove(app.tray.hwnd);
    app.voice.mic.take();
    app.engine.quit();
    pages::close();
    settings_window::close();
    ghost::close();
    ask_box::close();
    pill::close();
    mark::close();
    // Before the windows go: their last messages must not come back here.
    APP.set(None);
    // Dropped here, where its windows still can go in order.
    drop(app);
    glass::Devices::leave();
    Ok(())
}

/// Show `file` in Windows' own Notepad.
fn read_in_notepad(file: &Path) -> Result<(), String> {
    let fail = "Windows did not open the file.";
    if !file.exists() {
        return Err("There is no memory file yet.".into());
    }
    let windows = std::env::var_os("SystemRoot").ok_or(fail)?;
    let notepad = Path::new(&windows).join("System32").join("notepad.exe");
    std::process::Command::new(notepad)
        .arg(file)
        .spawn()
        .map(drop)
        .map_err(|_| fail.into())
}

/// Open one of the companies' own pages for keys in the user's browser. Nothing
/// goes along: the address is one of a few fixed ones.
fn browse(page: &'static str) -> Result<(), String> {
    if !models::PROVIDERS.iter().any(|p| p.key_page() == Some(page)) {
        return Err("That page is not on the list.".into());
    }
    // SAFETY: strings that outlive the call; no window and no other pointers.
    let done = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(page),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // By its own documentation, more than 32 is success.
    match done.0 as usize > 32 {
        true => Ok(()),
        false => Err(format!("Windows opened no browser. The page is {page}")),
    }
}

/// Let Windows start Casper at sign-in, or no longer.
fn at_sign_in(old: &Settings, new: &Settings) -> Result<(), String> {
    if old.launch_at_login == new.launch_at_login {
        return Ok(());
    }
    let run = RunKey::default();
    match new.launch_at_login {
        true => run.write(&this_program()?),
        false => run.remove(),
    }
}

fn this_program() -> Result<String, String> {
    let program = std::env::current_exe().map_err(|e| format!("Windows does not say where Casper is: {e}"))?;
    autostart::line(&program)
}

/// The user may have moved Casper, or removed the line themselves.
fn mend_sign_in(settings: &mut Settings, store: &mut Store) {
    let run = RunKey::default();
    let Ok(line) = this_program() else { return };
    match autostart::at_start(settings.launch_at_login, run.line().as_deref(), &line) {
        Fix::Nothing => {}
        Fix::Write(line) => {
            let _ = run.write(&line);
        }
        Fix::TurnOff => {
            settings.launch_at_login = false;
            let _ = store.save(settings);
        }
    }
}

/// The last one is other apps' until the user may talk.
fn keys(s: &Settings) -> (Hotkey, Option<Hotkey>, Option<Hotkey>) {
    (s.hotkey_open, s.hotkey_stop, s.speech().map(|_| s.hotkey_talk))
}

fn release_shortcuts(owner: HWND) {
    for id in [HOTKEY_OPEN, HOTKEY_STOP, HOTKEY_TALK] {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = UnregisterHotKey(Some(owner), id);
        }
    }
}

/// Take a shortcut for the whole desktop. False when another app has it.
fn hotkey(owner: HWND, id: i32, key: Hotkey) -> bool {
    // SAFETY: a window of this thread.
    unsafe {
        RegisterHotKey(
            Some(owner),
            id,
            HOT_KEY_MODIFIERS(key.modifiers) | MOD_NOREPEAT,
            u32::from(key.vk),
        )
    }
    .is_ok()
}

/// Give a window Casper's icons. They must live as long as it shows them.
pub fn window_icons(hwnd: HWND) -> Option<[Icon; 2]> {
    // SAFETY: a window of this thread; the caller keeps the icons.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let icon = |metric| Icon::new(APP_ICON, GetSystemMetricsForDpi(metric, dpi)).ok();
        let icons = [icon(SM_CXSMICON)?, icon(SM_CXICON)?];
        for (which, icon) in [ICON_SMALL, ICON_BIG].into_iter().zip(&icons) {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0.0 as isize)),
            );
        }
        Some(icons)
    }
}

/// The screen the next request is about. What runs keeps its own.
fn look_for_screen(shell: &mut Shell) {
    if shell.running() {
        return;
    }
    let mut at = POINT::default();
    // SAFETY: a valid out pointer.
    let pointer = unsafe { GetCursorPos(&mut at) }.is_ok().then_some((at.x, at.y));
    let screen = screens::choose(
        &capture::displays(),
        &shell.settings().display,
        ask_box::came_from(),
        pointer,
    );
    shell.works_on(screen);
}

impl App {
    fn on(&self, event: Event) {
        match event {
            Event::TalkDown if !self.shell.borrow().talking() => self.voice.by_key.set(true),
            Event::TalkClicked if !self.shell.borrow().talking() => self.voice.by_key.set(false),
            _ => {}
        }
        // Before it is dealt with: how it stands is told at the end.
        if let Event::Session(_, report) = &event
            && let Some(act) = Act::of(report)
        {
            ghost::act(act);
        }
        // The borrow ends here: an effect can bring the next event.
        let effects = {
            let mut shell = self.shell.borrow_mut();
            let pending = self.consent.pending(&consent::recipients(shell.settings()));
            shell.consent_pending(pending);
            shell.settings_open(settings_window::is_open());
            look_for_screen(&mut shell);
            shell.on(event)
        };
        sheet::task(self.running());
        for effect in effects {
            match effect {
                Effect::ShowIcon => self.show_icon(),
                Effect::RemoveIcon => tray::remove(self.tray.hwnd),
                Effect::OpenWindow => ask_box::open(self.running()),
                Effect::ShowQuietly => ask_box::show_quietly(self.running()),
                Effect::LeaveBox { sent, hide } => ask_box::leave(&sent, hide),
                Effect::HideBox => ask_box::hide(),
                Effect::AskConsent(request) => self.ask(request),
                Effect::OpenSettings => self.open_settings(None),
                Effect::OpenModels => self.open_settings(Some(Tab::Model)),
                Effect::OpenKey => {
                    self.open_settings(None);
                    settings_window::change_key();
                }
                Effect::OpenVoice => self.open_settings(Some(Tab::Voice)),
                Effect::SettingsAgreed => settings_window::answered(true),
                Effect::SettingsRefused => settings_window::answered(false),
                Effect::ShowMark => self.show_mark(),
                Effect::MarkListens => mark::listens(),
                Effect::HideMark => self.hide_mark(),
                Effect::OpenMic => self.open_mic(),
                Effect::CloseMic => {
                    if let Some(mic) = &*self.voice.mic.borrow() {
                        mic.finish();
                    }
                }
                Effect::DropMic => drop(self.voice.mic.take()),
                Effect::WarmBrain => self.warm(),
                Effect::Speak { run, what, to } => self.engine.send(Msg::Speak { run, what, to }),
                Effect::CheckConsent => self.on(Event::ConsentDue),
                Effect::Run { run, what, plan } => self.run(run, what, plan),
                Effect::ShowQuestion(question) => {
                    let id = question.id.clone();
                    if !pill::ask(question, self.running()) {
                        self.on(Event::Answer {
                            id,
                            approve: false,
                            how: How::NotShown,
                        });
                    }
                }
                Effect::HideQuestion => pill::hide(),
                Effect::Answer { id, approve, how } => self.engine.send(Msg::Answer { id, approve, how }),
                Effect::Hold(on) => self.engine.send(Msg::Hold(on)),
                Effect::ClearDrawings => self.engine.send(Msg::ClearDrawings),
                Effect::PauseDrawing(on) => self.engine.send(Msg::PauseDrawing(on)),
                Effect::StopTask(run) => self.engine.stop(run),
                Effect::Release => self.engine.release(),
                Effect::EndSession => self.engine.end_session(),
                Effect::ChangeBrain => self.change_brain(),
                Effect::StopBrain => self.engine.tell_brain(supervisor::Event::Revoked),
                Effect::RetryBrain => self.engine.tell_brain(supervisor::Event::Retry),
                Effect::Leave => self.engine.leave(),
                Effect::SaveSettings => {
                    let saved = self.store.borrow_mut().save(self.shell.borrow().settings());
                    if let Err(problem) = saved {
                        self.shell.borrow_mut().problem(problem);
                    }
                }
                // SAFETY: ends this thread's message loop.
                Effect::Exit => unsafe { PostQuitMessage(0) },
            }
        }
        ask_box::refresh();
        settings_window::look_again();
        let view = self.shell.borrow().view();
        ghost::mood(match () {
            () if pill::asked().is_some() => Act::Ask,
            () if view.hears.is_some() => Act::Listen,
            () if view.busy => Act::Think,
            () => Act::Rest,
        });
    }

    fn running(&self) -> bool {
        self.shell.borrow().running()
    }

    /// What these settings run with. The keys are read now.
    fn setup(&self, s: &Settings) -> Result<Setup, String> {
        Ok(Setup {
            launch: supervisor::launch(s, &CredManager::default(), self.brain_folder.clone())?,
            own_brain: s.auto_start_brain,
            mode: s.mode,
            capture: s.capture,
            private_app: s.private_app.clone(),
            display: s.display.clone(),
            confirm: (s.confirm_risky, s.confirm_wait_s),
            hide_password_managers: s.hide_password_managers,
            draw: s.draw,
            drive: s.mode == freefall_client_core::protocol::Mode::Drive && s.drive_consent,
        })
    }

    fn show_mark(&self) {
        let hint = match self.voice.by_key.get() {
            true => "Let go to send",
            false => "Press Done to send",
        };
        let shown = mark::show(self.running(), hint);
        self.on(Event::MarkShown(shown));
    }

    fn hide_mark(&self) {
        // SAFETY: our own window and timer.
        unsafe {
            let _ = KillTimer(Some(self.tray.hwnd), TALK);
        }
        self.voice.mic.take();
        mark::hide();
    }

    fn open_mic(&self) {
        let said = self.voice.said.clone();
        // A window handle is a number; the window may be gone by then.
        let window = self.tray.hwnd.0 as isize;
        self.voice.up.set(0);
        let mic = Mic::open(move |heard| {
            said.lock().unwrap_or_else(PoisonError::into_inner).push_back(heard);
            // The timer looks too, should this one be lost.
            // SAFETY: a message with no pointers.
            unsafe {
                let _ = PostMessageW(Some(HWND(window as *mut _)), MIC_MESSAGE, WPARAM(0), LPARAM(0));
            }
        });
        self.voice.mic.replace(Some(mic));
        // SAFETY: our own window and timer.
        let timed = unsafe { SetTimer(Some(self.tray.hwnd), TALK, TALK_MS, None) } != 0;
        if !timed {
            // Nothing would see that the keys are let go.
            self.on(Event::TalkCancelled);
        }
    }

    fn mic_said(&self) {
        loop {
            let next = self
                .voice
                .said
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front();
            let Some(heard) = next else { return };
            self.on(Event::Mic(match heard {
                Heard::Open => shell::Mic::Open,
                Heard::Finished(what) => shell::Mic::Finished(Arc::new(what)),
                Heard::Dropped => shell::Mic::Dropped,
                Heard::Failed(why) => shell::Mic::Failed(why),
            }));
        }
    }

    /// Every 30 ms while the microphone is open.
    fn watch_talk(&self) {
        self.mic_said();
        let Some(level) = self.voice.mic.borrow().as_ref().map(Mic::level) else {
            return;
        };
        mark::level(level);
        ask_box::level(level);
        ghost::level(level);
        // SAFETY: no pointers.
        let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;
        if !mark::visible() || down(VK_ESCAPE.0) {
            return self.on(Event::TalkCancelled);
        }
        if self.voice.by_key.get() {
            let held = down(self.shell.borrow().settings().hotkey_talk.vk);
            let up = if held { 0 } else { self.voice.up.get().saturating_add(1) };
            self.voice.up.set(up);
            // One look alone may be wrong.
            if up == 2 {
                self.on(Event::TalkUp);
            }
        }
    }

    /// Have the brain ready. Without the user's yes there is none, and what is
    /// wrong is said when there is a request.
    fn warm(&self) {
        let settings = self.shell.borrow().settings().clone();
        let Ok(setup) = self.setup(&settings) else { return };
        let Ok(cleared) = self.consent.clear(setup.launch.clone()) else {
            return;
        };
        *self.setup.borrow_mut() = Some(setup);
        self.engine.warm(supervisor::Event::Want(cleared));
    }

    fn run(&self, run: u64, what: What, plan: Plan) {
        if let Err(report) = self.try_run(run, what, plan) {
            self.on(Event::Session(run, report));
        }
    }

    /// The supervisor takes a cleared launch only: without the yes there is no
    /// brain, and so no session.
    fn try_run(&self, run: u64, what: What, plan: Plan) -> Result<(), Report> {
        let settings = self.shell.borrow().settings().clone();
        let setup = self.setup(&settings).map_err(|why| Report::Failed(why.into()))?;
        let mut names = setup.launch.clone();
        names.keys.clear();
        let cleared = self.consent.clear(setup.launch.clone()).map_err(Report::NeedsConsent)?;
        *self.setup.borrow_mut() = Some(setup);
        let brain = match settings.auto_start_brain {
            true => supervisor::Event::Want(cleared),
            false => supervisor::Event::WantTheirs,
        };
        let (memory, problem) = self.memory.borrow_mut().begin(run, &what, &settings, SystemTime::now());
        if let Some(problem) = problem {
            self.shell.borrow_mut().problem(problem);
        }
        let job = Job {
            run,
            what,
            plan,
            names,
            memory,
        };
        self.engine.run(job, brain);
        Ok(())
    }

    /// What `new` means for what runs. What cannot be told stops it.
    fn compare(&self, new: &Settings) -> Change {
        let Some(old) = self.setup.borrow().clone() else {
            return Change::Nothing;
        };
        match self.setup(new) {
            Ok(new) => {
                let accepted = self.consent.clear(new.launch.clone()).is_ok();
                supervisor::change(&old, &new, accepted)
            }
            Err(_) => Change::Ask,
        }
    }

    /// Remember what runs from now on.
    fn compared(&self, new: &Settings, change: Change) {
        if change != Change::Nothing {
            *self.setup.borrow_mut() = self.setup(new).ok().filter(|_| change != Change::Ask);
        }
    }

    fn change_brain(&self) {
        let setup = self.setup.borrow().clone();
        let cleared = setup.and_then(|s| self.consent.clear(s.launch).ok());
        self.engine.tell_brain(match cleared {
            Some(cleared) => supervisor::Event::Changed(cleared),
            None => supervisor::Event::Revoked,
        });
    }

    /// The session thread said something.
    fn heard(&self) {
        for mut told in self.engine.read() {
            // These go on the screen as they are.
            if let Told::Run(_, Report::Failed(Failure { why: words, .. }) | Report::Note(words)) = &mut told {
                *words = brain_log::without_keys(std::mem::take(words), &CredManager::default());
            }
            if let Told::Run(run, report) = &told {
                let kept = self.memory.borrow_mut().heard(*run, report, SystemTime::now());
                if let Err(problem) = kept {
                    self.shell.borrow_mut().problem(problem);
                }
            }
            self.on(match told {
                Told::Run(run, report) => Event::Session(run, report),
                Told::Died(why) => Event::SessionDied(why),
            });
        }
    }

    fn show_icon(&self) {
        let (tip, running) = {
            let shell = self.shell.borrow();
            (shell.tooltip(), shell.running() || shell.talking())
        };
        let file = if running { TRAY_ACTIVE } else { TRAY_IDLE };
        // SAFETY: our own window.
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(self.tray.hwnd)) };
        let shown = Icon::new(file, size).is_ok_and(|icon| tray::show(self.tray.hwnd, TRAY_MESSAGE, &icon, &tip));
        // SAFETY: our own window and timer.
        unsafe {
            if shown {
                let _ = KillTimer(Some(self.tray.hwnd), RETRY_ICON);
            } else {
                SetTimer(Some(self.tray.hwnd), RETRY_ICON, RETRY_MS, None);
            }
        }
    }

    /// `at`: this page of them.
    fn open_settings(&self, at: Option<Tab>) {
        let consent = Consent::new(self.consent_file.clone());
        let tell = |event: Event| {
            if let Some(app) = app() {
                app.on(event);
            }
        };
        let opened = settings_window::open(Host {
            settings: Box::new(|| app().map(|a| a.shell.borrow().settings().clone()).unwrap_or_default()),
            save: Box::new(|new| match app() {
                Some(app) => app.change(new),
                None => Err("Casper is closing.".into()),
            }),
            keys: Box::new(CredManager::default()),
            keys_changed: Box::new(|| {
                if let Some(app) = app() {
                    let settings = app.shell.borrow().settings().clone();
                    let change = app.compare(&settings);
                    app.compared(&settings, change);
                    app.on(Event::KeysChanged(change));
                }
            }),
            pending: Box::new(|s| {
                let request = app().and_then(|a| a.consent.pending(&consent::recipients(s)));
                request.map(|r| r.new).unwrap_or_default()
            }),
            busy: Box::new(|| app().is_some_and(|a| a.running())),
            ask_again: Box::new(move || tell(Event::ConsentDue)),
            ask: Box::new(move || tell(Event::Activated)),
            browse: Box::new(browse),
            key_field: Box::new(move |open| tell(Event::KeyField(open))),
            forget: Box::new(move || {
                consent.forget()?;
                tell(Event::Revoked);
                Ok(())
            }),
            memory: Box::new(|| {
                app()
                    .map(|a| a.memory.borrow_mut().look(SystemTime::now()))
                    .unwrap_or_default()
            }),
            erase: Box::new(move || {
                // A task that runs has a part of it, and so has its brain.
                tell(Event::StopPressed);
                let Some(app) = app() else {
                    return Err("Casper is closing.".into());
                };
                app.engine.end_session();
                app.memory.borrow_mut().erase_all()
            }),
            act: Box::new(|act| match app() {
                Some(app) => app.memory.borrow_mut().act(act, SystemTime::now()),
                None => Err("Casper is closing.".into()),
            }),
            open_file: Box::new(|| match app() {
                Some(app) => read_in_notepad(&app.memory.borrow().path()),
                None => Err("Casper is closing.".into()),
            }),
        });
        match opened {
            Ok(()) => {
                if let Some(tab) = at {
                    settings_window::show(tab);
                }
            }
            Err(problem) => self.shell.borrow_mut().problem(problem),
        }
    }

    /// Keep new settings, then use them: never settings that were not kept.
    fn change(&self, new: Settings) -> Result<(), String> {
        let old = self.shell.borrow().settings().clone();
        self.take_shortcuts(&old, &new)?;
        let kept = at_sign_in(&old, &new).and_then(|()| self.store.borrow_mut().save(&new));
        if let Err(why) = kept {
            if keys(&old) != keys(&new) {
                self.register(&old);
            }
            let _ = at_sign_in(&new, &old);
            return Err(why);
        }
        if (new.look, new.wave) != (old.look, old.wave) {
            glass::want(new.look);
            glass::want_wave(new.wave);
            window::dress_again();
        }
        let change = self.compare(&new);
        self.compared(&new, change);
        self.on(Event::SettingsChanged(Box::new(new), change));
        Ok(())
    }

    /// Take the shortcuts of `s` instead of those there are; which of them worked.
    fn register(&self, s: &Settings) -> [bool; 3] {
        let owner = self.tray.hwnd;
        release_shortcuts(owner);
        let open = hotkey(owner, HOTKEY_OPEN, s.hotkey_open);
        let stop = s.hotkey_stop.is_none_or(|stop| hotkey(owner, HOTKEY_STOP, stop));
        let talk = keys(s).2.is_none_or(|talk| hotkey(owner, HOTKEY_TALK, talk));
        let mut shell = self.shell.borrow_mut();
        shell.open_key_registered(open);
        shell.talk_key_registered(talk);
        [open, stop, talk]
    }

    /// Swap the shortcuts of `old` for those of `new`. One that another app has
    /// is refused, and the old ones are taken back.
    fn take_shortcuts(&self, old: &Settings, new: &Settings) -> Result<(), String> {
        if keys(old) == keys(new) {
            return Ok(());
        }
        let [open, stop, talk] = self.register(new);
        // One that was not free before keeps nobody from changing another.
        let refused = if !open && new.hotkey_open != old.hotkey_open {
            Some(new.hotkey_open)
        } else if !stop && new.hotkey_stop != old.hotkey_stop {
            new.hotkey_stop
        } else {
            // Turning voice on goes on without it: the ask box has a button too.
            Some(new.hotkey_talk).filter(|key| !talk && *key != old.hotkey_talk)
        };
        if refused.is_some() {
            self.register(old);
        }
        match refused {
            Some(key) => Err(format!("{key} is in use by another app; pick another one.")),
            None => Ok(()),
        }
    }

    /// Ask who may receive data. The answer comes back as an event.
    fn ask(&self, request: Request) {
        let running = self.running();
        let consent = Consent::new(self.consent_file.clone());
        let store = Box::new(move |names: &[String]| consent.record(names));
        let closed = Box::new(|stored| {
            if let Some(app) = app() {
                // With nothing picked there is nothing to ask for yet.
                let picked = app.shell.borrow().settings().provider.is_some();
                app.on(match stored {
                    true if picked || settings_window::is_open() => Event::ConsentStored,
                    true => Event::PickModel,
                    false => Event::ConsentRefused,
                });
            }
        });
        if let Err(problem) = pages::open(request, running, store, closed) {
            self.shell.borrow_mut().problem(problem);
        }
    }

    fn menu(&self, at: POINT) {
        // A second right click while it is open would nest another one.
        if self.menu_open.replace(true) {
            return;
        }
        let entries = self.shell.borrow().menu();
        let chosen = tray::choose(self.tray.hwnd, at, &entries);
        self.menu_open.set(false);
        if let Some(command) = chosen {
            self.on(Event::Menu(command));
        }
    }
}

/// The two halves of a packed point: screen coordinates, so signed.
fn point(packed: usize) -> POINT {
    POINT {
        x: i32::from(packed as u16 as i16),
        y: i32::from((packed >> 16) as u16 as i16),
    }
}

extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(app) = app() else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        TRAY_MESSAGE => match (lparam.0 & 0xFFFF) as u32 {
            WM_CONTEXTMENU => app.menu(point(wparam.0)),
            NIN_SELECT | NIN_KEYSELECT => app.on(Event::Activated),
            _ => {}
        },
        WM_HOTKEY if wparam.0 == HOTKEY_OPEN as usize => app.on(Event::Activated),
        WM_HOTKEY if wparam.0 == HOTKEY_STOP as usize => app.on(Event::StopPressed),
        WM_HOTKEY if wparam.0 == HOTKEY_TALK as usize => {
            // The agent never opens the microphone.
            // SAFETY: no arguments; of the message being handled.
            let extra = unsafe { GetMessageExtraInfo() };
            if !filter::from_agent(extra.0 as usize, input::since_input()) {
                app.on(Event::TalkDown);
            }
        }
        // Our menu is a window too: keep it out of every capture.
        // SAFETY: Windows passes the menu's window.
        WM_ENTERIDLE => unsafe {
            let _ = SetWindowDisplayAffinity(HWND(lparam.0 as *mut _), WDA_EXCLUDEFROMCAPTURE);
        },
        WM_TIMER if wparam.0 == RETRY_ICON => app.show_icon(),
        WM_TIMER if wparam.0 == TALK => app.watch_talk(),
        SESSION_MESSAGE => app.heard(),
        MIC_MESSAGE => app.mic_said(),
        WM_DISPLAYCHANGE => {
            app.on(Event::DisplaysChanged);
            app.show_icon();
        }
        WM_SETTINGCHANGE => app.show_icon(),
        WM_WTSSESSION_CHANGE
            if [WTS_SESSION_LOCK, WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT].contains(&(wparam.0 as u32)) =>
        {
            app.on(Event::Away)
        }
        WM_POWERBROADCAST if wparam.0 as u32 == PBT_APMSUSPEND => {
            app.on(Event::Away);
            return LRESULT(1);
        }
        // Yes, Windows may close: everything is stopped before the answer.
        WM_QUERYENDSESSION => {
            app.on(Event::Leaving);
            return LRESULT(1);
        }
        // An installer that replaces this program asks the same way, and waits
        // until it has ended. A closing Windows does not mind.
        WM_ENDSESSION if wparam.0 != 0 => {
            app.on(Event::Leaving);
            tray::remove(hwnd);
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
        }
        m if m == app.taskbar_created => app.on(Event::TaskbarCreated),
        m if m == app.show => app.on(Event::SecondLaunch),
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
