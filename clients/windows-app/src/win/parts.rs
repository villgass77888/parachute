//! Paints the parts of a [`Page`](crate::layout::Page), at the places of the
//! real controls (docs/windows-ui-design.md, section 5).

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES1, D2D1_CAP_STYLE_ROUND,
    D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_PARAMETERS1, D2D1_LINE_JOIN_ROUND,
    D2D1_STROKE_STYLE_PROPERTIES, ID2D1DeviceContext,
};

use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use super::glass::{Brush, Shape};
use super::letters::{Fit, Letters};
use crate::ghost;
use crate::glass::Icon;
use crate::layout::{self, Dot, Font, Have, Ink, Kind, Measure, Part, Place, Tone};
use crate::models::Mark;
use crate::motion::{self, Lively, Pose, React, Store, Truth};
use crate::theme::{Glass, Paint, Rgb, Skin, Theme};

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
    /// What is on its way. None: everything is where it goes, and no light is
    /// at the pointer.
    pub store: Option<&'a Store>,
}

/// What a part does when it is touched. `group`: the first one of its group.
fn react(kind: &Kind, group: i32) -> React {
    match kind {
        k if k.is_button() => React::Button,
        Kind::Filter | Kind::Pick(_) => React::Pick,
        Kind::Segment | Kind::Entry(_) => React::Member(group),
        Kind::Row(_) | Kind::Model(_) => React::Model,
        Kind::Switch => React::Switch,
        _ => React::Nothing,
    }
}

fn truth(part: &Part, state: &State, group: i32, press: Option<(f32, f32)>) -> Truth {
    let (icon, what) = match &part.kind {
        Kind::Main(Some(i)) | Kind::Quiet(Some(i)) | Kind::QuietSmall(Some(i)) => (i.code(), 0),
        Kind::Round(i) | Kind::IconButton(i) => (i.code(), 0),
        // The same number is another one's on another page.
        Kind::Row(_) | Kind::Model(_) => (0, motion::what(part.text.split('\n').next().unwrap_or_default())),
        Kind::Filter | Kind::Pick(_) | Kind::Segment => (0, motion::what(&part.text)),
        _ => (0, 0),
    };
    Truth {
        id: part.id,
        react: react(&part.kind, group),
        at: part.at,
        over: state.over,
        down: state.down,
        on: state.on,
        off: part.off,
        focus: state.focus,
        press,
        icon,
        what,
    }
}

/// What is true of each part. `press`: where the pointer is, if its button is
/// down.
pub fn truths(parts: &[Part], states: &[State], press: Option<(f32, f32)>) -> Vec<Truth> {
    let mut group: Option<(Kind, i32)> = None;
    let of = |(part, state): (&Part, &State)| {
        // Choices of one kind, one after the other, are one group.
        let class = match part.kind {
            Kind::Segment => Some(Kind::Segment),
            Kind::Entry(_) => Some(Kind::Side),
            _ => None,
        };
        group = class.map(|class| match group.take() {
            Some((same, first)) if same == class => (same, first),
            _ => (class, part.id),
        });
        truth(part, state, group.as_ref().map_or(layout::PLAIN, |g| g.1), press)
    };
    parts.iter().zip(states).map(of).collect()
}

/// `b` over the place of `a`, as far as `t` says.
fn blend(a: Paint, b: Paint, t: f32) -> Paint {
    if t <= 0.0 {
        return a;
    }
    if t >= 1.0 {
        return b;
    }
    let of = |p: Paint| {
        let [r, g, b] = [p.rgb.0, p.rgb.1, p.rgb.2].map(|v| f32::from(v) / 255.0);
        [r, g, b, f32::from(p.alpha) / 1000.0]
    };
    let [r, g, blue, alpha] = motion::mix(of(a), of(b), t);
    let byte = |v: f32| (v * 255.0).round() as u8;
    Paint {
        rgb: Rgb(byte(r), byte(g), byte(blue)),
        alpha: (alpha * 1000.0).round() as u16,
    }
}

fn times(p: Paint, by: f32) -> Paint {
    Paint {
        alpha: (f32::from(p.alpha) * by).round().clamp(0.0, 1000.0) as u16,
        ..p
    }
}

fn none(p: Paint) -> Paint {
    Paint { alpha: 0, ..p }
}

/// The emerald bar at the left of a plate at rest.
fn bar_of([x, y, _, h]: [f32; 4]) -> [f32; 4] {
    [x + 5.0, y + (h - 16.0) / 2.0, 3.0, 16.0]
}

fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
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
        self.lights(parts, states)?;
        let all = || parts.iter().zip(states);
        for (part, state) in all().filter(|(p, _)| p.kind.is_ground()) {
            self.arriving(part, parts, || self.part(part, state))?;
        }
        for (part, state) in all().filter(|(p, _)| !p.kind.is_ground()) {
            self.arriving(part, parts, || self.part(part, state))?;
        }
        Ok(())
    }

    /// One that comes in with its page is only partly there, and a little lower
    /// than it will be.
    fn arriving(&self, part: &Part, page: &[Part], draw: impl FnOnce() -> Done) -> Done {
        let known = self.store.and_then(|store| match store.of(part.id) {
            Some(life) => life.enter,
            None => store.enters(part.at).filter(|_| !layout::steady(part, page)),
        });
        let Some(enter) = known else { return draw() };
        let (seen, low) = motion::arrives(&enter, part.kind.is_used());
        if seen <= 0.0 {
            return Ok(());
        }
        // Its ring, and light around it, lie outside its place.
        let Shape([x, y, w, h], _) = Shape(boxed(part.at), 0.0).around(16.0);
        let mut layer = D2D1_LAYER_PARAMETERS1 {
            contentBounds: D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            },
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            opacity: seen,
            ..Default::default()
        };
        (layer.maskTransform.M11, layer.maskTransform.M22) = (1.0, 1.0);
        // SAFETY: structures that outlive the calls; the layer and the place
        // are given back below.
        unsafe {
            let mut before = Default::default();
            self.dc.GetTransform(&mut before);
            let mut now = before;
            (now.M31, now.M32) = (before.M31 + low * before.M21, before.M32 + low * before.M22);
            self.dc.SetTransform(&now);
            self.dc.PushLayer(&layer, None);
            let done = draw();
            self.dc.PopLayer();
            self.dc.SetTransform(&before);
            done
        }
    }

    /// The light at the pointer, and around the part under it: below all parts,
    /// so that it is seen between them and never on words.
    fn lights(&self, parts: &[Part], states: &[State]) -> Done {
        let (g, b) = (self.glass(), Brush(self.dc));
        let Some(store) = self.store else { return Ok(()) };
        if let Some(light) = store.light() {
            let stops = motion::WASH.map(|(at, strong)| (at, times(g.light, strong * light.strength)));
            let wide = light.wash();
            b.fill(self.card, &b.round(light.at, (wide, wide), &stops)?);
        }
        for (part, _) in parts.iter().zip(states) {
            let Some(glow) = store.of(part.id).map(Lively::glow).filter(|glow| *glow > 0.0) else {
                continue;
            };
            let color = match part.kind {
                Kind::Main(_) | Kind::Round(_) => solid(g.primary),
                _ => self.hue(motion::across(part.at, self.card.0[2] as i32)),
            };
            for (out, wide, strong) in motion::GLOW {
                let shape = self.shape(part).around(out + wide / 2.0);
                self.line(shape, wide, times(color, strong * glow))?;
            }
        }
        self.edge(self.card)
    }

    /// The colour of light at `x` across the window, of 1.
    fn hue(&self, x: f32) -> Paint {
        let [_, blue, violet, magenta, _] = self.glass().aurora;
        let parts = motion::hue(x).into_iter().zip([blue, violet, magenta]);
        let [mut r, mut g, mut b] = [0.0; 3];
        for (much, Paint { rgb: color, .. }) in parts {
            r += much * f32::from(color.0);
            g += much * f32::from(color.1);
            b += much * f32::from(color.2);
        }
        solid(Rgb(r.round() as u8, g.round() as u8, b.round() as u8))
    }

    /// The light at the pointer on the edge of a shape near it.
    fn edge(&self, shape: Shape) -> Done {
        let Some(light) = self.store.and_then(Store::light) else {
            return Ok(());
        };
        if !light.reaches(shape.0.map(|v| v as i32)) {
            return Ok(());
        }
        let peak = motion::EDGE_PEAK[usize::from(self.skin.theme == Theme::Light)];
        let color = self.hue(light.at.0 / self.card.0[2].max(1.0));
        let stops = motion::EDGE.map(|(at, strong)| (at, times(color, strong * peak * light.strength)));
        let (b, wide) = (Brush(self.dc), light.edge());
        b.line(shape, 1.5, &b.round(light.at, (wide, wide), &stops)?);
        Ok(())
    }

    /// The light from where a part was pressed, on its ground and its rim.
    fn press(&self, shape: Shape, life: &Lively, main: bool) -> Done {
        let Some(ring) = life.ring() else { return Ok(()) };
        let g = self.glass();
        let light = self.skin.theme == Theme::Light;
        let (body, rim) = motion::peaks(main, light);
        let body = body * life.body();
        let crest = solid(g.prism.crest);
        let [_, blue, violet, ..] = g.aurora.map(|p| solid(p.rgb));
        let colors = if main {
            [crest; 5]
        } else {
            [violet, violet, blue, crest, crest]
        };
        // White on emerald would take the words with it.
        let ground = if main && light { [solid(g.text); 5] } else { colors };
        let (b, wide) = (Brush(self.dc), ring.reach());
        let brush = |colors: [Paint; 5], most: f32| {
            let stops = ring.stops();
            let stops: Vec<_> = stops
                .iter()
                .zip(colors)
                .map(|((at, a), c)| (*at, times(c, a * most)))
                .collect();
            b.round(ring.from, (wide, wide), &stops)
        };
        if body > 0.0 {
            b.fill(shape, &brush(ground, body)?);
        }
        b.line(shape, 1.5, &brush(colors, rim)?);
        Ok(())
    }

    /// Everything `draw` paints is so large around `middle`, and turned.
    fn posed(&self, (mx, my): (f32, f32), (across, down): (f32, f32), turn: f32, draw: impl FnOnce() -> Done) -> Done {
        if (across, down, turn) == (1.0, 1.0, 0.0) {
            return draw();
        }
        let (sin, cos) = turn.to_radians().sin_cos();
        let [a, b, c, d] = [cos * across, sin * across, -sin * down, cos * down];
        let (x, y) = (mx - mx * a - my * c, my - mx * b - my * d);
        // SAFETY: valid pointers to a structure that outlives the calls.
        unsafe {
            let mut before = Default::default();
            self.dc.GetTransform(&mut before);
            let mut now = before;
            (now.M11, now.M12) = (a * before.M11 + b * before.M21, a * before.M12 + b * before.M22);
            (now.M21, now.M22) = (c * before.M11 + d * before.M21, c * before.M12 + d * before.M22);
            now.M31 = x * before.M11 + y * before.M21 + before.M31;
            now.M32 = x * before.M12 + y * before.M22 + before.M32;
            self.dc.SetTransform(&now);
            let done = draw();
            self.dc.SetTransform(&before);
            done
        }
    }

    /// An icon that may be on its way from another one.
    fn living_icon(&self, life: &Lively, icon: Icon, size: f32, at: [f32; 4], p: Paint) -> Done {
        let Some((before, old, new)) = life.swap() else {
            return match icon {
                Icon::Tick => self.tick(1.0, size, at, p),
                _ => self.icon(icon, size, at, p),
            };
        };
        let posed = |code: u16, pose: Pose| {
            self.posed(middle(at), (pose.scale, pose.scale), pose.turn, || {
                let brush = Brush(self.dc).solid(times(p, pose.alpha))?;
                self.letters.sign(self.dc, code, size, at, &brush)
            })
        };
        if before != 0 {
            posed(before, old)?;
        }
        match icon {
            // It is drawn, as with a pen.
            Icon::Tick => self.tick(new.alpha, size, at, p),
            _ => posed(icon.code(), new),
        }
    }

    /// So much of a tick, in the middle of its place.
    fn tick(&self, part: f32, size: f32, at: [f32; 4], p: Paint) -> Done {
        if part <= 0.0 {
            return Ok(());
        }
        let (mx, my) = middle(at);
        let point = |(x, y): (f32, f32)| {
            let mut e = D2D1_ELLIPSE::default();
            (e.point.X, e.point.Y) = (mx + (x - 0.5) * size, my + (y - 0.5) * size);
            e.point
        };
        let line = motion::tick_line(part);
        let brush = Brush(self.dc).solid(p)?;
        let ends = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 1.0,
            ..Default::default()
        };
        // SAFETY: objects of one factory, used on this thread; structures that
        // outlive the calls.
        unsafe {
            let factory = self.dc.GetFactory()?;
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(line[0]), D2D1_FIGURE_BEGIN_HOLLOW);
            for next in &line[1..] {
                sink.AddLine(point(*next));
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            let round = factory.CreateStrokeStyle(&ends, None)?;
            self.dc.DrawGeometry(&path, &brush, size / 8.0, &round);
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

    /// The shape a used part has at rest.
    fn shape(&self, part: &Part) -> Shape {
        let at = boxed(part.at);
        match part.kind {
            Kind::Entry(_) | Kind::Row(_) => Shape(at, (at[3] / 2.0).min(self.glass().radius.row as f32)),
            Kind::Round(_) => Shape(at, at[2] / 2.0),
            Kind::IconButton(_) | Kind::Segment => pill(at),
            _ => Shape(at, at[3] / 2.0),
        }
    }

    /// What lies under the chosen one of a group.
    fn plate(&self, kind: &Kind, at: [f32; 4], bar: [f32; 4], seen: f32) -> Done {
        let g = self.glass();
        if matches!(kind, Kind::Segment) {
            let shape = pill(at);
            self.fill(shape, times(g.segment, seen))?;
            return self.line(shape, 1.0, times(g.quiet_line, seen));
        }
        let shape = Shape(at, (at[3] / 2.0).min(g.radius.row as f32));
        self.fill(shape, times(g.panel_strong, seen))?;
        self.line(shape, 1.0, times(g.quiet_line, seen))?;
        self.fill(Shape(bar, 1.5), times(solid(g.primary), seen))
    }

    /// Before the first of a group: its plate, wherever that is now.
    fn plates(&self, part: &Part, state: &State) -> Done {
        let moving = self.store.map(|store| store.plate(part.id));
        if let Some(plate) = moving.flatten() {
            if let Some((at, seen)) = plate.leaving() {
                self.plate(&part.kind, at, bar_of(at), seen)?;
            }
            let (at, seen) = plate.now();
            return self.plate(&part.kind, at, plate.mark(), seen);
        }
        if self.store.is_none() && state.on {
            let at = boxed(part.at);
            return self.plate(&part.kind, at, bar_of(at), 1.0);
        }
        Ok(())
    }

    /// The colours around what is chosen. They go round it once when it is
    /// chosen, then they rest. A mark beside it says it too.
    fn chosen(&self, shape: Shape, life: &Lively) -> Done {
        let (b, Shape([_, _, w, h], _)) = (Brush(self.dc), shape);
        let [_, blue, violet, magenta, gold] = self.glass().aurora.map(|p| times(p, life.chosen()));
        let stops = [(0.0, blue), (0.40, violet), (0.75, magenta), (1.0, gold)];
        let tilt = (w * 20f32.to_radians().tan()).min(h) / 2.0;
        // The ends stay where the shape ends, in whatever direction they are.
        let reach = |a: f32| (a.cos() * w).abs() + (a.sin() * h).abs();
        let rest = tilt.atan2(w / 2.0);
        let turned = rest + life.turned() * std::f32::consts::TAU;
        let long = (w / 2.0).hypot(tilt) * reach(turned) / reach(rest).max(1.0);
        let ((x, y), (dx, dy)) = (middle(shape.0), (long * turned.cos(), long * turned.sin()));
        b.line(shape, 1.5, &b.linear((x - dx, y - dy), (x + dx, y + dy), &stops)?);
        Ok(())
    }

    /// Around the control that has the keyboard.
    fn ring(&self, shape: Shape) -> Done {
        self.line(shape.around(4.0), 2.0, solid(self.glass().focus))
    }

    fn part(&self, part: &Part, state: &State) -> Done {
        let known = self.store.and_then(|store| store.of(part.id));
        let still = || Lively::still(&truth(part, state, layout::PLAIN, None));
        let life = known.cloned().unwrap_or_else(still);
        // It lies under all of them: it does not go down with the first.
        if matches!(part.kind, Kind::Segment | Kind::Entry(_)) {
            self.plates(part, state)?;
        }
        self.posed(middle(boxed(part.at)), life.squash(), 0.0, || {
            self.inner(part, state, &life)
        })?;
        // It stays where the control is.
        match &part.kind {
            _ if !state.focus => Ok(()),
            Kind::Entry(_) | Kind::Row(_) => self.ring(self.shape(part).inside(4.0)),
            Kind::Field(_) | Kind::Area(_) => Ok(()),
            k if k.is_used() && !(part.off && k.is_button()) => self.ring(self.shape(part)),
            _ => Ok(()),
        }
    }

    fn inner(&self, part: &Part, state: &State, life: &Lively) -> Done {
        let (g, at) = (self.glass(), boxed(part.at));
        // Words and icons go down with what they are on; where nothing gets
        // smaller they show the press by going down alone.
        let low = match life.squash() {
            (1.0, 1.0) if !part.off => life.pressed(),
            _ => 0.0,
        };
        let muted = |on: bool| {
            if on {
                solid(g.text)
            } else {
                blend(solid(g.muted), solid(g.text), life.words())
            }
        };
        let radius = &g.radius;
        let [x, y, w, h] = at;
        match &part.kind {
            Kind::Panel(radius) => {
                let shape = Shape(at, *radius as f32);
                self.fill(shape, g.panel)?;
                self.luminous(shape)?;
                self.edge(shape)
            }
            Kind::Well(open) => {
                let shape = pill(at);
                self.fill(shape, solid(g.well))?;
                if *open {
                    self.line(shape, 2.0, solid(g.ember))
                } else {
                    self.line(shape, 1.0, g.well_line)?;
                    self.edge(shape)
                }
            }
            Kind::Bar => {
                let shape = pill(at);
                self.fill(shape, solid(g.well))?;
                self.line(shape, 1.0, g.well_line)?;
                self.edge(shape)
            }
            Kind::Side => {
                let b = Brush(self.dc);
                let [top, foot] = g.side;
                let shade = b.linear((x, y), (x, y + h), &[(0.0, top), (1.0, foot)])?;
                let shape = Shape(at, radius.panel as f32);
                self.fill(shape, g.panel)?;
                b.fill(shape, &shade);
                self.luminous(shape)?;
                self.edge(shape)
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
            Kind::Spot => self.fill(Shape(at, w / 2.0), solid(g.waiting_text)),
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
            Kind::Main(icon) => self.button(part, life, *icon, true, low),
            Kind::Quiet(icon) | Kind::QuietSmall(icon) => self.button(part, life, *icon, false, low),
            Kind::Round(icon) => {
                let shape = self.shape(part);
                self.main_ground(shape, part, life)?;
                let ink = if part.off {
                    self.dim(solid(g.muted))
                } else {
                    solid(g.primary_ink)
                };
                self.living_icon(life, *icon, 16.0, lower(at, low), ink)
            }
            Kind::IconButton(icon) => {
                let shape = self.shape(part);
                let pinned = *icon == Icon::Pinned;
                if pinned {
                    self.fill(shape, g.tile)?;
                }
                let over = blend(none(g.over), g.over, life.bright());
                self.fill(shape, blend(over, g.down, life.pressed()))?;
                self.press(shape, life, false)?;
                let ink = match pinned {
                    true => solid(g.tile_ink),
                    false => muted(self.skin.gray.is_some()),
                };
                // This one fills more of its square than the others.
                let size = if *icon == Icon::Close { 11.0 } else { 14.0 };
                self.living_icon(life, *icon, size, at, if part.off { self.dim(ink) } else { ink })
            }
            Kind::Segment => {
                let shape = self.shape(part);
                if !state.on {
                    let over = blend(none(g.quiet), g.quiet, life.bright());
                    self.fill(shape, blend(over, g.down, life.pressed()))?;
                }
                self.press(shape, life, false)?;
                let ink = blend(muted(false), solid(g.segment_text), life.chosen());
                let ink = if part.off { self.dim(ink) } else { ink };
                let locked = part.off.then_some(Icon::Lock);
                self.labelled(&part.text, Font::ButtonSmall, locked, at, ink, None)
            }
            Kind::Entry(icon) => {
                let shape = self.shape(part);
                if !state.on {
                    let over = blend(none(g.over), g.over, life.bright());
                    self.fill(shape, blend(over, g.down, life.pressed()))?;
                }
                self.press(shape, life, false)?;
                let font = if state.on { Font::Button } else { Font::Body };
                let ink = muted(state.on);
                // Only the icon where there is no room for its name.
                let narrow = w < 80.0;
                let icon_at = if narrow { at } else { [x + 14.0, y, 16.0, h] };
                self.icon(*icon, 15.0, icon_at, ink)?;
                if narrow {
                    return Ok(());
                }
                let words = [x + 42.0, y + (h - 20.0) / 2.0, w - 50.0, 20.0];
                self.text(&part.text, font, Fit::Cut, words, ink)
            }
            Kind::Filter => {
                self.chip_ground(part, life)?;
                if state.on {
                    self.chosen(self.shape(part), life)?;
                }
                let ink = blend(muted(false), solid(g.tile_ink), life.chosen());
                self.text(&part.text, Font::Caption, Fit::Middle, lower(at, low), ink)
            }
            Kind::Row(icon) => {
                let shape = self.shape(part);
                if !part.off {
                    let over = blend(none(g.over), g.over, life.bright());
                    self.fill(shape, blend(over, g.down, life.pressed()))?;
                }
                self.press(shape, life, false)?;
                if state.on {
                    self.chosen(shape, life)?;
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
                let under = [left, top + 22.0, wide, 18.0];
                self.text(means, Font::Sub, Fit::Cut, under, muted(false))?;
                let round = [x + w - 32.0, y + (h - 18.0) / 2.0, 18.0, 18.0];
                self.round_mark(round, life, muted(false))
            }
            Kind::Pick(have) => {
                let shape = self.shape(part);
                self.chip_ground(part, life)?;
                let ink = blend(muted(false), solid(g.tile_ink), life.chosen());
                let ink = if part.off { self.dim(ink) } else { ink };
                let mut words = lower(at, low);
                if *have != Have::Plain {
                    let dot = Shape([x + 14.0, y + (h - 8.0) / 2.0, 8.0, 8.0], 4.0);
                    match have {
                        Have::Yes => self.fill(dot, solid(g.emerald_text))?,
                        Have::Unknown => self.fill(dot, solid(g.stopped_text))?,
                        _ => self.line(dot, 1.5, ink)?,
                    }
                    words = [words[0] + 16.0, words[1], w - 16.0, h];
                }
                let locked = part.off.then_some(Icon::Lock);
                self.labelled(&part.text, Font::ButtonSmall, locked, words, ink, None)?;
                if state.on { self.chosen(shape, life) } else { Ok(()) }
            }
            Kind::Model(mark) => {
                let shape = self.shape(part);
                self.chip_ground(part, life)?;
                if state.on {
                    self.chosen(shape, life)?;
                }
                let round = [x + w - 34.0, y + (h - 18.0) / 2.0, 18.0, 18.0];
                let mut end = round[0] - 12.0;
                if let Some(words) = mark.words() {
                    let wide = layout::chip_width(&Sizes(self.letters), words, Dot::None) as f32;
                    end -= wide;
                    self.tag(words, *mark, [end, y + (h - 20.0) / 2.0, wide, 20.0])?;
                    end -= 12.0;
                }
                let (name, means) = part.text.split_once('\n').unwrap_or((&part.text, ""));
                let (left, wide) = (x + 20.0, end - x - 20.0);
                let high = if means.is_empty() { 22.0 } else { 38.0 };
                let top = y + low + (h - high) / 2.0;
                self.text(name, Font::Heading, Fit::Cut, [left, top, wide, 22.0], solid(g.text))?;
                let under = blend(muted(false), solid(g.tile_ink), life.chosen());
                self.text(means, Font::Caption, Fit::Cut, [left, top + 21.0, wide, 16.0], under)?;
                self.mark_ground(round, life, muted(false))?;
                self.tick(life.tick(), 11.0, round, times(solid(g.primary_ink), life.chosen()))
            }
            Kind::Switch => {
                let (shape, knob) = (self.shape(part), life.knob());
                let off = blend(g.quiet, g.over, life.bright());
                let track = blend(off, solid(g.primary), knob.on);
                let fade = |p| if part.off { self.dim(p) } else { p };
                self.fill(shape, fade(track))?;
                self.line(shape, 1.0, fade(times(g.quiet_line, life.line() * (1.0 - knob.on))))?;
                self.edge(shape)?;
                let ball = blend(solid(g.muted), solid(g.primary_ink), knob.on);
                self.fill(Shape([knob.left, y + 3.0, knob.width, 18.0], 9.0), fade(ball))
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

    /// Under a choice that is a pill of its own.
    fn chip_ground(&self, part: &Part, life: &Lively) -> Done {
        let (g, shape) = (self.glass(), self.shape(part));
        let over = blend(g.quiet, g.over, life.bright());
        let fill = blend(blend(over, g.down, life.pressed()), g.tile, life.chosen());
        self.fill(shape, if part.off { weaker(fill, 50) } else { fill })?;
        self.line(shape, 1.0, times(g.quiet_line, life.line() * (1.0 - life.chosen())))?;
        self.edge(shape)?;
        self.press(shape, life, false)
    }

    /// The round mark of a choice.
    fn round_mark(&self, at: [f32; 4], life: &Lively, ink: Paint) -> Done {
        self.mark_ground(at, life, ink)?;
        let ((mx, my), dot) = (middle(at), life.dot());
        let dot = Shape([mx - dot, my - dot, 2.0 * dot, 2.0 * dot], dot);
        self.fill(dot, solid(self.glass().primary_ink))
    }

    fn mark_ground(&self, at: [f32; 4], life: &Lively, ink: Paint) -> Done {
        let round = Shape(at, at[2] / 2.0);
        self.line(round, 1.5, times(ink, 1.0 - life.chosen()))?;
        self.fill(round, times(solid(self.glass().primary), life.chosen()))
    }

    /// What Casper knows about a model, in a word.
    fn tag(&self, words: &str, mark: Mark, at: [f32; 4]) -> Done {
        let (g, shape) = (self.glass(), Shape(at, at[3] / 2.0));
        let (fill, ink) = match mark {
            Mark::Best | Mark::Passed => (g.tile, g.tile_ink),
            Mark::Failed => (g.tile_stop, g.stopped_text),
            Mark::Typed | Mark::None => (g.quiet, g.muted),
        };
        self.fill(shape, fill)?;
        self.line(shape, 1.0, g.quiet_line)?;
        self.text(words, Font::Label, Fit::Middle, at, solid(ink))
    }

    fn well(&self, shape: Shape, state: &State) -> Done {
        let g = self.glass();
        self.fill(shape, solid(g.well))?;
        if state.focus {
            return self.line(shape, 2.0, solid(g.focus));
        }
        self.line(shape, 1.0, g.well_line)?;
        self.edge(shape)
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
        self.edge(Shape(at, radius))?;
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

    fn main_ground(&self, shape: Shape, part: &Part, life: &Lively) -> Done {
        let g = self.glass();
        if part.off {
            self.fill(shape, g.panel)?;
            return self.line(shape, 1.0, g.quiet_line);
        }
        self.fill(shape, solid(g.primary))?;
        // The user's own colours stay as they are.
        if self.skin.gray.is_none() {
            let [over, down] = g.on_primary;
            self.fill(
                shape,
                blend(blend(none(over), over, life.bright()), down, life.pressed()),
            )?;
            self.press(shape, life, true)?;
        }
        Ok(())
    }

    fn button(&self, part: &Part, life: &Lively, icon: Option<Icon>, main: bool, low: f32) -> Done {
        let (g, at) = (self.glass(), boxed(part.at));
        let shape = self.shape(part);
        let ink = if main {
            self.main_ground(shape, part, life)?;
            solid(if part.off { g.muted } else { g.primary_ink })
        } else {
            let fade = |p| if part.off { self.dim(p) } else { p };
            let fill = blend(blend(g.quiet, g.over, life.bright()), g.down, life.pressed());
            self.fill(shape, fade(fill))?;
            self.line(shape, 1.0, fade(times(g.quiet_line, life.line())))?;
            self.edge(shape)?;
            self.press(shape, life, false)?;
            fade(solid(g.text))
        };
        let font = if matches!(part.kind, Kind::QuietSmall(_)) {
            Font::ButtonSmall
        } else {
            Font::Button
        };
        self.labelled(&part.text, font, icon, lower(at, low), ink, Some(life))
    }

    /// An icon and words, together in the middle.
    fn labelled(
        &self,
        text: &str,
        font: Font,
        icon: Option<Icon>,
        at: [f32; 4],
        ink: Paint,
        life: Option<&Lively>,
    ) -> Done {
        let Some(icon) = icon else {
            return self.text(text, font, Fit::Middle, at, ink);
        };
        const ICON: f32 = 14.0;
        const GAP: f32 = 8.0;
        let [x, y, w, h] = at;
        let words = Sizes(self.letters).size(font, text, 1000).0 as f32;
        let left = x + ((w - words - ICON - GAP) / 2.0).max(0.0);
        let place = [left, y, ICON, h];
        match life {
            Some(life) => self.living_icon(life, icon, ICON, place, ink)?,
            None => self.icon(icon, ICON, place, ink)?,
        }
        self.text(text, font, Fit::Middle, [left + ICON + GAP, y, words + 1.0, h], ink)
    }

    /// Casper as he is on the screen; `assets/parachute/make_icons.py` made the
    /// picture.
    fn mark(&self, at: [f32; 4]) -> Done {
        const SIDE: u32 = 128;
        const MARK: &[u8; (SIDE * SIDE * 4) as usize] = include_bytes!("../../../../assets/parachute/mark.bgra");
        if self.skin.gray.is_some() {
            return self.plain_mark(at);
        }
        let [x, y, side, _] = at;
        let to = D2D_RECT_F {
            left: x,
            top: y,
            right: x + side,
            bottom: y + side,
        };
        let kind = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let size = D2D_SIZE_U {
            width: SIDE,
            height: SIDE,
        };
        // SAFETY: as many bytes as the size says, and structures that outlive
        // the calls.
        unsafe {
            let picture = self
                .dc
                .CreateBitmap(size, Some(MARK.as_ptr().cast()), SIDE * 4, &kind)?;
            let smooth = D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
            self.dc.DrawBitmap(&picture, Some(&to), 1.0, smooth, None, None);
        }
        Ok(())
    }

    /// In the user's own colours: its outline.
    fn plain_mark(&self, [x, y, side, _]: [f32; 4]) -> Done {
        let g = self.glass();
        let (ground, ink) = (g.primary, g.primary_ink);
        let unit = side / 64.0;
        self.fill(Shape([x, y, side, side], 15.0 * unit), solid(ground))?;
        let part = 0.66 * unit;
        let at = |p: (f32, f32)| (x + side / 2.0 + p.0 * part, y + side / 2.0 + (p.1 + 1.5) * part);
        let fill = |points: Vec<(f32, f32)>, paint: Paint| -> Done {
            let points: Vec<_> = points.into_iter().map(at).collect();
            let shape = super::ghost::path(self.dc, &points, true)?;
            let brush = Brush(self.dc).solid(paint)?;
            // SAFETY: objects of one factory, used on this thread.
            unsafe { self.dc.FillGeometry(&shape, &brush, None) };
            Ok(())
        };
        let on_edge = |points: Vec<(f32, f32)>| points.into_iter().map(|p| (p.0, p.1 + 20.0)).collect::<Vec<_>>();
        let body = ghost::peeking().into_iter().map(|p| (p.0, p.1.min(2.0)));
        fill(on_edge(body.collect()), solid(ink))?;
        for eye in [-9.4, 9.4] {
            fill(on_edge(ghost::oval((eye, -24.0), (6.4, 8.6))), solid(ground))?;
            fill(on_edge(ghost::oval((eye - 1.6, -26.6), (2.2, 2.8))), solid(ink))?;
        }
        for hand in [-24.0, 24.0] {
            for finger in [-5.4, 0.0, 5.4] {
                let x = hand + finger;
                fill(on_edge(ghost::limb((x, 5.0), (x, -5.0), 3.4)), solid(ground))?;
                fill(on_edge(ghost::limb((x, 5.0), (x, -5.0), 2.3)), solid(ink))?;
            }
        }
        Ok(())
    }
}
