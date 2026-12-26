//! Paints the parts of a [`Page`](crate::layout::Page), at the places of the
//! real controls (docs/windows-ui-design.md, section 5).

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, ID2D1Brush, ID2D1DeviceContext,
};

use super::glass::{Brush, Shape};
use super::letters::{Fit, Letters};
use crate::glass::Icon;
use crate::layout::{self, Dot, Font, Ink, Kind, Measure, Part, Place, Tone};
use crate::theme::{Glass, Paint, Rgb, Skin, Tokens};

type Done = windows::core::Result<()>;

/// What a control is like at this moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// It has the keyboard, and the user should see that.
    pub focus: bool,
    pub down: bool,
    /// The pointer is over it.
    pub over: bool,
    pub on: bool,
    /// Which part of the lines is in sight: from and to, of 1.
    pub seen: Option<(f32, f32)>,
    /// The words in a field, in a picture without the real one. Never those
    /// of a field for a key.
    pub stand_in: Option<Vec<Line>>,
}

/// A line of a field, and where its middle on the left is from the field's
/// corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub at: (f32, f32),
    pub text: String,
}

/// Text sizes with the skin's own kinds of text.
pub struct Sizes<'a>(pub &'a Letters);

impl Measure for Sizes<'_> {
    fn size(&self, font: Font, text: &str, width: i32) -> (i32, i32) {
        let kind = font.of(&Glass::get(Default::default()).types);
        // It fails only when Windows has no memory left.
        self.0.measure(text, kind, width).unwrap_or((width, kind.line))
    }
}

pub struct Painter<'a> {
    pub dc: &'a ID2D1DeviceContext,
    pub letters: &'a Letters,
    pub skin: &'a Skin,
    /// The whole window; what lies along its edge ends where it is round.
    pub card: Shape,
    /// Lights move, and for so many seconds. None: they stand still.
    pub clock: Option<f32>,
}

fn solid(rgb: Rgb) -> Paint {
    Paint { rgb, alpha: 1000 }
}

fn weaker(p: Paint, percent: u16) -> Paint {
    Paint {
        alpha: (u32::from(p.alpha) * u32::from(percent) / 100) as u16,
        ..p
    }
}

fn boxed([x, y, w, h]: Place) -> [f32; 4] {
    [x as f32, y as f32, w as f32, h as f32]
}

/// Round at both ends. What is high is not a half circle.
fn pill(at: [f32; 4]) -> Shape {
    Shape(at, (at[3] / 2.0).min(28.0))
}

fn lower([x, y, w, h]: [f32; 4], by: f32) -> [f32; 4] {
    [x, y + by, w, h]
}

impl Painter<'_> {
    /// `states`: one for each part.
    pub fn paint(&self, parts: &[Part], states: &[State]) -> Done {
        let all = || parts.iter().zip(states);
        for (part, state) in all().filter(|(p, _)| p.kind.is_ground()) {
            self.part(part, state)?;
        }
        for (part, state) in all().filter(|(p, _)| !p.kind.is_ground()) {
            self.part(part, state)?;
        }
        Ok(())
    }

    fn glass(&self) -> &Glass {
        &self.skin.glass
    }

    fn fill(&self, shape: Shape, p: Paint) -> Done {
        if p.alpha > 0 {
            let b = Brush(self.dc);
            b.fill(shape, &b.solid(p)?);
        }
        Ok(())
    }

    fn line(&self, shape: Shape, width: f32, p: Paint) -> Done {
        let b = Brush(self.dc);
        b.line(shape, width, &b.solid(p)?);
        Ok(())
    }

    fn text(&self, text: &str, font: Font, fit: Fit, at: [f32; 4], p: Paint) -> Done {
        let brush = Brush(self.dc).solid(p)?;
        let kind = font.of(&self.glass().types);
        self.letters.draw(self.dc, text, kind, fit, at, &brush)
    }

    /// Where Windows has the same words, so that nothing moves when they come.
    fn stand_in(&self, lines: &[Line], font: Font, [x, y, w, h]: [f32; 4]) -> Done {
        let high = font.of(&self.glass().types).line as f32;
        let rect = D2D_RECT_F {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        // SAFETY: a rectangle that outlives the call; it is popped below.
        unsafe { self.dc.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED) };
        let done = lines.iter().try_for_each(|line| {
            let at = [x + line.at.0, y + line.at.1 - high / 2.0, w, high];
            self.text(&line.text, font, Fit::Cut, at, solid(self.glass().text))
        });
        // SAFETY: the one from above.
        unsafe { self.dc.PopAxisAlignedClip() };
        done
    }

    fn icon(&self, icon: Icon, size: f32, at: [f32; 4], p: Paint) -> Done {
        self.letters.icon(self.dc, icon, size, at, &Brush(self.dc).solid(p)?)
    }

    fn ink(&self, ink: Ink) -> Paint {
        let g = self.glass();
        solid(match ink {
            Ink::Text => g.text,
            Ink::Muted => g.muted,
            Ink::Good => g.emerald_text,
            Ink::Live => g.ember_text,
            Ink::Stopped => g.stopped_text,
        })
    }

    /// Of a control that cannot be used.
    fn dim(&self, p: Paint) -> Paint {
        match self.skin.gray {
            Some(gray) => Paint { rgb: gray, ..p },
            None => weaker(p, 55),
        }
    }

    /// A thin edge that catches the light at its top.
    fn luminous(&self, shape: Shape) -> Done {
        let g = self.glass();
        // The user's own colours stay as they are.
        if self.skin.gray.is_some() {
            return self.line(shape, 1.0, g.quiet_line);
        }
        let (b, Shape([x, y, _, h], _)) = (Brush(self.dc), shape);
        self.line(shape, 1.0, g.edge)?;
        let top = Paint { alpha: 0, ..g.edge_top };
        let lit = b.linear((x, y), (x, y + h.min(56.0)), &[(0.0, g.edge_top), (1.0, top)])?;
        b.line(shape, 1.0, &lit);
        Ok(())
    }

    /// The colours around what is chosen, still. A mark beside it says it too.
    fn chosen(&self, shape: Shape) -> Done {
        let (b, Shape([x, y, w, h], _)) = (Brush(self.dc), shape);
        let [_, blue, violet, magenta, gold] = self.glass().aurora;
        let stops = [(0.0, blue), (0.40, violet), (0.75, magenta), (1.0, gold)];
        let tilt = (w * 20f32.to_radians().tan()).min(h) / 2.0;
        let middle = y + h / 2.0;
        b.line(
            shape,
            1.5,
            &b.linear((x, middle - tilt), (x + w, middle + tilt), &stops)?,
        );
        Ok(())
    }

    /// Around the control that has the keyboard.
    fn ring(&self, shape: Shape) -> Done {
        self.line(shape.around(4.0), 2.0, solid(self.glass().focus))
    }

    fn part(&self, part: &Part, state: &State) -> Done {
        let (g, at) = (self.glass(), boxed(part.at));
        let radius = &g.radius;
        let [x, y, w, h] = at;
        match &part.kind {
            Kind::Panel(radius) => {
                let shape = Shape(at, *radius as f32);
                self.fill(shape, g.panel)?;
                self.luminous(shape)
            }
            Kind::Well(open) => {
                let shape = pill(at);
                self.fill(shape, solid(g.well))?;
                if *open {
                    self.line(shape, 2.0, solid(g.ember))
                } else {
                    self.line(shape, 1.0, g.well_line)
                }
            }
            Kind::Bar => {
                let shape = pill(at);
                self.fill(shape, solid(g.well))?;
                self.line(shape, 1.0, g.well_line)
            }
            Kind::Side => {
                let b = Brush(self.dc);
                let [top, foot] = g.side;
                let shade = b.linear((x, y), (x, y + h), &[(0.0, top), (1.0, foot)])?;
                let shape = Shape(at, radius.panel as f32);
                self.fill(shape, g.panel)?;
                b.fill(shape, &shade);
                self.luminous(shape)
            }
            Kind::Strip => {
                let shape = Shape(at, radius.strip as f32);
                self.fill(shape, solid(g.strip))?;
                self.luminous(shape)
            }
            Kind::Line => self.fill(Shape(at, 0.0), g.line),
            Kind::Mark => self.mark(at),
            Kind::Tile(icon, tone) => self.tile(*icon, *tone, at),
            Kind::Dashes(reached, all) => {
                let left = x + (w - (f32::from(*all) * 36.0 - 8.0)) / 2.0;
                for n in 0..*all {
                    let dash = Shape([left + f32::from(n) * 36.0, y, 28.0, 4.0], 2.0);
                    self.fill(dash, if n < *reached { solid(g.primary) } else { g.dash })?;
                }
                Ok(())
            }
            Kind::Working => {
                let b = Brush(self.dc);
                let Some(clock) = self.clock else {
                    b.fill_within(self.card, at, &b.solid(solid(g.ember))?);
                    return Ok(());
                };
                let long = w * 0.42;
                let left = x - long + (w + long) * (clock / 1.6).fract();
                let (none, full) = (weaker(solid(g.ember), 0), solid(g.ember));
                let glow = b.linear((left, y), (left + long, y), &[(0.0, none), (0.5, full), (1.0, none)])?;
                b.fill_within(self.card, at, &glow);
                Ok(())
            }
            Kind::Time(left) => {
                let all = f32::from(*left).min(1000.0) / 1000.0;
                let edge = |at: [f32; 4], p: Paint| -> Done {
                    let b = Brush(self.dc);
                    b.fill_within(self.card, at, &b.solid(p)?);
                    Ok(())
                };
                edge(at, g.line)?;
                edge([x, y, w * all, h], solid(g.ember))
            }
            Kind::Orb(open) => {
                // A ring of light only while the microphone hears.
                let ring = (w / 8.0).round();
                let ball = [x + ring, y + ring, w - 2.0 * ring, h - 2.0 * ring];
                let (fill, ink) = if *open {
                    self.fill(Shape(at, w / 2.0), weaker(solid(g.ember), 18))?;
                    (solid(g.ember), g.on_ember)
                } else {
                    (g.tile_plain, g.muted)
                };
                self.fill(Shape(ball, ball[2] / 2.0), fill)?;
                self.icon(Icon::Microphone, 13.0, ball, solid(ink))
            }
            Kind::Bars(levels) => {
                let step = layout::BAR_STEP as f32;
                for (n, level) in levels.iter().enumerate() {
                    // Silence is a row of dots.
                    let high = 3.0 + (h - 3.0) * f32::from(*level) / 255.0;
                    let bar = [x + n as f32 * step, y + (h - high) / 2.0, 3.0, high];
                    self.fill(Shape(bar, 1.5), solid(g.ember_text))?;
                }
                Ok(())
            }
            Kind::Text(font, ink) => self.text(&part.text, *font, Fit::Wrap, at, self.ink(*ink)),
            Kind::Middle(font, ink) => self.text(&part.text, *font, Fit::Centre, at, self.ink(*ink)),
            Kind::Sign(icon) => self.icon(*icon, 16.0, at, solid(g.primary)),
            Kind::Receiver => {
                let (name, new) = match part.text.strip_suffix(" (new)") {
                    Some(name) => (name, true),
                    None => (part.text.as_str(), false),
                };
                self.text(name, Font::Heading, Fit::Wrap, at, solid(g.text))?;
                if new {
                    let m = Sizes(self.letters);
                    let from = m.size(Font::Heading, name, part.at[2]).0 + 10;
                    let chip = Part {
                        kind: Kind::Chip(Dot::None),
                        text: "new".into(),
                        on: true,
                        ..part.clone()
                    };
                    let wide = layout::chip_width(&m, "new", Dot::None) as f32;
                    self.chip(&chip, Dot::None, [x + from as f32, y + (h - 20.0) / 2.0, wide, 20.0])?;
                }
                Ok(())
            }
            Kind::Chip(dot) => self.chip(part, *dot, at),
            Kind::Keys => self.keys(part),
            Kind::Main(icon) => self.button(part, state, *icon, true),
            Kind::Quiet(icon) | Kind::QuietSmall(icon) => self.button(part, state, *icon, false),
            Kind::Round(icon) => {
                let shape = Shape(at, w / 2.0);
                self.main_ground(shape, part, state)?;
                let ink = if part.off {
                    self.dim(solid(g.muted))
                } else {
                    solid(g.primary_ink)
                };
                self.icon(*icon, 16.0, lower(at, if state.down { 1.0 } else { 0.0 }), ink)
            }
            Kind::IconButton(icon) => {
                let shape = pill(at);
                if (state.over || state.down) && !part.off {
                    self.fill(shape, if state.down { g.down } else { g.over })?;
                }
                let lit = state.over || self.skin.gray.is_some();
                let pinned = *icon == Icon::Pinned;
                let ink = solid(match pinned {
                    true => g.tile_ink,
                    false if lit => g.text,
                    false => g.muted,
                });
                if pinned {
                    self.fill(shape, g.tile)?;
                }
                // This one fills more of its square than the others.
                let size = if *icon == Icon::Close { 11.0 } else { 14.0 };
                self.icon(*icon, size, at, if part.off { self.dim(ink) } else { ink })?;
                if state.focus { self.ring(shape) } else { Ok(()) }
            }
            Kind::Segment => {
                let shape = pill(at);
                if state.on {
                    self.fill(shape, g.segment)?;
                    self.line(shape, 1.0, g.quiet_line)?;
                } else if state.over && !part.off {
                    self.fill(shape, g.quiet)?;
                }
                let ink = solid(if state.on { g.segment_text } else { g.muted });
                let ink = if part.off { self.dim(ink) } else { ink };
                let locked = part.off.then_some(Icon::Lock);
                self.labelled(&part.text, Font::ButtonSmall, locked, at, ink)?;
                if state.focus { self.ring(shape) } else { Ok(()) }
            }
            Kind::Entry(icon) => {
                let shape = Shape(at, (h / 2.0).min(radius.row as f32));
                if state.on {
                    self.fill(shape, g.panel_strong)?;
                    self.line(shape, 1.0, g.quiet_line)?;
                    self.fill(Shape([x + 5.0, y + (h - 16.0) / 2.0, 3.0, 16.0], 1.5), solid(g.primary))?;
                } else if state.over {
                    self.fill(shape, g.over)?;
                }
                let (font, ink) = if state.on {
                    (Font::Button, Ink::Text)
                } else {
                    (Font::Body, Ink::Muted)
                };
                let ink = self.ink(ink);
                // Only the icon where there is no room for its name.
                let narrow = w < 80.0;
                let icon_at = if narrow { at } else { [x + 14.0, y, 16.0, h] };
                self.icon(*icon, 15.0, icon_at, ink)?;
                if !narrow {
                    let words = [x + 42.0, y + (h - 20.0) / 2.0, w - 50.0, 20.0];
                    self.text(&part.text, font, Fit::Cut, words, ink)?;
                }
                if state.focus {
                    self.ring(shape.inside(4.0))
                } else {
                    Ok(())
                }
            }
            Kind::Filter => {
                let shape = Shape(at, h / 2.0);
                let (fill, ink) = match state {
                    State { on: true, .. } => (g.tile, g.tile_ink),
                    State { over: true, .. } => (g.over, g.muted),
                    _ => (g.quiet, g.muted),
                };
                self.fill(shape, fill)?;
                if state.on {
                    self.chosen(shape)?;
                } else {
                    self.line(shape, 1.0, g.quiet_line)?;
                }
                self.text(&part.text, Font::Caption, Fit::Middle, at, solid(ink))?;
                if state.focus { self.ring(shape) } else { Ok(()) }
            }
            Kind::Row(icon) => {
                let shape = Shape(at, (h / 2.0).min(radius.row as f32));
                if (state.over || state.down) && !part.off {
                    self.fill(shape, if state.down { g.down } else { g.over })?;
                }
                if state.on {
                    self.chosen(shape)?;
                }
                let tone = if state.on { Tone::Good } else { Tone::Off };
                self.tile(*icon, tone, [x + 10.0, y + (h - 32.0) / 2.0, 32.0, 32.0])?;
                let (name, means) = part.text.split_once('\n').unwrap_or((&part.text, ""));
                let (left, wide) = (x + 54.0, w - 54.0 - 44.0);
                let high = if means.is_empty() { 22.0 } else { 40.0 };
                let top = y + (h - high) / 2.0;
                self.text(
                    name,
                    Font::Heading,
                    Fit::Cut,
                    [left, top, wide, 22.0],
                    self.ink(Ink::Text),
                )?;
                self.text(
                    means,
                    Font::Sub,
                    Fit::Cut,
                    [left, top + 22.0, wide, 18.0],
                    self.ink(Ink::Muted),
                )?;
                // The round mark of a choice.
                let round = Shape([x + w - 32.0, y + (h - 18.0) / 2.0, 18.0, 18.0], 9.0);
                if state.on {
                    self.fill(round, solid(g.primary))?;
                    self.fill(round.inside(6.0), solid(g.primary_ink))?;
                } else {
                    self.line(round, 1.5, solid(g.muted))?;
                }
                if state.focus {
                    self.ring(shape.inside(4.0))
                } else {
                    Ok(())
                }
            }
            Kind::Switch => {
                let shape = Shape(at, h / 2.0);
                let (track, knob) = if state.on {
                    (solid(g.primary), solid(g.primary_ink))
                } else {
                    (if state.over { g.over } else { g.quiet }, solid(g.muted))
                };
                let fade = |p| if part.off { self.dim(p) } else { p };
                self.fill(shape, fade(track))?;
                if !state.on {
                    self.line(shape, 1.0, fade(g.quiet_line))?;
                }
                let left = if state.on { x + w - 21.0 } else { x + 3.0 };
                self.fill(Shape([left, y + 3.0, 18.0, 18.0], 9.0), fade(knob))?;
                if state.focus { self.ring(shape) } else { Ok(()) }
            }
            Kind::Field(f) => {
                self.well(pill(at), state)?;
                let font = if f.large { Font::Field } else { Font::Body };
                match state.stand_in.as_deref() {
                    None => Ok(()),
                    Some([]) => self.text(&f.hint, font, Fit::Cut, boxed(part.inside()), solid(g.muted)),
                    Some(lines) => self.stand_in(lines, font, boxed(part.inside())),
                }
            }
            Kind::Area(_) => {
                self.well(Shape(at, radius.lines as f32), state)?;
                if let Some(lines) = &state.stand_in {
                    self.stand_in(lines, Font::Body, boxed(part.inside()))?;
                }
                let Some((from, to)) = state.seen else { return Ok(()) };
                let (top, all) = (y + 14.0, h - 28.0);
                let long = ((to - from) * all).max(24.0);
                let from = (from * all).min(all - long);
                let thumb = [x + w - 6.0 - 8.0, top + from, 4.0, long];
                let ink = weaker(solid(g.muted), if self.skin.gray.is_some() { 100 } else { 45 });
                self.fill(Shape(thumb, 2.0), ink)
            }
        }
    }

    fn well(&self, shape: Shape, state: &State) -> Done {
        let g = self.glass();
        self.fill(shape, solid(g.well))?;
        if state.focus {
            return self.line(shape, 2.0, solid(g.focus));
        }
        self.line(shape, 1.0, g.well_line)
    }

    fn tile(&self, icon: Icon, tone: Tone, at: [f32; 4]) -> Done {
        let (g, side) = (self.glass(), at[2]);
        let (fill, ink) = match tone {
            Tone::Good => (g.tile, g.tile_ink),
            Tone::Waiting => (g.tile_wait, g.waiting_text),
            Tone::Stopped => (g.tile_stop, g.stopped_text),
            Tone::Off => (g.tile_plain, g.muted),
        };
        let (radius, size) = match side {
            48.0.. => (g.radius.tile_hero as f32, 24.0),
            36.0.. => (g.radius.tile as f32, 18.0),
            _ => ((g.radius.tile as f32).min(side * 0.36), 15.0),
        };
        self.fill(Shape(at, radius), fill)?;
        self.icon(icon, size, at, solid(ink))
    }

    fn chip(&self, part: &Part, dot: Dot, at: [f32; 4]) -> Done {
        let (g, shape) = (self.glass(), Shape(at, at[3] / 2.0));
        let (fill, ink) = if part.on {
            (g.tile, g.tile_ink)
        } else {
            (g.quiet, g.muted)
        };
        self.fill(shape, fill)?;
        self.line(shape, 1.0, g.quiet_line)?;
        let mut words = at;
        if dot != Dot::None {
            let [x, y, _, h] = at;
            let round = [x + 10.0, y + (h - 8.0) / 2.0, 8.0, 8.0];
            let color = if dot == Dot::Live {
                // Out and back in 1.2 s.
                let wide = self.clock.map_or(4.0, |clock| {
                    let way = 1.0 - ((clock / 0.6) % 2.0 - 1.0).abs();
                    2.0 + 3.0 * way * way * (3.0 - 2.0 * way)
                });
                self.fill(Shape(round, 4.0).around(wide), weaker(solid(g.ember), 22))?;
                g.ember
            } else {
                g.emerald_text
            };
            self.fill(Shape(round, 4.0), solid(color))?;
            words = [x + 14.0, y, at[2] - 14.0, h];
        }
        self.text(&part.text, Font::Label, Fit::Middle, words, solid(ink))
    }

    fn keys(&self, part: &Part) -> Done {
        let (g, [x, y, w, h]) = (self.glass(), part.at);
        let sizes = Sizes(self.letters);
        let (caps, (rest, left, _)) = layout::key_places(&sizes, &part.text, x);
        for (cap, left, wide) in caps {
            let at = boxed([left, y, wide, h]);
            let shape = Shape(at, g.radius.key_cap as f32);
            self.fill(shape, g.quiet)?;
            self.line(shape, 1.0, g.quiet_line)?;
            self.text(cap, Font::Label, Fit::Middle, at, solid(g.text))?;
        }
        let words = boxed([left, y + (h - 16) / 2, x + w - left + 4, 16]);
        self.text(rest, Font::Caption, Fit::Cut, words, solid(g.muted))
    }

    fn main_ground(&self, shape: Shape, part: &Part, state: &State) -> Done {
        let g = self.glass();
        if part.off {
            self.fill(shape, g.panel)?;
            return self.line(shape, 1.0, g.quiet_line);
        }
        self.fill(shape, solid(g.primary))?;
        // The user's own colours stay as they are.
        if self.skin.gray.is_none() {
            if state.down {
                self.fill(shape, g.on_primary[1])?;
            } else if state.over {
                self.fill(shape, g.on_primary[0])?;
            }
        }
        if state.focus { self.ring(shape) } else { Ok(()) }
    }

    fn button(&self, part: &Part, state: &State, icon: Option<Icon>, main: bool) -> Done {
        let (g, at) = (self.glass(), boxed(part.at));
        let shape = Shape(at, at[3] / 2.0);
        let ink = if main {
            self.main_ground(shape, part, state)?;
            solid(if part.off { g.muted } else { g.primary_ink })
        } else {
            let fade = |p| if part.off { self.dim(p) } else { p };
            let fill = match state {
                _ if part.off => g.quiet,
                State { down: true, .. } => g.down,
                State { over: true, .. } => g.over,
                _ => g.quiet,
            };
            self.fill(shape, fade(fill))?;
            self.line(shape, 1.0, fade(g.quiet_line))?;
            if state.focus {
                self.ring(shape)?;
            }
            fade(solid(g.text))
        };
        let font = if matches!(part.kind, Kind::QuietSmall(_)) {
            Font::ButtonSmall
        } else {
            Font::Button
        };
        let down = if state.down && !part.off { 1.0 } else { 0.0 };
        self.labelled(&part.text, font, icon, lower(at, down), ink)
    }

    /// An icon and words, together in the middle.
    fn labelled(&self, text: &str, font: Font, icon: Option<Icon>, at: [f32; 4], ink: Paint) -> Done {
        let Some(icon) = icon else {
            return self.text(text, font, Fit::Middle, at, ink);
        };
        const ICON: f32 = 14.0;
        const GAP: f32 = 8.0;
        let [x, y, w, h] = at;
        let words = Sizes(self.letters).size(font, text, 1000).0 as f32;
        let left = x + ((w - words - ICON - GAP) / 2.0).max(0.0);
        self.icon(icon, ICON, [left, y, ICON, h], ink)?;
        self.text(text, font, Fit::Middle, [left + ICON + GAP, y, words + 1.0, h], ink)
    }

    /// `assets/parachute/parachute.svg`, a drawing 64 wide.
    fn mark(&self, [x, y, side, _]: [f32; 4]) -> Done {
        let (g, tokens) = (self.glass(), Tokens::get());
        let (ground, ink) = match self.skin.gray {
            Some(_) => (g.primary, g.primary_ink),
            None => (tokens.emerald, tokens.white),
        };
        let unit = side / 64.0;
        self.fill(Shape([x, y, side, side], 15.0 * unit), solid(ground))?;
        let white: ID2D1Brush = Brush(self.dc).solid(solid(ink))?;
        let at = |px: f32, py: f32| {
            let mut e = D2D1_ELLIPSE::default();
            (e.point.X, e.point.Y) = (x + px * unit, y + py * unit);
            e.point
        };
        let mut weight = D2D1_ELLIPSE {
            radiusX: 4.5 * unit,
            radiusY: 4.5 * unit,
            ..Default::default()
        };
        weight.point = at(32.0, 52.0);
        // SAFETY: objects of one factory, used on this thread; structures that
        // outlive the calls.
        unsafe {
            let factory = self.dc.GetFactory()?;
            let canopy = factory.CreatePathGeometry()?;
            let sink = canopy.Open()?;
            sink.BeginFigure(at(10.0, 31.0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: at(54.0, 31.0),
                size: D2D_SIZE_F {
                    width: 22.0 * unit,
                    height: 20.0 * unit,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            for right in [54.0, 43.0, 32.0, 21.0] {
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
                    point1: at(right - 5.5, 26.5),
                    point2: at(right - 11.0, 31.0),
                });
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close()?;
            self.dc.FillGeometry(&canopy, &white, None);
            for from in [10.0, 21.0, 43.0, 54.0] {
                self.dc
                    .DrawLine(at(from, 31.0), at(32.0, 52.0), &white, 2.0 * unit, None);
            }
            self.dc.FillEllipse(&weight, &white);
        }
        Ok(())
    }
}
