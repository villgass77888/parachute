//! The overlay: a window over each monitor that shows what
//! [`crate::overlay`] says. Clicks pass through it, it never takes the focus,
//! and Windows leaves it out of every capture; without that it is not shown.
//!
//! It has a thread of its own, so that a drawing keeps moving while a session
//! waits, and a session never waits for the screen. The windows are made for
//! the first drawing and go ten seconds after the last one.

use std::cell::Cell;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Once, OnceLock};
use std::time::{Duration, Instant};

use freefall_client_core::backend::{Overlay, Pointed};
use freefall_client_core::draw::board::{Item, Rect};
use freefall_client_core::draw::place::{Font, Screen, TextMeasure};
use freefall_client_core::privacy::TargetBinding;
use freefall_windows::win::{capture, probe};
use windows::Win32::Foundation::{COLORREF, CloseHandle, E_POINTER, HANDLE, HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateDevice, ID2D1Bitmap1, ID2D1Brush, ID2D1Device, ID2D1DeviceContext,
    ID2D1Factory, ID2D1PathGeometry, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_METRICS, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
    IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DispatchMessageW, FindWindowW, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA, MSG, MWMO_INPUTAVAILABLE,
    MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, QS_ALLINPUT, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, SystemParametersInfoW, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, HSTRING, Interface, PCWSTR, w};

use super::window::{self, Spec, Window};
use super::{PILL_CLASS, paint};
use crate::overlay::{Ink, Layer, Next, Order, Paint};
use crate::theme::{Palette, Tokens};

pub const OVERLAY_CLASS: PCWSTR = w!("ParachuteOverlay");

/// The windows go this long after the last drawing.
const REST: Duration = Duration::from_secs(10);
/// Between two pictures of something that moves.
const FRAME: Duration = Duration::from_millis(8);

/// Wakes the overlay thread.
struct Bell(HANDLE);

// SAFETY: an event object may be used from any thread.
unsafe impl Send for Bell {}
// SAFETY: as above.
unsafe impl Sync for Bell {}

impl Bell {
    fn new() -> Result<Bell, String> {
        // SAFETY: no name and no security attributes; closed in Drop.
        unsafe { CreateEventW(None, false, false, None) }
            .map(Bell)
            .map_err(|e| format!("overlay: {e}"))
    }

    fn ring(&self) {
        // SAFETY: a live event.
        unsafe {
            let _ = SetEvent(self.0);
        }
    }
}

impl Drop for Bell {
    fn drop(&mut self) {
        // SAFETY: made in `new`, closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The session's end of the overlay. Dropping it takes everything away.
pub struct ScreenOverlay {
    /// None only while it drops.
    orders: Option<Sender<Order>>,
    bell: Arc<Bell>,
    words: Words,
    /// Why nothing can be shown.
    broken: Arc<OnceLock<String>>,
}

impl ScreenOverlay {
    /// `log` hears why the overlay stopped working, if it does.
    pub fn start(log: impl Fn(&str) + Send + 'static) -> Result<ScreenOverlay, String> {
        static CLASS: Once = Once::new();
        let mut registered = Ok(());
        CLASS.call_once(|| registered = window::register(OVERLAY_CLASS, Some(overlay_proc)));
        registered?;
        let words = Words::new().map_err(|e| format!("overlay: fonts: {e}"))?;
        let bell = Arc::new(Bell::new()?);
        let broken = Arc::new(OnceLock::new());
        let (orders, inbox) = channel();
        let (its_bell, its_broken) = (bell.clone(), broken.clone());
        std::thread::Builder::new()
            .name("overlay".into())
            .spawn(move || {
                if let Err(why) = run(&inbox, &its_bell) {
                    log(&why);
                    let _ = its_broken.set(why);
                }
            })
            .map_err(|e| format!("overlay: {e}"))?;
        Ok(ScreenOverlay {
            orders: Some(orders),
            bell,
            words,
            broken,
        })
    }

    fn send(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // The thread is gone only when it is broken: then nothing shows.
            let _ = orders.send(order);
            self.bell.ring();
        }
    }

    /// Why it can not show anything, once that is so.
    pub fn problem(&self) -> Option<&str> {
        self.broken.get().map(String::as_str)
    }
}

impl Drop for ScreenOverlay {
    fn drop(&mut self) {
        self.orders = None;
        self.bell.ring();
    }
}

impl Overlay for ScreenOverlay {
    fn screens(&self) -> Vec<Screen> {
        capture::screens()
    }

    fn words(&self) -> &dyn TextMeasure {
        &self.words
    }

    fn show(&mut self, item: &Item) {
        self.send(Order::Show(Box::new(item.clone())));
    }

    fn point(&mut self, pointed: Pointed) {
        self.send(Order::Point(pointed));
    }

    fn unpoint(&mut self) {
        self.send(Order::Unpoint);
    }

    fn remove(&mut self, keys: &[u64]) {
        if !keys.is_empty() {
            self.send(Order::Remove(keys.to_vec()));
        }
    }

    fn clear(&mut self) {
        self.send(Order::Clear);
    }

    /// The corners and the middle are what is asked about.
    fn over_target(&self, target: TargetBinding, [x, y, w, h]: Rect) -> bool {
        // The last pixel inside, not the first one outside.
        let (right, bottom) = (x + (w - 1.0).max(0.0), y + (h - 1.0).max(0.0));
        let places = [
            (x, y),
            (right, y),
            (x, bottom),
            (right, bottom),
            (x + w / 2.0, y + h / 2.0),
        ];
        self.problem().is_none() && probe::shows(target, &places)
    }
}

/// Sets and measures text; each thread has its own.
struct Words {
    factory: IDWriteFactory,
    label: IDWriteTextFormat,
    text: IDWriteTextFormat,
    card: IDWriteTextFormat,
}

impl Words {
    fn new() -> windows::core::Result<Words> {
        // SAFETY: strings that outlive the calls; the objects release themselves.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let family = HSTRING::from(&Tokens::get().font);
            let format = |weight, size: f32| {
                factory.CreateTextFormat(
                    &family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!(""),
                )
            };
            Ok(Words {
                label: format(DWRITE_FONT_WEIGHT_SEMI_BOLD, 12.5)?,
                text: format(DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0)?,
                card: format(DWRITE_FONT_WEIGHT_NORMAL, 12.5)?,
                factory,
            })
        }
    }

    /// `text` in a box of this size, in points.
    fn layout(&self, text: &str, font: Font, width: f64, height: f64) -> windows::core::Result<IDWriteTextLayout> {
        let format = match font {
            Font::Label => &self.label,
            Font::Text => &self.text,
            Font::Card => &self.card,
        };
        let units: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: the text is copied.
        unsafe {
            self.factory
                .CreateTextLayout(&units, format, width as f32, height as f32)
        }
    }
}

impl TextMeasure for Words {
    fn measure(&self, text: &str, font: Font, width: f64) -> (f64, f64) {
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: a valid out pointer.
        let measured = self
            .layout(text, font, width, 4000.0)
            .and_then(|l| unsafe { l.GetMetrics(&mut m) });
        match measured {
            // Whole points, so that the same words wrap the same when drawn.
            Ok(()) => (f64::from(m.width).ceil(), f64::from(m.height).ceil()),
            // Too big for anywhere: it is refused.
            Err(_) => (width, 4000.0),
        }
    }
}

thread_local! {
    /// The monitors or the user's colours may have changed.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
}

extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            let _ = CHANGED.try_with(|c| c.set(true));
            LRESULT(0)
        }
        // Only this program takes it away.
        WM_CLOSE => LRESULT(0),
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Until the session's end is dropped. An error: nothing can be shown.
fn run(inbox: &Receiver<Order>, bell: &Bell) -> Result<(), String> {
    let mut layer = Layer::default();
    let mut easel: Option<Easel> = None;
    let mut last_used = Instant::now();
    // What is on the screen may differ from `layer`.
    let mut stale = false;
    loop {
        let mut raise = false;
        loop {
            match inbox.try_recv() {
                Ok(order) => {
                    raise |= matches!(order, Order::Show(_) | Order::Point(_));
                    layer.on(order);
                    stale = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        handle_messages();
        if CHANGED.take()
            && let Some(e) = &mut easel
        {
            e.taste = Taste::now();
            stale = true;
            if e.screens != capture::screens() {
                // The places are about the old monitors. The session notices
                // it too and tells the brain.
                layer = Layer::default();
                easel = None;
            }
        }
        let now = Instant::now();
        stale |= layer.expire(now);
        let next = layer.next(now);
        if layer.is_empty() {
            if let Some(e) = &mut easel {
                if stale {
                    e.empty();
                    last_used = now;
                }
                if now >= last_used + REST {
                    easel = None;
                }
            }
            stale = false;
            let rest = easel
                .as_ref()
                .map(|_| (last_used + REST).saturating_duration_since(now));
            wait(bell, rest);
            continue;
        }
        if stale || next == Next::Now {
            if let Err(first) = show(&mut easel, &layer, now, raise) {
                // The graphics driver may have started again: once more, new.
                easel = None;
                show(&mut easel, &layer, now, true).map_err(|e| format!("overlay: {e} (before that: {first})"))?;
            }
            // The last picture of a movement comes after its end.
            stale = next == Next::Now;
        }
        wait(
            bell,
            match next {
                Next::Now => Some(FRAME),
                Next::At(at) => Some(at.saturating_duration_since(now)),
                Next::Never => None,
            },
        );
    }
}

fn show(easel: &mut Option<Easel>, layer: &Layer, now: Instant, raise: bool) -> Result<(), String> {
    let easel = match easel {
        Some(e) => e,
        None => easel.insert(Easel::new()?),
    };
    easel.paint(layer, now, raise)
}

/// Until the bell, a message for a window or the end of `time`.
fn wait(bell: &Bell, time: Option<Duration>) {
    let ms = time.map_or(INFINITE, |t| t.as_micros().div_ceil(1000).min(60_000) as u32);
    // SAFETY: a live event.
    unsafe {
        MsgWaitForMultipleObjectsEx(Some(&[bell.0]), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
    }
}

fn handle_messages() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own messages.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

/// How the user wants windows to look.
struct Taste {
    palette: Palette,
    /// Less motion.
    still: bool,
}

impl Taste {
    fn now() -> Taste {
        let mut moves = BOOL(1);
        // SAFETY: a valid out pointer; a failure leaves it on.
        unsafe {
            let _ = SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                Some((&raw mut moves).cast()),
                Default::default(),
            );
        }
        Taste {
            palette: paint::palette(),
            still: !moves.as_bool(),
        }
    }
}

/// The windows and what draws in them.
struct Easel {
    sheets: Vec<Sheet>,
    screens: Vec<Screen>,
    taste: Taste,
    words: Words,
}

/// The overlay's window on one monitor. The window goes last.
struct Sheet {
    chain: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    round: ID2D1StrokeStyle,
    dashed: ID2D1StrokeStyle,
    _shown: (IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2),
    window: Window,
    bounds: Rect,
    visible: bool,
}

impl Easel {
    fn new() -> Result<Easel, String> {
        let screens = capture::screens();
        let (dxgi, device) = devices().map_err(|e| format!("graphics: {e}"))?;
        let sheets = screens.iter().map(|s| Sheet::new(&dxgi, &device, s.bounds));
        Ok(Easel {
            sheets: sheets.collect::<Result<_, _>>()?,
            screens,
            taste: Taste::now(),
            words: Words::new().map_err(|e| format!("fonts: {e}"))?,
        })
    }

    fn paint(&mut self, layer: &Layer, now: Instant, raise: bool) -> Result<(), String> {
        let inks = layer.inks(now, self.taste.still, &self.words, &self.taste.palette);
        for sheet in &mut self.sheets {
            let used = layer.touches(sheet.bounds);
            if used {
                sheet.paint(&inks, &self.words).map_err(|e| format!("drawing: {e}"))?;
                if raise || !sheet.visible {
                    sheet.show();
                }
            } else {
                sheet.empty();
            }
        }
        Ok(())
    }

    fn empty(&mut self) {
        for sheet in &mut self.sheets {
            sheet.empty();
        }
    }
}

fn devices() -> windows::core::Result<(IDXGIDevice, ID2D1Device)> {
    let made = |kind| {
        let mut d3d = None;
        // SAFETY: a valid out pointer; the object releases itself.
        unsafe {
            D3D11CreateDevice(
                None,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
        }
        d3d.ok_or_else(|| windows::core::Error::from(E_POINTER))?
            .cast::<IDXGIDevice>()
    };
    // Without a graphics card Windows draws with the processor (WARP).
    let dxgi = made(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| made(D3D_DRIVER_TYPE_WARP))?;
    // SAFETY: a live device.
    let device = unsafe { D2D1CreateDevice(&dxgi, None) }?;
    Ok((dxgi, device))
}

impl Sheet {
    fn new(dxgi: &IDXGIDevice, device: &ID2D1Device, bounds: Rect) -> Result<Sheet, String> {
        let window = window::create(&Spec {
            class: OVERLAY_CLASS,
            title: w!("Parachute drawings"),
            style: WS_POPUP,
            ex_style: WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP,
            rect: bounds.map(|v| v as i32),
        })?;
        if !window.excluded() {
            return Err("Windows would show the drawings in captures, so there are none".into());
        }
        Sheet::on(window, dxgi, device, bounds).map_err(|e| format!("graphics: {e}"))
    }

    fn on(window: Window, dxgi: &IDXGIDevice, device: &ID2D1Device, bounds: Rect) -> windows::core::Result<Sheet> {
        // SAFETY: COM objects that release themselves, structures that outlive
        // the calls, and a window of this thread.
        unsafe {
            SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            let factory: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: bounds[2] as u32,
                Height: bounds[3] as u32,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForComposition(dxgi, &desc, None)?;
            let dc = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let surface: IDXGISurface = chain.GetBuffer(0)?;
            let target: ID2D1Bitmap1 = dc.CreateBitmapFromDxgiSurface(
                &surface,
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    // One unit is one pixel on every monitor.
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    ..Default::default()
                }),
            )?;
            debug_assert_eq!(
                target.GetPixelSize(),
                D2D_SIZE_U {
                    width: desc.Width,
                    height: desc.Height
                }
            );
            dc.SetTarget(&target);
            // Colour fringes need to know what is behind the letters.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let shapes: ID2D1Factory = device.GetFactory()?;
            let stroke = |dashes: Option<&[f32]>| {
                let style = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: if dashes.is_some() {
                        D2D1_DASH_STYLE_CUSTOM
                    } else {
                        D2D1_DASH_STYLE_SOLID
                    },
                    dashOffset: 0.0,
                };
                shapes.CreateStrokeStyle(&style, dashes)
            };
            let comp: IDCompositionDesktopDevice = DCompositionCreateDevice2(dxgi)?;
            let on = comp.CreateTargetForHwnd(window.hwnd, true)?;
            let visual = comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            on.SetRoot(&visual)?;
            comp.Commit()?;
            Ok(Sheet {
                round: stroke(None)?,
                // In widths of the line.
                dashed: stroke(Some(&[2.0, 3.0]))?,
                chain,
                dc,
                _shown: (comp, on, visual),
                window,
                bounds,
                visible: false,
            })
        }
    }

    /// Above everything, but never over Parachute's own question: what is drawn
    /// must not change how that reads.
    fn show(&mut self) {
        // SAFETY: windows of this program; a stale handle fails harmlessly.
        unsafe {
            let question = FindWindowW(PILL_CLASS, None)
                .ok()
                .filter(|h| probe::pid_of(*h) == std::process::id() && IsWindowVisible(*h).as_bool());
            let _ = SetWindowPos(
                self.window.hwnd,
                Some(question.unwrap_or(HWND_TOPMOST)),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
        self.visible = true;
    }

    /// Nothing on it, and hidden: a window that is not there costs nothing.
    fn empty(&mut self) {
        if std::mem::take(&mut self.visible) {
            self.window.hide();
            // Else the old picture shows for a moment the next time.
            let _ = self.frame(|_| Ok(()));
        }
    }

    fn frame(&self, draw: impl FnOnce(&Sheet) -> windows::core::Result<()>) -> windows::core::Result<()> {
        // SAFETY: the context and the swap chain are used on this thread only.
        unsafe {
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let drawn = draw(self);
            self.dc.EndDraw(None, None)?;
            drawn?;
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    fn paint(&self, inks: &[Ink], words: &Words) -> windows::core::Result<()> {
        self.frame(|s| inks.iter().try_for_each(|ink| s.ink(ink, words)))
    }

    fn brush(&self, [r, g, b, a]: Paint) -> windows::core::Result<ID2D1Brush> {
        // SAFETY: a structure that outlives the call.
        unsafe { self.dc.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a }, None) }?.cast()
    }

    /// Where a place on the screen is on this window.
    fn here(&self, (x, y): (f64, f64)) -> (f32, f32) {
        ((x - self.bounds[0]) as f32, (y - self.bounds[1]) as f32)
    }

    fn rect(&self, [x, y, w, h]: Rect) -> D2D_RECT_F {
        let (left, top) = self.here((x, y));
        let (right, bottom) = self.here((x + w, y + h));
        D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        }
    }

    fn path(&self, points: &[(f64, f64)]) -> windows::core::Result<ID2D1PathGeometry> {
        // An ellipse has the point type that the calls below want.
        let points: Vec<D2D1_ELLIPSE> = points
            .iter()
            .map(|p| {
                let mut e = D2D1_ELLIPSE::default();
                (e.point.X, e.point.Y) = self.here(*p);
                e
            })
            .collect();
        // SAFETY: a geometry of this thread, open until `Close`.
        unsafe {
            let shapes: ID2D1Factory = self.dc.GetFactory()?;
            let path = shapes.CreatePathGeometry()?;
            let pen = path.Open()?;
            if let Some((first, rest)) = points.split_first() {
                pen.BeginFigure(first.point, D2D1_FIGURE_BEGIN_FILLED);
                for p in rest {
                    pen.AddLine(p.point);
                }
                // A point alone is a dot.
                if rest.is_empty() {
                    pen.AddLine(first.point);
                }
                pen.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            pen.Close()?;
            Ok(path)
        }
    }

    fn ink(&self, ink: &Ink, words: &Words) -> windows::core::Result<()> {
        // SAFETY: between BeginDraw and EndDraw, with objects of this thread.
        unsafe {
            match ink {
                Ink::Line {
                    points,
                    width,
                    paint,
                    dashed,
                } => {
                    let style = if *dashed { &self.dashed } else { &self.round };
                    self.dc
                        .DrawGeometry(&self.path(points)?, &self.brush(*paint)?, *width as f32, style);
                }
                Ink::Fill { points, paint } => {
                    self.dc.FillGeometry(&self.path(points)?, &self.brush(*paint)?, None);
                }
                Ink::Plate { area, radius, paint } => {
                    let plate = D2D1_ROUNDED_RECT {
                        rect: self.rect(*area),
                        radiusX: *radius as f32,
                        radiusY: *radius as f32,
                    };
                    self.dc.FillRoundedRectangle(&plate, &self.brush(*paint)?);
                }
                Ink::Words {
                    text,
                    font,
                    area,
                    scale,
                    paint,
                    edge,
                } => {
                    let layout = words.layout(text, *font, area[2] / scale, area[3] / scale)?;
                    // Points become pixels here, so the lines break as measured.
                    let mut to_pixels = Default::default();
                    self.dc.GetTransform(&mut to_pixels);
                    let before = to_pixels;
                    let (x, y) = self.here((area[0], area[1]));
                    let s = *scale as f32;
                    (to_pixels.M11, to_pixels.M22) = (s, s);
                    (to_pixels.M31, to_pixels.M32) = (x, y);
                    self.dc.SetTransform(&to_pixels);
                    let write = |dx: f32, dy: f32, brush: &ID2D1Brush| {
                        let mut at = D2D1_ELLIPSE::default().point;
                        (at.X, at.Y) = (dx, dy);
                        self.dc.DrawTextLayout(at, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    };
                    if let Some(edge) = edge {
                        let brush = self.brush(*edge)?;
                        for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                            write(dx, dy, &brush);
                        }
                    }
                    write(0.0, 0.0, &self.brush(*paint)?);
                    self.dc.SetTransform(&before);
                }
            }
        }
        Ok(())
    }
}
