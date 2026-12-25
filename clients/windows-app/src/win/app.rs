//! The UI thread: the hidden window that owns the tray icon, the main window,
//! the shortcut and the message loop.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_client_core::consent::Request;
use freefall_windows::hooks::{Pumped, pumped};
use freefall_windows::win::input;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{DT_LEFT, DT_SINGLELINE, DT_TOP, DT_VCENTER, DT_WORDBREAK, InvalidateRect};
use windows::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_ESCAPE,
};
use windows::Win32::UI::Shell::NIN_SELECT;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, DI_NORMAL, DefWindowProcW, DispatchMessageW, DrawIconEx, FindWindowExW,
    FindWindowW, GetMessageExtraInfo, GetMessageW, GetWindowThreadProcessId, HHOOK, ICON_BIG, ICON_SMALL,
    IsWindowVisible, KillTimer, MSG, MSGF_MENU, PBT_APMSUSPEND, PostMessageW, PostQuitMessage, RegisterWindowMessageW,
    SM_CXICON, SM_CXSMICON, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowDisplayAffinity, SetWindowPos, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    WDA_EXCLUDEFROMCAPTURE, WH_MSGFILTER, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_ENTERIDLE, WM_ERASEBKGND, WM_HOTKEY, WM_KEYDOWN, WM_PAINT,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETICON, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WS_CAPTION, WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU, WTS_CONSOLE_DISCONNECT,
    WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK,
};
use windows::core::{PCWSTR, w};

use super::cred_manager::CredManager;
use super::engine::{self, Engine};
use super::pages;
use super::paint::{self, Canvas, Look};
use super::settings_window::{self, Host};
use super::tray::{self, Icon};
use super::window::{self, Spec, Window};
use crate::consent::{self, Consent};
use crate::filter;
use crate::hotkey::Hotkey;
use crate::session::{Job, Plan, Report, Told};
use crate::settings::{self, Settings, Store};
use crate::shell::{Effect, Event, Shell};
use crate::supervisor::{self, Change, Setup};
use crate::theme::{Tokens, scale};

/// The class of the hidden window that owns the tray icon. A second launch
/// finds the first by it.
pub const TRAY_CLASS: PCWSTR = w!("ParachuteTray");
pub const WINDOW_CLASS: PCWSTR = w!("ParachuteWindow");
/// Posted by a second launch.
const SHOW_MESSAGE: PCWSTR = w!("ai.parachute.app.show");
const MUTEX: PCWSTR = w!("Local\\ai.parachute.app.single");

/// What the tray icon sends its window.
const TRAY_MESSAGE: u32 = WM_APP + 1;
/// The session thread said something.
const SESSION_MESSAGE: u32 = WM_APP + 2;
/// The icon chosen with the keyboard (NIN_SELECT | NINF_KEY in shellapi.h).
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const HOTKEY_OPEN: i32 = 1;
const HOTKEY_STOP: i32 = 2;
/// Explorer did not take the icon: ask again every two seconds.
const RETRY_ICON: usize = 1;
const RETRY_MS: u32 = 2000;

/// The main window's inside at 96 DPI.
const WIDTH: i32 = 420;
const HEIGHT: i32 = 196;
const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_POPUP.0 | WS_CAPTION.0 | WS_SYSMENU.0);

const APP_ICON: &[u8] = include_bytes!("../../../../assets/parachute/parachute.ico");
const TRAY_IDLE: &[u8] = include_bytes!("../../../../assets/parachute/tray-idle.ico");
const TRAY_ACTIVE: &[u8] = include_bytes!("../../../../assets/parachute/tray-active.ico");

/// Only one Parachute runs for a user; the handle says so while it lives.
struct Single(HANDLE);

impl Drop for Single {
    fn drop(&mut self) {
        // SAFETY: made in `single`, closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// None when another Parachute is running.
fn single() -> Result<Option<Single>, String> {
    // SAFETY: a static name.
    unsafe {
        let handle = CreateMutexW(None, false, MUTEX).map_err(|e| format!("single instance: {e}"))?;
        let taken = GetLastError() == ERROR_ALREADY_EXISTS;
        let single = Single(handle);
        Ok((!taken).then_some(single))
    }
}

/// Ask the Parachute that runs to come to the front.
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

struct App {
    shell: RefCell<Shell>,
    store: RefCell<Store>,
    consent: Consent,
    consent_file: PathBuf,
    /// The brain's own folder.
    brain_folder: PathBuf,
    engine: Arc<Engine>,
    /// What the last request ran with; None: nothing runs that a change could
    /// make wrong.
    setup: RefCell<Option<Setup>>,
    tray: Window,
    main: Window,
    look: RefCell<Look>,
    /// The window's own icons: small, large.
    icons: RefCell<Option<[Icon; 2]>>,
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
    window::register(WINDOW_CLASS, Some(main_proc))?;
    pages::register()?;
    settings_window::register()?;
    // Hidden, but top-level: a message-only window never hears that Explorer
    // started again or that Windows is closing.
    let tray = window::create(&Spec {
        class: TRAY_CLASS,
        title: w!("Parachute"),
        style: WS_POPUP,
        ex_style: WS_EX_TOOLWINDOW,
        rect: [0; 4],
    })?;
    let main = window::create(&Spec {
        class: WINDOW_CLASS,
        title: w!("Parachute"),
        style: STYLE,
        ex_style: WINDOW_EX_STYLE(0),
        rect: [0, 0, WIDTH, HEIGHT],
    })?;
    // SAFETY: static names and our own window.
    let (taskbar_created, show, dpi) = unsafe {
        (
            RegisterWindowMessageW(w!("TaskbarCreated")),
            RegisterWindowMessageW(SHOW_MESSAGE),
            GetDpiForWindow(main.hwnd),
        )
    };
    let app_data = std::env::var_os("APPDATA").ok_or("Windows names no folder for settings (APPDATA)")?;
    let (store, settings, problem) = Store::open(settings::path(Path::new(&app_data)));
    let key_set = hotkey(tray.hwnd, HOTKEY_OPEN, settings.hotkey_open);
    let stop_taken = settings
        .hotkey_stop
        .filter(|stop| !hotkey(tray.hwnd, HOTKEY_STOP, *stop))
        .map(|stop| format!("{stop} is in use by another app, so it stops nothing. Esc twice does."));
    let mut shell = Shell::new(settings);
    shell.open_key_registered(key_set);
    if let Some(problem) = stop_taken.or(problem) {
        shell.problem(problem);
    }
    let consent_file = consent::path(Path::new(&app_data));
    let local = std::env::var_os("LOCALAPPDATA").ok_or("Windows names no folder for logs (LOCALAPPDATA)")?;
    let folder = Path::new(&local).join(crate::NAME);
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
        engine,
        setup: RefCell::new(None),
        tray,
        main,
        look: RefCell::new(Look::new(dpi)),
        icons: RefCell::new(None),
        menu_open: Cell::new(false),
        taskbar_created,
        show,
    });
    APP.set(Some(app.clone()));
    app.window_icons();
    app.on(Event::Started { open });

    let mut msg = MSG::default();
    // SAFETY: the message loop of this thread.
    unsafe {
        while pumped(GetMessageW(&mut msg, None, 0, 0).0) == Pumped::Message {
            if dropped(&msg) || pages::takes(&msg) || settings_window::takes(&msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for id in [HOTKEY_OPEN, HOTKEY_STOP] {
            let _ = UnregisterHotKey(Some(app.tray.hwnd), id);
        }
        let _ = WTSUnRegisterSessionNotification(app.tray.hwnd);
    }
    tray::remove(app.tray.hwnd);
    app.engine.quit();
    pages::close();
    settings_window::close();
    // Before the windows go: their last messages must not come back here.
    APP.set(None);
    Ok(())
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

/// Give a window Parachute's icons. They must live as long as it shows them.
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

impl App {
    fn on(&self, event: Event) {
        // The borrow ends here: an effect can bring the next event.
        let effects = {
            let mut shell = self.shell.borrow_mut();
            let pending = self.consent.pending(&consent::recipients(shell.settings()));
            shell.consent_pending(pending);
            shell.on(event)
        };
        for effect in effects {
            match effect {
                Effect::ShowIcon => self.show_icon(),
                Effect::RemoveIcon => tray::remove(self.tray.hwnd),
                Effect::OpenWindow => self.open(),
                Effect::AskConsent(request) => self.ask(request),
                Effect::OpenSettings => self.open_settings(),
                Effect::CheckConsent => self.on(Event::ConsentDue),
                Effect::Run { run, text, plan } => self.run(run, text, plan),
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
        self.repaint();
    }

    /// What these settings run with. The keys are read now.
    fn setup(&self, s: &Settings) -> Result<Setup, String> {
        Ok(Setup {
            launch: supervisor::launch(s, &CredManager::default(), self.brain_folder.clone())?,
            mode: s.mode,
            capture: s.capture,
            private_app: s.private_app.clone(),
            display: s.display,
        })
    }

    fn run(&self, run: u64, text: String, plan: Plan) {
        if let Err(report) = self.try_run(run, text, plan) {
            self.on(Event::Session(run, report));
        }
    }

    /// The supervisor takes a cleared launch only: without the yes there is no
    /// brain, and so no session.
    fn try_run(&self, run: u64, text: String, plan: Plan) -> Result<(), Report> {
        let settings = self.shell.borrow().settings().clone();
        let setup = self.setup(&settings).map_err(Report::Failed)?;
        let mut names = setup.launch.clone();
        names.keys.clear();
        let cleared = self.consent.clear(setup.launch.clone()).map_err(Report::NeedsConsent)?;
        *self.setup.borrow_mut() = Some(setup);
        let brain = match settings.auto_start_brain {
            true => supervisor::Event::Want(cleared),
            false => supervisor::Event::WantTheirs,
        };
        let job = Job { run, text, plan, names };
        self.engine.run(job, brain);
        Ok(())
    }

    /// What `new` means for what runs. What cannot be told stops it.
    fn compare(&self, new: &Settings) -> Change {
        let Some(old) = self.setup.borrow().clone() else {
            return Change::Nothing;
        };
        if new.auto_start_brain != self.shell.borrow().settings().auto_start_brain {
            return Change::Ask;
        }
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
        for told in self.engine.read() {
            self.on(match told {
                Told::Run(run, report) => Event::Session(run, report),
                Told::Died(why) => Event::SessionDied(why),
            });
        }
    }

    fn repaint(&self) {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = InvalidateRect(Some(self.main.hwnd), None, false);
        }
    }

    fn show_icon(&self) {
        let (tip, running) = {
            let shell = self.shell.borrow();
            (shell.tooltip(), shell.running())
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

    fn window_icons(&self) {
        if let Some(icons) = window_icons(self.main.hwnd) {
            *self.icons.borrow_mut() = Some(icons);
        }
    }

    fn open_settings(&self) {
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
                None => Err("Parachute is closing.".into()),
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
            key_field: Box::new(move |open| tell(Event::KeyField(open))),
            forget: Box::new(move || {
                consent.forget()?;
                tell(Event::Revoked);
                Ok(())
            }),
        });
        if let Err(problem) = opened {
            self.shell.borrow_mut().problem(problem);
        }
    }

    /// Keep new settings, then use them: never settings that were not kept.
    fn change(&self, new: Settings) -> Result<(), String> {
        self.store.borrow_mut().save(&new)?;
        let change = self.compare(&new);
        self.compared(&new, change);
        self.on(Event::SettingsChanged(Box::new(new), change));
        Ok(())
    }

    /// Ask who may receive data. The answer comes back as an event.
    fn ask(&self, request: Request) {
        let running = self.shell.borrow().running();
        let consent = Consent::new(self.consent_file.clone());
        let store = Box::new(move |names: &[String]| consent.record(names));
        let closed = Box::new(|stored| {
            if let Some(app) = app() {
                app.on(if stored {
                    Event::ConsentStored
                } else {
                    Event::ConsentRefused
                });
            }
        });
        if let Err(problem) = pages::open(request, running, store, closed) {
            self.shell.borrow_mut().problem(problem);
        }
    }

    /// Show the window, in the middle of the screen the pointer is on.
    fn open(&self) {
        // SAFETY: our own window and valid out pointers.
        unsafe {
            if !IsWindowVisible(self.main.hwnd).as_bool() {
                let at = window::pointer_monitor();
                at.centre(self.main.hwnd, STYLE, scale(WIDTH, at.dpi), scale(HEIGHT, at.dpi));
            }
            if self.main.show(self.shell.borrow().running()) {
                let _ = SetForegroundWindow(self.main.hwnd);
            }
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

    fn draw(&self, c: &Canvas) {
        let t = Tokens::get();
        let look = c.look;
        let summary = self.shell.borrow().summary();
        let [_, small, gap, margin, _] = t.space.map(|s| look.px(s));
        let logo = look.px(40);
        if let Ok(icon) = Icon::new(APP_ICON, logo) {
            // SAFETY: a live device context and icon.
            unsafe {
                let _ = DrawIconEx(c.dc, margin, margin, icon.0, logo, logo, 0, None, DI_NORMAL);
            }
        }
        let left = margin + logo + gap;
        let line = |top: i32, height: i32| RECT {
            left,
            top,
            right: c.width - margin,
            bottom: top + height,
        };
        let one = DT_LEFT | DT_SINGLELINE | DT_VCENTER;
        let title = look.px(26);
        c.text("Parachute", &look.title, look.palette.text, line(margin, title), one);
        let state = line(margin + title, look.px(18));
        c.text(&summary.state, &look.caption, look.palette.text_muted, state, one);

        let card = RECT {
            left: margin,
            top: margin + logo + margin,
            right: c.width - margin,
            bottom: c.height - margin - look.px(18) - small,
        };
        c.card(card);
        let inside = |top: i32, bottom: i32| RECT {
            left: card.left + gap,
            top,
            right: card.right - gap,
            bottom,
        };
        let heading = card.top + small + look.px(22);
        c.text(
            &summary.mode,
            &look.heading,
            look.palette.text,
            inside(card.top + small, heading),
            one,
        );
        c.text(
            summary.meaning,
            &look.body,
            look.palette.text,
            inside(heading, card.bottom - small),
            DT_LEFT | DT_TOP | DT_WORDBREAK,
        );
        let foot = RECT {
            left: margin,
            top: c.height - margin - look.px(18),
            right: c.width - margin,
            bottom: c.height - margin,
        };
        let (note, ink) = match &summary.problem {
            Some(problem) => (problem, look.palette.stopped),
            None => (&summary.shortcut, look.palette.text_muted),
        };
        c.text(note, &look.caption, ink, foot, one);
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
        // Our menu is a window too: keep it out of every capture.
        // SAFETY: Windows passes the menu's window.
        WM_ENTERIDLE => unsafe {
            let _ = SetWindowDisplayAffinity(HWND(lparam.0 as *mut _), WDA_EXCLUDEFROMCAPTURE);
        },
        WM_TIMER if wparam.0 == RETRY_ICON => app.show_icon(),
        SESSION_MESSAGE => app.heard(),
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
        WM_ENDSESSION if wparam.0 != 0 => {
            app.on(Event::Leaving);
            tray::remove(hwnd);
        }
        m if m == app.taskbar_created => app.on(Event::TaskbarCreated),
        m if m == app.show => app.on(Event::SecondLaunch),
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}

extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(app) = app() else {
        // SAFETY: default handling.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    match msg {
        WM_PAINT => paint::paint(hwnd, &app.look.borrow(), |c| app.draw(c)),
        // WM_PAINT covers all of it.
        WM_ERASEBKGND => return LRESULT(1),
        // Closing the window leaves the app in the tray.
        WM_CLOSE => app.main.hide(),
        WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => app.main.hide(),
        WM_DPICHANGED => {
            *app.look.borrow_mut() = Look::new((wparam.0 & 0xFFFF) as u32);
            // SAFETY: Windows passes the rectangle it suggests.
            unsafe {
                let r = *(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            app.window_icons();
            app.repaint();
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let dpi = app.look.borrow().dpi;
            *app.look.borrow_mut() = Look::new(dpi);
            app.repaint();
        }
        // SAFETY: default handling for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
    LRESULT(0)
}
