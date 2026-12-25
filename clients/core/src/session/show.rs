//! Lines that show something: `point`, the shapes, `clear`. They never reach
//! the input backend, so they need no mode and no consent.
//!
//! What a session shows:
//!
//! | Session | `point` | shapes and `clear` |
//! |---|---|---|
//! | without an overlay | acknowledged | acknowledged |
//! | full screen | the pointer; its label is for the ask box | acknowledged |
//! | bound to an app | the pointer and its label | drawn |
//!
//! `ink.draw` and the preview target in `computer.safety.started` are not
//! handled here: this client draws nothing for them.

use std::time::Instant;

use serde_json::{Value, json};

use super::Client;
use crate::backend::{Overlay, Pointed};
use crate::draw::board::{DRAW_TIME, Item, Rect};
use crate::draw::place::{draw_time, place, screen_of};
use crate::draw::text::{asks_for_secret, unseen};
use crate::draw::{self, DrawLine, Drawing, Place, Shape};
use crate::lines::ShowLine;
use crate::plan::Mapping;
use crate::protocol::WireCommand;
use crate::transport::Transport;

fn acknowledged() -> Value {
    json!({ "via": "noop" })
}

fn shown() -> Value {
    json!({ "via": "overlay" })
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
            // A shape is about one app's window.
            _ if self.binding().is_none() => Ok(acknowledged()),
            _ => self.draw(c),
        }
    }

    /// Point at the middle of `area`, and write `label` under it.
    fn point(&mut self, area: Rect, map: &Mapping, label: &str) {
        let bound = self.binding().is_some();
        let Some(overlay) = self.overlay.as_mut().filter(|_| !self.board.paused()) else {
            return;
        };
        let at = (area[0] + area[2] / 2.0, area[1] + area[3] / 2.0);
        let Some(screen) = screen_of(at, &overlay.screens()) else {
            return;
        };
        overlay.point(Pointed {
            at,
            scale: screen.scale,
            start: Instant::now(),
        });
        if label.is_empty() || label.contains(unseen) || asks_for_secret(label) {
            return;
        }
        if !bound {
            self.pointed.push(label.into());
            return;
        }
        // Under the pointer's glyph, and under the element.
        let bottom = (at.1 + 28.0 * screen.scale).max(area[1] + area[3]);
        let under = [at.0, at.1, 0.0, bottom - at.1];
        let tag = Drawing::new(Shape::Label, Place::Element(0), Some(label.into()));
        // Over a limit, the pointer stays without its label.
        let _ = self.put(tag, map, Some(under));
    }

    /// Draw a shape, or take drawings away.
    fn draw(&mut self, c: &WireCommand) -> Result<Value, String> {
        if c.line.trim() == "clear" {
            self.clear_drawings();
            return Ok(shown());
        }
        let map = self.mapping(c)?;
        let [w, h] = map.frame.map(i64::from);
        match draw::parse(&c.line, (w, h)).map_err(|e| format!("bad_command: {e}"))? {
            DrawLine::Draw(d) => self.put(d, &map, None)?,
            DrawLine::Clear => self.clear_drawings(),
            DrawLine::Erase(id) => {
                let gone = self.board.erase(&id);
                self.take_away(gone);
            }
            DrawLine::EraseArea(area) => {
                let gone = self.board.erase_area(map.area(area));
                self.take_away(gone);
            }
        }
        Ok(shown())
    }

    /// Put `d` on the board and on the screen.
    fn put(&mut self, d: Drawing, map: &Mapping, element: Option<Rect>) -> Result<(), String> {
        let Some(overlay) = &mut self.overlay else {
            return Ok(());
        };
        let placed = place(&d, map, element, &overlay.screens(), overlay.words()).ok_or("stale_target")?;
        let mut item = Item {
            key: 0,
            draw_time: if d.shape == Shape::Answer {
                DRAW_TIME
            } else {
                draw_time(&d, &placed)
            },
            drawing: d,
            placed,
            region: map.region,
            start: Instant::now(),
        };
        let added = self.board.add(item.clone())?;
        item.key = added.key;
        overlay.remove(&added.gone);
        overlay.show(&item);
        Ok(())
    }

    fn take_away(&mut self, gone: Vec<Item>) {
        let keys: Vec<u64> = gone.iter().map(|i| i.key).collect();
        if let Some(overlay) = self.overlay.as_mut().filter(|_| !keys.is_empty()) {
            overlay.remove(&keys);
        }
    }

    /// Everything goes, the pointer too.
    pub(super) fn clear_drawings(&mut self) {
        self.board.clear();
        if let Some(overlay) = &mut self.overlay {
            overlay.clear();
        }
    }

    /// Show nothing until it is off again: what is on the screen goes.
    pub fn pause_drawing(&mut self, on: bool) {
        self.board.pause(on);
        if let Some(overlay) = self.overlay.as_mut().filter(|_| on) {
            overlay.clear();
        }
    }

    /// Forget drawings that have faded. The overlay fades them by itself.
    pub(super) fn expire_drawings(&mut self) {
        self.board.expire(Instant::now());
    }
}
