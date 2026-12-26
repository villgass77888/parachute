//! The wave as it is really painted, looked at point by point. No window and
//! no screen: this runs with every other test.
#![cfg(windows)]

#[path = "common/picture.rs"]
mod picture;

use freefall_windows_app::glass::Device;
use freefall_windows_app::layout::{Font, Ink, Kind as Shape_, Part};
use freefall_windows_app::theme::{Glass, Paint, Rgb, Skin, Theme};
use freefall_windows_app::wave::{Kind, Wave};
use freefall_windows_app::win::glass::{Brush, Devices, Shape};
use freefall_windows_app::win::letters::Letters;
use freefall_windows_app::win::parts::{Painter, State};
use freefall_windows_app::win::wave::{Pass, Pictures};
use picture::Picture;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

/// Of the cards here, at 96 DPI, and where their waves start.
const SIZE: (i32, i32) = (220, 160);
const FROM: (i32, i32) = (190, 30);
const KINDS: [Kind; 4] = [Kind::Send, Kind::Done, Kind::Stopped, Kind::Saved];
const OLD: Rgb = Rgb(0x20, 0x40, 0x60);

fn old(dc: &ID2D1DeviceContext) -> windows::core::Result<()> {
    let b = Brush(dc);
    let whole = Shape([0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32], 0.0);
    b.fill(whole, &b.solid(Paint { rgb: OLD, alpha: 1000 })?);
    Ok(())
}

fn new(dc: &ID2D1DeviceContext) -> windows::core::Result<()> {
    let b = Brush(dc);
    let spots = [
        ([0.0, 0.0, 220.0, 160.0], Rgb(0x12, 0x20, 0x1A)),
        ([20.0, 90.0, 60.0, 40.0], Rgb(0x90, 0x30, 0x30)),
        ([120.0, 80.0, 70.0, 50.0], Rgb(0x30, 0x90, 0x70)),
    ];
    for (at, rgb) in spots {
        b.fill(Shape(at, 0.0), &b.solid(Paint { rgb, alpha: 1000 })?);
    }
    let words = Part {
        id: -1,
        kind: Shape_::Text(Font::Heading, Ink::Text),
        text: "The new page".into(),
        name: String::new(),
        at: [20, 30, 180, 40],
        on: false,
        off: false,
    };
    let letters = Letters::new()?;
    let painter = Painter {
        dc,
        letters: &letters,
        skin: &Skin::new(Theme::Dark, None),
        card: Shape([0.0, 0.0, 220.0, 160.0], 28.0),
        clock: None,
        store: None,
    };
    painter.paint(&[words], &[State::default()])
}

struct Scene {
    devices: Devices,
    pictures: Pictures,
    dpi: u32,
}

impl Scene {
    fn new(kind: Device, dpi: u32, pages: [fn(&ID2D1DeviceContext) -> windows::core::Result<()>; 2]) -> Option<Scene> {
        let devices = Devices::of(kind).ok()?;
        let dc = devices.context().unwrap();
        // SAFETY: a context of this thread.
        unsafe { dc.SetDpi(dpi as f32, dpi as f32) };
        let pass = devices.wave().expect("every Windows of today can");
        let pictures = pass.pictures(&dc, pixels(dpi), dpi).unwrap();
        for (n, page) in pages.into_iter().enumerate() {
            pictures.paint(&dc, n, page).unwrap();
        }
        Some(Scene { devices, pictures, dpi })
    }

    fn at(&self, wave: &Wave, theme: Theme, t: f32) -> Picture {
        let part = self.dpi as f32 / 96.0;
        let block = wave.block(t, self.pictures.size, part, theme, &Glass::get(theme).prism);
        let device: ID3D11Device = self.devices.dxgi.cast().unwrap();
        let (width, height) = self.pictures.size;
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let readable = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        };
        let make = |desc: &D3D11_TEXTURE2D_DESC| -> ID3D11Texture2D {
            let mut made = None;
            // SAFETY: a structure that outlives the call and a valid out
            // pointer.
            unsafe { device.CreateTexture2D(desc, None, Some(&mut made)) }.unwrap();
            made.unwrap()
        };
        let (onto, copy) = (make(&desc), make(&readable));
        self.devices
            .wave()
            .unwrap()
            .draw(&onto, &self.pictures, &block)
            .unwrap();
        // SAFETY: the picture is read before it is unmapped, as many rows and
        // bytes as it has.
        let points = unsafe {
            let context = device.GetImmediateContext().unwrap();
            context.CopyResource(&copy, &onto);
            let mut map = Default::default();
            context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
            let row = |y: u32| {
                let at = map
                    .pData
                    .cast::<u8>()
                    .add((y * map.RowPitch) as usize)
                    .cast::<[u8; 4]>();
                std::slice::from_raw_parts(at, width as usize).to_vec()
            };
            let points = (0..height).flat_map(row).collect();
            context.Unmap(&copy, 0);
            points
        };
        Picture {
            width: width as usize,
            height: height as usize,
            points,
        }
    }

    fn page(&self, draw: fn(&ID2D1DeviceContext) -> windows::core::Result<()>) -> Picture {
        Picture::draw(&self.devices, pixels(self.dpi), self.dpi, draw)
    }
}

fn pixels(dpi: u32) -> (u32, u32) {
    (SIZE.0 as u32 * dpi / 96, SIZE.1 as u32 * dpi / 96)
}

fn wave(kind: Kind) -> Wave {
    Wave::new(kind, SIZE, 28, FROM)
}

/// With a graphics card, if there is one, and without; at two sizes.
fn scenes() -> Vec<Scene> {
    let all: Vec<Scene> = [Device::Software, Device::Hardware]
        .into_iter()
        .flat_map(|d| [96, 144].map(|dpi| Scene::new(d, dpi, [old, new])))
        .flatten()
        .collect();
    assert!(!all.is_empty());
    all
}

fn off(a: [u8; 4], b: [u8; 4]) -> u8 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap()
}

/// The largest difference where both are inside the card.
fn furthest(a: &Picture, b: &Picture) -> u8 {
    let inside = a.points.iter().zip(&b.points).filter(|(p, _)| p[3] == 255);
    inside.map(|(a, b)| off(*a, *b)).max().unwrap()
}

fn light(p: [u8; 4]) -> u32 {
    p[..3].iter().map(|v| u32::from(*v)).sum()
}

#[test]
fn it_begins_with_the_old_page_and_ends_with_the_new_one() {
    for scene in scenes() {
        let (before, after) = (scene.page(old), scene.page(new));
        for theme in [Theme::Dark, Theme::Light] {
            for kind in KINDS {
                let wave = wave(kind);
                let first = scene.at(&wave, theme, -1.0);
                assert_eq!(furthest(&first, &before), 0, "{kind:?}");
                for t in [wave.end, wave.end + 1.0] {
                    let last = scene.at(&wave, theme, t);
                    assert_eq!(furthest(&last, &after), 0, "{kind:?} at {} DPI", scene.dpi);
                    let (right, bottom) = (last.width - 1, last.height - 1);
                    for (x, y) in [(0, 0), (right, 0), (0, bottom), (right, bottom)] {
                        assert_eq!(last.at(x, y), [0; 4], "a corner is not part of it");
                    }
                }
                let nearly = scene.at(&wave, theme, wave.end - 0.02);
                assert!(furthest(&nearly, &after) <= 3, "{kind:?} jumps at its end");
            }
        }
    }
}

#[test]
fn light_crosses_it_from_where_it_started() {
    for scene in scenes() {
        let (before, after) = (scene.page(old), scene.page(new));
        let wave = wave(Kind::Send);
        let scale = |v: usize| v * scene.dpi as usize / 96;
        let far = (scale(40), scale(120));
        // The crest is on its way; it has not come to the far corner.
        let t = (0..200)
            .map(|n| n as f32 / 100.0)
            .find(|t| wave.front(*t) > 60.0)
            .unwrap();
        let p = scene.at(&wave, Theme::Dark, t);
        assert!(
            off(p.at(far.0, far.1), after.at(far.0, far.1)) > 20,
            "the new page is there too soon"
        );
        let pages = before.points.iter().zip(&after.points);
        let lit = |(now, (a, b)): (&[u8; 4], (&[u8; 4], &[u8; 4]))| light(*now) > light(*a).max(light(*b)) + 200;
        assert!(p.points.iter().zip(pages).any(lit), "there is no crest");
        // Behind it the old page is gone.
        let t = wave.settles([170, 10, 40, 40]);
        let p = scene.at(&wave, Theme::Dark, t);
        let near = (scale(195), scale(40));
        assert!(off(p.at(near.0, near.1), before.at(near.0, near.1)) > 20);
    }
}

#[test]
fn a_place_that_counts_as_settled_can_be_read() {
    for scene in scenes() {
        let after = scene.page(new);
        let scale = |v: i32| v as usize * scene.dpi as usize / 96;
        // The words, which are not near the edge with its light.
        let place = [40, 40, 100, 14];
        for kind in KINDS {
            let wave = wave(kind);
            let p = scene.at(&wave, Theme::Dark, wave.settles(place));
            let points = (scale(40)..scale(140)).flat_map(|x| (scale(40)..scale(54)).map(move |y| (x, y)));
            // Light may still lie on it, but nothing is moved or out of focus:
            // each point has at least what the page has there.
            for (x, y) in points {
                let (now, page) = (p.at(x, y), after.at(x, y));
                assert!(
                    (0..3).all(|c| now[c] + 4 >= page[c]),
                    "{kind:?} at {x} {y}: {now:?} {page:?}"
                );
            }
        }
    }
}

#[test]
fn a_save_is_light_only_and_a_stop_is_no_show() {
    for scene in [Device::Software, Device::Hardware]
        .into_iter()
        .filter_map(|d| Scene::new(d, 96, [new, new]))
    {
        let page = scene.page(new);
        let saved = wave(Kind::Saved);
        for n in 0..20 {
            let p = scene.at(&saved, Theme::Dark, saved.end * n as f32 / 20.0);
            for (now, page) in p.points.iter().zip(&page.points).filter(|(p, _)| p[3] == 255) {
                assert!((0..3).all(|c| now[c] + 1 >= page[c]), "{now:?} {page:?}");
            }
        }
        let most = |kind| {
            let wave = wave(kind);
            let all = (0..40).map(|n| scene.at(&wave, Theme::Dark, wave.end * n as f32 / 40.0));
            all.map(|p| p.points.iter().map(|p| u64::from(light(*p))).sum::<u64>())
                .max()
                .unwrap()
        };
        assert!(most(Kind::Stopped) < most(Kind::Done));
    }
}

#[test]
fn the_built_shader_says_nothing_about_who_built_it() {
    for bytes in [
        &include_bytes!("../shaders/wave_vs.cso")[..],
        &include_bytes!("../shaders/wave_ps.cso")[..],
    ] {
        for word in [&b":\\"[..], b"Users", b"hlsl"] {
            assert!(!bytes.windows(word.len()).any(|w| w == word));
        }
    }
    let _ = Pass::new;
}
