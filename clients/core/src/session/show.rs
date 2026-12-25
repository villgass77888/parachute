//! Lines that show something: `point` and the lines of `x-draw`. They never
//! reach the input backend, so they need no mode and no consent.
//!
//! What a session shows:
//!
//! | Session | `point` | drawings |
//! |---|---|---|
//! | without an overlay | acknowledged | acknowledged |
//! | full screen | the pointer; its label is for the ask box | acknowledged |
//! | bound to an app (`draw` capability) | the pointer and its label | drawn; an answer is for the ask box |
//!
//! Nothing is drawn over a password field or over another app's window, and a
//! drawing goes when that may no longer hold ([`Client::check_drawings`]).
//!
//! `ink.draw` and the preview target in `computer.safety.started` are not
//! handled here: this client draws nothing for them.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Client;
use crate::backend::{Overlay, Pointed};
use crate::draw::answer::plain;
use crate::draw::board::{self, DRAW_TIME, Item, LIFE, Placed, Rect, grown, overlap};
use crate::draw::place::{Screen, covers, draw_time, place, pointer_covers, screen_of};
use crate::draw::text::{asks_for_secret, unseen};
use crate::draw::{self, DrawLine, Drawing, Place, Shape};
use crate::lines::ShowLine;
use crate::plan::Mapping;
use crate::privacy::{AxNode, CROP_PADDING_PT, TargetBinding, plan_capture};
use crate::protocol::brain::{DrawBy, DrawEvent, DrawKind};
use crate::protocol::{WireCommand, ev};
use crate::transport::Transport;

const PAUSED: &str = "draw_paused: the user turned drawing off";
const SECURE: &str = "draw_secure_field: never drawn over a password field";
const OFF_TARGET: &str =
    "off_target_window: that place is not on a visible part of the app's windows, or another window covers it";
/// Between frames (no task runs, or a frame is late), look this often.
const CHECK_EVERY: Duration = Duration::from_millis(1500);

/// The pointer on the screen.
pub(super) struct Pointer {
    at: (f64, f64),
    covers: Rect,
    region: Rect,
    start: Instant,
}

fn acknowledged() -> Value {
    json!({ "via": "noop" })
}

fn shown() -> Value {
    json!({ "via": "overlay" })
}

/// `r` inside `bounds`; it may have no width or height. None: outside.
fn inside([x, y, w, h]: Rect, [bx, by, bw, bh]: Rect) -> Option<Rect> {
    let (left, top) = (x.max(bx), y.max(by));
    let (right, bottom) = ((x + w).min(bx + bw), (y + h).min(by + bh));
    (right >= left && bottom >= top).then_some([left, top, right - left, bottom - top])
}

/// A frame shows a little more than the window: this much of it is the window.
fn window_part(region: Rect) -> Rect {
    grown(region, -(CROP_PADDING_PT + 2.0))
}

/// Everything `placed` puts on the screen lies over windows of `target`. What
/// goes round an element at the edge of the window may stand out a little.
fn on_target(overlay: &dyn Overlay, target: TargetBinding, placed: &Placed, region: Rect) -> bool {
    let shape = inside(placed.rect, window_part(region));
    let words = placed.words.into_iter();
    shape.is_some_and(|s| words.chain([s]).all(|r| overlay.over_target(target, r)))
}

fn on_any(fields: &[Rect], parts: &[Rect]) -> bool {
    fields.iter().any(|f| parts.iter().any(|p| overlap(*f, *p)))
}

impl<T: Transport> Client<T> {
    /// What draws on the user's screen. Call it before `start`. Only a client
    /// that proves who started its brain gets one: another program that holds
    /// the brain's port must not draw.
    pub fn set_overlay(&mut self, overlay: Box<dyn Overlay>) {
        if self.cfg.owner_token.is_some() {
            self.overlay = Some(overlay);
        }
    }

    /// This session draws: it says so to the brain (`draw`).
    pub(super) fn draws(&self) -> bool {
        self.overlay.is_some() && self.binding().is_some()
    }

    pub(super) fn show(&mut self, c: &WireCommand, line: &ShowLine) -> Result<Value, String> {
        if self.overlay.is_none() {
            return Ok(acknowledged());
        }
        match line {
            // The brain stops its whole task when a `point` fails, so it fails
            // only when there is no place to point at.
            ShowLine::Point { x, y, label } => {
                let map = self.mapping(c)?;
                let (x, y) = map.to_global(*x, *y)?;
                self.point([x, y, 0.0, 0.0], &map, label);
                Ok(shown())
            }
            ShowLine::PointElement { n, label } => {
                let found = self.live_element(c, *n);
                let (el, _, map) =
                    found.map_err(|e| match e.starts_with("bad_command") || e == "no_frame_mapping" {
                        true => e,
                        false => "stale_target".into(),
                    })?;
                self.point(map.area([el.x, el.y, el.w, el.h]), &map, label);
                Ok(shown())
            }
            // A shape is about one app's window: `draws` took it before.
            _ => Ok(acknowledged()),
        }
    }

    /// Point at the middle of `area`, and write `label` under it.
    fn point(&mut self, area: Rect, map: &Mapping, label: &str) {
        if self.board.paused() {
            return;
        }
        let at = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
        let label = (!label.is_empty() && !label.contains(unseen) && !asks_for_secret(label)).then_some(label);
        let target = self.binding();
        let fields = match target {
            Some(_) => self.secure_fields(),
            // No app is bound, so none is read.
            None => Some(Vec::new()),
        };
        let Some(overlay) = &mut self.overlay else { return };
        let screens = overlay.screens();
        let Some(screen) = screen_of(at, &screens) else { return };
        let glyph = pointer_covers(at, screen.scale);
        if fields.as_ref().is_none_or(|f| on_any(f, &[glyph])) {
            return;
        }
        if target.is_some_and(|t| !overlay.over_target(t, [at.0, at.1, 0.0, 0.0])) {
            // Another window is in the way: it is read in the ask box.
            self.pointed.extend(label.map(str::to_string));
            return;
        }
        self.screens = screens;
        self.pointer = Some(Pointer {
            at,
            covers: glyph,
            region: map.region,
            start: Instant::now(),
        });
        overlay.point(Pointed {
            at,
            scale: screen.scale,
            start: Instant::now(),
        });
        let Some(label) = label else { return };
        if target.is_none() {
            self.pointed.push(label.into());
            return;
        }
        // Under the pointer's glyph, and under the element.
        let bottom = (at.1 + 28.0 * screen.scale).max(area[1] + area[3]);
        let under = [at.0, at.1, 0.0, bottom - at.1];
        let tag = Drawing::new(Shape::Label, Place::Element(0), Some(label.into()));
        // The pointer stays without its label when that has no place.
        let _ = self.put(tag, map, Some(under), fields);
    }

    /// Draw a shape, or take drawings away.
    pub(super) fn draw(&mut self, c: &WireCommand) -> Result<Value, String> {
        if c.line.trim() == "clear" {
            self.wipe();
            return Ok(shown());
        }
        let map = self.mapping(c)?;
        let [w, h] = map.frame.map(i64::from);
        let drawing = match draw::parse(&c.line, (w, h)).map_err(|e| format!("bad_command: {e}"))? {
            DrawLine::Draw(d) => d,
            DrawLine::Clear => {
                self.wipe();
                return Ok(shown());
            }
            DrawLine::Erase(id) => {
                let gone = self.board.erase(&id);
                self.take_away(&gone);
                return Ok(shown());
            }
            DrawLine::EraseArea(area) => {
                let gone = self.board.erase_area(map.area(area));
                self.take_away(&gone);
                return Ok(shown());
            }
        };
        if self.board.paused() {
            return Err(PAUSED.into());
        }
        // An element is where it is now, in the newest frame.
        let (map, element) = match drawing.place {
            Place::Element(n) => {
                let (el, _, now) = self.live_element(c, n)?;
                (now, Some(now.area([el.x, el.y, el.w, el.h])))
            }
            _ => (map, None),
        };
        // An answer is read in Parachute's own window and covers nothing.
        let fields = match drawing.shape {
            Shape::Answer => Some(Vec::new()),
            _ => self.secure_fields(),
        };
        self.put(drawing, &map, element, fields)?;
        Ok(shown())
    }

    /// Put `d` on the board and on the screen, unless it would lie over one of
    /// the password `fields` (None: they could not be read) or another window.
    fn put(
        &mut self,
        d: Drawing,
        map: &Mapping,
        element: Option<Rect>,
        fields: Option<Vec<Rect>>,
    ) -> Result<(), String> {
        let (Some(overlay), Some(target)) = (&mut self.overlay, self.cfg.scope.binding()) else {
            return Ok(());
        };
        let screens = overlay.screens();
        // The words stay in the app's window, so that they pass for its own
        // and for nothing else on the screen.
        let window = window_part(map.region);
        let within: Vec<Screen> = screens
            .iter()
            .filter_map(|s| {
                let bounds = inside(s.bounds, window)?;
                Some(Screen { bounds, ..*s })
            })
            .collect();
        let placed = place(&d, map, element, &within, overlay.words()).ok_or(OFF_TARGET)?;
        if d.shape != Shape::Answer {
            if fields.is_none_or(|f| on_any(&f, &covers(&d, &placed))) {
                return Err(SECURE.into());
            }
            if !on_target(overlay.as_ref(), target, &placed, map.region) {
                return Err(OFF_TARGET.into());
            }
        }
        let mut item = Item {
            key: 0,
            draw_time: match d.shape {
                Shape::Answer => DRAW_TIME,
                _ => draw_time(&d, &placed),
            },
            drawing: d,
            placed,
            region: map.region,
            start: Instant::now(),
        };
        let added = self.board.add(item.clone())?;
        item.key = added.key;
        self.screens = screens;
        overlay.remove(&added.gone);
        overlay.show(&item);
        if item.drawing.shape == Shape::Answer {
            // Read in Parachute's own window, never on the screen.
            self.pointed.extend(item.drawing.text.as_deref().map(plain));
        }
        Ok(())
    }

    /// Where the target's password fields are on the screen, read now for the
    /// newest frame. None: no frame, or the read failed.
    fn secure_fields(&mut self) -> Option<Vec<Rect>> {
        let target = self.binding()?;
        let map = self.frames.back().map(|(_, m)| *m)?;
        let tree = self.b.ax.tree(target, map.region, map.frame);
        let found = tree.and_then(|t| self.fields_of(&t, target, &map));
        found
            .inspect_err(|e| {
                self.log
                    .push(format!("password fields not read, so nothing is drawn: {e}"));
            })
            .ok()
    }

    fn fields_of(&mut self, tree: &[AxNode], target: TargetBinding, map: &Mapping) -> Result<Vec<Rect>, String> {
        let fields = self.b.ax.secure_fields(target, map.region, map.frame, tree)?;
        // A pixel more on each side: the frame may be smaller than the screen.
        let (across, down) = map.scale();
        Ok(fields
            .into_iter()
            .map(|f| grown(map.area(f), across.max(down).max(1.0)))
            .collect())
    }

    /// Take away every drawing that is no longer where it belongs, and tell the
    /// brain. `region` is what a frame of the target shows now (None: it has no
    /// window on the screen) and `tree` its accessibility tree.
    ///
    /// A drawing goes when the window moved, closed or was minimised, when the
    /// monitors changed, when a password field is under it, and when another
    /// window covers it. An answer has its own window and stays.
    pub(super) fn check_drawings(&mut self, region: Option<Rect>, tree: Option<&[AxNode]>) -> Result<(), String> {
        self.checked = Instant::now();
        let Some(target) = self.binding() else { return Ok(()) };
        if self.board.items().is_empty() && self.pointer.is_none() {
            return Ok(());
        }
        let map = self.frames.back().map(|(_, m)| *m);
        let fields = match (tree, map) {
            (Some(tree), Some(map)) => self.fields_of(tree, target, &map).ok(),
            _ => None,
        };
        let Some(overlay) = &mut self.overlay else {
            return Ok(());
        };
        let same_screens = overlay.screens() == self.screens;
        let free = |parts: &[Rect]| fields.as_ref().is_some_and(|f| !on_any(f, parts));
        let stays = |i: &Item| {
            i.drawing.shape == Shape::Answer
                || (same_screens
                    && region == Some(i.region)
                    && free(&covers(&i.drawing, &i.placed))
                    && on_target(overlay.as_ref(), target, &i.placed, i.region))
        };
        let gone = self.board.take(|i| !stays(i));
        let pointer_stays = |p: &Pointer| {
            let tip = [p.at.0, p.at.1, 0.0, 0.0];
            same_screens && region == Some(p.region) && free(&[p.covers]) && overlay.over_target(target, tip)
        };
        if self.pointer.as_ref().is_some_and(|p| !pointer_stays(p)) {
            self.pointer = None;
            overlay.unpoint();
        }
        self.take_away(&gone);
        let kind = match self.board.items().is_empty() {
            true => DrawKind::Cleared,
            false => DrawKind::Dismissed,
        };
        self.tell(kind, &gone, DrawBy::Client)
    }

    /// Forget what has faded, and check the rest when no frame did it lately.
    /// This looks at the target's windows and password fields only: nothing is
    /// captured and nothing is sent about them.
    pub(super) fn look_after_drawings(&mut self) -> Result<(), String> {
        let now = Instant::now();
        // The overlay fades them by itself.
        self.board.expire(now);
        if self.pointer.as_ref().is_some_and(|p| now >= p.start + LIFE) {
            self.pointer = None;
        }
        let nothing = self.board.items().is_empty() && self.pointer.is_none();
        if self.stopped || nothing || !self.draws() || self.checked.elapsed() < CHECK_EVERY {
            return Ok(());
        }
        self.b.capture.refresh();
        let bounds = self.b.capture.display_bounds(self.cfg.scope.display());
        let windows = self.b.capture.windows();
        let region = bounds.and_then(|b| plan_capture(&self.cfg.scope, b, &windows).ok().map(|p| p.region));
        let map = self.frames.back().map(|(_, m)| *m);
        let tree = match (self.binding(), map) {
            (Some(target), Some(m)) if region.is_some() => self.b.ax.tree(target, m.region, m.frame).ok(),
            _ => None,
        };
        self.check_drawings(region, tree.as_deref())
    }

    /// Tell the brain what happened to `items` that it did not do.
    fn tell(&mut self, kind: DrawKind, items: &[Item], by: DrawBy) -> Result<(), String> {
        let news = !items.is_empty() || matches!(kind, DrawKind::Paused | DrawKind::Resumed);
        if self.stopped || !news || !self.draws() {
            return Ok(());
        }
        let ids = board::ids(items);
        let event = DrawEvent {
            kind,
            ids: (!ids.is_empty()).then_some(ids),
            by: Some(by),
        };
        self.log
            .push(format!("drawings: {kind:?} by {by:?}, {} of them", items.len()));
        self.send(ev::DRAW_EVENT, &event)
    }

    fn take_away(&mut self, gone: &[Item]) {
        let keys: Vec<u64> = gone.iter().map(|i| i.key).collect();
        if let Some(overlay) = self.overlay.as_mut().filter(|_| !keys.is_empty()) {
            overlay.remove(&keys);
        }
    }

    /// Everything goes, the pointer too.
    pub(super) fn wipe(&mut self) -> Vec<Item> {
        self.pointer = None;
        if let Some(overlay) = &mut self.overlay {
            overlay.clear();
        }
        self.board.clear()
    }

    /// The user wants the screen clear.
    pub fn clear_by_user(&mut self) -> Result<(), String> {
        let gone = self.wipe();
        self.tell(DrawKind::Cleared, &gone, DrawBy::User)
    }

    /// The user turned drawing off, or on again. Off clears the screen.
    pub fn pause_drawing(&mut self, on: bool) -> Result<(), String> {
        if self.board.pause(on).is_none() {
            return Ok(());
        }
        if on {
            self.wipe();
        }
        let kind = if on { DrawKind::Paused } else { DrawKind::Resumed };
        self.tell(kind, &[], DrawBy::User)
    }
}
