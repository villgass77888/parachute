//! Paints the glass look (docs/windows-ui-design.md, section 8): a frosted
//! card behind a window's own controls, and the light around it. What is
//! painted is decided in [`crate::glass`] and [`crate::theme`].
//!
//! All measures here are at 96 DPI; Direct2D turns them into pixels.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, E_POINTER, HANDLE, HMODULE, HWND, WAIT_OBJECT_0};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BORDER_MODE_SOFT, D2D1_COLOR_F,
    D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, CLSID_D2D1Opacity, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_BRUSH_PROPERTIES1,
    D2D1_BITMAP_OPTIONS, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_BUFFER_PRECISION_8BPC_UNORM,
    D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED, D2D1_COLOR_SPACE_SRGB, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_EXTEND_MODE_WRAP, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_OPACITY_PROP_OPACITY,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_PROPERTY_TYPE_ENUM, D2D1_PROPERTY_TYPE_FLOAT,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateDevice,
    ID2D1Bitmap1, ID2D1Brush, ID2D1Device, ID2D1DeviceContext, ID2D1GradientStopCollection1,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, IDXGISwapChain2,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, LWA_ALPHA, SM_REMOTESESSION, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, SystemParametersInfoW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, Interface, Owned, PCWSTR, w};

use super::aurora::Pass as AuroraPass;
use super::paint;
use super::wave::Pass;
use super::window::{self, Spec, Window};
use crate::aurora;
use crate::glass::{self, AROUND, Device, Facts, GRAIN, Glow, Light, Look, Pool, Shadow};
use crate::settings;
use crate::theme::{Glass, Paint, Rgb, SystemColors, Theme};

pub const HALO_CLASS: PCWSTR = w!("ParachuteLight");

/// The light window is so much larger than its card on each side: the light's
/// own box, and room for it to fade out.
pub const REACH: i32 = AROUND + 80;
/// The seed of the noise. Any one will do, but always the same.
const SEED: u32 = 0x5EED;

type Done = windows::core::Result<()>;

/// What everything is drawn with.
#[derive(Clone)]
pub struct Devices {
    pub dxgi: IDXGIDevice,
    pub d2d: ID2D1Device,
    pub kind: Device,
    /// Made when it is first asked for; inside is None when it cannot be.
    wave: Rc<OnceCell<Option<Pass>>>,
    aurora: Rc<OnceCell<Option<AuroraPass>>>,
}

thread_local! {
    /// One for all windows: each takes a good part of the memory.
    static SHARED: RefCell<Option<Devices>> = const { RefCell::new(None) };
}

impl Devices {
    /// Those of all windows of this thread.
    pub fn shared() -> windows::core::Result<Devices> {
        if let Some(there) = SHARED.with_borrow(Clone::clone) {
            return Ok(there);
        }
        let new = Devices::new()?;
        SHARED.set(Some(new.clone()));
        Ok(new)
    }

    /// The app is leaving. Left to the end of the thread, they would go while
    /// Windows takes the program apart, and the exit would be an error.
    pub fn leave() {
        SHARED.take();
    }

    /// These do not work any more. Another window may have found out before.
    pub fn after(&self) -> windows::core::Result<Devices> {
        let same = |there: &Option<Devices>| there.as_ref().is_some_and(|d| d.dxgi == self.dxgi);
        if SHARED.with_borrow(same) {
            SHARED.take();
        }
        Devices::shared()
    }

    /// With the graphics card, or with the processor where there is none.
    pub fn new() -> windows::core::Result<Devices> {
        Devices::of(Device::Hardware).or_else(|_| Devices::of(Device::Software))
    }

    pub fn of(kind: Device) -> windows::core::Result<Devices> {
        let driver = match kind {
            Device::Hardware => D3D_DRIVER_TYPE_HARDWARE,
            Device::Software => D3D_DRIVER_TYPE_WARP,
            Device::None => return Err(E_POINTER.into()),
        };
        let mut d3d = None;
        // SAFETY: a valid out pointer; the objects release themselves.
        unsafe {
            D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let dxgi: IDXGIDevice = d3d.ok_or(E_POINTER)?.cast()?;
            Ok(Devices {
                d2d: D2D1CreateDevice(&dxgi, None)?,
                dxgi,
                kind,
                wave: Rc::default(),
                aurora: Rc::default(),
            })
        }
    }

    /// What the wave is painted with, if this device can.
    pub fn wave(&self) -> Option<&Pass> {
        let made = || Pass::new(&self.dxgi).map_err(|e| eprintln!("no wave: {e}")).ok();
        self.wave.get_or_init(made).as_ref()
    }

    /// The same for the aurora on a card.
    pub fn aurora(&self) -> Option<&AuroraPass> {
        let made = || {
            AuroraPass::new(&self.dxgi)
                .map_err(|e| eprintln!("no aurora: {e}"))
                .ok()
        };
        self.aurora.get_or_init(made).as_ref()
    }

    /// To draw with, not on anything yet.
    pub fn context(&self) -> windows::core::Result<ID2D1DeviceContext> {
        // SAFETY: a live device.
        unsafe {
            let dc = self.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            // Colour fringes need to know what is behind the letters.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(dc)
        }
    }
}

fn dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    // SAFETY: an out pointer with its size.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    };
    read.is_ok().then_some(value)
}

const PERSONAL: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// Windows shows its apps light. So it is when it does not say.
pub fn windows_is_light() -> bool {
    dword(PERSONAL, w!("AppsUseLightTheme")) != Some(0)
}

/// Windows shows things that move.
pub fn moves() -> bool {
    let mut moves = BOOL(1);
    // SAFETY: a valid out pointer; a failure leaves it on.
    unsafe {
        let out = Some((&raw mut moves).cast());
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, out, Default::default());
    }
    moves.as_bool()
}

/// What decides the look, now.
pub fn facts(device: Device) -> Facts {
    let mut power = SYSTEM_POWER_STATUS::default();
    // SAFETY: a valid out pointer; a failure leaves it at "not saving".
    let remote = unsafe {
        let _ = GetSystemPowerStatus(&mut power);
        GetSystemMetrics(SM_REMOTESESSION) != 0
    };
    Facts {
        high_contrast: paint::high_contrast().is_some(),
        device,
        remote,
        battery_saver: power.SystemStatusFlag == 1,
        transparency: dword(PERSONAL, w!("EnableTransparency")) != Some(0),
        animations: moves(),
        build: super::build().unwrap_or(0),
        live_built: false,
    }
}

pub(super) fn properties(options: D2D1_BITMAP_OPTIONS, dpi: f32) -> D2D1_BITMAP_PROPERTIES1 {
    D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        bitmapOptions: options,
        ..Default::default()
    }
}

/// The picture of a window that has none of its own
/// (`WS_EX_NOREDIRECTIONBITMAP`), under its controls.
pub struct Surface {
    chain: IDXGISwapChain1,
    dc: ID2D1DeviceContext,
    shown: (IDCompositionDesktopDevice, IDCompositionVisual2),
    /// What it is shown on; the one over another has none of its own.
    _on: Option<IDCompositionTarget>,
    size: (u32, u32),
    dpi: u32,
    /// What is drawn now goes on the chain's next picture.
    aimed: Cell<bool>,
    /// Windows' own: signalled once for each picture that it has taken.
    taken: Owned<HANDLE>,
    /// It has been waited for already.
    free: Cell<bool>,
    /// When the last picture was given to Windows.
    given: Cell<Instant>,
}

/// A window is there after so many seconds.
const APPEARS: f64 = 0.12;
/// The light around a window comes and goes with what is live in so many.
const CHANGES: f64 = 0.30;
/// So much less of it there is at the end of each breath out.
const BREATH_DEPTH: f32 = 0.15;

/// Windows takes none while the screen is off; then nobody waits for it.
const TAKES: Duration = Duration::from_millis(100);

const WAITS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

impl Surface {
    /// `size` in pixels.
    pub fn new(devices: &Devices, hwnd: HWND, size: (i32, i32), dpi: u32) -> windows::core::Result<Surface> {
        // SAFETY: COM objects that release themselves, and a window of this
        // thread.
        let (comp, on, visual) = unsafe {
            let comp: IDCompositionDesktopDevice = DCompositionCreateDevice2(&devices.dxgi)?;
            // False: under the window's own controls.
            let on = comp.CreateTargetForHwnd(hwnd, false)?;
            let visual = comp.CreateVisual()?;
            on.SetRoot(&visual)?;
            (comp, on, visual)
        };
        Surface::shown_by(devices, (comp, visual), Some(on), size, dpi)
    }

    /// A second picture over this one, in the same window. It gets lighter and
    /// darker with this one, and on its own.
    pub fn over(&self, devices: &Devices) -> windows::core::Result<Surface> {
        let (comp, under) = &self.shown;
        // SAFETY: live objects of this thread.
        let visual = unsafe {
            let visual = comp.CreateVisual()?;
            under.AddVisual(&visual, true, None)?;
            visual
        };
        let size = (self.size.0 as i32, self.size.1 as i32);
        Surface::shown_by(devices, (comp.clone(), visual), None, size, self.dpi)
    }

    fn shown_by(
        devices: &Devices,
        (comp, visual): (IDCompositionDesktopDevice, IDCompositionVisual2),
        on: Option<IDCompositionTarget>,
        size: (i32, i32),
        dpi: u32,
    ) -> windows::core::Result<Surface> {
        let size = (size.0.max(1) as u32, size.1.max(1) as u32);
        // SAFETY: COM objects that release themselves, and structures that
        // outlive the calls.
        unsafe {
            let factory: IDXGIFactory2 = devices.dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: WAITS.0 as u32,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForComposition(&devices.dxgi, &desc, None)?;
            let waits: IDXGISwapChain2 = chain.cast()?;
            waits.SetMaximumFrameLatency(1)?;
            let taken = Owned::new(waits.GetFrameLatencyWaitableObject());
            visual.SetContent(&chain)?;
            comp.Commit()?;
            let surface = Surface {
                chain,
                dc: devices.context()?,
                shown: (comp, visual),
                _on: on,
                size,
                dpi,
                aimed: Cell::new(false),
                taken,
                free: Cell::new(false),
                given: Cell::new(Instant::now()),
            };
            surface.aim()?;
            Ok(surface)
        }
    }

    /// The next picture can be given to Windows without waiting. What moves by
    /// itself asks this first: else the window waits for the screen in each
    /// frame, and hears nothing meanwhile.
    pub fn free(&self) -> bool {
        self.wait(0);
        self.free.get()
    }

    fn wait(&self, ms: u32) {
        if !self.free.get() {
            // SAFETY: our own handle.
            let taken = unsafe { WaitForSingleObject(*self.taken, ms) } == WAIT_OBJECT_0;
            self.free.set(taken || self.given.get().elapsed() >= TAKES);
        }
    }

    /// Give Windows the picture that was drawn.
    fn give(&self) -> Done {
        self.wait(TAKES.as_millis() as u32);
        self.free.set(false);
        self.given.set(Instant::now());
        // SAFETY: the swap chain is used on this thread only.
        unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() }
    }

    /// Draw on the chain's next picture.
    fn aim(&self) -> Done {
        let dpi = self.dpi as f32;
        // SAFETY: structures that outlive the calls.
        unsafe {
            let next: IDXGISurface = self.chain.GetBuffer(0)?;
            let options = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let target = self
                .dc
                .CreateBitmapFromDxgiSurface(&next, Some(&properties(options, dpi)))?;
            self.dc.SetTarget(&target);
            self.dc.SetDpi(dpi, dpi);
        }
        self.aimed.set(true);
        Ok(())
    }

    /// The window has another size or is on another screen. What was drawn is
    /// gone: draw again.
    pub fn resize(&mut self, size: (i32, i32), dpi: u32) -> Done {
        let size = (size.0.max(1) as u32, size.1.max(1) as u32);
        if (size, dpi) == (self.size, self.dpi) {
            return Ok(());
        }
        // SAFETY: nothing else holds the chain's pictures.
        unsafe {
            self.dc.SetTarget(None);
            self.chain
                .ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, WAITS)?;
        }
        (self.size, self.dpi) = (size, dpi);
        self.aim()
    }

    /// From nothing to all of it in a moment. Without it, all of it is there
    /// at once.
    pub fn appear(&self) {
        self.glide(0.0, 1.0, APPEARS, false);
    }

    /// How much of it is seen goes from `from` to `to` in so many seconds, and
    /// with `breathes` on from there, for as long as nothing else is asked for.
    /// Windows does all of it: no frame is painted.
    fn glide(&self, from: f32, to: f32, time: f64, breathes: bool) {
        let (part, way_to_go) = (1.0 / time as f32, to - from);
        let (comp, visual) = &self.shown;
        // SAFETY: live objects of this thread.
        let _ = unsafe {
            (|| -> Done {
                let (way, effect) = (comp.CreateAnimation()?, comp.CreateEffectGroup()?);
                // Fast at first: 1 - (1 - t)^3.
                let [a, b, c] = [3.0 * part, -3.0 * part * part, part * part * part].map(|v| v * way_to_go);
                way.AddCubic(0.0, from, a, b, c)?;
                if breathes {
                    // From its highest place, where the way there ends.
                    let half = BREATH_DEPTH / 2.0;
                    way.AddSinusoidal(time, 1.0 - half, half, 1.0 / aurora::BREATH, 90.0)?;
                } else {
                    way.End(time, to)?;
                }
                effect.SetOpacity(&way)?;
                visual.SetEffect(&effect)?;
                comp.Commit()
            })()
        };
    }

    /// To draw something else with, before [`Surface::wave_frame`].
    pub fn dc(&self) -> &ID2D1DeviceContext {
        &self.dc
    }

    /// Show a picture that `draw` makes with Direct3D.
    pub fn wave_frame(&self, draw: impl FnOnce(&ID3D11Texture2D) -> Done) -> Done {
        self.aimed.set(false);
        // SAFETY: as in `frame`. Direct2D holds no picture of the chain while
        // Direct3D draws on it.
        unsafe {
            self.dc.SetTarget(None);
            draw(&self.chain.GetBuffer(0)?)?;
        }
        self.give()
    }

    /// In pixels.
    pub fn pixels(&self) -> (u32, u32) {
        self.size
    }

    /// Width and height at 96 DPI.
    pub fn size(&self) -> (f32, f32) {
        let part = |v: u32| v as f32 * 96.0 / self.dpi as f32;
        (part(self.size.0), part(self.size.1))
    }

    /// Draw all of it anew and show it.
    pub fn frame(&self, draw: impl FnOnce(&ID2D1DeviceContext) -> Done) -> Done {
        self.frame_under(draw, None::<fn(&ID3D11Texture2D) -> Done>)
    }

    /// The same, and `over` lays something on the finished picture with
    /// Direct3D before Windows gets it.
    pub fn frame_under(
        &self,
        draw: impl FnOnce(&ID2D1DeviceContext) -> Done,
        over: Option<impl FnOnce(&ID3D11Texture2D) -> Done>,
    ) -> Done {
        if !self.aimed.get() {
            self.aim()?;
        }
        // SAFETY: the context and the swap chain are used on this thread only.
        unsafe {
            self.dc.BeginDraw();
            self.dc.Clear(None);
            let drawn = draw(&self.dc);
            self.dc.EndDraw(None, None)?;
            drawn?;
            if let Some(over) = over {
                // As in `wave_frame`.
                self.aimed.set(false);
                self.dc.SetTarget(None);
                over(&self.chain.GetBuffer(0)?)?;
            }
        }
        self.give()
    }
}

fn color(p: Paint) -> D2D1_COLOR_F {
    let part = |v: u8| f32::from(v) / 255.0;
    D2D1_COLOR_F {
        r: part(p.rgb.0),
        g: part(p.rgb.1),
        b: part(p.rgb.2),
        a: f32::from(p.alpha) / 1000.0,
    }
}

fn solid(rgb: Rgb) -> Paint {
    Paint { rgb, alpha: 1000 }
}

fn faded(p: Paint) -> Paint {
    Paint { alpha: 0, ..p }
}

/// A rounded box: left, top, width, height, and the radius of its corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape(pub [f32; 4], pub f32);

impl Shape {
    /// The same `by` further inside on each side.
    pub fn inside(self, by: f32) -> Shape {
        let Shape([x, y, w, h], radius) = self;
        Shape([x + by, y + by, w - 2.0 * by, h - 2.0 * by], (radius - by).max(0.0))
    }

    /// The same `by` further out on each side.
    pub fn around(self, by: f32) -> Shape {
        let Shape([x, y, w, h], radius) = self;
        Shape([x - by, y - by, w + 2.0 * by, h + 2.0 * by], radius + by)
    }

    fn d2d(self) -> D2D1_ROUNDED_RECT {
        let Shape([x, y, w, h], radius) = self;
        D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            radiusX: radius,
            radiusY: radius,
        }
    }
}

/// Fills and lines on a context that is drawing.
pub struct Brush<'a>(pub &'a ID2D1DeviceContext);

impl Brush<'_> {
    pub fn solid(&self, p: Paint) -> windows::core::Result<ID2D1Brush> {
        // SAFETY: a structure that outlives the call.
        unsafe { self.0.CreateSolidColorBrush(&color(p), None) }?.cast()
    }

    fn stops(&self, stops: &[(f32, Paint)]) -> windows::core::Result<ID2D1GradientStopCollection1> {
        let stop = |(position, p): &(f32, Paint)| D2D1_GRADIENT_STOP {
            position: *position,
            color: color(*p),
        };
        let stops: Vec<_> = stops.iter().map(stop).collect();
        // SAFETY: the stops are copied.
        unsafe {
            self.0.CreateGradientStopCollection(
                &stops,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_COLOR_SPACE_SRGB,
                D2D1_BUFFER_PRECISION_8BPC_UNORM,
                D2D1_EXTEND_MODE_CLAMP,
                D2D1_COLOR_INTERPOLATION_MODE_PREMULTIPLIED,
            )
        }
    }

    pub fn linear(
        &self,
        from: (f32, f32),
        to: (f32, f32),
        stops: &[(f32, Paint)],
    ) -> windows::core::Result<ID2D1Brush> {
        let mut line = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
        (line.startPoint.X, line.startPoint.Y) = from;
        (line.endPoint.X, line.endPoint.Y) = to;
        // SAFETY: structures that outlive the call.
        unsafe { self.0.CreateLinearGradientBrush(&line, None, &self.stops(stops)?) }?.cast()
    }

    /// `p` in the middle, nothing at the radii.
    fn radial(&self, middle: (f32, f32), radii: (f32, f32), p: Paint) -> windows::core::Result<ID2D1Brush> {
        self.round(middle, radii, &[(0.0, p), (1.0, faded(p))])
    }

    pub fn round(
        &self,
        middle: (f32, f32),
        radii: (f32, f32),
        stops: &[(f32, Paint)],
    ) -> windows::core::Result<ID2D1Brush> {
        let mut round = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            radiusX: radii.0,
            radiusY: radii.1,
            ..Default::default()
        };
        (round.center.X, round.center.Y) = middle;
        let stops = self.stops(stops)?;
        // SAFETY: structures that outlive the call.
        unsafe { self.0.CreateRadialGradientBrush(&round, None, &stops) }?.cast()
    }

    pub fn fill(&self, shape: Shape, brush: &ID2D1Brush) {
        // SAFETY: a structure that outlives the call.
        unsafe { self.0.FillRoundedRectangle(&shape.d2d(), brush) }
    }

    /// What lies in both the shape and this area.
    pub fn fill_within(&self, shape: Shape, [x, y, w, h]: [f32; 4], brush: &ID2D1Brush) {
        let area = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        // SAFETY: a structure that outlives the call; the clip ends here.
        unsafe {
            self.0.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
            self.fill(shape, brush);
            self.0.PopAxisAlignedClip();
        }
    }

    /// A line of this width just inside the shape.
    pub fn line(&self, shape: Shape, width: f32, brush: &ID2D1Brush) {
        // SAFETY: as above.
        unsafe {
            self.0
                .DrawRoundedRectangle(&shape.inside(width / 2.0).d2d(), brush, width, None)
        }
    }
}

/// The tile of noise, one point for each pixel.
pub fn grain(dc: &ID2D1DeviceContext) -> windows::core::Result<ID2D1Bitmap1> {
    // White, with the strength in all four parts: the colour is premultiplied.
    let points: Vec<u8> = glass::grain(SEED).iter().flat_map(|v| [*v; 4]).collect();
    let (mut dpi, mut dpi_y) = (96.0, 96.0);
    let side = GRAIN as u32;
    // SAFETY: the points are copied, and are as many as the size says.
    unsafe {
        dc.GetDpi(&mut dpi, &mut dpi_y);
        dc.CreateBitmap(
            D2D_SIZE_U {
                width: side,
                height: side,
            },
            Some(points.as_ptr().cast()),
            side * 4,
            &properties(D2D1_BITMAP_OPTIONS_NONE, dpi),
        )
    }
}

/// A card's frost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub shape: Shape,
    pub theme: Theme,
    /// Only the emerald light is in it.
    pub calm: bool,
    /// There is no light around it: it needs an outer line.
    pub alone: bool,
}

impl Card {
    /// `noise`: from [`grain`], for the same context.
    pub fn paint(&self, dc: &ID2D1DeviceContext, noise: &ID2D1Bitmap1) -> Done {
        let (b, g) = (Brush(dc), Glass::get(self.theme));
        let Shape([x, y, w, h], _) = self.shape;
        let card = self.shape;
        b.fill(card, &b.solid(solid(g.tint))?);
        let mut pools = glass::pools(self.theme).to_vec();
        if self.calm {
            pools.truncate(1);
        }
        for Pool { paint, centre, radii } in pools {
            let stops = glass::FALL.map(|(at, strong)| {
                let alpha = (f32::from(paint.alpha) * strong).round() as u16;
                (at, Paint { alpha, ..paint })
            });
            let middle = (x + w * centre.0, y + h * centre.1);
            b.fill(card, &b.round(middle, (w * radii.0, h * radii.1), &stops)?);
        }
        let sheen = [(0.0, g.sheen), (1.0, faded(g.sheen))];
        b.fill(card, &b.linear((x, y), (x, y + h * 0.34), &sheen)?);
        let tiled = D2D1_BITMAP_BRUSH_PROPERTIES1 {
            extendModeX: D2D1_EXTEND_MODE_WRAP,
            extendModeY: D2D1_EXTEND_MODE_WRAP,
            interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
        };
        let mut weak = D2D1_BRUSH_PROPERTIES {
            opacity: f32::from(g.grain.alpha) / 1000.0,
            ..Default::default()
        };
        (weak.transform.M11, weak.transform.M22) = (1.0, 1.0);
        // SAFETY: structures that outlive the call.
        let noise = unsafe { dc.CreateBitmapBrush(noise, Some(&tiled), Some(&weak)) }?;
        b.fill(card, &noise.cast()?);

        b.line(card, 1.0, &b.solid(g.edge)?);
        let top = [(0.0, g.edge_top), (1.0, faded(g.edge_top))];
        b.line(card, 1.0, &b.linear((x, y), (x, y + 28.0), &top)?);
        let rim = [(0.0, g.rim[0]), (0.20, g.rim[1]), (0.44, faded(g.rim[1]))];
        b.line(card, 1.5, &b.linear((x, y), (x + w, y + h), &rim)?);
        if self.alone {
            let line = match self.theme {
                Theme::Dark => Paint {
                    rgb: Rgb(0, 0, 0),
                    alpha: 400,
                },
                Theme::Light => Paint {
                    rgb: g.text,
                    alpha: 140,
                },
            };
            b.line(card, 1.0, &b.solid(line)?);
        }
        Ok(())
    }
}

/// A card in the user's own colours, for high contrast.
pub fn plain_card(dc: &ID2D1DeviceContext, area: [f32; 4], colors: &SystemColors) -> Done {
    let (b, card) = (Brush(dc), Shape(area, 8.0));
    b.fill(card, &b.solid(solid(colors.window))?);
    b.line(card, 2.0, &b.solid(solid(colors.window_text))?);
    Ok(())
}

/// What the light around a card depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glowing {
    /// The card's width, height and radius.
    pub card: (f32, f32),
    pub radius: f32,
    pub theme: Theme,
    /// Not the light itself, but what comes on top of it while something
    /// listens or works.
    pub more: bool,
    /// The question's card has half of it.
    pub half: bool,
}

/// Draw something, then all of it out of focus.
fn blurred(
    dc: &ID2D1DeviceContext,
    sigma: f32,
    opacity: f32,
    draw: impl FnOnce(&Brush) -> Done,
) -> windows::core::Result<()> {
    let (mut dpi, mut dpi_y) = (96.0, 96.0);
    // SAFETY: valid out pointers, structures that outlive the calls, and a
    // context of this thread; the first target is put back in any case.
    unsafe {
        dc.GetDpi(&mut dpi, &mut dpi_y);
        let onto = dc.GetTarget()?;
        let sheet = dc.CreateBitmap(dc.GetPixelSize(), None, 0, &properties(D2D1_BITMAP_OPTIONS_TARGET, dpi))?;
        dc.SetTarget(&sheet);
        dc.Clear(None);
        // Finished before the blur reads it. Without this an NVIDIA driver
        // sometimes gave a light more than half as strong again.
        let drawn = draw(&Brush(dc)).and_then(|()| dc.Flush(None, None));
        dc.SetTarget(&onto);
        drawn?;
        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, &sheet, true);
        let deviation = D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32;
        blur.SetValue(deviation, D2D1_PROPERTY_TYPE_FLOAT, &sigma.to_ne_bytes())?;
        let border = D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32;
        blur.SetValue(border, D2D1_PROPERTY_TYPE_ENUM, &D2D1_BORDER_MODE_SOFT.0.to_ne_bytes())?;
        let weaker = dc.CreateEffect(&CLSID_D2D1Opacity)?;
        weaker.SetInput(0, &blur.GetOutput()?, true);
        let strength = D2D1_OPACITY_PROP_OPACITY.0 as u32;
        weaker.SetValue(strength, D2D1_PROPERTY_TYPE_FLOAT, &opacity.to_ne_bytes())?;
        dc.DrawImage(
            &weaker.GetOutput()?,
            None,
            None,
            D2D1_INTERPOLATION_MODE_LINEAR,
            D2D1_COMPOSITE_MODE_SOURCE_OVER,
        );
    }
    Ok(())
}

impl Glowing {
    /// With the card's corner at `REACH`, and nothing where the card is.
    pub fn paint(&self, dc: &ID2D1DeviceContext) -> Done {
        let g = Glass::get(self.theme);
        let (w, h) = self.card;
        let reach = REACH as f32;
        let card = Shape([reach, reach, w, h], self.radius);
        let shadows = glass::shadows(self.theme).into_iter().filter(|_| !self.more);
        for Shadow {
            paint,
            down,
            sigma,
            inside,
        } in shadows
        {
            blurred(dc, sigma, 1.0, |b| {
                let Shape([x, y, w, h], radius) = card.inside(inside);
                b.fill(Shape([x, y + down, w, h], radius), &b.solid(paint)?);
                Ok(())
            })?;
        }
        let shown = f32::from(g.halo_percent) / if self.half { 200.0 } else { 100.0 };
        blurred(dc, glass::HALO_SIGMA, shown, |b| self.lights(b))?;
        let nothing = Brush(dc).solid(Paint {
            rgb: Rgb(0, 0, 0),
            alpha: 0,
        })?;
        // SAFETY: a context of this thread.
        unsafe {
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            Brush(dc).fill(card, &nothing);
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
        Ok(())
    }

    fn lights(&self, b: &Brush) -> Done {
        let around = AROUND as f32;
        let (w, h) = (self.card.0 + 2.0 * around, self.card.1 + 2.0 * around);
        let from = (REACH - AROUND) as f32;
        let paint = |of: Glow, percent: u16| Paint {
            rgb: of.rgb(),
            alpha: percent * 10,
        };
        let clip = Shape([from, from, w, h], 0.0).d2d().rect;
        // SAFETY: a structure that outlives the call; popped below.
        unsafe { b.0.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED) };
        let lights = if self.more { glass::halo_live() } else { glass::halo() };
        let drawn = lights.into_iter().try_for_each(|light| {
            match light {
                Light::Ellipse {
                    of,
                    percent,
                    centre,
                    radii,
                    gone,
                } => {
                    let middle = (from + centre.0 * w, from + centre.1 * h);
                    let radii = (radii.0 * w * gone, radii.1 * h * gone);
                    let mut round = D2D1_ELLIPSE {
                        radiusX: radii.0,
                        radiusY: radii.1,
                        ..Default::default()
                    };
                    (round.point.X, round.point.Y) = middle;
                    // SAFETY: a structure that outlives the call.
                    unsafe { b.0.FillEllipse(&round, &b.radial(middle, radii, paint(of, percent))?) };
                }
                Light::Beam {
                    top,
                    width,
                    height,
                    degrees,
                    around,
                    stops,
                } => {
                    let bar = [from, from + top * h, width * w, height];
                    let stops = stops.map(|(at, of, percent)| (at, paint(of, percent)));
                    let brush = b.linear((bar[0], bar[1]), (bar[0] + bar[2], bar[1]), &stops)?;
                    let (px, py) = (bar[0] + around * bar[2], bar[1] + height / 2.0);
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let mut turn = Default::default();
                    // SAFETY: valid pointers; the turn is taken back.
                    unsafe {
                        b.0.GetTransform(&mut turn);
                        let before = turn;
                        (turn.M11, turn.M12, turn.M21, turn.M22) = (cos, sin, -sin, cos);
                        (turn.M31, turn.M32) = (px - px * cos + py * sin, py - px * sin - py * cos);
                        b.0.SetTransform(&turn);
                        b.fill(Shape(bar, height / 2.0), &brush);
                        b.0.SetTransform(&before);
                    }
                }
            }
            Ok(())
        });
        // SAFETY: pushed above.
        unsafe { b.0.PopAxisAlignedClip() };
        drawn
    }
}

/// The light around a card, in a window of its own right above it. Clicks
/// pass through it, and it is in no capture.
pub struct Halo {
    /// What comes on top while something is live, over `surface`; made when it
    /// is first wanted. First, so that it goes first.
    more: Option<Lit>,
    surface: Surface,
    window: Window,
    devices: Devices,
    /// What is on it.
    painted: Option<(Glowing, u32)>,
    /// Since when it breathes.
    breathes: Cell<Option<Instant>>,
}

/// A picture that comes and goes.
struct Lit {
    surface: Surface,
    painted: Option<(Glowing, u32)>,
    /// It comes, or goes, since then, from so much of it.
    comes: bool,
    since: Instant,
    from: f32,
}

impl Lit {
    fn seen(&self) -> f32 {
        let u = (self.since.elapsed().as_secs_f32() / CHANGES as f32).min(1.0);
        let to = f32::from(u8::from(self.comes));
        self.from + (to - self.from) * (1.0 - (1.0 - u).powi(3))
    }

    fn turn(&mut self, comes: bool, moves: bool) {
        if comes != self.comes {
            (self.from, self.comes, self.since) = (self.seen(), comes, Instant::now());
            let to = f32::from(u8::from(comes));
            let from = if moves { self.from } else { to };
            self.surface.glide(from, to, CHANGES, false);
        }
    }
}

impl Halo {
    /// An error when Windows would show it in captures: the card then does
    /// without ([`Card::alone`]).
    pub fn new(devices: &Devices, card: HWND) -> Result<Halo, String> {
        static CLASS: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
        CLASS
            .get_or_init(|| window::register(HALO_CLASS, Some(window::quiet)))
            .clone()?;
        let window = window::create(&Spec {
            class: HALO_CLASS,
            title: w!("Parachute light"),
            style: WS_POPUP,
            ex_style: WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP,
            rect: [0, 0, 1, 1],
            owner: Some(card),
        })?;
        if !window.excluded() {
            return Err("Windows would show the light around a window in captures, so there is none".into());
        }
        // SAFETY: a window of this thread.
        unsafe { SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA) }
            .map_err(|e| format!("light: {e}"))?;
        let surface = Surface::new(devices, window.hwnd, (1, 1), 96).map_err(|e| format!("light: {e}"))?;
        Ok(Halo {
            more: None,
            surface,
            window,
            devices: devices.clone(),
            painted: None,
            breathes: Cell::new(None),
        })
    }

    /// Around a card at this place (left, top, width, height in pixels).
    /// `glow.card` is taken from there.
    pub fn follow(&mut self, card: [i32; 4], dpi: u32, glow: Glowing) -> Done {
        let reach = crate::theme::scale(REACH, dpi);
        let size = (card[2] + 2 * reach, card[3] + 2 * reach);
        let part = |v: i32| v as f32 * 96.0 / dpi as f32;
        let glow = Glowing {
            card: (part(card[2]), part(card[3])),
            ..glow
        };
        // SAFETY: a window of this thread.
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_NOZORDER;
            SetWindowPos(
                self.window.hwnd,
                None,
                card[0] - reach,
                card[1] - reach,
                size.0,
                size.1,
                flags,
            )?;
        }
        if self.painted != Some((glow, dpi)) {
            self.painted = None;
            self.surface.resize(size, dpi)?;
            self.surface.frame(|dc| glow.paint(dc))?;
            self.painted = Some((glow, dpi));
        }
        // Where the card has moved to or how large it is now. While nothing is
        // live nobody sees it, and it is painted when it comes.
        if let Some(more) = self.more.as_mut().filter(|more| more.seen() > 0.0 || more.comes) {
            Self::paint_more(more, size, dpi, glow)?;
        }
        Ok(())
    }

    fn paint_more(more: &mut Lit, size: (i32, i32), dpi: u32, glow: Glowing) -> Done {
        let glow = Glowing { more: true, ..glow };
        if more.painted != Some((glow, dpi)) {
            more.painted = None;
            more.surface.resize(size, dpi)?;
            more.surface.frame(|dc| glow.paint(dc))?;
            more.painted = Some((glow, dpi));
        }
        Ok(())
    }

    /// Something listens or works in the card, or not. `moves`: the light may
    /// come and go; `breathes`: and get lighter and darker meanwhile.
    pub fn live(&mut self, on: bool, moves: bool, breathes: bool) -> Done {
        if on && self.more.is_none() {
            let surface = self.surface.over(&self.devices)?;
            surface.glide(0.0, 0.0, CHANGES, false);
            self.more = Some(Lit {
                surface,
                painted: None,
                comes: false,
                since: Instant::now(),
                from: 0.0,
            });
        }
        if let Some(more) = &mut self.more {
            if let Some((glow, dpi)) = self.painted.filter(|_| on) {
                let size = (self.surface.size.0 as i32, self.surface.size.1 as i32);
                Self::paint_more(more, size, dpi, glow)?;
            }
            more.turn(on, moves);
        }
        let breathes = breathes && moves;
        if breathes != self.breathes.get().is_some() {
            let now = self
                .breathes
                .get()
                .map_or(1.0, |since| breath(since.elapsed().as_secs_f32()));
            self.breathes.set(breathes.then(Instant::now));
            // Where nothing may move, it is all there at once.
            self.surface
                .glide(if moves { now } else { 1.0 }, 1.0, CHANGES, breathes);
        }
        Ok(())
    }

    /// Nothing is live any more, at once: nobody sees it.
    pub fn put_out(&mut self) {
        if let Some(more) = &mut self.more {
            (more.comes, more.from) = (false, 0.0);
            more.surface.glide(0.0, 0.0, CHANGES, false);
        }
        if self.breathes.take().is_some() {
            self.surface.glide(1.0, 1.0, CHANGES, false);
        }
    }

    /// For the tests: how much there is of what is live, and whether it
    /// breathes.
    pub fn lit(&self) -> (f32, bool) {
        (self.more.as_ref().map_or(0.0, Lit::seen), self.breathes.get().is_some())
    }

    pub fn show(&self, yes: bool) {
        match yes {
            // It is in no capture, so it may be there during one. It is
            // above its card already, and above others only where that is.
            // SAFETY: a window of this thread.
            true => unsafe {
                let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(self.window.hwnd, None, 0, 0, 0, 0, flags);
            },
            false => self.window.hide(),
        }
    }

    pub fn appear(&self) {
        let breathes = self.breathes.get().is_some();
        self.breathes.set(breathes.then(Instant::now));
        self.surface.glide(0.0, 1.0, APPEARS, breathes);
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd
    }
}

/// How much of a light is seen that breathes, so long after it began.
fn breath(t: f32) -> f32 {
    let half = BREATH_DEPTH / 2.0;
    let turn = (t - CHANGES as f32).max(0.0) / aurora::BREATH;
    1.0 - half + half * (std::f32::consts::TAU * turn).cos()
}

/// 0 dark, 1 light, 2 as Windows.
static WANTED: AtomicU8 = AtomicU8::new(0);

/// What the user chose. The windows ask when they are made or styled again.
pub fn want(look: settings::Look) {
    WANTED.store(look as u8, Ordering::Relaxed);
}

/// The user wants the wave.
static WAVE: AtomicBool = AtomicBool::new(true);

pub fn want_wave(on: bool) {
    WAVE.store(on, Ordering::Relaxed);
}

pub fn wave_wanted() -> bool {
    WAVE.load(Ordering::Relaxed)
}

/// Dark or light, now.
pub fn theme() -> Theme {
    let all = [settings::Look::Dark, settings::Look::Light, settings::Look::System];
    let wanted = all[usize::from(WANTED.load(Ordering::Relaxed)).min(2)];
    wanted.theme(windows_is_light())
}

/// The look for a window now; None when nothing can be drawn.
pub fn look(devices: Option<&Devices>) -> Option<Look> {
    glass::look(&facts(devices.map_or(Device::None, |d| d.kind)))
}
