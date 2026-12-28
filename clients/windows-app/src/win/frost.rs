//! What is behind a card, out of focus: a window of its own right under the
//! card, with Windows' own blurred picture of the desktop in it
//! (docs/windows-ui-design.md, section 8.5, "live"). The card over it is see-
//! through. Clicks pass through it, and it is in no capture.
//!
//! This program never gets to see the picture: Windows puts it there.

use std::cell::RefCell;

use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, RectangleClip, SpriteVisual};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{
    CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowPos, WINDOW_EX_STYLE, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, Interface, w};

use super::window::{self, Spec, Window};

/// What makes the pictures of this thread. The queue has to live as long.
struct Maker {
    compositor: Compositor,
    _queue: Option<DispatcherQueueController>,
}

thread_local! {
    /// Some(None): this Windows cannot.
    static MAKER: RefCell<Option<Option<Maker>>> = const { RefCell::new(None) };
}

fn compositor() -> Option<Compositor> {
    MAKER
        .try_with(|maker| {
            let mut maker = maker.borrow_mut();
            let made = maker.get_or_insert_with(|| {
                // SAFETY: a structure that outlives the call; the queue is of
                // this thread, which runs a message loop.
                let queue = unsafe {
                    CreateDispatcherQueueController(DispatcherQueueOptions {
                        dwSize: size_of::<DispatcherQueueOptions>() as u32,
                        threadType: DQTYPE_THREAD_CURRENT,
                        apartmentType: DQTAT_COM_NONE,
                    })
                }
                .ok();
                let compositor = Compositor::new().map_err(|e| eprintln!("no live glass: {e}")).ok()?;
                Some(Maker {
                    compositor,
                    _queue: queue,
                })
            });
            made.as_ref().map(|m| m.compositor.clone())
        })
        .ok()
        .flatten()
}

/// This computer can do it.
pub fn works() -> bool {
    compositor().is_some()
}

/// The app is leaving; see [`super::glass::Devices::leave`].
pub fn leave() {
    let _ = MAKER.try_with(RefCell::take);
}

pub struct Frost {
    clip: RectangleClip,
    sprite: SpriteVisual,
    compositor: Compositor,
    _target: DesktopWindowTarget,
    window: Window,
}

impl Frost {
    /// Under `card`.
    pub fn new(card: HWND) -> Result<Frost, String> {
        static CLASS: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
        let class = w!("ParachuteFrost");
        CLASS
            .get_or_init(|| window::register(class, Some(window::quiet)))
            .clone()?;
        // SAFETY: any window may be asked.
        let above = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(card, GWL_EXSTYLE) } as u32) & WS_EX_TOPMOST;
        let window = window::create(&Spec {
            class,
            title: w!("Casper glass"),
            style: WS_POPUP,
            ex_style: above
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_NOACTIVATE
                | WS_EX_TOOLWINDOW
                | WS_EX_NOREDIRECTIONBITMAP,
            rect: [0, 0, 1, 1],
            owner: None,
        })?;
        if !window.excluded() {
            return Err("Windows would show the glass under a window in captures, so there is none".into());
        }
        let compositor = compositor().ok_or("no live glass here")?;
        let made = || -> windows::core::Result<_> {
            // SAFETY: a window of this thread, a value that outlives the call,
            // and objects that release themselves.
            unsafe {
                SetLayeredWindowAttributes(window.hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                let on = BOOL(1);
                DwmSetWindowAttribute(
                    window.hwnd,
                    DWMWA_USE_HOSTBACKDROPBRUSH,
                    std::ptr::from_ref(&on).cast(),
                    size_of::<BOOL>() as u32,
                )?;
                let desktop: ICompositorDesktopInterop = compositor.cast()?;
                let target = desktop.CreateDesktopWindowTarget(window.hwnd, false)?;
                let sprite = compositor.CreateSpriteVisual()?;
                sprite.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
                let clip = compositor.CreateRectangleClip()?;
                sprite.SetClip(&clip)?;
                target.SetRoot(&sprite)?;
                Ok((target, sprite, clip))
            }
        };
        let (target, sprite, clip) = made().map_err(|e| format!("live glass: {e}"))?;
        Ok(Frost {
            clip,
            sprite,
            compositor,
            _target: target,
            window,
        })
    }

    /// Right under `card`, which is at this place (left, top, width, height)
    /// and has corners of this radius, all in pixels.
    pub fn follow(&self, card: HWND, at: [i32; 4], radius: f32) {
        let set = || -> windows::core::Result<()> {
            // Half a pixel inside: the card's own edge is over it.
            let (w, h, r) = (at[2] as f32, at[3] as f32, (radius - 0.5).max(0.0));
            let mut size = self.sprite.Size()?;
            (size.X, size.Y) = (w, h);
            self.sprite.SetSize(size)?;
            self.clip.SetLeft(0.5)?;
            self.clip.SetTop(0.5)?;
            self.clip.SetRight(w - 0.5)?;
            self.clip.SetBottom(h - 0.5)?;
            (size.X, size.Y) = (r, r);
            self.clip.SetTopLeftRadius(size)?;
            self.clip.SetTopRightRadius(size)?;
            self.clip.SetBottomLeftRadius(size)?;
            self.clip.SetBottomRightRadius(size)
        };
        if let Err(e) = set() {
            eprintln!("live glass: {e}");
        }
        // SAFETY: two windows of this thread.
        unsafe {
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(self.window.hwnd, Some(card), at[0], at[1], at[2], at[3], flags);
        }
    }

    pub fn hide(&self) {
        self.window.hide();
    }

    /// It comes with its card, in so many seconds.
    pub fn appear(&self, time: f64) {
        let set = || -> windows::core::Result<()> {
            let way = self.compositor.CreateScalarKeyFrameAnimation()?;
            way.InsertKeyFrame(0.0, 0.0)?;
            way.InsertKeyFrame(1.0, 1.0)?;
            way.SetDuration(windows::Foundation::TimeSpan {
                Duration: (time * 1e7) as i64,
            })?;
            self.sprite
                .StartAnimation(&windows::core::HSTRING::from("Opacity"), &way)
        };
        let _ = set();
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd
    }
}
