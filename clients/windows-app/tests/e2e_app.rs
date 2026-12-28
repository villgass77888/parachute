//! The real program. The tests that open windows, click or send keys need
//! `FREEFALL_WINDOWS_E2E=1` and one process each: only one Casper runs at
//! a time. The others only read the program or its output.
#![cfg(windows)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use freefall_windows::keys::EXTRA_INFO;
use freefall_windows_app::ask_box::PROBLEM;
use freefall_windows_app::consent;
use freefall_windows_app::hotkey::{DEFAULT_OPEN, Hotkey};
use freefall_windows_app::models::PROVIDERS;
use freefall_windows_app::secrets::{Secret, SecretStore};
use freefall_windows_app::settings;
use freefall_windows_app::settings_page::Tab;
use freefall_windows_app::win::ask_box::{ANSWER, CLOSE, FIELD, KEY, MODELS, RETRY, SEND, STATE, WHO};
use freefall_windows_app::win::cred_manager::{self, CredManager};
use freefall_windows_app::win::settings_window::{
    ADD, ADDRESS, BACK, CONFIRM, DELETE, DRAW, DRIVE, DRIVE_NO, DRIVE_SCREEN, DRIVE_SCREEN_NO, DRIVE_SCREEN_YES,
    DRIVE_YES, ENTRIES, ENTRY, ERASE, ERASE_SURE, FORGET_ONE, KEEP_ONE, LEARN, LEARN_YES, LIGHT, LOOK, MEMORY,
    MEMORY_YES, MODEL, MODEL_ROW, MORE, ONE_APP, OPEN_KEY, PAGE, PROVIDER, PROVIDER_ROW, SAVE, SCREEN_ROW, SENT,
    SHORTCUTS, STOP_KEY, WAIT_MORE, WHICH_SCREEN, WORDS, WORDS_SAVE,
};
use freefall_windows_app::win::{PAGES_CLASS, SETTINGS_CLASS, TRAY_CLASS, WINDOW_CLASS, tray};
use freefall_windows_app::{memory, seal};
use windows::Win32::Foundation::{FILETIME, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmShutdown, RmStartSession,
};
use windows::Win32::System::Threading::GetProcessTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, IsWindowEnabled, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    RegisterHotKey, SendInput, UnregisterHotKey, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::Shell::{
    NIM_DELETE, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BM_CLICK, CreateWindowExW, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
    GUITHREADINFO, GWL_EXSTYLE, GetDlgCtrlID, GetDlgItem, GetForegroundWindow, GetGUIThreadInfo,
    GetWindowDisplayAffinity, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, HWND_TOPMOST,
    IsWindowVisible, MSG, PBT_APMSUSPEND, PM_REMOVE, PeekMessageW, PostMessageW, RegisterWindowMessageW, SMTO_BLOCK,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW, SendMessageW, SetForegroundWindow, SetWindowPos,
    WDA_EXCLUDEFROMCAPTURE, WM_APP, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_GETTEXT, WM_KEYDOWN, WM_KEYUP, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTEXT, WM_WTSSESSION_CHANGE,
    WS_BORDER, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE, WTS_SESSION_LOCK,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

#[path = "common/click.rs"]
mod click;
use click::click;

const APP: &str = env!("CARGO_BIN_EXE_casper-app");
const TRAY_MESSAGE: u32 = WM_APP + 1;

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

/// The settings of the program under test: never the user's own.
fn app_data() -> PathBuf {
    std::env::temp_dir().join(format!("parachute-e2e-{}", std::process::id()))
}

fn program(args: &[&str]) -> Command {
    let mut c = Command::new(APP);
    c.args(args).env("APPDATA", app_data()).env("LOCALAPPDATA", app_data());
    if let Some(python) = std::env::var_os("FREEFALL_PYTHON") {
        c.env("FREEFALL_DEV_PYTHON", python);
    }
    c
}

/// The program under test; killed when the test ends, however it ends.
struct App(Child);

/// As after an earlier run where the user accepted `names`.
fn accepted(names: &[&str]) {
    let file = consent::path(&app_data());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, format!(r#"{{"accepted": {names:?}}}"#)).unwrap();
}

impl App {
    /// With the first run behind it.
    fn start(args: &[&str]) -> App {
        accepted(&[]);
        App::start_new(args)
    }

    fn start_new(args: &[&str]) -> App {
        // SAFETY: static name.
        let running = unsafe { FindWindowW(TRAY_CLASS, None) };
        assert!(running.is_err(), "quit the Casper that is running first");
        let app = App(program(args).spawn().unwrap());
        app.window(TRAY_CLASS);
        // The windows are there before the icon and the first message.
        std::thread::sleep(Duration::from_millis(300));
        app
    }

    fn window(&self, class: PCWSTR) -> HWND {
        until("its window", || find(class, self.0.id()))
    }

    fn exited(&mut self) -> i32 {
        until("the exit", || self.0.try_wait().unwrap()).code().unwrap()
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            // Killed, the icon would stay until the pointer crosses it.
            if let Some(tray) = find(TRAY_CLASS, self.0.id()) {
                tray::remove(tray);
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
        let _ = std::fs::remove_dir_all(app_data());
    }
}

fn until<T>(what: &str, mut get: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(t) = get() {
            return t;
        }
        assert!(start.elapsed() < Duration::from_secs(5), "waited 5 s for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn find(class: PCWSTR, pid: u32) -> Option<HWND> {
    let mut after = None;
    loop {
        // SAFETY: a static name; a window that goes away ends the search.
        unsafe {
            let hwnd = FindWindowExW(None, after, class, None).ok()?;
            let mut owner = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == pid {
                return Some(hwnd);
            }
            after = Some(hwnd);
        }
    }
}

fn post(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) {
    // SAFETY: a message with no pointers.
    unsafe { PostMessageW(Some(hwnd), msg, WPARAM(wparam), LPARAM(lparam)) }.unwrap();
}

fn visible(hwnd: HWND) -> bool {
    // SAFETY: any handle may be asked.
    unsafe { IsWindowVisible(hwnd) }.as_bool()
}

fn excluded(hwnd: HWND) -> bool {
    let mut affinity = 0;
    // SAFETY: a valid out pointer.
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }.is_ok() && affinity == WDA_EXCLUDEFROMCAPTURE.0
}

fn icon_in_tray(owner: HWND) -> bool {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: owner,
        uID: tray::ICON_ID,
        ..Default::default()
    };
    // SAFETY: a sized structure.
    unsafe { Shell_NotifyIconGetRect(&id) }.is_ok()
}

fn menu(app: &App, tray: HWND, at: POINT) -> HWND {
    let packed = (at.x as u16 as usize) | (at.y as u16 as usize) << 16;
    post(tray, TRAY_MESSAGE, packed, WM_CONTEXTMENU as isize);
    until("the menu", || find(w!("#32768"), app.0.id()).filter(|m| visible(*m)))
}

/// What a control says.
fn says(control: HWND) -> String {
    let mut units = [0u16; 4000];
    // SAFETY: a buffer with its length; Windows carries it to the other program.
    let n = unsafe {
        SendMessageW(
            control,
            WM_GETTEXT,
            Some(WPARAM(units.len())),
            Some(LPARAM(units.as_mut_ptr() as isize)),
        )
    };
    String::from_utf16_lossy(&units[..n.0 as usize])
}

/// Press Enter as the user (`extra` 0) or as the agent. Only when `on` is in
/// front: it goes to whatever has the keyboard.
fn enter(on: HWND, extra: usize) {
    let key = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_RETURN,
                dwFlags: flags,
                dwExtraInfo: extra,
                ..Default::default()
            },
        },
    };
    let both = [key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)];
    // SAFETY: input records that outlive the call.
    unsafe {
        assert_eq!(GetForegroundWindow(), on, "another window has the keyboard");
        assert_eq!(SendInput(&both, size_of::<INPUT>() as i32), 2);
    }
}

/// Other apps' windows must not be where a test clicks.
fn topmost(hwnd: HWND) {
    // SAFETY: a window of the program under test.
    let raised = || unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
        GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
    };
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() } == hwnd;
    if front() || raised() {
        return;
    }
    // While the user is in another program Windows may say yes and do
    // nothing. After a click on our own window we may switch to this one.
    let ours = click_target();
    in_front(ours);
    // SAFETY: as above, and our own window.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        DestroyWindow(ours).unwrap();
    }
    until("the window in front", || front().then_some(()));
}

/// A window of this test, to click on. It goes with this thread.
fn click_target() -> HWND {
    // SAFETY: a system class.
    unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            w!("BUTTON"),
            w!("click target"),
            WS_POPUP | WS_VISIBLE | WS_BORDER,
            60,
            60,
            160,
            120,
            None,
            None,
            None,
            None,
        )
    }
    .unwrap()
}

/// This thread's window messages.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// Windows lets only the program the user touched last come to the front. A
/// real click on the tray gives that to the app; here a click on our own
/// window gives it to us, and we pass it on.
fn allow_front(target: HWND, app: &App) {
    in_front(target);
    // SAFETY: a process id.
    unsafe { AllowSetForegroundWindow(app.0.id()) }.unwrap();
}

fn in_front(target: HWND) {
    click(target, POINT { x: 140, y: 120 }, 0, &mut || ());
    until("our window in front", || {
        pump();
        // SAFETY: no arguments.
        (unsafe { GetForegroundWindow() } == target).then_some(())
    });
}

#[test]
fn it_says_its_version_and_refuses_other_arguments() {
    let run = |args: &[&str]| {
        let out = program(args).stdin(Stdio::null()).output().unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap())
    };
    let (code, said) = run(&["--version"]);
    assert_eq!(
        (code, said.trim()),
        (Some(0), concat!("Casper ", env!("CARGO_PKG_VERSION")))
    );
    let (code, said) = run(&["--self-test"]);
    assert_eq!(code, Some(0), "{said}");
    assert!(said.contains("before the yes no brain starts"), "{said}");
    let (code, said) = run(&["--text", "open notepad"]);
    assert_eq!(code, Some(2));
    assert!(said.contains("--tray, --version"), "{said}");
}

#[test]
fn the_program_has_no_console_and_carries_its_manifest() {
    let exe = std::fs::read(APP).unwrap();
    let u32_at = |at: usize| u32::from_le_bytes(exe[at..at + 4].try_into().unwrap()) as usize;
    let optional = u32_at(0x3C) + 24;
    let subsystem = u16::from_le_bytes(exe[optional + 68..optional + 70].try_into().unwrap());
    assert_eq!(subsystem, 2, "a window program: no console flashes up");
    let has = |text: &str| exe.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(has(">PerMonitorV2<") && has("Microsoft.Windows.Common-Controls"));
    // The tests carry the same one, so they see the screen as the app does.
    freefall_windows::win::require_physical_pixels().unwrap();
}

#[test]
fn the_icon_comes_back_and_quit_removes_it() {
    if !real_desktop() {
        return;
    }
    let mut app = App::start(&["--tray"]);
    let tray = app.window(TRAY_CLASS);
    until("the icon", || icon_in_tray(tray).then_some(()));
    assert!(!visible(app.window(WINDOW_CLASS)), "--tray opens no window");
    assert!(excluded(tray) && excluded(app.window(WINDOW_CLASS)));

    // As when Explorer starts again: the icon is gone, then the message comes.
    let gone = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: tray,
        uID: tray::ICON_ID,
        ..Default::default()
    };
    // SAFETY: a sized structure; a static name.
    let created = unsafe {
        assert!(Shell_NotifyIconW(NIM_DELETE, &gone).as_bool());
        RegisterWindowMessageW(w!("TaskbarCreated"))
    };
    assert!(!icon_in_tray(tray));
    post(tray, created, 0, 0);
    until("the icon again", || icon_in_tray(tray).then_some(()));

    // Quit is the last line of the menu.
    let menu = menu(&app, tray, POINT { x: 400, y: 400 });
    until("a menu no capture sees", || excluded(menu).then_some(()));
    for key in [VK_UP, VK_RETURN] {
        post(menu, WM_KEYDOWN, key.0.into(), 0);
        post(menu, WM_KEYUP, key.0.into(), 0);
    }
    assert_eq!(app.exited(), 0);
    assert!(!icon_in_tray(tray));
}

#[test]
fn a_lock_a_sleep_and_a_shutdown_that_is_called_off_leave_it_running() {
    if !real_desktop() {
        return;
    }
    let mut app = App::start(&["--tray"]);
    let tray = app.window(TRAY_CLASS);
    let ask = |msg: u32, wparam: usize| {
        let mut answer = 0;
        // SAFETY: a message with no pointers and a valid out pointer.
        let heard = unsafe {
            SendMessageTimeoutW(
                tray,
                msg,
                WPARAM(wparam),
                LPARAM(0),
                SMTO_BLOCK,
                5000,
                Some(&mut answer),
            )
        };
        assert_ne!(heard.0, 0, "{msg:#x}: no answer in time");
        answer
    };
    ask(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize);
    assert_eq!(ask(WM_POWERBROADCAST, PBT_APMSUSPEND as usize), 1);
    ask(WM_DISPLAYCHANGE, 32);
    assert_eq!(ask(WM_QUERYENDSESSION, 0), 1, "it never keeps Windows from closing");
    ask(WM_ENDSESSION, 0);
    assert!(app.0.try_wait().unwrap().is_none() && icon_in_tray(tray));
    ask(WM_ENDSESSION, 1);
    assert!(!icon_in_tray(tray), "Windows closes: no icon is left behind");
    assert_eq!(app.exited(), 0);
}

/// Windows Installer closes the programs whose files it replaces through the
/// Restart Manager. Only this test's own process is named to it.
#[test]
fn an_installer_can_close_it() {
    if !real_desktop() {
        return;
    }
    let mut app = App::start(&["--tray"]);
    let tray = app.window(TRAY_CLASS);
    until("the icon", || icon_in_tray(tray).then_some(()));
    let mut us = RM_UNIQUE_PROCESS {
        dwProcessId: app.0.id(),
        ..Default::default()
    };
    let (mut session, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    let mut other = [FILETIME::default(); 3];
    // SAFETY: a handle this test holds, and valid out pointers.
    let closed = unsafe {
        let handle = HANDLE(app.0.as_raw_handle());
        GetProcessTimes(
            handle,
            &mut us.ProcessStartTime,
            &mut other[0],
            &mut other[1],
            &mut other[2],
        )
        .unwrap();
        assert_eq!(RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).0, 0);
        assert_eq!(RmRegisterResources(session, None, Some(&[us]), None).0, 0);
        // No force: a program that does not end by itself fails this.
        let closed = RmShutdown(session, 0, None);
        let _ = RmEndSession(session);
        closed
    };
    assert_eq!(closed.0, 0, "it did not close when asked");
    assert_eq!(app.exited(), 0);
    assert!(!icon_in_tray(tray));
}

#[test]
fn the_settings_give_the_shortcut_and_keep_the_mode() {
    if !real_desktop() {
        return;
    }
    let file = settings::path(&app_data());
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        r#"{"version": 1, "hotkey_open": "Ctrl+Alt+Shift+F11", "confirm_wait_s": 5}"#,
    )
    .unwrap();
    let app = App::start(&["--tray"]);
    let key = Hotkey::parse("Ctrl+Alt+Shift+F11").unwrap();
    // SAFETY: a shortcut of this thread; it is refused, so there is nothing to give back.
    let taken = unsafe { RegisterHotKey(None, 1, HOT_KEY_MODIFIERS(key.modifiers), key.vk.into()) };
    assert!(taken.is_err(), "Casper has the shortcut from the file");

    // From below: Quit, Settings, Mode. In there: Dry-run, Background, Guide.
    let menu = menu(&app, app.window(TRAY_CLASS), POINT { x: 400, y: 400 });
    for key in [VK_UP, VK_UP, VK_UP, VK_RIGHT, VK_DOWN, VK_DOWN, VK_RETURN] {
        post(menu, WM_KEYDOWN, key.0.into(), 0);
        post(menu, WM_KEYUP, key.0.into(), 0);
    }
    let saved = until("the mode in the file", || {
        std::fs::read_to_string(&file)
            .ok()
            .filter(|s| s.contains(r#""mode": "guide""#))
    });
    assert!(
        saved.contains(r#""confirm_wait_s": 5"#) && saved.contains("Ctrl+Alt+Shift+F11"),
        "{saved}"
    );
}

/// The consent window: its page, and its buttons.
struct Asked(HWND);

impl Asked {
    fn by(app: &App) -> Asked {
        let hwnd = until("the question", || find(PAGES_CLASS, app.0.id()).filter(|w| visible(*w)));
        assert!(excluded(hwnd), "in no capture");
        topmost(hwnd);
        Asked(hwnd)
    }

    fn title(&self) -> String {
        let mut text = [0; 200];
        // SAFETY: a buffer with its length.
        let n = unsafe { GetWindowTextW(self.0, &mut text) } as usize;
        String::from_utf16_lossy(&text[..n])
    }

    /// The id of the button that has the keyboard.
    fn focus(&self) -> i32 {
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the window of the program under test; a valid out pointer.
        unsafe {
            GetGUIThreadInfo(GetWindowThreadProcessId(self.0, None), &mut gui).unwrap();
            GetDlgCtrlID(gui.hwndFocus)
        }
    }

    /// Click the main button, once it counts. `extra` as in [`click`].
    fn press(&self, wait_ms: u64, extra: usize) {
        std::thread::sleep(Duration::from_millis(wait_ms));
        // Again: while it was just coming up, that can get lost.
        topmost(self.0);
        // SAFETY: the window of the program under test; a valid out pointer.
        unsafe {
            let button = GetDlgItem(Some(self.0), 100).unwrap();
            let mut r = RECT::default();
            GetWindowRect(button, &mut r).unwrap();
            let at = POINT {
                x: (r.left + r.right) / 2,
                y: (r.top + r.bottom) / 2,
            };
            click(button, at, extra, &mut || ());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn nothing_opens_before_the_first_yes_and_the_agent_cannot_give_it() {
    if !real_desktop() {
        return;
    }
    let file = consent::path(&app_data());
    let app = App::start_new(&[]);
    let main = app.window(WINDOW_CLASS);
    let asked = Asked::by(&app);
    assert!(asked.title().contains("Welcome") && !visible(main));
    asked.press(800, EXTRA_INFO);
    assert!(asked.title().contains("Welcome"), "the agent's click does nothing");
    asked.press(0, 0);
    assert!(asked.title().contains("with whom"), "{}", asked.title());
    assert_eq!(asked.focus(), 102, "Enter by habit is a no");
    asked.press(0, 0);
    assert!(asked.title().contains("with whom"), "too soon after the page came");
    asked.press(800, 0);
    assert!(asked.title().contains("How to stop"), "{}", asked.title());
    assert!(!file.exists() && !visible(main), "not all pages yet");
    asked.press(0, 0);
    assert!(asked.title().contains("Can this computer"), "{}", asked.title());
    assert!(std::fs::read_to_string(&file).unwrap().contains("accepted"));
    std::thread::sleep(Duration::from_millis(1500));
    asked.press(0, 0);
    // Nobody is picked yet who does the thinking: that comes first.
    until("the settings, to pick a model", || {
        find(SETTINGS_CLASS, app.0.id()).filter(|w| visible(*w))
    });
    assert!(find(PAGES_CLASS, app.0.id()).is_none() && !visible(main));
}

/// It once ended in a crash, not in an exit.
#[test]
fn quitting_with_the_question_open_ends_well_and_is_no_yes() {
    if !real_desktop() {
        return;
    }
    let file = consent::path(&app_data());
    let mut app = App::start_new(&[]);
    let tray = app.window(TRAY_CLASS);
    Asked::by(&app);
    post(tray, WM_ENDSESSION, 1, 0);
    assert_eq!(app.exited(), 0);
    assert!(!file.exists());
}

#[test]
fn a_new_company_is_asked_about_and_no_means_no() {
    if !real_desktop() {
        return;
    }
    accepted(&["OpenAI"]);
    let settings = settings::path(&app_data());
    std::fs::write(settings, r#"{"version": 1, "provider": "anthropic:a-model"}"#).unwrap();
    let kept = || std::fs::read_to_string(consent::path(&app_data())).unwrap();
    let app = App::start_new(&[]);
    let (tray, main) = (app.window(TRAY_CLASS), app.window(WINDOW_CLASS));
    let asked = Asked::by(&app);
    assert!(asked.title().contains("Someone new"), "{}", asked.title());
    // Esc is a no.
    // SAFETY: the window of the program under test.
    let leave = unsafe { GetDlgItem(Some(asked.0), 102) }.unwrap();
    post(leave, WM_KEYDOWN, VK_ESCAPE.0.into(), 0);
    until("the question gone", || {
        find(PAGES_CLASS, app.0.id()).is_none().then_some(())
    });
    assert!(!visible(main) && !kept().contains("Anthropic"));

    post(tray, TRAY_MESSAGE, 0, NIN_SELECT as isize);
    let asked = Asked::by(&app);
    asked.press(800, 0);
    until("the main window", || visible(main).then_some(()));
    assert!(kept().contains("Anthropic") && kept().contains("OpenAI"), "{}", kept());
}

/// The whole way: the menu, the settings window, the file, the question.
/// The settings window, opened from the menu.
fn settings_window(app: &App) -> HWND {
    // From below: Quit, Settings.
    let from_menu = menu(app, app.window(TRAY_CLASS), POINT { x: 400, y: 400 });
    for key in [VK_UP, VK_UP, VK_RETURN] {
        post(from_menu, WM_KEYDOWN, key.0.into(), 0);
        post(from_menu, WM_KEYUP, key.0.into(), 0);
    }
    until("the settings", || {
        find(SETTINGS_CLASS, app.0.id()).filter(|w| visible(*w))
    })
}

/// Starting at sign-in is not switched here: it would change this PC. Its
/// parts are tested in `autostart.rs` and `win/autostart.rs`.
#[test]
fn the_safety_and_general_settings_count_at_once() {
    if !real_desktop() {
        return;
    }
    let file = || std::fs::read_to_string(settings::path(&app_data())).unwrap_or_default();
    let taken = |key: &str| {
        let key = Hotkey::parse(key).unwrap();
        // SAFETY: a shortcut of this thread, given back at once.
        unsafe {
            let free = RegisterHotKey(None, 1, HOT_KEY_MODIFIERS(key.modifiers), key.vk.into()).is_ok();
            let _ = UnregisterHotKey(None, 1);
            !free
        }
    };
    let (first, ours, second) = ("Ctrl+Alt+Shift+F11", "Ctrl+Alt+Shift+F9", "Ctrl+Alt+Shift+F10");
    std::fs::create_dir_all(settings::path(&app_data()).parent().unwrap()).unwrap();
    std::fs::write(
        settings::path(&app_data()),
        format!(r#"{{"version": 1, "hotkey_open": "{first}"}}"#),
    )
    .unwrap();
    let app = App::start(&["--tray"]);
    let window = settings_window(&app);
    // A page is made anew after each choice.
    let control = |id: i32| {
        // SAFETY: a control of the program under test.
        until("a control", || unsafe { GetDlgItem(Some(window), id) }.ok())
    };
    let page = |n: i32| post(window, WM_COMMAND, (PAGE + n) as usize, 0);

    page(2);
    // The first is "The screen I am working on", then the main one.
    post(control(WHICH_SCREEN), BM_CLICK, 0, 0);
    post(control(SCREEN_ROW + 1), BM_CLICK, 0, 0);
    until("the main screen in the file", || {
        file().contains(r#""display": "\\\\?\\DISPLAY#"#).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));

    page(3);
    // SAFETY: a control of the program under test.
    let enabled = |id: i32| unsafe { IsWindowEnabled(control(id)) }.as_bool();
    assert!(enabled(DRIVE) && enabled(CONFIRM));
    // A control is there a moment before it is locked.
    until("the whole screen only after the first yes", || {
        (!enabled(DRIVE_SCREEN)).then_some(())
    });
    post(window, WM_COMMAND, DRIVE_SCREEN as usize, 0);
    std::thread::sleep(Duration::from_millis(300));
    // SAFETY: a control of the program under test, or none.
    assert!(
        unsafe { GetDlgItem(Some(window), DRIVE_SCREEN_YES) }.is_err(),
        "it asks nothing"
    );
    // The switch only asks. A no, and a yes that comes at once, keep it off.
    let consent = |on: bool| file().contains(&format!(r#""drive_consent": {on}"#));
    assert!(consent(false));
    for answer in [DRIVE_NO, DRIVE_YES] {
        post(control(DRIVE), BM_CLICK, 0, 0);
        post(control(answer), BM_CLICK, 0, 0);
        std::thread::sleep(Duration::from_millis(900));
        assert!(consent(false), "{answer}");
    }
    // The question of the second round is still there.
    post(control(DRIVE_YES), BM_CLICK, 0, 0);
    until("the consent in the file", || consent(true).then_some(()));
    assert!(file().contains(r#""mode": "dry-run""#), "a consent changes no mode");
    std::thread::sleep(Duration::from_millis(300));
    // The whole screen has a question of its own.
    let screen = |on: bool| file().contains(&format!(r#""drive_screen_consent": {on}"#));
    for answer in [DRIVE_SCREEN_NO, DRIVE_SCREEN_YES] {
        assert!(screen(false));
        post(control(DRIVE_SCREEN), BM_CLICK, 0, 0);
        post(control(answer), BM_CLICK, 0, 0);
        std::thread::sleep(Duration::from_millis(900));
    }
    assert!(screen(false), "a yes that comes at once is none");
    post(control(DRIVE_SCREEN_YES), BM_CLICK, 0, 0);
    until("the whole screen in the file", || screen(true).then_some(()));
    std::thread::sleep(Duration::from_millis(300));
    post(control(DRIVE), BM_CLICK, 0, 0);
    until("both consents taken back", || {
        (consent(false) && screen(false)).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    post(control(CONFIRM), BM_CLICK, 0, 0);
    until("asking less in the file", || {
        file().contains(r#""confirm_risky": false"#).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    post(control(DRAW), BM_CLICK, 0, 0);
    until("no drawing in the file", || {
        file().contains(r#""draw": false"#).then_some(())
    });
    std::thread::sleep(Duration::from_millis(300));
    for seconds in 4..=7 {
        post(control(WAIT_MORE), BM_CLICK, 0, 0);
        until("a second more in the file", || {
            file()
                .contains(&format!(r#""confirm_wait_s": {seconds}"#))
                .then_some(())
        });
        std::thread::sleep(Duration::from_millis(300));
    }

    page(4);
    let type_in = |id: i32, text: &str| {
        let text = HSTRING::from(text);
        // SAFETY: Windows carries the text of WM_SETTEXT to the other process.
        unsafe { SendMessageW(control(id), WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize))) };
    };
    let save = || {
        post(window, WM_COMMAND, SHORTCUTS as usize, 0);
        std::thread::sleep(Duration::from_millis(400));
    };
    let key = Hotkey::parse(ours).unwrap();
    // SAFETY: a shortcut of this thread, given back below.
    unsafe { RegisterHotKey(None, 2, HOT_KEY_MODIFIERS(key.modifiers), key.vk.into()) }.unwrap();
    for wrong in [ours, "Esc", "F5"] {
        type_in(OPEN_KEY, wrong);
        save();
        assert!(file().contains(first) && taken(first), "{wrong}: the old one stays");
        assert_eq!(says(control(OPEN_KEY)), wrong, "what was typed stays there");
    }
    type_in(OPEN_KEY, second);
    type_in(STOP_KEY, first);
    // Not after a fixed time: a busy PC takes longer.
    let is = |yes: bool| yes.then_some(());
    save();
    until("the new shortcut in the file", || {
        is(file().contains(&format!(r#""hotkey_open": "{second}""#)))
    });
    until("both shortcuts count", || is(taken(first) && taken(second)));
    type_in(STOP_KEY, "");
    save();
    until("no shortcut to stop in the file", || {
        is(file().contains(r#""hotkey_stop": null"#))
    });
    until("the old one given back", || is(!taken(first)));
    // SAFETY: taken above.
    let _ = unsafe { UnregisterHotKey(None, 2) };
    assert!(file().contains(r#""launch_at_login": false"#));

    page(5);
    for (id, said) in [(LOOK + 1, r#""look": "light""#), (LIGHT, r#""wave": false"#)] {
        post(control(id), BM_CLICK, 0, 0);
        until("the look in the file", || file().contains(said).then_some(()));
        std::thread::sleep(Duration::from_millis(300));
    }
}

#[test]
fn a_model_picked_in_the_settings_is_saved_and_asked_about() {
    if !real_desktop() {
        return;
    }
    let file = || std::fs::read_to_string(settings::path(&app_data())).unwrap_or_default();
    let app = App::start(&["--tray"]);
    let window = settings_window(&app);
    assert!(excluded(window));
    // SAFETY: a control of the program under test.
    let control = |id: i32| unsafe { GetDlgItem(Some(window), id) }.unwrap_or_else(|_| panic!("{id} is not there"));

    let press = |id: i32| {
        post(control(id), BM_CLICK, 0, 0);
        std::thread::sleep(Duration::from_millis(400));
    };
    // SAFETY: a control of the program under test.
    let there = |id: i32| unsafe { GetDlgItem(Some(window), id) }.is_ok();
    let row = |vendor: &str| PROVIDER_ROW + PROVIDERS.iter().position(|p| p.vendor == vendor).unwrap() as i32;
    // A company: its models are there to pick from, and nothing is saved.
    press(row("openai"));
    assert!(there(MODEL_ROW) && !there(MODEL), "a list, no field");
    if there(ENTRY) {
        // No key for it on this PC. None is typed here.
        post(control(ENTRY), WM_KEYDOWN, VK_ESCAPE.0.into(), 0);
        until("the field for a key gone", || (!there(ENTRY)).then_some(()));
    }
    assert!(!file().contains("openai"), "not before the button");

    // A server that is not on this computer. It needs no key, so the rest is
    // the same on every PC. The address is one of those that never exist.
    press(PROVIDER);
    if !there(row("openai-compatible")) {
        // The list comes in parts when the screen is low.
        press(MORE);
    }
    press(row("openai-compatible"));
    for (id, text) in [(MODEL, "made-up"), (ADDRESS, "https://192.0.2.1:8000/v1")] {
        // SAFETY: Windows carries the text of WM_SETTEXT to the other process.
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        unsafe { SendMessageW(control(id), WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize))) };
    }
    std::thread::sleep(Duration::from_millis(300));
    // A field's own menu is a window as well. It opens only for the user, so
    // after a real click.
    let mut r = RECT::default();
    topmost(window);
    // SAFETY: a window of the program under test; a valid out pointer.
    unsafe { GetWindowRect(control(MODEL), &mut r) }.unwrap();
    let middle = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    click(control(MODEL), middle, 0, &mut || ());
    post(control(MODEL), WM_CONTEXTMENU, 0, -1);
    let of_field = until("the field's menu", || {
        find(w!("#32768"), app.0.id()).filter(|m| visible(*m))
    });
    until("a menu no capture sees", || excluded(of_field).then_some(()));
    post(of_field, WM_KEYDOWN, VK_ESCAPE.0.into(), 0);
    until("the menu gone", || (!visible(of_field)).then_some(()));

    assert!(!file().contains("made-up"), "not before the button");
    press(SAVE);
    until("the model in the file", || {
        file()
            .contains(r#""provider": "openai-compatible:made-up""#)
            .then_some(())
    });
    let asked = Asked::by(&app);
    assert!(asked.title().contains("Someone new"), "{}", asked.title());

    // One app instead of the screen counts at once, without Save.
    post(window, WM_COMMAND, (PAGE + 2) as usize, 0);
    std::thread::sleep(Duration::from_millis(500));
    post(window, WM_COMMAND, ONE_APP as usize, 0);
    until("one app in the file", || {
        file().contains(r#""capture": "app""#).then_some(())
    });

    // The page is made anew after each choice.
    std::thread::sleep(Duration::from_millis(500));
    // Esc closes the settings, and only them.
    post(control(ONE_APP), WM_KEYDOWN, VK_ESCAPE.0.into(), 0);
    until("the settings gone", || {
        find(SETTINGS_CLASS, app.0.id()).is_none().then_some(())
    });
    assert!(visible(asked.0));
}

/// Windows Credential Manager itself, under names the app never uses.
#[test]
fn a_key_is_saved_read_and_deleted() {
    if !real_desktop() {
        return;
    }
    let prefix = format!("parachute-test-{}/", std::process::id());
    assert!(!prefix.starts_with(cred_manager::PREFIX));
    let store = CredManager::with_prefix(&prefix);
    let key = |word: &str| Secret::new([word, "made", "up"].join("-")).unwrap();
    assert_eq!(store.names(), Ok(vec![]));
    assert_eq!(store.read("OPENAI_API_KEY"), Ok(None));
    store.save("OPENAI_API_KEY", &key("one")).unwrap();
    store.save("OPENAI_API_KEY", &key("two")).unwrap();
    store.save("GEMINI_API_KEY", &key("three")).unwrap();
    let (read, names) = (store.read("OPENAI_API_KEY"), store.names());
    let too_long = store.save("DEEPGRAM_API_KEY", &Secret::new("k".repeat(2561)).unwrap());
    // Nothing stays behind, whatever the answers were.
    store.delete_all().unwrap();
    assert_eq!(read, Ok(Some(key("two"))));
    assert_eq!(
        names,
        Ok(vec!["GEMINI_API_KEY".to_string(), "OPENAI_API_KEY".to_string()])
    );
    assert!(too_long.is_err());
    assert_eq!(store.names(), Ok(vec![]));
    store
        .delete("OPENAI_API_KEY")
        .expect("deleting what is not there is fine");
}

#[test]
fn a_click_elsewhere_closes_the_menu() {
    if !real_desktop() {
        return;
    }
    let app = App::start(&["--tray"]);
    let tray = app.window(TRAY_CLASS);
    let elsewhere = click_target();
    allow_front(elsewhere, &app);
    let menu = menu(&app, tray, POINT { x: 500, y: 400 });
    click(elsewhere, POINT { x: 140, y: 120 }, 0, &mut || ());
    until("the menu to close", || {
        pump();
        (!visible(menu)).then_some(())
    });
}

#[test]
fn a_second_launch_brings_up_the_first_and_ends() {
    if !real_desktop() {
        return;
    }
    let app = App::start(&["--tray"]);
    let main = app.window(WINDOW_CLASS);
    let mut quiet = App(program(&["--tray"]).spawn().unwrap());
    assert_eq!(quiet.exited(), 0);
    assert!(!visible(main), "at sign-in it stays quiet");
    let target = click_target();
    allow_front(target, &app);
    let mut second = App(program(&[]).spawn().unwrap());
    assert_eq!(second.exited(), 0);
    until("the first one's window", || visible(main).then_some(()));
    until("it to be in front", || {
        pump();
        // SAFETY: no arguments.
        (unsafe { GetForegroundWindow() } == main).then_some(())
    });
    post(main, WM_CLOSE, 0, 0);
    until("the window to close", || (!visible(main)).then_some(()));
    assert!(
        icon_in_tray(app.window(TRAY_CLASS)),
        "closing the window is not quitting"
    );
    post(app.window(TRAY_CLASS), TRAY_MESSAGE, 0, NIN_SELECT as isize);
    until("a click on the icon to open it", || visible(main).then_some(()));
}

#[test]
fn the_agents_own_click_does_nothing_here() {
    if !real_desktop() {
        return;
    }
    let app = App::start(&[]);
    let main = app.window(WINDOW_CLASS);
    until("the window", || visible(main).then_some(()));
    // Above everything, so the clicks land on it.
    topmost(main);
    let mut r = RECT::default();
    // SAFETY: a control of the program under test and a valid out pointer.
    let button = unsafe {
        let button = GetDlgItem(Some(main), CLOSE).unwrap();
        GetWindowRect(button, &mut r).unwrap();
        button
    };
    let close = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    click(button, close, EXTRA_INFO, &mut || ());
    std::thread::sleep(Duration::from_millis(500));
    assert!(visible(main), "a tagged click never reaches the window");
    click(button, close, 0, &mut || ());
    until("the user's click to close it", || (!visible(main)).then_some(()));
}

/// Milestone 1: a request typed into the box, with the demo model, which
/// stays on this computer and only shows.
#[test]
fn a_request_typed_in_the_box_runs_and_the_agent_cannot_send_one() {
    if !real_desktop() {
        return;
    }
    accepted(&[]);
    let settings = settings::path(&app_data());
    std::fs::write(settings, r#"{"version": 1, "provider": "fake:demo"}"#).unwrap();
    let app = App::start_new(&["--tray"]);
    let (tray, main) = (app.window(TRAY_CLASS), app.window(WINDOW_CLASS));
    // The window the user is in before.
    let theirs = click_target();
    allow_front(theirs, &app);
    post(tray, TRAY_MESSAGE, 0, NIN_SELECT as isize);
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() };
    until("the box in front", || {
        pump();
        (front() == main).then_some(())
    });
    // SAFETY: a control of the program under test.
    let control = |id: i32| unsafe { GetDlgItem(Some(main), id) };
    let state = || control(STATE).map(says).unwrap_or_default();
    assert_eq!(state(), "Ready. Nothing is running.");
    assert_eq!(says(control(WHO).unwrap()), "Everything stays on this computer.");
    let field = control(FIELD).unwrap();
    for unit in "what is on my screen?".encode_utf16() {
        post(field, WM_CHAR, unit.into(), 0);
    }
    until("the text", || (says(field) == "what is on my screen?").then_some(()));

    // The box comes out of the ghost: it is not in its place at once.
    std::thread::sleep(Duration::from_millis(1500));
    // The agent's own Enter and click.
    let mut r = RECT::default();
    // SAFETY: a window of the program under test; a valid out pointer.
    unsafe { GetWindowRect(control(SEND).unwrap(), &mut r) }.unwrap();
    let middle = |r: RECT| POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    enter(main, EXTRA_INFO);
    click(control(SEND).unwrap(), middle(r), EXTRA_INFO, &mut || ());
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(state(), "Ready. Nothing is running.");
    assert_eq!(says(field), "what is on my screen?", "nothing was sent");

    // The user's: with Enter, then with the button.
    for way in ["enter", "button"] {
        match way {
            "enter" => enter(main, 0),
            _ => click(control(SEND).unwrap(), middle(r), 0, &mut || ()),
        }
        until("the request to start", || {
            pump();
            (!state().contains("Nothing is running")).then_some(())
        });
        assert_eq!(says(field), "", "{way}: it left the field");
        until("their window in front again", || {
            pump();
            (front() == theirs).then_some(())
        });
        assert!(visible(main), "{way}: a dry run needs nothing out of its way");
        let start = Instant::now();
        while state() != "Done. Nothing is running." {
            pump();
            assert!(start.elapsed() < Duration::from_secs(60), "{way}: {}", state());
            std::thread::sleep(Duration::from_millis(50));
        }
        let answer = control(ANSWER).map(says).unwrap_or_default();
        println!("{way}: {} ms, {answer:?}", start.elapsed().as_millis());
        assert!(answer.contains("dry run"), "{way}: {answer:?}");
        assert_eq!(front(), theirs, "{way}: the end takes no keyboard");
        if way == "enter" {
            post(field, WM_CHAR, b'?'.into(), 0);
            until("the text", || (says(field) == "?").then_some(()));
            // Light crosses the box: no press counts before Send can be seen.
            std::thread::sleep(Duration::from_millis(1500));
            // The box grew upwards: the button is somewhere else.
            // SAFETY: as above.
            unsafe { GetWindowRect(control(SEND).unwrap(), &mut r) }.unwrap();
        }
    }
}

/// A server on this computer that answers every request with this status, and
/// what is in it with words that no user should have to read.
fn refuses(status: Arc<AtomicUsize>) -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut link in server.incoming().map_while(Result::ok) {
            let mut got = Vec::new();
            let mut some = [0; 65536];
            // The head, then as much as it says that follows.
            let whole = |got: &[u8]| {
                let head = got.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
                let words = String::from_utf8_lossy(&got[..head]).to_ascii_lowercase();
                let long = words
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:")?.trim().parse::<usize>().ok());
                (got.len() >= head + long.unwrap_or(0)).then_some(())
            };
            while whole(&got).is_none() {
                match link.read(&mut some) {
                    Ok(n) if n > 0 => got.extend(&some[..n]),
                    _ => break,
                }
            }
            let body = r#"{"error": {"message": "raw words of the server"}}"#;
            let status = status.load(Ordering::SeqCst);
            let _ = write!(
                link,
                "HTTP/1.1 {status} No\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    address
}

/// From the server's no to the button that mends it, with the real brain: a
/// failed request never says "Done".
#[test]
fn what_failed_is_named_and_one_press_leads_to_where_it_is_mended() {
    if !real_desktop() {
        return;
    }
    accepted(&[]);
    let status = Arc::new(AtomicUsize::new(401));
    let address = refuses(status.clone());
    std::fs::write(
        settings::path(&app_data()),
        format!(
            r#"{{"version": 1, "provider": "openai-compatible:made-up", "base_urls": {{"openai-compatible": "{address}"}}}}"#
        ),
    )
    .unwrap();
    let app = App::start_new(&["--tray"]);
    let (tray, main) = (app.window(TRAY_CLASS), app.window(WINDOW_CLASS));
    post(tray, TRAY_MESSAGE, 0, NIN_SELECT as isize);
    until("the box", || visible(main).then_some(()));
    // SAFETY: a control of the program under test.
    let control = |on: HWND, id: i32| unsafe { GetDlgItem(Some(on), id) }.ok();
    let state = || control(main, STATE).map(says).unwrap_or_default();
    let ends = |with: &str| {
        let start = Instant::now();
        while !state().ends_with("Nothing is running.") || state().starts_with("Ready") {
            assert!(start.elapsed() < Duration::from_secs(60), "{}", state());
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(state(), "Failed. Nothing is running.");
        assert_eq!(says(control(main, PROBLEM).unwrap()), with);
    };
    let helps = || [KEY, MODELS, RETRY].map(|id| control(main, id).is_some());
    let ask = || {
        let field = control(main, FIELD).unwrap();
        for unit in "hello".encode_utf16() {
            post(field, WM_CHAR, unit.into(), 0);
        }
        until("the text", || (says(field) == "hello").then_some(()));
        post(control(main, SEND).unwrap(), BM_CLICK, 0, 0);
        until("the field to be empty", || says(field).is_empty().then_some(()));
    };

    ask();
    ends("The server did not accept the key.");
    assert_eq!(helps(), [true, false, false]);
    // The page may still be coming in: no press counts before it is there.
    std::thread::sleep(Duration::from_millis(1500));
    post(control(main, KEY).unwrap(), BM_CLICK, 0, 0);
    let settings = until("the settings", || {
        find(SETTINGS_CLASS, app.0.id()).filter(|w| visible(*w))
    });
    let entry = until("the place for the key", || control(settings, ENTRY));
    assert!(excluded(settings) && says(entry).is_empty());
    // Nothing is typed there. Without a new key it stays as it is.
    post(entry, WM_KEYDOWN, VK_ESCAPE.0.into(), 0);
    until("the place for the key to go", || {
        control(settings, ENTRY).is_none().then_some(())
    });
    assert_eq!(helps(), [true, false, false]);
    post(settings, WM_CLOSE, 0, 0);
    until("the settings to go", || {
        find(SETTINGS_CLASS, app.0.id()).is_none().then_some(())
    });

    status.store(404, Ordering::SeqCst);
    post(tray, TRAY_MESSAGE, 0, NIN_SELECT as isize);
    until("the box", || visible(main).then_some(()));
    ask();
    ends("The server does not know the model made-up.");
    assert_eq!(helps(), [false, true, false]);
    std::thread::sleep(Duration::from_millis(1500));
    post(control(main, MODELS).unwrap(), BM_CLICK, 0, 0);
    let settings = until("the settings", || {
        find(SETTINGS_CLASS, app.0.id()).filter(|w| visible(*w))
    });
    until("the models", || control(settings, MODEL));
    assert!(control(settings, ENTRY).is_none(), "no key is asked for");
}

/// Memory from the switch to the file and back: nothing is kept before the
/// yes, the user's words are kept after it, and forgetting leaves no file.
/// The demo model stays on this computer.
#[test]
fn memory_is_switched_on_used_and_forgotten() {
    if !real_desktop() {
        return;
    }
    let keys = CredManager::default();
    let sealed_before = keys.names().unwrap().iter().any(|name| name == seal::NAME);
    accepted(&[]);
    let settings = settings::path(&app_data());
    std::fs::write(&settings, r#"{"version": 1, "provider": "fake:demo"}"#).unwrap();
    let kept = || {
        let files = std::fs::read_dir(memory::folder(&app_data()))
            .into_iter()
            .flatten()
            .flatten();
        files
            .map(|f| std::fs::read_to_string(f.path()).unwrap_or_default())
            .collect::<String>()
    };
    let app = App::start_new(&["--tray"]);
    let (tray, main) = (app.window(TRAY_CLASS), app.window(WINDOW_CLASS));
    let theirs = click_target();
    let ask = |text: &str| {
        allow_front(theirs, &app);
        post(tray, TRAY_MESSAGE, 0, NIN_SELECT as isize);
        // SAFETY: a control of the program under test.
        let control = |id: i32| unsafe { GetDlgItem(Some(main), id) };
        let state = || control(STATE).map(says).unwrap_or_default();
        until("the box in front", || {
            pump();
            // SAFETY: no arguments.
            (unsafe { GetForegroundWindow() } == main).then_some(())
        });
        std::thread::sleep(Duration::from_millis(1500));
        let field = control(FIELD).unwrap();
        for unit in text.encode_utf16() {
            post(field, WM_CHAR, unit.into(), 0);
        }
        until("the text", || (says(field) == text).then_some(()));
        enter(main, 0);
        until("the request to start", || {
            pump();
            (!state().contains("Nothing is running")).then_some(())
        });
        let start = Instant::now();
        while state() != "Done. Nothing is running." {
            pump();
            assert!(start.elapsed() < Duration::from_secs(60), "{}", state());
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    ask("remember that I use Firefox");
    assert_eq!(kept(), "", "nothing before the yes");

    let window = settings_window(&app);
    let control = |id: i32| {
        // SAFETY: a control of the program under test.
        until("a control", || unsafe { GetDlgItem(Some(window), id) }.ok())
    };
    // SAFETY: as above.
    let there = |id: i32| unsafe { GetDlgItem(Some(window), id) }.is_ok();
    let page = || {
        post(window, WM_COMMAND, Tab::Memory.id() as usize, 0);
        std::thread::sleep(Duration::from_millis(500));
    };
    let yes = |switch: i32, yes: i32| {
        post(control(switch), BM_CLICK, 0, 0);
        let button = control(yes);
        std::thread::sleep(Duration::from_millis(900));
        post(button, BM_CLICK, 0, 0);
        until("the page again", || there(switch).then_some(()));
    };
    page();
    assert!(!there(ERASE) && !there(SENT), "there is nothing yet");
    yes(MEMORY, MEMORY_YES);
    yes(LEARN, LEARN_YES);
    until("both in the file", || {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&settings).ok()?).ok()?;
        (v["memory"]["use"] == true && v["memory"]["learn"] == true).then_some(())
    });

    ask("remember that I use Edge, not Chrome");
    ask("what is on my screen?");
    ask("what is on my screen?");
    let text = kept();
    assert!(text.contains("I use Edge, not Chrome"), "{text}");
    assert!(!text.contains("Firefox"), "that was before the yes: {text}");

    // On a small screen the box lies over the settings.
    post(main, WM_CLOSE, 0, 0);
    // SAFETY: a window of the program under test.
    until("the box to go", || {
        (!unsafe { IsWindowVisible(main) }.as_bool()).then_some(())
    });
    page();
    assert!(there(SENT), "the last requests took it along");
    // The list: write one, and the agent's hand does nothing here.
    let press = |id: i32| {
        post(control(id), BM_CLICK, 0, 0);
        std::thread::sleep(Duration::from_millis(500));
    };
    press(ENTRIES);
    press(ADD);
    for unit in "I like short answers".encode_utf16() {
        post(control(WORDS), WM_CHAR, unit.into(), 0);
    }
    until("the words", || {
        (says(control(WORDS)) == "I like short answers").then_some(())
    });
    press(WORDS_SAVE);
    until("it in the file", || {
        kept().contains("I like short answers").then_some(())
    });
    topmost(window);
    let mut r = RECT::default();
    // SAFETY: a window of the program under test; a valid out pointer.
    unsafe { GetWindowRect(control(DELETE), &mut r) }.unwrap();
    let middle = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    click(control(DELETE), middle, EXTRA_INFO, &mut || ());
    std::thread::sleep(Duration::from_millis(500));
    assert!(!there(FORGET_ONE), "the agent's click");
    // Each one, with its question.
    let count = || {
        let v: serde_json::Value = serde_json::from_str(&kept()).unwrap();
        v["entries"].as_array().unwrap().len()
    };
    let before = count();
    assert!(before > 1, "{before}");
    press(DELETE);
    assert_eq!(count(), before, "a question first");
    press(KEEP_ONE);
    press(DELETE);
    press(FORGET_ONE);
    until("one fewer", || (count() == before - 1).then_some(()));
    press(BACK);
    post(control(ERASE), BM_CLICK, 0, 0);
    std::thread::sleep(Duration::from_millis(900));
    assert_ne!(kept(), "", "one press forgets nothing");
    post(control(ERASE_SURE), BM_CLICK, 0, 0);
    until("no file", || {
        let mut left = std::fs::read_dir(memory::folder(&app_data())).into_iter().flatten();
        left.next().is_none().then_some(())
    });
    page();
    assert!(!there(ERASE) && !there(SENT));
    drop(app);
    if !sealed_before {
        keys.delete(seal::NAME).unwrap();
    }
}

#[test]
fn the_shortcut_is_registered_or_the_menu_says_it_is_taken() {
    if !real_desktop() {
        return;
    }
    // SAFETY: a shortcut of this thread, given back at once.
    let free = || unsafe {
        let ok = RegisterHotKey(
            None,
            1,
            HOT_KEY_MODIFIERS(DEFAULT_OPEN.modifiers),
            u32::from(DEFAULT_OPEN.vk),
        )
        .is_ok();
        let _ = UnregisterHotKey(None, 1);
        ok
    };
    let before = free();
    println!("{DEFAULT_OPEN} is free on this PC: {before}");
    let app = App::start(&["--tray"]);
    assert!(!free(), "Casper has it, or the app that had it before");
    drop(app);
    assert_eq!(free(), before, "given back at the end");
}
