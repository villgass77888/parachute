//! What the overlay, the ask box and the confirmation rest on, asked of
//! Windows itself before anything is built on it: a window left out of every
//! capture, that clicks pass through and that never takes the focus.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. For about two
//! seconds it shows a magenta block and captures the main display in memory;
//! nothing is saved or sent. Each "is not in the frame" has its opposite next
//! to it: the same window, allowed into the capture, is in the frame.
#![cfg(windows)]

#[path = "common/frame.rs"]
mod frame;

#[path = "common/click.rs"]
mod click;

use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

use freefall_client_core::backend::Backends;
use freefall_client_core::disclosure::{Goes, Speech};
use freefall_client_core::lines::Button;
use freefall_client_core::plan::PlannedEvent;
use freefall_client_core::privacy::{self, CaptureScope};
use freefall_client_core::protocol::Mode;
use freefall_windows::win;
use freefall_windows::winlist::RawWindow;
use freefall_windows_app::ask_box::View;
use freefall_windows_app::memory::{Act, Do, Memories, group};
use freefall_windows_app::pill::Question;
use freefall_windows_app::secrets::{self, Secret, SecretStore};
use freefall_windows_app::settings::Settings;
use freefall_windows_app::settings_page::Tab;
use freefall_windows_app::shell::Event;
use freefall_windows_app::voice::Voice;
use freefall_windows_app::win::mark::{self, MARK_CLASS};
use freefall_windows_app::win::settings_window::{
    self, BACK, CLEAR, CLEAR_SURE, DELETE, DELETE_ALL, DELETE_NOT, DELETE_SURE, ENGINE, ENTRIES, ENTRY, ENTRY_SAVE,
    ERASE, ERASE_NOT, ERASE_SURE, GROUP, Host, KEY_SET, LEARN, LEARN_YES, LEFT_OUT, MEMORY, MEMORY_NO, MEMORY_YES,
    MORE, ONE_APP, OUT_NO, OUT_ROW, OUT_YES, PAGE, PAUSE_ONE, PROVIDER, PROVIDER_ROW, SAVE, VOICE, VOICE_NO, VOICE_YES,
};
use freefall_windows_app::win::window::{self, Spec, Window};
use freefall_windows_app::win::{PILL_CLASS, SETTINGS_CLASS, WINDOW_CLASS, ask_box, pill};
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1CreateDevice, ID2D1DeviceContext};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionDevice2, IDCompositionSurface,
    IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{IsWindowEnabled, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_CLICK, DefWindowProcW, DispatchMessageW, FindWindowExW, GWL_EXSTYLE, GetCursorPos, GetDlgItem,
    GetForegroundWindow, GetWindowDisplayAffinity, GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SW_SHOWMAXIMIZED,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetLayeredWindowAttributes,
    SetWindowDisplayAffinity, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOW_EX_STYLE, WM_CHAR,
    WM_COMMAND, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW, WS_POPUP, WindowFromPoint,
};
use windows::core::{Interface, PCWSTR, w};

/// The magenta block and the fixture under it, in pixels of the main display.
const BLOCK: [i32; 4] = [300, 300, 440, 200];
/// The middle of the fixture's button, see clients/windows/src/bin/fixture.rs.
const BUTTON: POINT = POINT { x: 471, y: 428 };

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

extern "system" fn plain(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: default handling.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Handle messages for a moment, long enough for the screen to change.
fn settle() {
    for _ in 0..25 {
        let mut msg = MSG::default();
        // SAFETY: this thread's own messages.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn register() {
    // SAFETY: a static name; the brush lives as long as the process.
    unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(plain),
            hInstance: window::instance(),
            lpszClassName: w!("ParachuteProbe"),
            hbrBackground: CreateSolidBrush(COLORREF(0x00FF_00FF)),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&class), 0);
    }
}

fn in_captures(w: &Window, yes: bool) {
    let affinity = if yes { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
    // SAFETY: a window of this process.
    unsafe { SetWindowDisplayAffinity(w.hwnd, affinity) }.unwrap();
    settle();
}

/// The overlay as it will be: a layered, click-through, topmost window over
/// the whole display, drawn by DirectComposition.
struct Overlay {
    window: Window,
    device: IDCompositionDevice2,
    surface: IDCompositionSurface,
    _alive: (IDCompositionTarget, IDCompositionVisual2),
}

impl Overlay {
    fn new(display: [f64; 4]) -> Overlay {
        let window = window::create(&Spec {
            class: w!("ParachuteProbe"),
            title: w!("overlay probe"),
            style: WS_POPUP,
            ex_style: WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP,
            rect: display.map(|v| v as i32),
            owner: None,
        })
        .unwrap();
        assert!(window.excluded());
        // SAFETY: COM objects that release themselves; valid out pointers.
        unsafe {
            SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA).unwrap();
            let mut d3d = None;
            // A computer without a graphics card (GitHub's) draws with WARP.
            [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
                .into_iter()
                .find(|kind| {
                    D3D11CreateDevice(
                        None,
                        *kind,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut d3d),
                        None,
                        None,
                    )
                    .is_ok()
                })
                .unwrap();
            let dxgi: IDXGIDevice = d3d.unwrap().cast().unwrap();
            let d2d = D2D1CreateDevice(&dxgi, None).unwrap();
            let desktop: IDCompositionDesktopDevice = DCompositionCreateDevice2(&d2d).unwrap();
            let device: IDCompositionDevice2 = desktop.cast().unwrap();
            let target = desktop.CreateTargetForHwnd(window.hwnd, true).unwrap();
            let visual = device.CreateVisual().unwrap();
            let surface = device
                .CreateSurface(
                    BLOCK[2] as u32,
                    BLOCK[3] as u32,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_ALPHA_MODE_PREMULTIPLIED,
                )
                .unwrap();
            visual.SetContent(&surface).unwrap();
            visual.SetOffsetX2(BLOCK[0] as f32 - display[0] as f32).unwrap();
            visual.SetOffsetY2(BLOCK[1] as f32 - display[1] as f32).unwrap();
            target.SetRoot(&visual).unwrap();
            let overlay = Overlay {
                window,
                device,
                surface,
                _alive: (target, visual),
            };
            overlay.draw();
            overlay
        }
    }

    fn draw(&self) {
        // SAFETY: the surface is drawn on this thread only.
        unsafe {
            let mut at = POINT::default();
            let dc: ID2D1DeviceContext = self.surface.BeginDraw(None, &mut at).unwrap();
            assert_eq!(dc.GetPixelFormat().alphaMode, D2D1_ALPHA_MODE_PREMULTIPLIED);
            dc.Clear(Some(&D2D1_COLOR_F {
                r: 1.0,
                g: 0.0,
                b: 1.0,
                a: 1.0,
            }));
            self.surface.EndDraw().unwrap();
            self.device.Commit().unwrap();
        }
    }

    fn show(&self) {
        // SAFETY: a window of this thread.
        unsafe {
            let _ = ShowWindow(self.window.hwnd, SW_SHOWNOACTIVATE);
        }
        settle();
    }
}

/// How much of the block's place is magenta in a frame of the main display.
fn magenta(b: &mut Backends) -> f64 {
    magenta_in(b, BLOCK)
}

/// The same for the place `at` (left, top, width, height), without a small
/// square around the pointer: frames show the pointer, and it may rest there.
fn magenta_in(b: &mut Backends, at: [i32; 4]) -> f64 {
    // The question and the mark come where the pointer is, on any display.
    let holds = |d: &[f64; 4]| {
        let (x, y) = (f64::from(at[0] + at[2] / 2), f64::from(at[1] + at[3] / 2));
        (d[0]..d[0] + d[2]).contains(&x) && (d[1]..d[1] + d[3]).contains(&y)
    };
    let (n, display) = (1..=8)
        .filter_map(|n| Some((n, b.capture.display_bounds(n)?)))
        .find(|(_, d)| holds(d))
        .expect("the display it is on");
    let plan = privacy::plan_capture(&CaptureScope::FullScreen { display: n }, display, &[]).unwrap();
    // The first frame of a stream may be older than the window.
    let _ = b.capture.grab(n, &plan).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let shot = b.capture.grab(n, &plan).unwrap();
    let (rows, stride) = frame::pixels(&shot);
    let scale = f64::from(shot.width) / display[2];
    let edge = |v: i32, from: f64| ((f64::from(v) - from) * scale) as usize;
    let (left, top) = (display[0], display[1]);
    let mut pointer = POINT::default();
    // SAFETY: a plain out structure.
    unsafe { GetCursorPos(&mut pointer) }.unwrap();
    let near = |v: usize, from: f64, to: i32| (v as f64 / scale + from - f64::from(to)).abs() < 32.0;
    let (mut hits, mut all) = (0, 0);
    // A little inside, away from the block's edges.
    for y in edge(at[1] + 8, top)..edge(at[1] + at[3] - 8, top) {
        for x in edge(at[0] + 8, left)..edge(at[0] + at[2] - 8, left) {
            if near(x, left, pointer.x) && near(y, top, pointer.y) {
                continue;
            }
            let p = &rows[y * stride + x * 3..][..3];
            all += 1;
            hits += usize::from(p[0] > 200 && p[1] < 60 && p[2] > 200);
        }
    }
    hits as f64 / all as f64
}

fn listed(w: &Window) -> (usize, RawWindow) {
    let all = win::probe::raw_windows();
    let at = all.iter().position(|r| r.hwnd == w.hwnd.0 as isize).unwrap();
    (at, all[at].clone())
}

struct Fixture {
    child: Child,
    out: BufReader<std::process::ChildStdout>,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn fixture() -> Fixture {
    let exe = Path::new(env!("CARGO_BIN_EXE_casper-app")).with_file_name("freefall-fixture.exe");
    assert!(exe.is_file(), "build it first: cargo build -p freefall-windows");
    let mut child = Command::new(exe)
        .args(["--topmost", "--at", &format!("{},{}", BLOCK[0], BLOCK[1])])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert!(line.starts_with("ready"), "{line}");
    Fixture { child, out }
}

#[test]
fn the_overlay_is_in_no_frame_and_clicks_pass_through_it() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    let display = screen.capture.display_bounds(1).unwrap();
    let mut under = fixture();
    let target = win::find_target("freefall-fixture").unwrap();
    assert_eq!(target.pid, under.child.id());

    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    let before = front();
    let overlay = Overlay::new(display);
    overlay.show();
    overlay.draw();
    settle();
    assert_eq!(front(), before, "3: showing and drawing takes no focus");

    let (hidden, (_, raw)) = (magenta(&mut screen), listed(&overlay.window));
    in_captures(&overlay.window, true);
    let shown = magenta(&mut screen);
    in_captures(&overlay.window, false);
    let again = magenta(&mut screen);
    println!("1: magenta in the frame: excluded {hidden}, allowed {shown}, excluded again {again}");
    assert!(shown > 0.98, "the overlay really is on screen: {shown}");
    assert_eq!((hidden, again), (0.0, 0.0), "1: in no frame");
    assert!(raw.see_through && raw.excluded_from_capture, "4: {raw:?}");

    // SAFETY: a point and a window that may go away.
    let owner = unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(WindowFromPoint(BUTTON), Some(&mut pid));
        pid
    };
    assert_eq!(owner, target.pid, "2: the window under the overlay is the one found");
    let mut app = runtime.backends(Some(target), true).unwrap();
    let click = [
        PlannedEvent::MouseMove {
            x: f64::from(BUTTON.x),
            y: f64::from(BUTTON.y),
        },
        PlannedEvent::MouseDown { button: Button::Left },
        PlannedEvent::MouseUp { button: Button::Left },
    ];
    app.input.post(&click, Mode::Background, Some(target)).unwrap();
    let mut line = String::new();
    under.out.read_line(&mut line).unwrap();
    assert!(line.starts_with("pressed"), "2: a click under the overlay: {line}");
    drop(under);

    let large = window::create(&Spec {
        class: w!("STATIC"),
        title: w!("maximised probe"),
        style: WS_OVERLAPPEDWINDOW,
        ex_style: WINDOW_EX_STYLE(0),
        rect: [100, 100, 600, 400],
        owner: None,
    })
    .unwrap();
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(large.hwnd, SW_SHOWMAXIMIZED);
    }
    settle();
    assert!(
        listed(&overlay.window).0 < listed(&large).0,
        "5: above a maximised window"
    );
    in_captures(&overlay.window, true);
    let above = magenta(&mut screen);
    println!("5: magenta over a maximised window: {above}");
    assert!(above > 0.98, "5: and seen there: {above}");
}

#[test]
fn an_ordinary_topmost_window_is_in_no_frame_either() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    let own = window::create(&Spec {
        class: w!("ParachuteProbe"),
        title: w!("ask box probe"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        rect: BLOCK,
        owner: None,
    })
    .unwrap();
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(own.hwnd, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(own.hwnd);
    }
    settle();
    let hidden = magenta(&mut screen);
    in_captures(&own, true);
    let shown = magenta(&mut screen);
    println!("magenta in the frame: excluded {hidden}, allowed {shown}");
    assert!(shown > 0.98, "it really is on screen: {shown}");
    assert_eq!(hidden, 0.0);
    in_captures(&own, false);
    assert!(listed(&own).1.excluded_from_capture);
}

/// Whether Windows leaves a window out of every capture.
fn left_out(hwnd: HWND) -> bool {
    let mut affinity = 0;
    // SAFETY: a valid out pointer.
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }.is_ok() && affinity == WDA_EXCLUDEFROMCAPTURE.0
}

/// How much of the magenta around `hwnd` a capture shows: with the window left
/// out of it, allowed in, and left out again. `show` puts it on top.
fn behind_it(screen: &mut Backends, hwnd: HWND, show: &dyn Fn()) -> [f64; 3] {
    show();
    let mut r = RECT::default();
    // SAFETY: a window of this thread; a valid out pointer.
    unsafe { GetWindowRect(hwnd, &mut r) }.unwrap();
    // Around it too, for its shadow; the ask box ends 12 pixels above the taskbar.
    let above = 60.min(r.top);
    let behind = [
        r.left - 60,
        r.top - above,
        r.right - r.left + 60,
        r.bottom - r.top + above,
    ];
    let own = window::create(&Spec {
        class: w!("ParachuteProbe"),
        title: w!("behind it"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        rect: behind,
        owner: None,
    })
    .unwrap();
    in_captures(&own, true);
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(own.hwnd, SW_SHOWNOACTIVATE);
    }
    show();
    settle();
    let hidden = magenta_in(screen, behind);
    // SAFETY: a window of this thread.
    let affinity = |to| unsafe { SetWindowDisplayAffinity(hwnd, to) }.unwrap();
    affinity(WDA_NONE);
    settle();
    let shown = magenta_in(screen, behind);
    affinity(WDA_EXCLUDEFROMCAPTURE);
    settle();
    [hidden, shown, magenta_in(screen, behind)]
}

/// Both with everything in them, over a magenta block.
#[test]
fn the_ask_box_and_the_question_are_in_no_frame() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    let view = View {
        mode: Mode::DryRun,
        meaning: "Nothing is clicked or typed.",
        who: "Everything stays on this computer.".into(),
        state: "Working on your request".into(),
        busy: true,
        answer: "An answer.\n".repeat(30),
        problem: Some("A problem.".into()),
        help: Some(freefall_windows_app::ask_box::Help::Retry),
        hears: None,
        shortcut: String::new(),
        chip: "Working",
        asked: None,
        no_model: false,
        drive: false,
    };
    ask_box::register().unwrap();
    ask_box::create(ask_box::Host {
        view: Box::new(move || view.clone()),
        tell: Box::new(|_| {}),
    })
    .unwrap();
    pill::register().unwrap();
    pill::create(Box::new(|_| {})).unwrap();
    mark::register().unwrap();
    mark::create(Box::new(|_| {})).unwrap();
    assert!(!mark::visible());
    let listening = || {
        assert!(mark::show(true, "Let go to send"), "it is on screen");
        mark::listens();
        mark::level(0.5);
    };
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() };
    let before = front();
    let question = || {
        let question = Question {
            id: "k".into(),
            summary: "press return (send)".into(),
            wait: Duration::from_secs(60),
        };
        assert!(pill::ask(question, true));
        // It has no control a screen reader could read it from.
        let name = title(own_window(PILL_CLASS));
        assert_eq!(name, "Casper asks before it does this: press return (send)");
    };
    for (name, hwnd, show) in [
        (
            "ask box",
            own_window(WINDOW_CLASS),
            &(|| ask_box::show_quietly(true)) as &dyn Fn(),
        ),
        ("question", own_window(PILL_CLASS), &question),
        ("mark", own_window(MARK_CLASS), &listening),
    ] {
        let [hidden, shown, again] = behind_it(&mut screen, hwnd, show);
        println!("magenta where the {name} is: left out {hidden}, allowed {shown}, left out again {again}");
        assert!(shown < 0.7, "it really is on screen: {shown}");
        assert_eq!((hidden, again), (1.0, 1.0), "neither it nor its shadow");
    }
    assert_eq!(front(), before, "they take no keyboard");
    assert!(mark::visible());
    mark::hide();
    assert!(!mark::visible());
    mark::close();
    pill::hide();
    assert_eq!(title(own_window(PILL_CLASS)), "Casper asks");
    ask_box::close();
    pill::close();
}

/// Its button closes the microphone and does nothing else. No microphone is
/// opened here.
#[test]
fn the_mark_has_one_button_and_it_stops_the_listening() {
    if !real_desktop() {
        return;
    }
    let _runtime = win::Runtime::new().unwrap();
    let told = Rc::new(RefCell::new(Vec::new()));
    mark::register().unwrap();
    mark::create(Box::new({
        let told = told.clone();
        move |event| told.borrow_mut().push(event)
    }))
    .unwrap();
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() };
    let before = front();
    assert!(mark::show(false, "Press Done to send"));
    mark::listens();
    settle();
    let press = |x: i32, y: i32| {
        click::click(own_window(MARK_CLASS), POINT { x, y }, 0, &mut settle);
        settle();
    };
    let r = mark::button().unwrap();
    press(r.left - 60, (r.top + r.bottom) / 2);
    assert_eq!(told.borrow().len(), 0, "beside it");
    press((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    assert_eq!(*told.borrow(), [Event::TalkCancelled]);
    assert!(mark::visible(), "it goes after the microphone, not before");
    assert_eq!(front(), before, "it takes no keyboard");
    mark::close();
}

/// What the settings window did to the app.
#[derive(Default)]
struct Told {
    settings: RefCell<Settings>,
    key_field: RefCell<Vec<bool>>,
    keys_changed: Cell<u32>,
    erased: Cell<u32>,
    memory: RefCell<Memories>,
    acts: RefCell<Vec<Act>>,
}

/// The store, shared with the test.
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

/// Open the settings on a store in memory; what they did is told.
fn open_settings(told: &Rc<Told>, keys: &Rc<secrets::Fake>) -> HWND {
    let with = |t: &Rc<Told>| t.clone();
    let (a, b, c, d) = (with(told), with(told), with(told), with(told));
    let (e, f, g) = (with(told), with(told), with(told));
    settings_window::register().unwrap();
    settings_window::open(Host {
        settings: Box::new(move || a.settings.borrow().clone()),
        save: Box::new(move |s| {
            b.settings.replace(s);
            Ok(())
        }),
        keys: Box::new(Shared(keys.clone())),
        keys_changed: Box::new(move || c.keys_changed.set(c.keys_changed.get() + 1)),
        pending: Box::new(|_| Vec::new()),
        busy: Box::new(|| false),
        ask_again: Box::new(|| ()),
        ask: Box::new(|| ()),
        browse: Box::new(|_| Ok(())),
        key_field: Box::new(move |open| d.key_field.borrow_mut().push(open)),
        forget: Box::new(|| Ok(())),
        memory: Box::new(move || Memories {
            there: true,
            ..f.memory.borrow().clone()
        }),
        erase: Box::new(move || {
            e.erased.set(e.erased.get() + 1);
            Ok(())
        }),
        act: Box::new(move |act| {
            g.acts.borrow_mut().push(act);
            Ok(())
        }),
        open_file: Box::new(|| Ok(())),
    })
    .unwrap();
    let hwnd = own_window(SETTINGS_CLASS);
    let flags = SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: a window of this thread.
    unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), 120, 96, 0, 0, flags) }.unwrap();
    raise(hwnd);
    settle();
    hwnd
}

/// Above everything, the magenta block too. While the user is in another
/// program Windows may say yes and do nothing; after a click on a window of
/// ours it does it.
fn raise(hwnd: HWND) {
    let raised = || {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: a window of this thread.
        unsafe {
            SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0
        }
    };
    if raised() {
        return;
    }
    let ours = window::create(&Spec {
        class: w!("ParachuteProbe"),
        title: w!("to click on"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        rect: [4, 4, 24, 24],
        owner: None,
    })
    .unwrap();
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(ours.hwnd, SW_SHOWNOACTIVATE);
    }
    settle();
    click::click(ours.hwnd, POINT { x: 16, y: 16 }, 0, &mut settle);
    assert!(raised(), "it is above the block");
}

fn title(hwnd: HWND) -> String {
    let mut text = [0; 300];
    // SAFETY: a buffer that outlives the call.
    let length = unsafe { GetWindowTextW(hwnd, &mut text) } as usize;
    String::from_utf16_lossy(&text[..length])
}

/// The window of this process: the user's own Casper may be running too.
fn own_window(class: PCWSTR) -> HWND {
    let mut after = None;
    loop {
        // SAFETY: static names and plain out parameters.
        let (hwnd, pid) = unsafe {
            let hwnd = FindWindowExW(None, after, class, None).expect("a window of this test");
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            (hwnd, pid)
        };
        if pid == std::process::id() {
            return hwnd;
        }
        after = Some(hwnd);
    }
}

/// The two questions of the memory, and forgetting it: only a yes that was
/// not a double click counts, and it is for the company that was named.
#[test]
fn the_memory_page_asks_first_and_forgets_only_on_a_second_press() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    let (told, keys) = (Rc::new(Told::default()), Rc::new(secrets::Fake::default()));
    let hwnd = open_settings(&told, &keys);
    // SAFETY: a control of this thread's window.
    let control = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) }.unwrap();
    let double = |id: i32, then: i32| {
        // SAFETY: messages without pointers, to this thread's window.
        unsafe { SendMessageW(control(id), BM_CLICK, None, None) };
        settle();
        // SAFETY: as above.
        unsafe { SendMessageW(control(then), BM_CLICK, None, None) };
        settle();
    };
    let click = |id: i32| {
        // SAFETY: a message without pointers, to this thread's window.
        unsafe { SendMessageW(control(id), BM_CLICK, None, None) };
        settle();
    };
    let wait = || std::thread::sleep(Duration::from_millis(800));
    let to = || told.settings.borrow().memory_to();
    let model = |name: &str| told.settings.borrow_mut().provider = Some(name.into());
    let anthropic = Goes::To("Anthropic".into());

    click(Tab::Memory.id());
    // SAFETY: a control of this thread.
    assert!(
        !unsafe { IsWindowEnabled(control(MEMORY)) }.as_bool(),
        "no model, no memory"
    );
    model("anthropic:claude-haiku-5-5");
    click(Tab::Memory.id());
    double(MEMORY, MEMORY_YES);
    assert_eq!(to(), None, "the end of a double click is no yes");
    click(MEMORY_NO);
    assert_eq!(to(), None);
    click(MEMORY);
    let [hidden, shown, again] = behind_it(&mut screen, hwnd, &|| raise(hwnd));
    println!("magenta where the question is: left out {hidden}, allowed {shown}, left out again {again}");
    assert!(shown < 0.7, "it really is on screen: {shown}");
    assert_eq!((hidden, again), (1.0, 1.0));
    // The model is changed while the question is there: the yes is for the
    // company that it named.
    model("openai:a-model");
    click(MEMORY_YES);
    assert_eq!(told.settings.borrow().memory.agreed, Some(anthropic.clone()));
    assert_eq!(to(), None, "nobody agreed to OpenAI");
    model("anthropic:claude-haiku-5-5");
    assert_eq!(to(), Some(anthropic));

    let learns = || told.settings.borrow().memory.learn;
    double(LEARN, LEARN_YES);
    assert!(!learns());
    wait();
    click(LEARN_YES);
    assert!(learns());
    click(LEARN);
    assert!(!learns(), "off at once");

    // Leave out an app that is not open, but was shared before.
    let mut kept = freefall_client_core::memory::Memory::default();
    kept.worked("made-up.exe", "f2", "change it", 0).unwrap();
    told.memory.borrow_mut().entries = kept.entries().to_vec();
    told.settings.borrow_mut().private_app = Some("made-up.exe".into());
    // SAFETY: a window of this thread, or none.
    let there = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) }.is_ok();
    let text = |hwnd: HWND| {
        let mut name = [0; 200];
        // SAFETY: a control of this thread and a valid buffer.
        let n = unsafe { GetWindowTextW(hwnd, &mut name) };
        String::from_utf16_lossy(&name[..n as usize])
    };
    let find = || {
        click(LEFT_OUT);
        loop {
            let mine = |id: &i32| there(*id) && text(control(*id)).contains("made-up.exe");
            if let Some(id) = (OUT_ROW..OUT_ROW + 200).find(mine) {
                return id;
            }
            click(MORE);
        }
    };
    let out = || told.settings.borrow().memory.left_out("MADE-UP");
    let row = find();
    double(row, OUT_NO);
    assert!(!out() && there(row), "a question first");
    click(row);
    click(OUT_YES);
    assert!(out());
    assert_eq!(*told.acts.borrow(), [Act::ForgetApp("made-up.exe".into())]);
    // Back again without a question: nothing is lost by it.
    told.memory.borrow_mut().entries.clear();
    click(row);
    assert!(!out() && there(row));
    click(row);
    assert!(out(), "nothing to delete, nothing to ask");
    assert_eq!(told.acts.borrow().len(), 1);
    click(BACK);

    // One thing is paused instead of deleted, and one group is forgotten.
    let e = kept.entries()[0].clone();
    told.memory.borrow_mut().entries = vec![e.clone()];
    told.acts.borrow_mut().clear();
    click(ENTRIES);
    assert!(!there(CLEAR), "not all of them, from here");
    click(DELETE);
    click(PAUSE_ONE);
    let (id, seen, what) = (e.id, e.text.clone(), Do::Pause);
    assert_eq!(told.acts.take(), [Act::On { id, seen, what }]);
    let shortcuts = GROUP + 1 + group(e.class) as i32;
    click(shortcuts);
    double(CLEAR, CLEAR_SURE);
    assert_eq!(told.acts.take(), [], "the end of a double click");
    click(shortcuts);
    assert!(!there(CLEAR_SURE), "anything else takes the question back");
    click(CLEAR);
    wait();
    click(CLEAR_SURE);
    assert_eq!(told.acts.take(), [Act::ForgetThese(vec![(e.id, e.text)])]);
    click(BACK);

    double(ERASE, ERASE_SURE);
    assert_eq!(told.erased.get(), 0, "the end of a double click");
    click(ERASE_NOT);
    click(ERASE);
    wait();
    click(ERASE_SURE);
    assert_eq!(told.erased.get(), 1);

    click(MEMORY);
    assert_eq!(
        (to(), told.settings.borrow().memory.agreed.clone()),
        (None, None),
        "off at once"
    );
    settings_window::close();
}

/// The question comes before the microphone, and only a yes that was not a
/// double click counts. Nothing here opens the microphone.
#[test]
fn the_voice_page_asks_first_and_is_in_no_frame() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    let (told, keys) = (Rc::new(Told::default()), Rc::new(secrets::Fake::default()));
    let made_up = |word: &str| Secret::new([word, "made", "up"].join("-")).unwrap();
    let hwnd = open_settings(&told, &keys);
    settings_window::show(Tab::Voice);
    settle();
    // SAFETY: a control of this thread's window.
    let control = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) }.unwrap();
    // SAFETY: a control of this thread.
    let can = |id: i32| unsafe { IsWindowEnabled(control(id)) }.as_bool();
    let click = |id: i32| {
        // SAFETY: a message without pointers, to this thread's window.
        unsafe { SendMessageW(control(id), BM_CLICK, None, None) };
        settle();
    };
    let voice = || told.settings.borrow().voice.clone();
    assert!(!can(VOICE), "no key, no voice");

    keys.save("OPENAI_API_KEY", &made_up("one")).unwrap();
    settings_window::show(Tab::Voice);
    settle();
    assert!(can(VOICE));
    click(VOICE);
    assert_eq!(voice(), Voice::default(), "a question, not a yes");
    // SAFETY: a message without pointers, to this thread's window.
    unsafe { SendMessageW(control(VOICE_YES), BM_CLICK, None, None) };
    click(VOICE_NO);
    assert_eq!(voice(), Voice::default());

    click(VOICE);
    std::thread::sleep(Duration::from_millis(800));
    click(VOICE_YES);
    let agreed = Speech::To("OpenAI".into());
    assert!(voice().on);
    assert_eq!(told.settings.borrow().speech(), Some(agreed.clone()));

    // Another company is a new question; no keeps the old one.
    let pick = |n: i32| {
        click(ENGINE + n);
    };
    keys.save("GEMINI_API_KEY", &made_up("two")).unwrap();
    pick(1);
    click(VOICE_NO);
    assert_eq!(told.settings.borrow().speech(), Some(agreed));
    pick(1);
    let [hidden, shown, again] = behind_it(&mut screen, hwnd, &|| raise(hwnd));
    println!("magenta where the question is: left out {hidden}, allowed {shown}, left out again {again}");
    assert!(shown < 0.7, "it really is on screen: {shown}");
    assert_eq!((hidden, again), (1.0, 1.0));
    click(VOICE_YES);
    assert_eq!(told.settings.borrow().speech(), Some(Speech::To("Google".into())));

    click(VOICE);
    assert_eq!((voice().on, voice().agreed), (false, None), "off at once");
    settings_window::close();
}

/// The settings window itself, over a magenta block, with a store in memory.
/// The key is made up here; nothing reaches Credential Manager.
#[test]
fn the_settings_and_a_key_being_typed_are_in_no_frame() {
    if !real_desktop() {
        return;
    }
    let runtime = win::Runtime::new().unwrap();
    register();
    let mut screen = runtime.backends(None, false).unwrap();
    // Larger than the settings window, so that its shadow falls inside too,
    // and within the smallest display it runs on: GitHub's is 1024 x 768.
    let behind = [40, 16, 920, 720];
    let own = window::create(&Spec {
        class: w!("ParachuteProbe"),
        title: w!("behind the settings"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        rect: behind,
        owner: None,
    })
    .unwrap();
    in_captures(&own, true);
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(own.hwnd, SW_SHOWNOACTIVATE);
    }
    settle();

    let (told, keys) = (Rc::new(Told::default()), Rc::new(secrets::Fake::default()));
    let hwnd = open_settings(&told, &keys);
    assert!(left_out(hwnd));
    // SAFETY: a control of this thread's window.
    let control = |id: i32| unsafe { GetDlgItem(Some(hwnd), id) }.unwrap();
    let press = |id: i32| {
        // SAFETY: messages without pointers, to this thread's windows.
        unsafe {
            SendMessageW(
                hwnd,
                WM_COMMAND,
                Some(WPARAM(id as usize)),
                Some(LPARAM(control(id).0 as isize)),
            )
        };
        settle();
    };

    // The list of providers takes the place of the page, in the same window.
    press(PROVIDER);
    let list = magenta_in(&mut screen, behind);
    println!("the list of providers: {list}");
    assert_eq!(list, 1.0);

    // Pick OpenAI: the place for its key opens on the same page.
    let made_up = ["made", "up", "value"].join("-");
    let typed = || {
        for unit in made_up.encode_utf16() {
            // SAFETY: a message without pointers.
            unsafe { SendMessageW(control(ENTRY), WM_CHAR, Some(WPARAM(unit.into())), None) };
        }
        settle();
    };
    press(PROVIDER_ROW + 1);
    assert_eq!(*told.key_field.borrow(), [true]);
    typed();
    assert_eq!(magenta_in(&mut screen, behind), 1.0, "a key on the Models page");
    // It closes by itself when another window takes the focus.
    assert_eq!(*told.key_field.borrow(), [true], "the key field is still open");
    press(SAVE);
    assert_eq!(told.settings.borrow().provider.as_deref(), Some("openai:gpt-6-luna"));
    assert_eq!(told.key_field.take(), [true, false]);
    assert_eq!(told.keys_changed.replace(0), 1);
    assert_eq!(keys.names().unwrap(), ["OPENAI_API_KEY"]);
    keys.delete("OPENAI_API_KEY").unwrap();

    // The Keys page, and a key typed into the field of its second row.
    press(PAGE + 1);
    press(KEY_SET + 1);
    assert_eq!(*told.key_field.borrow(), [true]);
    typed();
    // SAFETY: a control of this thread.
    assert_eq!(unsafe { GetWindowTextLengthW(control(ENTRY)) }, made_up.len() as i32);
    let hidden = magenta_in(&mut screen, behind);
    // The opposite, so that the frame is known to be of this place.
    // SAFETY: a window of this thread.
    let affinity = |to| unsafe { SetWindowDisplayAffinity(hwnd, to) }.unwrap();
    affinity(WDA_NONE);
    settle();
    let shown = magenta_in(&mut screen, behind);
    affinity(WDA_EXCLUDEFROMCAPTURE);
    settle();
    let again = magenta_in(&mut screen, behind);
    println!("magenta where the keys page is: left out {hidden}, allowed {shown}, left out again {again}");
    assert!(shown < 0.6, "it really is on screen: {shown}");
    assert_eq!((hidden, again), (1.0, 1.0), "neither the window nor what is typed");

    press(ENTRY_SAVE);
    assert_eq!(*told.key_field.borrow(), [true, false]);
    assert_eq!(told.keys_changed.get(), 1);
    assert!(keys.read("OPENAI_API_KEY").unwrap() == Some(Secret::new(made_up).unwrap()));
    assert_eq!(keys.names().unwrap(), ["OPENAI_API_KEY"]);

    // Delete all asks once more; Keep them keeps them.
    press(DELETE_ALL);
    assert_eq!(keys.names().unwrap().len(), 1);
    press(DELETE_NOT);
    press(DELETE_ALL);
    // What a double click ends with is not a second press.
    press(DELETE_SURE);
    assert!(!keys.names().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(800));
    press(DELETE_SURE);
    assert_eq!(keys.names().unwrap().len(), 0);

    // Another page closes the field, whatever is in it.
    press(KEY_SET);
    press(PAGE + 2);
    assert_eq!(*told.key_field.borrow(), [true, false, true, false]);
    // The keyboard arriving at the other round button does not choose it.
    let before = told.settings.borrow().clone();
    // SAFETY: a control of this thread.
    unsafe {
        let _ = SetFocus(Some(control(ONE_APP)));
    }
    settle();
    assert_eq!(*told.settings.borrow(), before);
    settings_window::close();
}
