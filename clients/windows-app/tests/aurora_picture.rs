//! The aurora as it is really painted, looked at point by point. No window and
//! no screen: this runs with every other test.
#![cfg(windows)]

#[path = "common/picture.rs"]
mod picture;

use freefall_windows_app::aurora::{self, Mode, Shown};
use freefall_windows_app::glass::Device;
use freefall_windows_app::theme::{Glass, Paint, Rgb, Theme, contrast};
use freefall_windows_app::win::aurora::border;
use freefall_windows_app::win::glass::{Brush, Devices, Shape};
use picture::Picture;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, ID3D11Device, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

const SIZE: (u32, u32) = (320, 200);
const RADIUS: f32 = 28.0;
const BOTH: [Theme; 2] = [Theme::Dark, Theme::Light];

fn ground(theme: Theme) -> Rgb {
    match theme {
        Theme::Dark => Rgb(0x0B, 0x14, 0x10),
        Theme::Light => Rgb(0xF4, 0xF8, 0xF5),
    }
}

fn devices() -> Vec<Devices> {
    let all: Vec<Devices> = [Device::Software, Device::Hardware]
        .into_iter()
        .filter_map(|kind| Devices::of(kind).ok())
        .collect();
    assert!(!all.is_empty());
    all
}

/// The card with nothing on it.
fn card(d: &Devices, theme: Theme, dpi: u32) -> Picture {
    let pixels = |v: u32| v * dpi / 96;
    Picture::draw(d, (pixels(SIZE.0), pixels(SIZE.1)), dpi, |dc| {
        let b = Brush(dc);
        let rgb = ground(theme);
        let whole = Shape([0.0, 0.0, SIZE.0 as f32, SIZE.1 as f32], RADIUS);
        b.fill(whole, &b.solid(Paint { rgb, alpha: 1000 })?);
        Ok(())
    })
}

/// `before` with the light laid over it.
fn over(d: &Devices, before: &Picture, shown: &Shown, theme: Theme, dpi: u32) -> Picture {
    let device: ID3D11Device = d.dxgi.cast().unwrap();
    let (width, height) = (before.width as u32, before.height as u32);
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
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: before.points.as_ptr().cast(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };
    let (mut onto, mut copy) = (None, None);
    // SAFETY: structures and points that outlive the calls, and valid out
    // pointers.
    unsafe {
        device.CreateTexture2D(&desc, Some(&data), Some(&mut onto)).unwrap();
        device.CreateTexture2D(&readable, None, Some(&mut copy)).unwrap();
    }
    let (onto, copy): (ID3D11Texture2D, ID3D11Texture2D) = (onto.unwrap(), copy.unwrap());
    let block = shown.block((width, height), dpi as f32 / 96.0, RADIUS, theme);
    let pass = d.aurora().expect("every Windows of today can");
    pass.draw(&onto, (width, height), &block).unwrap();
    // SAFETY: the picture is read before it is unmapped, as many rows and
    // bytes as it has.
    let points = unsafe {
        let context = device.GetImmediateContext().unwrap();
        context.CopyResource(&copy, &onto);
        let mut map = Default::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
        let row = |y: u32| {
            let at = map.pData.cast::<u8>().add((y * map.RowPitch) as usize);
            std::slice::from_raw_parts(at.cast::<[u8; 4]>(), width as usize).to_vec()
        };
        let points = (0..height).flat_map(row).collect();
        context.Unmap(&copy, 0);
        points
    };
    Picture {
        width: before.width,
        height: before.height,
        points,
    }
}

fn full(turn: f32, t: f32, green: f32) -> Shown {
    Shown {
        turn,
        t,
        strength: 1.0,
        green,
    }
}

fn off(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap()
}

/// How many units the middle of a point is inside the card.
fn inside(x: usize, y: usize, scale: f32) -> f32 {
    let (px, py) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
    let (w, h) = (SIZE.0 as f32 / 2.0, SIZE.1 as f32 / 2.0);
    let (qx, qy) = ((px - w).abs() - w + RADIUS, (py - h).abs() - h + RADIUS);
    RADIUS - qx.max(0.0).hypot(qy.max(0.0)) - qx.max(qy).min(0.0)
}

#[test]
fn it_is_strong_on_the_edge_and_words_stay_readable_over_the_water() {
    for d in devices() {
        for theme in BOTH {
            for dpi in [96, 144] {
                let scale = dpi as f32 / 96.0;
                let before = card(&d, theme, dpi);
                let (mut most, mut moves) = (0, 0);
                for turn in [0.0, 0.3, 0.7] {
                    let after = over(&d, &before, &full(turn, turn * 7.0, 0.0), theme, dpi);
                    let g = Glass::get(theme);
                    for y in 0..before.height {
                        for x in 0..before.width {
                            let (old, new) = (before.at(x, y), after.at(x, y));
                            assert_eq!(new[3], old[3], "the card is as solid as before at {x} {y}");
                            if old[3] == 0 {
                                assert_eq!(new, [0; 4], "nothing is beside the card at {x} {y}");
                            }
                            let (deep, by) = (inside(x, y, scale), off(old, new));
                            most = most.max(by);
                            if deep >= aurora::WORDS {
                                // The words as they are, on what is behind them now.
                                let behind = Rgb(new[2], new[1], new[0]);
                                let (text, muted) = (contrast(g.text, behind), contrast(g.muted, behind));
                                assert!(text >= 7.0 && muted >= 4.5, "{theme:?} at {x} {y}: {text} {muted}");
                                let (cx, cy) = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
                                let far = cx.min(SIZE.0 as f32 - cx).hypot(cy.min(SIZE.1 as f32 - cy));
                                if deep >= aurora::REACH && far >= aurora::CORNER {
                                    assert_eq!(by, 0, "{theme:?} at {x} {y}: only the corners are lit");
                                }
                                moves += usize::from(by > 6 && deep >= aurora::REACH);
                            }
                        }
                    }
                }
                assert!(
                    moves > 400,
                    "{theme:?} at {dpi}: there is light in the corners, {moves}"
                );
                assert!(most > 70, "{theme:?} at {dpi}: it is seen, {most}");
            }
        }
    }
}

/// The colours 2 units inside the edge, once round.
fn round(p: &Picture) -> Vec<[u8; 4]> {
    let (w, h) = (p.width, p.height);
    let corner = RADIUS as usize;
    let top = (corner..w - corner).map(|x| (x, 2));
    let right = (corner..h - corner).map(|y| (w - 3, y));
    let bottom = (corner..w - corner).rev().map(|x| (x, h - 3));
    let left = (corner..h - corner).rev().map(|y| (2, y));
    top.chain(right)
        .chain(bottom)
        .chain(left)
        .map(|(x, y)| p.at(x, y))
        .collect()
}

#[test]
fn it_has_more_than_one_colour_goes_round_and_ends_emerald() {
    for d in devices() {
        let before = card(&d, Theme::Dark, 96);
        let shown = |s: Shown| over(&d, &before, &s, Theme::Dark, 96);
        let first = shown(full(0.0, 0.0, 0.0));
        assert_eq!(first.points, shown(full(0.0, 0.0, 0.0)).points, "the same each time");
        // Blue leads somewhere, red somewhere else, and green too.
        let leads = |p: &Picture, c: usize| {
            let rest = |v: &[u8; 4]| (0..3).filter(|o| *o != c).map(|o| v[o]).max().unwrap();
            round(p).iter().filter(|v| v[c] > rest(v).saturating_add(8)).count()
        };
        let all = [0, 1, 2].map(|c| leads(&first, c));
        // Emerald is kept for the end: it has the smallest part.
        assert!(all[1] > 8 && all[0] > 100 && all[2] > 100, "{all:?}");
        // It goes the way the clock goes: what was at one place is further on.
        let bright = |p: &Picture| {
            let line = round(p);
            let red = |n: usize| i32::from(line[n][2]) - i32::from(line[n][1]);
            (0..line.len()).max_by_key(|n| red(*n)).unwrap() as i32
        };
        let (from, to) = (bright(&first), bright(&shown(full(0.1, 0.0, 0.0))));
        let all = round(&first).len() as i32;
        let far = (to - from).rem_euclid(all);
        assert!((1..all / 2).contains(&far), "{far} of {all}");
        // Done: nothing of it is red or blue any more.
        let done = shown(full(0.4, 5.0, 1.0));
        for v in round(&done) {
            assert!(v[1] >= v[0] && v[1] >= v[2], "{v:?}");
        }
    }
}

#[test]
fn where_nothing_may_move_it_is_a_line_with_the_same_colours() {
    for d in devices() {
        for theme in BOTH {
            for (high, radius, full) in [(48.0, 24.0, true), (120.0, 28.0, false)] {
                let pill = Shape([20.0, 20.0, 280.0, high], radius);
                let draw = |shown: Shown| Picture::draw(&d, SIZE, 96, |dc| border(dc, pill, &shown, theme, full));
                let still = Shown::still(Mode::Working);
                let p = draw(still);
                assert_eq!(p.points, draw(still).points);
                // Only at the edge.
                assert_eq!(p.at(160, 20 + high as usize / 2), [0; 4]);
                assert_eq!(p.at(160, 10), [0; 4]);
                assert!(p.at(160, 20)[3] > 60, "{theme:?}: {:?}", p.at(160, 20));
                let (left, right) = (p.at(50, 20), p.at(270, 20));
                assert!(off(left, right) > 20, "{theme:?}: {left:?} {right:?}");
                let turned = draw(Shown { turn: 0.5, ..still });
                assert!(off(turned.at(50, 20), left) > 20, "{theme:?}");
            }
        }
    }
}
