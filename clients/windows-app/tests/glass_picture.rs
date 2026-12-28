//! The glass look as it is really painted, looked at point by point. No window
//! and no screen: this runs with every other test.
#![cfg(windows)]

#[path = "common/picture.rs"]
mod picture;

use freefall_windows_app::glass::{Device, Icon};
use freefall_windows_app::layout::{self, Dot, Field, Font, Ink, Kind, Page, Part, Tone};
use freefall_windows_app::motion::{Calm, Flags, Newcomer, Store};
use freefall_windows_app::theme::{Glass, Paint, Rgb, Skin, SystemColors, Theme, contrast};
use freefall_windows_app::win::glass::{Brush, Card, Devices, Glowing, REACH, Shape, grain, plain_card};
use freefall_windows_app::win::letters::{Fit, Letters};
use freefall_windows_app::win::parts::{Painter, State, truths};
use picture::Picture;
use windows::Win32::Graphics::Direct2D::{ID2D1Brush, ID2D1DeviceContext};

/// Of the cards here, at 96 DPI.
const SIZE: (f32, f32) = (440.0, 300.0);
const BOTH: [Theme; 2] = [Theme::Dark, Theme::Light];
/// The light at rest, and what comes on top of it while something is live.
const EVERY: [(Theme, bool); 4] = [
    (Theme::Dark, false),
    (Theme::Dark, true),
    (Theme::Light, false),
    (Theme::Light, true),
];

/// With a graphics card, if there is one, and without.
fn devices() -> Vec<Devices> {
    let both = [Device::Software, Device::Hardware];
    let all: Vec<_> = both.into_iter().filter_map(|d| Devices::of(d).ok()).collect();
    assert!(!all.is_empty());
    all
}

fn rgb([b, g, r, _]: [u8; 4]) -> Rgb {
    Rgb(r, g, b)
}

fn card(d: &Devices, theme: Theme, dpi: u32) -> Picture {
    let scale = |v: f32| (v * dpi as f32 / 96.0) as u32;
    let card = Card {
        shape: Shape([0.0, 0.0, SIZE.0, SIZE.1], 28.0),
        theme,
        calm: false,
        alone: false,
        tint: 1000,
    };
    Picture::draw(d, (scale(SIZE.0), scale(SIZE.1)), dpi, |dc| card.paint(dc, &grain(dc)?))
}

#[test]
fn text_can_be_read_at_every_point_of_a_card() {
    for d in devices() {
        for theme in BOTH {
            for dpi in [96, 144] {
                let (g, p) = (Glass::get(theme), card(&d, theme, dpi));
                assert_eq!(p.at(0, 0), [0; 4], "a corner is not part of it");
                // No text is this near to the edge.
                for y in 4..p.height - 4 {
                    for x in 4..p.width - 4 {
                        let point = p.at(x, y);
                        let in_corner = x.min(p.width - 1 - x) + y.min(p.height - 1 - y) < 40;
                        if in_corner {
                            continue;
                        }
                        assert_eq!(point[3], 255, "nothing shows through at {x} {y}");
                        for text in [g.text, g.muted] {
                            let c = contrast(text, rgb(point));
                            assert!(c >= 4.5, "{theme:?} at {x} {y}: {c:.2} on {point:?}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_card_is_lit_from_one_corner() {
    for d in devices() {
        for theme in BOTH {
            let p = card(&d, theme, 96);
            let green = |[_, g, r, _]: [u8; 4]| i32::from(g) - i32::from(r);
            let (lit, dim) = (green(p.at(40, 30)), green(p.at(p.width - 40, p.height - 30)));
            // All of its light is blue; the light card has a white sheen over most of it.
            let more = if theme == Theme::Dark { 3 } else { 1 };
            assert!(lit >= dim + more, "{theme:?}: {lit} and {dim}");
        }
    }
}

fn light(d: &Devices, theme: Theme, more: bool, half: bool) -> Picture {
    let side = |v: f32| v as u32 + 2 * REACH as u32;
    let glow = Glowing {
        card: SIZE,
        radius: 28.0,
        theme,
        more,
        half,
    };
    Picture::draw(d, (side(SIZE.0), side(SIZE.1)), 96, |dc| glow.paint(dc))
}

#[test]
fn the_light_is_around_the_card_and_never_on_it() {
    let reach = REACH as usize;
    for d in devices() {
        for (theme, live) in EVERY {
            let p = light(&d, theme, live, false);
            for y in reach + 1..p.height - reach - 1 {
                for x in reach + 1..p.width - reach - 1 {
                    let from_corner = |v: usize, all: usize| (v - reach).min(all - reach - 1 - v);
                    if from_corner(x, p.width) + from_corner(y, p.height) >= 28 {
                        assert_eq!(p.at(x, y), [0; 4], "{theme:?} on the card at {x} {y}");
                    }
                }
            }
            // What is live only adds light; the shadow is there already.
            let there = p.at(reach + 60, reach - 4)[3];
            assert!(there > 30, "{theme:?} live {live}: {there}");
            if live {
                assert_eq!(p.at(reach + 60, reach - 20)[3], 0, "{theme:?}: it stays close");
            }
            // It ends before its window does: no straight edge is seen.
            let (right, bottom) = (p.width - 1, p.height - 1);
            let edge = (0..=right).flat_map(|x| [(x, 0), (x, bottom)]);
            let edge = edge.chain((0..=bottom).flat_map(|y| [(0, y), (right, y)]));
            let most = edge.map(|(x, y)| p.at(x, y)[3]).max().unwrap();
            assert!(most <= 3, "{theme:?} live {live}: {most} at the edge");
        }
    }
}

/// Without a wait between two steps a graphics driver mixed them up in three
/// of four pictures.
#[test]
fn the_same_light_is_the_same_each_time_and_half_is_half() {
    for d in devices() {
        // Close to the card; what is live has no shadow.
        let strength = |half| {
            let p = light(&d, Theme::Dark, true, half);
            i32::from(p.at(REACH as usize + 60, REACH as usize - 4)[3])
        };
        let whole = strength(false);
        for _ in 0..12 {
            assert!((strength(false) - whole).abs() <= 1, "{:?}", d.kind);
            assert!((strength(true) * 2 - whole).abs() <= 12, "{:?}", d.kind);
        }
    }
}

#[test]
fn high_contrast_shows_only_the_users_colours() {
    let colors = SystemColors {
        window: Rgb(0, 0, 0),
        window_text: Rgb(255, 255, 0),
        highlight: Rgb(0, 0, 255),
        highlight_text: Rgb(255, 255, 255),
        gray_text: Rgb(0, 255, 0),
    };
    for d in devices() {
        let p = Picture::draw(&d, (200, 100), 96, |dc| {
            plain_card(dc, [0.0, 0.0, 200.0, 100.0], &colors)
        });
        assert_eq!(
            (rgb(p.at(100, 50)), rgb(p.at(100, 1))),
            (colors.window, colors.window_text)
        );
        let mut inside = (12..88).flat_map(|y| (12..188).map(move |x| (x, y)));
        assert!(inside.all(|(x, y)| rgb(p.at(x, y)) == colors.window));
    }
}

#[test]
fn text_has_the_size_the_design_gives_it() {
    let (letters, t) = (Letters::new().unwrap(), &Glass::get(Theme::Dark).types);
    for kind in [
        t.display,
        t.title,
        t.heading,
        t.body,
        t.field,
        t.sub,
        t.caption,
        t.label,
        t.button,
        t.button_small,
    ] {
        let (short, one) = letters.measure("Casper", kind, 1000).unwrap();
        let (long, _) = letters.measure("Casper Casper", kind, 1000).unwrap();
        assert_eq!(one, kind.line, "{kind:?}");
        assert!(long > 2 * short - 4, "{kind:?}: {short} and {long}");
        let wrapped = letters.measure("Casper Casper", kind, short + 6).unwrap();
        assert_eq!(wrapped.1, 2 * kind.line, "{kind:?}");
        assert_eq!(letters.measure("", kind, 100).unwrap().1, kind.line);
    }
}

#[test]
fn letters_and_every_icon_are_drawn_inside_their_box() {
    let (letters, g) = (Letters::new().unwrap(), Glass::get(Theme::Dark));
    for d in devices() {
        let inked = |draw: &dyn Fn(&ID2D1DeviceContext, &ID2D1Brush) -> windows::core::Result<()>| {
            let ink = Paint {
                rgb: g.text,
                alpha: 1000,
            };
            let p = Picture::draw(&d, (120, 60), 96, |dc| draw(dc, &Brush(dc).solid(ink)?));
            let places = (0..60).flat_map(|y| (0..120).map(move |x| (x, y)));
            places.filter(|(x, y)| p.at(*x, *y)[3] > 60).collect::<Vec<_>>()
        };
        let inside = |all: &[(usize, usize)], [x, y, w, h]: [usize; 4]| {
            all.iter()
                .all(|p| (x..x + w).contains(&p.0) && (y..y + h).contains(&p.1))
        };
        for icon in Icon::ALL {
            assert!(letters.knows(icon).unwrap(), "{icon:?}");
            let all = inked(&|dc, ink| letters.icon(dc, icon, 18.0, [40.0, 10.0, 40.0, 40.0], ink));
            assert!(
                all.len() > 8 && inside(&all, [48, 18, 24, 24]),
                "{icon:?}: {}",
                all.len()
            );
        }
        for fit in [Fit::Cut, Fit::Middle] {
            let long = "A sentence that is much too long for this box";
            let all = inked(&|dc, ink| letters.draw(dc, long, g.types.body, fit, [10.0, 10.0, 90.0, 20.0], ink));
            assert!(all.len() > 80 && inside(&all, [9, 10, 92, 20]), "{fit:?}");
        }
        let all = inked(&|dc, ink| letters.draw(dc, "OK", g.types.button, Fit::Middle, [0.0, 0.0, 120.0, 60.0], ink));
        let (left, right) = (
            all.iter().map(|p| p.0).min().unwrap(),
            all.iter().map(|p| p.0).max().unwrap(),
        );
        assert!((left + right).abs_diff(119) <= 2, "in the middle: {left} to {right}");
    }
}

/// One of each part, each at the same place.
fn one_of_each() -> Vec<Part> {
    let field = |large| {
        Kind::Field(Field {
            large,
            secret: false,
            hint: String::new(),
            room: 0,
        })
    };
    let kinds = [
        (Kind::Panel(18), "", [160, 60]),
        (Kind::Bar, "", [160, 40]),
        (Kind::Line, "", [160, 1]),
        (Kind::Mark, "", [28, 28]),
        (Kind::Tile(Icon::Look, Tone::Good), "", [32, 32]),
        (Kind::Tile(Icon::Lock, Tone::Waiting), "", [36, 36]),
        (Kind::Tile(Icon::Warning, Tone::Stopped), "", [48, 48]),
        (Kind::Tile(Icon::Key, Tone::Off), "", [32, 32]),
        (Kind::Dashes(1, 4), "", [160, 4]),
        (Kind::Time(400), "", [160, 4]),
        (Kind::Orb(true), "", [32, 32]),
        (Kind::Orb(false), "", [32, 32]),
        (Kind::Bars(vec![0, 90, 255, 40]), "", [24, 28]),
        (
            Kind::Text(Font::Body, Ink::Text),
            "Some words that wrap in it",
            [100, 40],
        ),
        (
            Kind::Middle(Font::Sub, Ink::Muted),
            "Some words that wrap in it",
            [100, 40],
        ),
        (Kind::Chip(Dot::Live), "Working", [96, 24]),
        (Kind::Keys, "Ctrl+Alt opens it", [170, 22]),
        (Kind::Main(None), "Save", [90, 40]),
        (Kind::Quiet(Some(Icon::Copy)), "Copy", [90, 40]),
        (Kind::QuietSmall(None), "Retry", [90, 32]),
        (Kind::Round(Icon::Send), "Send", [40, 40]),
        (Kind::IconButton(Icon::Close), "Close", [36, 36]),
        (Kind::Segment, "Guide", [90, 32]),
        (Kind::Entry(Icon::Key), "Keys", [160, 40]),
        (Kind::Filter, "Tasks", [80, 32]),
        (Kind::Row(Icon::Globe), "OpenAI\nIts key is saved.", [160, 56]),
        (Kind::Switch, "Remember", [44, 24]),
        (field(true), "What to do", [160, 56]),
        (field(false), "A key", [160, 40]),
        (Kind::Area("Lines"), "", [160, 60]),
    ];
    let part = |(kind, text, [w, h]): (Kind, &str, [i32; 2])| Part {
        id: 1,
        kind,
        text: text.into(),
        name: String::new(),
        at: [20, 20, w, h],
        on: false,
        off: false,
    };
    kinds.into_iter().map(part).collect()
}

fn part(d: &Devices, letters: &Letters, skin: &Skin, one: &Part, state: State) -> Picture {
    kept(d, letters, skin, one, state, None)
}

fn kept(d: &Devices, letters: &Letters, skin: &Skin, part: &Part, state: State, store: Option<&Store>) -> Picture {
    let page = Page {
        size: (200, 100),
        parts: vec![part.clone()],
    };
    Picture::draw(d, (200, 100), 96, |dc| {
        let card = Shape([0.0, 0.0, 200.0, 100.0], 0.0);
        let painter = Painter {
            dc,
            letters,
            skin,
            card,
            clock: Some(0.8),
            store,
        };
        painter.paint(&page.parts, &[state])
    })
}

/// What says who gets something, and what is typed into, is there at once;
/// the rest comes in, and ends exactly where it belongs.
#[test]
fn a_page_flows_in_and_what_matters_is_there_from_the_first_frame() {
    let letters = Letters::new().unwrap();
    let make = |id: i32, kind: Kind, text: &str, at: [i32; 4]| Part {
        id,
        kind,
        text: text.into(),
        name: text.into(),
        at,
        on: false,
        off: false,
    };
    let field = Field {
        large: false,
        secret: false,
        hint: "Type here".into(),
        room: 0,
    };
    let steady = [
        make(layout::PLAIN, Kind::Strip, "", [10, 10, 280, 40]),
        make(
            layout::PLAIN,
            Kind::Text(Font::Body, Ink::Text),
            "It goes to OpenAI.",
            [20, 20, 200, 20],
        ),
        make(300, Kind::Field(field), "Name", [10, 60, 280, 40]),
        make(
            layout::PLAIN,
            Kind::Text(Font::Sub, Ink::Muted),
            "Nothing is sent.",
            [10, 102, 200, 16],
        ),
    ];
    let comes = [
        make(
            layout::PLAIN,
            Kind::Text(Font::Title, Ink::Text),
            "Models",
            [10, 120, 200, 28],
        ),
        make(301, Kind::Main(None), "Use it", [10, 150, 120, 40]),
    ];
    let parts = [&steady[..], &comes[..]].concat();
    let states = vec![State::default(); parts.len()];
    let shown = |p: &Picture, at: [i32; 4]| {
        let [x, y, w, h] = at.map(|v| v as usize);
        (y..y + h)
            .flat_map(|y| (x..x + w).map(move |x| (x, y)))
            .map(|(x, y)| p.at(x, y))
            .collect::<Vec<_>>()
    };
    for d in devices() {
        let skin = Skin::new(Theme::Dark, None);
        let draw = |store: Option<&Store>| {
            Picture::draw(&d, (300, 210), 96, |dc| {
                let card = Shape([0.0, 0.0, 300.0, 210.0], 0.0);
                let painter = Painter {
                    dc,
                    letters: &letters,
                    skin: &skin,
                    card,
                    clock: Some(0.0),
                    store,
                };
                painter.paint(&parts, &states)
            })
        };
        let flags = Flags {
            moving_light: true,
            ..Flags::default()
        };
        let there = draw(None);
        let mut store = Store::default();
        let new: Vec<Newcomer> = parts
            .iter()
            .map(|p| Newcomer {
                id: p.id,
                at: p.at,
                steady: layout::steady(p, &parts),
            })
            .collect();
        store.aim(&truths(&parts, &states, None), None, flags, Calm::Full);
        store.enter(&new);
        let first = draw(Some(&store));
        for p in &steady {
            assert!(shown(&first, p.at) == shown(&there, p.at), "{:?} {:?}", d.kind, p.kind);
        }
        for p in &comes {
            let solid = |p: &Picture, at| shown(p, at).iter().map(|v| u32::from(v[3])).sum::<u32>();
            assert!(solid(&first, p.at) * 4 < solid(&there, p.at), "{:?} comes in", p.kind);
        }
        for _ in 0..12 {
            store.step(1.0 / 60.0);
        }
        let between = draw(Some(&store));
        assert!(between.points != first.points && between.points != there.points);
        for _ in 0..120 {
            store.step(1.0 / 60.0);
        }
        assert!(draw(Some(&store)).points == there.points, "{:?}", d.kind);
    }
}

#[test]
fn what_has_settled_looks_as_if_nothing_ever_moved() {
    let letters = Letters::new().unwrap();
    let states = [(false, false), (true, false), (true, true)];
    for d in devices() {
        for (theme, system) in [(Theme::Dark, None), (Theme::Light, None)] {
            let skin = Skin::new(theme, system);
            for (mut one, on) in one_of_each().into_iter().flat_map(|p| [(p.clone(), false), (p, true)]) {
                one.on = on;
                for (over, down) in states {
                    let state = State {
                        on,
                        over,
                        down,
                        ..State::default()
                    };
                    let mut store = Store::default();
                    let flags = Flags {
                        moving_light: true,
                        ..Flags::default()
                    };
                    // It was another way, and moved for a while.
                    for state in [State::default(), state.clone()] {
                        let truths = truths(std::slice::from_ref(&one), &[state], down.then_some((40.0, 40.0)));
                        store.aim(&truths, Some((40.0, 40.0)), flags, Calm::Full);
                        store.step(0.0);
                        store.step(0.03);
                    }
                    // Then nothing may move any more.
                    let end = truths(std::slice::from_ref(&one), std::slice::from_ref(&state), None);
                    store.aim(&end, Some((40.0, 40.0)), flags, Calm::Still);
                    let a = kept(&d, &letters, &skin, &one, state.clone(), None);
                    let b = kept(&d, &letters, &skin, &one, state, Some(&store));
                    let other = (0..100).flat_map(|y| (0..200).map(move |x| (x, y)));
                    let other = other.filter(|(x, y)| a.at(*x, *y) != b.at(*x, *y)).count();
                    assert_eq!(other, 0, "{theme:?} {one:?} over {over} down {down}");
                }
            }
        }
    }
}

/// Left, top, right and bottom of what is painted.
fn painted(p: &Picture) -> Option<[usize; 4]> {
    let all = (0..p.height).flat_map(|y| (0..p.width).map(move |x| (x, y)));
    let mut all = all.filter(|(x, y)| p.at(*x, *y)[3] > 0);
    let (x, y) = all.next()?;
    Some(all.fold([x, y, x, y], |[l, t, r, b], (x, y)| {
        [l.min(x), t.min(y), r.max(x), b.max(y)]
    }))
}

#[test]
fn each_part_is_painted_where_its_control_is_and_shows_its_state() {
    let letters = Letters::new().unwrap();
    for d in devices() {
        for theme in [Theme::Dark, Theme::Light] {
            let skin = Skin::new(theme, None);
            for p in one_of_each() {
                let name = format!("{theme:?} {:?}", p.kind);
                let look = |p: &Part, state| part(&d, &letters, &skin, p, state);
                let at_rest = look(&p, State::default());
                let within = |picture: &Picture, more: i32| {
                    let [l, t, r, b] = painted(picture)
                        .unwrap_or_else(|| panic!("{name}: nothing"))
                        .map(|v| v as i32);
                    let [x, y, w, h] = p.at;
                    let inside = l >= x - more && t >= y - more && r < x + w + more && b < y + h + more;
                    assert!(inside, "{name}: {l}, {t} to {r}, {b}");
                };
                within(&at_rest, 1);
                if !p.kind.is_used() {
                    continue;
                }
                // The keyboard is on it: a ring around it, which can be seen.
                let focus = State {
                    focus: true,
                    ..State::default()
                };
                let focused = look(&p, focus);
                within(&focused, 5);
                assert!(focused.points != at_rest.points, "{name}: focus");
                if p.kind.is_button() || p.kind.is_choice() {
                    let over = State {
                        over: true,
                        ..State::default()
                    };
                    assert!(look(&p, over).points != at_rest.points, "{name}: pointer");
                    let off = Part { off: true, ..p.clone() };
                    // There is no entry or filter that is off.
                    if !matches!(p.kind, Kind::Entry(_) | Kind::Filter | Kind::Row(_)) {
                        assert!(look(&off, State::default()).points != at_rest.points, "{name}: off");
                    }
                }
                if p.kind.is_choice() || p.kind == Kind::Switch {
                    let on = State {
                        on: true,
                        ..State::default()
                    };
                    assert!(look(&p, on).points != at_rest.points, "{name}: on");
                }
            }
        }
    }
}
