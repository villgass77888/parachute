//! Casper as he is really painted. No window and no screen: this runs with every
//! other test.
//!
//! With `FREEFALL_WRITE_ICON=<folder>` it also writes the pictures that
//! `assets/parachute/make_icons.py <folder>` makes the icons from.
#![cfg(windows)]

use freefall_windows_app::ghost::{Act, Block, Ghost, View};
use freefall_windows_app::glass::Device;
use freefall_windows_app::win::aurora::Pass;
use freefall_windows_app::win::glass::Devices;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, ID3D11Device, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

/// Blue, green, red and how solid, premultiplied.
type Point = [u8; 4];

fn painted(d: &Devices, side: u32, block: &Block) -> Vec<Point> {
    let device: ID3D11Device = d.dxgi.cast().unwrap();
    let desc = D3D11_TEXTURE2D_DESC {
        Width: side,
        Height: side,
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
    let nothing = vec![0u8; (side * side * 4) as usize];
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: nothing.as_ptr().cast(),
        SysMemPitch: side * 4,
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
    Pass::ghost(&d.dxgi).unwrap().draw(&onto, (side, side), block).unwrap();
    // SAFETY: the picture is read before it is unmapped, as many rows and
    // bytes as it has.
    unsafe {
        let context = device.GetImmediateContext().unwrap();
        context.CopyResource(&copy, &onto);
        let mut map = Default::default();
        context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
        let row = |y: u32| {
            let at = map.pData.cast::<u8>().add((y * map.RowPitch) as usize);
            std::slice::from_raw_parts(at.cast::<Point>(), side as usize).to_vec()
        };
        let points = (0..side).flat_map(row).collect();
        context.Unmap(&copy, 0);
        points
    }
}

fn after(act: Act, seconds: f32) -> Ghost {
    let mut g = Ghost::default();
    g.mood(act);
    for _ in 0..(seconds / 0.02) as usize {
        g.step(0.02);
    }
    g
}

#[test]
fn it_is_a_white_cloth_one_can_see_through_in_blue_light_and_nothing_is_beyond_the_side() {
    const SIDE: u32 = 260;
    let all = [Device::Software, Device::Hardware];
    let devices: Vec<Devices> = all.into_iter().filter_map(|kind| Devices::of(kind).ok()).collect();
    assert!(!devices.is_empty());
    for d in devices {
        for (act, right) in [(Act::Rest, true), (Act::Rest, false), (Act::Think, true)] {
            let edge = if right { 162.0 } else { 78.0 };
            let view = View {
                at: (120.0, 148.0),
                edge,
                right,
                free: false,
                scale: 1.0,
                there: 1.0,
            };
            let begins = std::time::Instant::now();
            let points = painted(&d, SIDE, &after(act, 1.0).block(&view));
            println!("{:?} {act:?}: {:?}", d.kind, begins.elapsed());
            let (mut white, mut light, mut solid) = (0, 0, 0);
            for (n, [b, g, r, a]) in points.into_iter().enumerate() {
                let x = (n as u32 % SIDE) as f32 + 0.5;
                if (x - edge) * if right { 1.0 } else { -1.0 } > 1.0 {
                    assert_eq!([b, g, r, a], [0; 4], "beyond the side at {n}");
                }
                assert!(b <= a && g <= a && r <= a, "premultiplied");
                // White, and what is behind it shows: about three quarters are his.
                white += u32::from((178..230).contains(&a) && u32::from(r) * 10 > u32::from(a) * 8);
                solid += u32::from(a > 252);
                // Around it, the light: never redder than it is blue.
                if (3..150).contains(&a) {
                    light += 1;
                    assert!(b >= r.saturating_sub(2), "{act:?} at {n}: {:?}", [b, g, r, a]);
                }
            }
            assert!(white > 700, "{act:?}: {white}");
            assert!(solid * 10 < white, "{act:?}: {solid} of {white} let nothing through");
            assert!(light > 5000, "{act:?}: {light}");
        }
    }
}

#[test]
fn the_pictures_for_the_icons() {
    const SIDE: u32 = 768;
    let Ok(folder) = std::env::var("FREEFALL_WRITE_ICON") else {
        return;
    };
    let d = Devices::new().unwrap();
    let view = View {
        at: (48.0, 53.0),
        edge: 96.0,
        right: true,
        free: true,
        scale: SIDE as f32 / 96.0,
        there: 1.0,
    };
    let mut g = Ghost::default();
    g.carry(true);
    for _ in 0..90 {
        g.step(0.02);
    }
    let mut block = g.block(&view);
    // Straight ahead, with a smile and its arms a little up; as large as fits.
    (block[31], block[52], block[53]) = (41.0, 48.0, 48.0);
    for (n, side) in [(0, -1.0), (1, 1.0)] {
        block[32 + 4 * n..][..4].copy_from_slice(&[side * 33.0, 0.0, 12.0, 0.0]);
    }
    (block[8], block[9], block[16], block[17]) = (-0.16, 0.0, -0.8, -0.4);
    (block[18], block[19], block[21], block[4]) = (0.0, 0.9, 0.0, 3.0);
    for (name, shine, zoom) in [("casper", 1.0, 0.86), ("casper-plain", 0.0, 1.08)] {
        (block[2], block[24]) = (zoom, shine);
        let bytes = painted(&d, SIDE, &block).concat();
        std::fs::write(std::path::Path::new(&folder).join(format!("{name}.bgra")), bytes).unwrap();
    }
}
