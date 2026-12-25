//! What the glass look rests on, asked of Windows before anything is built on
//! it (docs/windows-ui-design.md, section 12, UI 1): real controls over a
//! picture that DirectComposition draws, buttons nobody sees that still work,
//! and a window of light around a card that clicks pass through.
//!
//! Needs `FREEFALL_WINDOWS_E2E=1` and one process per test. Each test shows
//! small coloured windows for a few seconds, clicks only on them, and looks at
//! their place in a frame held in memory; nothing is saved or sent.
#![cfg(windows)]

#[path = "common/click.rs"]
mod click;
#[path = "common/frame.rs"]
mod frame;

use std::cell::RefCell;
use std::time::Duration;

use freefall_client_core::backend::Backends;
use freefall_client_core::privacy::{self, CaptureScope};
use freefall_windows::win;
use freefall_windows_app::win::window::{self, Spec, Window};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Compositor;
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D1_PIXEL_FORMAT;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1CreateDevice,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, GetDC, HDC, InvalidateRect, ReleaseDC, SetBkColor, SetTextColor, TextOutW,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, UIA_ButtonControlTypeId};
use windows::Win32::UI::Controls::EM_GETFIRSTVISIBLELINE;
use windows::Win32::UI::Controls::EM_LINESCROLL;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_TAB};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    BN_CLICKED, CreateWindowExW, DefWindowProcW, DispatchMessageW, EN_CHANGE, ES_AUTOHSCROLL, ES_MULTILINE,
    ES_READONLY, GW_HWNDNEXT, GWLP_HWNDPARENT, GetCursorPos, GetForegroundWindow, GetSystemMenu, GetWindow,
    GetWindowTextW, HWND_TOPMOST, IsDialogMessageW, LWA_ALPHA, MA_NOACTIVATE, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW,
    SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_CTLCOLORSTATIC, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WindowFromPoint,
};
use windows::core::{HSTRING, Interface, PCWSTR, w};

/// Left, top, width, height in pixels of the main display.
const CARD: [i32; 4] = [300, 260, 440, 260];
/// In the card.
const FIELD: [i32; 4] = [20, 20, 300, 40];
const AREA: [i32; 4] = [20, 80, 300, 60];
const BUTTON: [i32; 4] = [20, 170, 160, 60];
const AROUND: i32 = 72;

type Colour = [u8; 3];
const FILL: Colour = [0, 160, 80];
const WELL: Colour = [0, 0, 200];
const INK: Colour = [255, 255, 255];
const HINT: Colour = [255, 0, 0];
const MAGENTA: Colour = [255, 0, 255];

thread_local! {
    /// The buttons pressed, and the windows clicked on.
    static PRESSED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static CLICKED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

fn real_desktop() -> bool {
    std::env::var("FREEFALL_WINDOWS_E2E").as_deref() == Ok("1")
}

fn rgb(c: Colour) -> COLORREF {
    COLORREF(u32::from(c[0]) | u32::from(c[1]) << 8 | u32::from(c[2]) << 16)
}

extern "system" fn probe(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if (wparam.0 >> 16) as u32 == BN_CLICKED => {
            PRESSED.with_borrow_mut(|p| p.push((wparam.0 & 0xFFFF) as i32));
            LRESULT(0)
        }
        // A control repaints only where its own letters are: the rest of a
        // hint would stay.
        WM_COMMAND if (wparam.0 >> 16) as u32 == EN_CHANGE => {
            // SAFETY: the control that says so, of this thread.
            let _ = unsafe { InvalidateRect(Some(HWND(lparam.0 as *mut _)), None, true) };
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            CLICKED.with_borrow_mut(|c| c.push(hwnd.0 as isize));
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: the control's own surface; the brush lives with the test.
            unsafe {
                SetTextColor(dc, rgb(INK));
                SetBkColor(dc, rgb(WELL));
                LRESULT(CreateSolidBrush(rgb(WELL)).0 as isize)
            }
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Draws a hint over an empty field, as the ask field will.
extern "system" fn hinted(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: the control's own handling, then its own surface.
    unsafe {
        let answer = DefSubclassProc(hwnd, msg, wparam, lparam);
        if msg == WM_PAINT && text(hwnd).is_empty() {
            let dc = GetDC(Some(hwnd));
            // On a ground of its own: thin red letters do not last in a frame.
            SetTextColor(dc, rgb(INK));
            SetBkColor(dc, rgb(HINT));
            let _ = TextOutW(dc, 4, 8, w!("Type what you want").as_wide());
            ReleaseDC(Some(hwnd), dc);
        }
        answer
    }
}

fn text(hwnd: HWND) -> String {
    let mut buffer = [0; 200];
    // SAFETY: a control of this thread and a buffer with its size.
    let n = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..n as usize])
}

fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// Handle messages for a moment, long enough for the screen to change.
fn settle() {
    for _ in 0..25 {
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn start() -> win::Runtime {
    let runtime = win::Runtime::new().unwrap();
    for (name, colour) in [(w!("GlassProbe"), FILL), (w!("GlassBehind"), MAGENTA)] {
        // SAFETY: static names; the brushes live as long as the process.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(probe),
                hInstance: window::instance(),
                lpszClassName: name,
                hbrBackground: CreateSolidBrush(rgb(colour)),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&class), 0);
        }
    }
    runtime
}

fn in_captures(hwnd: HWND, yes: bool) {
    let affinity = if yes { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
    // SAFETY: a window of this process.
    unsafe { SetWindowDisplayAffinity(hwnd, affinity) }.unwrap();
}

/// How much of a place on the main display has that colour, away from the
/// pointer.
fn share(b: &mut Backends, at: [i32; 4], colour: Colour) -> f64 {
    let display = b.capture.display_bounds(1).unwrap();
    let plan = privacy::plan_capture(&CaptureScope::FullScreen { display: 1 }, display, &[]).unwrap();
    // The first frame of a stream may be older than the window.
    let _ = b.capture.grab(1, &plan).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let shot = b.capture.grab(1, &plan).unwrap();
    let (rows, stride) = frame::pixels(&shot);
    let scale = f64::from(shot.width) / display[2];
    let edge = |v: i32| (f64::from(v) * scale) as usize;
    let mut pointer = POINT::default();
    // SAFETY: a plain out structure.
    unsafe { GetCursorPos(&mut pointer) }.unwrap();
    let near = |v: usize, to: i32| (v as f64 / scale - f64::from(to)).abs() < 32.0;
    let (mut hits, mut all) = (0, 0);
    // A little inside: the frame is compressed, and edges run into each other.
    for y in edge(at[1] + 3)..edge(at[1] + at[3] - 3) {
        for x in edge(at[0] + 3)..edge(at[0] + at[2] - 3) {
            if near(x, pointer.x) && near(y, pointer.y) {
                continue;
            }
            let p = &rows[y * stride + x * 3..][..3];
            all += 1;
            let close = |have: u8, want: u8| have.abs_diff(want) < 60;
            hits += usize::from(close(p[2], colour[0]) && close(p[1], colour[1]) && close(p[0], colour[2]));
        }
    }
    f64::from(hits as u32) / f64::from(all.max(1) as u32)
}

/// Where a part of the card is on the display.
fn part(of: [i32; 4]) -> [i32; 4] {
    [CARD[0] + of[0], CARD[1] + of[1], of[2], of[3]]
}

/// A window with no surface of its own: DirectComposition shows the pictures
/// of a swap chain in it, under its child windows.
struct Glass {
    window: Window,
    _shown: (IDXGISwapChain1, IDCompositionTarget, IDCompositionVisual2),
}

impl Glass {
    /// `hole`: a part that stays see-through, in the window.
    fn new(rect: [i32; 4], ex_style: WINDOW_EX_STYLE, colour: Colour, hole: Option<[i32; 4]>, warp: bool) -> Glass {
        let window = window::create(&Spec {
            class: w!("GlassProbe"),
            title: w!("glass probe"),
            style: WS_POPUP | WS_SYSMENU | WS_CLIPCHILDREN,
            ex_style: ex_style | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
            rect,
            owner: None,
        })
        .unwrap();
        assert!(window.excluded());
        // SAFETY: COM objects that release themselves; valid out pointers.
        let shown = unsafe {
            if ex_style.contains(WS_EX_LAYERED) {
                SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA).unwrap();
            }
            let mut d3d = None;
            // A computer without a graphics card (GitHub's) draws with WARP.
            let kinds = [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP];
            kinds[usize::from(warp)..]
                .iter()
                .find(|kind| {
                    D3D11CreateDevice(
                        None,
                        **kind,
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
                .expect("a device to draw with");
            let dxgi: IDXGIDevice = d3d.unwrap().cast().unwrap();
            let factory: IDXGIFactory2 = dxgi.GetAdapter().unwrap().GetParent().unwrap();
            let chain = factory
                .CreateSwapChainForComposition(
                    &dxgi,
                    &DXGI_SWAP_CHAIN_DESC1 {
                        Width: rect[2] as u32,
                        Height: rect[3] as u32,
                        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                        BufferCount: 2,
                        Scaling: DXGI_SCALING_STRETCH,
                        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                        AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                        ..Default::default()
                    },
                    None,
                )
                .unwrap();
            let d2d = D2D1CreateDevice(&dxgi, None).unwrap();
            let dc = d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).unwrap();
            let back: IDXGISurface = chain.GetBuffer(0).unwrap();
            let bitmap = dc
                .CreateBitmapFromDxgiSurface(
                    &back,
                    Some(&D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                        },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        ..Default::default()
                    }),
                )
                .unwrap();
            dc.SetTarget(&bitmap);
            dc.BeginDraw();
            let [r, g, b] = colour.map(|v| f32::from(v) / 255.0);
            dc.Clear(Some(&D2D1_COLOR_F { r, g, b, a: 1.0 }));
            if let Some(h) = hole {
                let rect = D2D_RECT_F {
                    left: h[0] as f32,
                    top: h[1] as f32,
                    right: (h[0] + h[2]) as f32,
                    bottom: (h[1] + h[3]) as f32,
                };
                dc.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
                dc.Clear(None);
                dc.PopAxisAlignedClip();
            }
            dc.EndDraw(None, None).unwrap();
            chain.Present(1, DXGI_PRESENT(0)).ok().unwrap();

            let desktop: IDCompositionDesktopDevice = DCompositionCreateDevice2(&d2d).unwrap();
            // False: under the window's own children.
            let target = desktop.CreateTargetForHwnd(window.hwnd, false).unwrap();
            let visual = desktop.CreateVisual().unwrap();
            visual.SetContent(&chain).unwrap();
            target.SetRoot(&visual).unwrap();
            desktop.Commit().unwrap();
            (chain, target, visual)
        };
        Glass { window, _shown: shown }
    }

    fn show(&self) {
        show(self.window.hwnd);
    }

    /// `seen`: over the picture; otherwise the picture is over it. Without
    /// `WS_EX_TRANSPARENT` it would leave a black hole there.
    fn child(&self, class: PCWSTR, name: PCWSTR, seen: bool, style: i32, id: isize, at: [i32; 4]) -> HWND {
        let ex = if seen { WS_EX_LAYERED } else { WS_EX_TRANSPARENT };
        let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style as u32);
        // SAFETY: system classes; the child goes with its window.
        unsafe {
            let hwnd = CreateWindowExW(
                ex,
                class,
                name,
                style,
                at[0],
                at[1],
                at[2],
                at[3],
                Some(self.window.hwnd),
                Some(windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _)),
                Some(window::instance()),
                None,
            )
            .unwrap();
            if seen {
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).unwrap();
            }
            hwnd
        }
    }
}

/// On top of the others, without the keyboard.
fn show(hwnd: HWND) {
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags).unwrap();
    }
    settle();
}

fn magenta_block(rect: [i32; 4]) -> Window {
    let block = window::create(&Spec {
        class: w!("GlassBehind"),
        title: w!("behind the glass"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
        rect,
        owner: None,
    })
    .unwrap();
    in_captures(block.hwnd, true);
    show(block.hwnd);
    block
}

/// `hwnd` is above `other` on the screen.
fn above(hwnd: HWND, other: HWND) -> bool {
    let mut next = hwnd;
    // SAFETY: windows of this thread, and whatever lies between them.
    while let Ok(below) = unsafe { GetWindow(next, GW_HWNDNEXT) } {
        if below == other {
            return true;
        }
        next = below;
    }
    false
}

/// P1: a real field over the picture is seen, takes text, shows a hint while
/// it is empty, and scrolls without a scroll bar.
fn a_field_over_the_picture(warp: bool) {
    let runtime = start();
    let mut screen = runtime.backends(None, false).unwrap();
    let glass = Glass::new(CARD, WINDOW_EX_STYLE(0), FILL, None, warp);
    let field = glass.child(w!("EDIT"), w!("MMMMMMMM"), true, ES_AUTOHSCROLL, 1, FIELD);
    let area = glass.child(w!("EDIT"), w!(""), true, ES_MULTILINE | ES_READONLY, 2, AREA);
    // SAFETY: controls of this thread; strings that outlive the calls.
    unsafe {
        assert!(SetWindowSubclass(field, Some(hinted), 1, 0).as_bool());
        SetWindowTextW(area, &HSTRING::from("a line\r\n".repeat(20))).unwrap();
    }
    in_captures(glass.window.hwnd, true);
    glass.show();
    let mut seen = |colour| share(&mut screen, part(FIELD), colour);
    let (well, ink, hint) = (seen(WELL), seen(INK), seen(HINT));
    println!("P1 field: well {well:.2}, text {ink:.3}, hint {hint:.3}");
    assert!(
        well > 0.5 && ink > 0.005 && hint == 0.0,
        "the field and its text are seen"
    );

    // SAFETY: a control of this thread.
    unsafe { SetWindowTextW(field, w!("")) }.unwrap();
    settle();
    let hint = seen(HINT);
    // SAFETY: a message without pointers.
    unsafe { SendMessageW(field, WM_CHAR, Some(WPARAM(usize::from(b'x'))), None) };
    settle();
    let after = seen(HINT);
    println!("P1 hint: empty {hint:.3}, after one letter {after:.3}");
    assert_eq!(text(field), "x");
    assert!(hint > 0.005 && after == 0.0, "the hint is there only while it is empty");

    // SAFETY: messages without pointers.
    let first = || unsafe { SendMessageW(area, EM_GETFIRSTVISIBLELINE, None, None) }.0;
    let before = first();
    // SAFETY: as above.
    unsafe { SendMessageW(area, EM_LINESCROLL, None, Some(LPARAM(5))) };
    assert_eq!((before, first()), (0, 5), "it scrolls without a bar");

    // The picture itself, where nothing lies over it.
    let fill = share(&mut screen, part([340, 20, 80, 220]), FILL);
    println!("P1 picture: {fill:.2}");
    assert!(fill > 0.98);
}

#[test]
fn a_field_shows_over_the_picture() {
    if real_desktop() {
        a_field_over_the_picture(false);
    }
}

/// P5: the same without a graphics card.
#[test]
fn a_field_shows_over_a_picture_drawn_in_software() {
    if real_desktop() {
        a_field_over_the_picture(true);
    }
}

/// P2: a real button under the picture is not seen, and everything about it
/// still works.
#[test]
fn a_button_nobody_sees_is_a_button() {
    if real_desktop() {
        a_button_under_the_picture(false);
    }
}

/// P5: the same without a graphics card.
#[test]
fn a_button_nobody_sees_under_a_picture_drawn_in_software() {
    if real_desktop() {
        a_button_under_the_picture(true);
    }
}

fn a_button_under_the_picture(warp: bool) {
    let runtime = start();
    let mut screen = runtime.backends(None, false).unwrap();
    let glass = Glass::new(CARD, WINDOW_EX_STYLE(0), FILL, None, warp);
    let field = glass.child(w!("EDIT"), w!(""), true, ES_AUTOHSCROLL, 1, FIELD);
    let button = glass.child(w!("BUTTON"), w!("Send"), false, 0, 7, BUTTON);
    in_captures(glass.window.hwnd, true);
    glass.show();
    let fill = share(&mut screen, part(BUTTON), FILL);
    println!("P2 the picture where the button is: {fill:.2}");
    assert!(fill > 0.98, "the button does not draw itself");

    let at = part(BUTTON);
    let middle = POINT {
        x: at[0] + at[2] / 2,
        y: at[1] + at[3] / 2,
    };
    click::click(button, middle, 0, &mut pump);
    assert_eq!(PRESSED.take(), [7], "a real click presses it");
    let after = share(&mut screen, part(BUTTON), FILL);
    assert!(after > 0.98, "nor when it was pressed: {after:.2}");

    // SAFETY: controls of this thread; a message made here.
    unsafe {
        let _ = SetFocus(Some(field));
        let tab = MSG {
            hwnd: field,
            message: WM_KEYDOWN,
            wParam: WPARAM(VK_TAB.0.into()),
            ..Default::default()
        };
        assert!(IsDialogMessageW(glass.window.hwnd, &tab).as_bool());
        assert_eq!(GetFocus(), button, "Tab goes to it");
        assert!(
            !GetSystemMenu(glass.window.hwnd, false).is_invalid(),
            "Alt+Space has a menu"
        );
    }

    // A screen reader asks from another program, so from another thread here.
    let asked = button.0 as isize;
    let reader = std::thread::spawn(move || {
        let _runtime = win::Runtime::new().unwrap();
        // SAFETY: COM is ready on this thread; the window lives until the join.
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let e = uia.ElementFromHandle(HWND(asked as *mut _)).unwrap();
            let name = e.CurrentName().unwrap().to_string();
            let kind = e.CurrentControlType().unwrap();
            (name, kind, e.CurrentIsOffscreen().unwrap().as_bool())
        }
    });
    while !reader.is_finished() {
        pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let said = reader.join().unwrap();
    println!("P2 a screen reader hears {said:?}");
    assert_eq!(said, ("Send".to_string(), UIA_ButtonControlTypeId, false));
}

/// P3 and P4: a window of light around the card stays right above it, lets
/// every click through, and none of it is in a capture.
#[test]
fn the_light_around_a_card_takes_nothing_and_is_in_no_frame() {
    if !real_desktop() {
        return;
    }
    let runtime = start();
    let mut screen = runtime.backends(None, false).unwrap();
    // SAFETY: no arguments.
    let front = || unsafe { GetForegroundWindow() }.0 as isize;
    let before = front();
    let around = [
        CARD[0] - AROUND,
        CARD[1] - AROUND,
        CARD[2] + 2 * AROUND,
        CARD[3] + 2 * AROUND,
    ];
    let behind = magenta_block(around);
    let card = Glass::new(CARD, WINDOW_EX_STYLE(0), FILL, None, false);
    let _field = card.child(w!("EDIT"), w!("MMMM"), true, ES_AUTOHSCROLL, 1, FIELD);
    let hole = Some([AROUND, AROUND, CARD[2], CARD[3]]);
    let light = Glass::new(around, WS_EX_LAYERED | WS_EX_TRANSPARENT, INK, hole, false);
    // SAFETY: windows of this thread; the card becomes the owner.
    unsafe { SetWindowLongPtrW(light.window.hwnd, GWLP_HWNDPARENT, card.window.hwnd.0 as isize) };
    light.show();
    card.show();
    let order = above(light.window.hwnd, card.window.hwnd);
    println!("P3 above its card after the card was raised: {order}");
    assert!(order);

    // P4: all of it is on the screen, and nothing of it in a frame.
    let hidden = share(&mut screen, around, MAGENTA);
    in_captures(light.window.hwnd, true);
    in_captures(card.window.hwnd, true);
    settle();
    let margin = [around[0], around[1], around[2], AROUND];
    let (lit, fill) = (
        share(&mut screen, margin, INK),
        share(&mut screen, part([340, 20, 80, 220]), FILL),
    );
    in_captures(light.window.hwnd, false);
    in_captures(card.window.hwnd, false);
    settle();
    let again = share(&mut screen, around, MAGENTA);
    println!("P4 left out {hidden}, light {lit:.2}, card {fill:.2}, left out again {again}");
    assert!(lit > 0.98 && fill > 0.98, "they really are on the screen");
    assert_eq!((hidden, again), (1.0, 1.0), "in no frame");

    // A click on the light goes to what is under it.
    let on_light = POINT {
        x: around[0] + 20,
        y: around[1] + 30,
    };
    // SAFETY: a point.
    assert_eq!(unsafe { WindowFromPoint(on_light) }, behind.hwnd);
    click::click(behind.hwnd, on_light, 0, &mut pump);
    assert_eq!(CLICKED.take(), [behind.hwnd.0 as isize], "P3 the click went through");

    let third = magenta_block([CARD[0] + 40, CARD[1] - 40, 100, 100]);
    assert!(above(third.hwnd, light.window.hwnd), "P3 another window goes over both");
    assert_eq!(front(), before, "nothing took the keyboard");
}

/// P6: whether Windows can put a blurred picture of what is behind under a
/// card that is never the active window. Only reported: nothing rests on it.
#[test]
fn what_is_behind_a_card_that_is_never_active() {
    if !real_desktop() {
        return;
    }
    let runtime = start();
    let mut screen = runtime.backends(None, false).unwrap();
    let _behind = magenta_block([CARD[0] - 60, CARD[1] - 60, CARD[2] + 120, CARD[3] + 120]);
    let card = window::create(&Spec {
        class: w!("GlassProbe"),
        title: w!("backdrop probe"),
        style: WS_POPUP,
        ex_style: WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP,
        rect: CARD,
        owner: None,
    })
    .unwrap();
    // SAFETY: a queue and objects of this thread that release themselves.
    let made = unsafe {
        let queue: windows::core::Result<DispatcherQueueController> =
            CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            });
        (|| {
            let queue = queue?;
            let on = windows::core::BOOL(1);
            let size = size_of_val(&on) as u32;
            DwmSetWindowAttribute(
                card.hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                std::ptr::from_ref(&on).cast(),
                size,
            )?;
            let compositor = Compositor::new()?;
            let desktop: ICompositorDesktopInterop = compositor.cast()?;
            let target = desktop.CreateDesktopWindowTarget(card.hwnd, false)?;
            let sprite = compositor.CreateSpriteVisual()?;
            let mut size = sprite.Size()?;
            (size.X, size.Y) = (CARD[2] as f32, CARD[3] as f32);
            sprite.SetSize(size)?;
            sprite.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
            target.SetRoot(&sprite)?;
            windows::core::Result::Ok((queue, target, sprite))
        })()
    };
    if let Err(why) = &made {
        println!("P6 Windows does not make it: {why}");
        return;
    }
    in_captures(card.hwnd, true);
    show(card.hwnd);
    let whole = share(&mut screen, CARD, MAGENTA);
    println!("P6 what is behind shows through in {whole:.2} of the card");
}
