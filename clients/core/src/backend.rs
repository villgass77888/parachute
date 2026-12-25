//! The OS seams. Each client implements these for its platform; `fakes`
//! implements them for tests on any OS.

use std::time::Instant;

use crate::draw::board::{Item, Rect};
use crate::draw::place::{Screen, TextMeasure};
use crate::plan::PlannedEvent;
use crate::privacy::{self, AxNode, CapturePlan, ProcessProbe, TargetBinding, WindowInfo};
use crate::protocol::{AxElement, DisplayInfo, Mode, Point};

/// One encoded frame.
#[derive(Debug, Clone)]
pub struct Frame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The process the pixels came from: Some(binding) for a Private-mode
    /// frame built only from that process's windows, None for full screen.
    pub owner: Option<TargetBinding>,
}

/// Said when the screen a session shows is gone. It never shows another one.
pub const DISPLAY_GONE: &str = "The screen that was shared is not connected any more, so the task was stopped.";

pub trait Capture {
    /// Re-read the display layout before bounds are used for a frame
    /// (#748). Default: no-op for backends that already read live
    /// coordinates (X11) or cannot change (portal snapshots). The session
    /// calls this at the top of every capture cycle.
    fn refresh(&mut self) {}
    fn displays(&self) -> Vec<DisplayInfo>;
    /// The id of the display the system knows by `path`. An id stands for the
    /// same display as long as this backend lives. Default: none is known so.
    fn display_at(&self, path: &str) -> Option<u32> {
        let _ = path;
        None
    }
    /// `[x, y, w, h]` of a display in global points.
    fn display_bounds(&self, display: u32) -> Option<[f64; 4]>;
    /// Top-level windows with their owning process (for Private mode).
    fn windows(&self) -> Vec<WindowInfo>;
    /// On-screen windows of password managers (`privacy::is_password_manager`),
    /// `[x, y, w, h]` in global points: `grab` blacks them out when the plan
    /// lists them. Default: none, for a backend that cannot list windows
    /// (the Wayland portal hands over finished frames).
    fn password_manager_windows(&self) -> Vec<[f64; 4]> {
        Vec::new()
    }
    /// Capture what `plan` allows: its region, masked to `plan.keep` when set,
    /// with `plan.hide` blacked out (`privacy::black_out`) before encoding.
    /// Windows: Windows.Graphics.Capture (per window in Private mode).
    /// Linux: X11 per-window capture, or the ScreenCast portal on Wayland.
    fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String>;
    /// No frame is needed until the next request: let go of what keeps the
    /// capture running (on Windows the open streams, and with them the yellow
    /// border). The next `grab` starts it again. Default: nothing to let go of.
    fn idle(&mut self) {}
}

#[derive(Debug, Clone, PartialEq)]
pub enum AxAction {
    Press,
    Focus,
    Insert(String),
}

pub trait Accessibility {
    /// The bound target's accessibility tree, rects in pixels of the frame
    /// that shows `region` at `frame` size. Reads only that process.
    /// Windows: UI Automation. Linux: AT-SPI.
    fn tree(&mut self, target: TargetBinding, region: [f64; 4], frame: [u32; 2]) -> Result<Vec<AxNode>, String>;
    /// Where the password fields of `target` are, in pixels of that frame.
    /// `tree` is what `tree` just returned for the same region. A backend that
    /// may leave parts of a big tree out finds them another way, or fails: a
    /// failure counts as a password field everywhere.
    fn secure_fields(
        &mut self,
        _target: TargetBinding,
        _region: [f64; 4],
        _frame: [u32; 2],
        tree: &[AxNode],
    ) -> Result<Vec<[i64; 4]>, String> {
        Ok(privacy::secure_fields(tree))
    }
    /// Act on an element without the pointer (invoke, focus, set value).
    /// Returns the `observed.via` value: ax-press, ax-focus, ax-insert, ax-value.
    fn act(&mut self, target: TargetBinding, element: &AxElement, action: &AxAction) -> Result<&'static str, String>;
}

pub trait Input {
    /// `input_backend` in session.create.
    fn name(&self) -> &'static str;
    /// Post events. Background mode delivers to `target` only (no pointer
    /// takeover); drive mode posts system input. Returns `observed.via`.
    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String>;
    /// Keys and buttons the agent holds down now (`plan::Held::names`). A
    /// backend that posts system input tracks them, leaves them out of its
    /// "user holds a modifier" check, and lets go of them in `release_all`.
    fn held(&self) -> Vec<String> {
        Vec::new()
    }
    /// Where the pointer is, and the app instance in front, for `client.state`
    /// in a drive session. None: not known.
    fn pointer(&self) -> Option<Point> {
        None
    }
    fn frontmost(&self) -> Option<TargetBinding> {
        None
    }
    /// Let go of everything the agent holds; returns what was released. The
    /// session calls it on Esc twice, user takeover, a failed post, `release
    /// all` and exit. A backend whose post fails part way through also
    /// releases before returning the error.
    fn release_all(&mut self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    /// Let go as a stop does (Esc twice, takeover, a failed post, exit): a
    /// held mouse button first goes back to where it went down
    /// (`Held::let_go_events`), so the control it was dragged onto does not
    /// fire. Backends that hold a button override it.
    fn let_go(&mut self) -> Result<Vec<String>, String> {
        self.release_all()
    }
}

/// The pointer the agent points with. It fades like a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointed {
    /// Its tip, in global physical pixels.
    pub at: (f64, f64),
    /// Pixels for a point on that monitor.
    pub scale: f64,
    pub start: Instant,
}

/// Shows drawings over the user's screen. It never takes a click or the
/// keyboard, posts no input, and is in no frame. Every call returns at once:
/// the session loop never waits for the screen.
pub trait Overlay {
    /// The monitors now, in global physical pixels.
    fn screens(&self) -> Vec<Screen>;
    /// Measures words the way they will be drawn.
    fn words(&self) -> &dyn TextMeasure;
    /// Show `item` until it fades or is removed.
    fn show(&mut self, item: &Item);
    /// Move the pointer here.
    fn point(&mut self, pointed: Pointed);
    /// Take the pointer away.
    fn unpoint(&mut self);
    /// Take the drawings with these keys away.
    fn remove(&mut self, keys: &[u64]);
    /// Take everything away, the pointer too.
    fn clear(&mut self);
    /// Whether `area` lies over parts of the target's windows that the user can
    /// see now, not over another program that covers them.
    fn over_target(&self, target: TargetBinding, area: Rect) -> bool;
}

/// Every OS seam a client needs, boxed so the session is OS-neutral.
pub struct Backends {
    pub capture: Box<dyn Capture>,
    pub ax: Box<dyn Accessibility>,
    pub input: Box<dyn Input>,
    pub probe: Box<dyn ProcessProbe>,
}
