//! What one whole repaint of a window costs, without showing it. It prints; it
//! fails only when a frame would not fit between two pictures of the screen.
#![cfg(windows)]

use std::time::Instant;

use freefall_client_core::protocol::Mode;
use freefall_windows_app::ask_box;
use freefall_windows_app::aurora::{Mode as Working, Shown};
use freefall_windows_app::glass::Device;
use freefall_windows_app::layout::{Page, Part};
use freefall_windows_app::memory::Memories;
use freefall_windows_app::models::{Form, PROVIDERS, keys};
use freefall_windows_app::models_page::Done;
use freefall_windows_app::motion::{Calm, Flags, Store};
use freefall_windows_app::settings::Settings;
use freefall_windows_app::settings_page::{self, Tab, View};
use freefall_windows_app::theme::{Skin, Theme};
use freefall_windows_app::win::glass::{Card, Devices, Shape, grain};
use freefall_windows_app::win::letters::Letters;
use freefall_windows_app::win::parts::{self, Painter, Sizes, State};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_U, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_MAP_OPTIONS_READ,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, ID3D11Device, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::core::Interface;

/// The pointer is on a button of the page and has just pressed it: every light
/// there is.
fn touched(page: &Page) -> Store {
    let last = page.parts.iter().rposition(|p| p.kind.is_button()).unwrap();
    let states = |down: bool| -> Vec<State> {
        let of = |(n, p): (usize, &Part)| State {
            on: p.on,
            over: n == last,
            down: down && n == last,
            ..State::default()
        };
        page.parts.iter().enumerate().map(of).collect()
    };
    let [x, y, w, h] = page.parts[last].at;
    let at = ((x + w / 2) as f32, (y + h / 2) as f32);
    let flags = Flags {
        moving_light: true,
        ..Flags::default()
    };
    let mut store = Store::default();
    for down in [false, true] {
        let truths = parts::truths(&page.parts, &states(down), down.then_some(at));
        store.aim(&truths, Some(at), flags, Calm::Full);
        for _ in 0..6 {
            store.step(0.016);
        }
    }
    let part = store.of(page.parts[last].id).unwrap();
    assert!(store.light().is_some() && part.ring().is_some() && part.squash() != (1.0, 1.0));
    store
}

/// Milliseconds: until all is told to the graphics card, and until it is done.
fn cost(d: &Devices, letters: &Letters, page: &Page, dpi: u32, frames: usize, store: Option<&Store>) -> (f32, f32) {
    let skin = Skin::new(Theme::Dark, None);
    let (w, h) = (page.size.0 as f32, page.size.1 as f32);
    let card = Card {
        calm: false,
        shape: Shape([0.0, 0.0, w, h], 28.0),
        theme: Theme::Dark,
        alone: false,
        tint: 1000,
    };
    let states: Vec<State> = page
        .parts
        .iter()
        .map(|p| State {
            on: p.on,
            ..State::default()
        })
        .collect();
    let of = |options| D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi as f32,
        dpiY: dpi as f32,
        bitmapOptions: options,
        ..Default::default()
    };
    let pixels = |v: f32| (v * dpi as f32 / 96.0) as u32;
    let size = |width: u32, height: u32| D2D_SIZE_U { width, height };
    let dc = d.context().unwrap();
    let (mut told, mut done) = (Vec::new(), Vec::new());
    // SAFETY: structures that outlive the calls; the picture is unmapped again.
    unsafe {
        let whole = size(pixels(w), pixels(h));
        let sheet = dc
            .CreateBitmap(whole, None, 0, &of(D2D1_BITMAP_OPTIONS_TARGET))
            .unwrap();
        let readable = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        let point = dc.CreateBitmap(size(1, 1), None, 0, &of(readable)).unwrap();
        dc.SetTarget(&sheet);
        dc.SetDpi(dpi as f32, dpi as f32);
        let noise = grain(&dc).unwrap();
        for _ in 0..frames {
            let since = Instant::now();
            dc.BeginDraw();
            dc.Clear(None);
            card.paint(&dc, &noise).unwrap();
            let painter = Painter {
                dc: &dc,
                letters,
                skin: &skin,
                card: card.shape,
                clock: None,
                store,
            };
            painter.paint(&page.parts, &states).unwrap();
            dc.EndDraw(None, None).unwrap();
            told.push(since.elapsed().as_secs_f32() * 1000.0);
            // Nobody can read a point before the picture is finished.
            let one = D2D_RECT_U {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            point.CopyFromBitmap(None, &sheet, Some(&one)).unwrap();
            point.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            point.Unmap().unwrap();
            done.push(since.elapsed().as_secs_f32() * 1000.0);
        }
    }
    let usual = |mut all: Vec<f32>| {
        all.sort_by(f32::total_cmp);
        all[all.len() / 2]
    };
    (usual(told), usual(done))
}

fn pages(letters: &Letters) -> Vec<(&'static str, Page)> {
    let m = Sizes(letters);
    let settings = Settings::default();
    let mut form = Form::new(&settings);
    let anthropic = PROVIDERS.iter().position(|p| p.vendor == "anthropic").unwrap();
    form.choose(anthropic, &settings);
    let memory = Memories {
        there: false,
        entries: Vec::new(),
        now: 0,
        sent: None,
        problem: None,
    };
    let saved = vec![Some(true); keys().len()];
    let of = |tab: Tab| {
        let view = View {
            tab,
            over: None,
            settings: &settings,
            form: &form,
            saved: &saved,
            entering: None,
            sure: None,
            screens: &[],
            screen: 0,
            apps: &[],
            speech: None,
            asked: None,
            memory: &memory,
            row: None,
            group: None,
            note: None,
            part: 0,
            find: None,
            still: false,
            busy: false,
            new_to: &[],
            typing: false,
            own: "",
            address_open: false,
            changing: None,
            back: None,
            done: Done::Nothing,
        };
        settings_page::page(&view, &m, (1920, 1032)).page
    };
    let work = ask_box::View {
        mode: Mode::DryRun,
        meaning: "Casper only says what it would do. Nothing is clicked or typed.",
        who: "Screen 1 and what you type go to Anthropic.".into(),
        state: "Working on your request".into(),
        busy: true,
        answer: String::new(),
        problem: None,
        help: None,
        hears: None,
        shortcut: "Ctrl+Alt+Space opens this box".into(),
        chip: "Working",
        asked: Some("Add last month's electric bill to my budget sheet.".into()),
        no_model: false,
        drive: false,
    };
    vec![
        ("settings, keys", of(Tab::Keys)),
        ("settings, model", of(Tab::Model)),
        ("ask box", ask_box::page(&work, &Default::default(), &m, 1032)),
    ]
}

/// Milliseconds until the light is laid over a finished picture of this size.
fn light(d: &Devices, page: &Page, dpi: u32, frames: usize) -> f32 {
    let part = dpi as f32 / 96.0;
    let pixels = |v: i32| (v as f32 * part) as u32;
    let size = (pixels(page.size.0), pixels(page.size.1));
    let device: ID3D11Device = d.dxgi.cast().unwrap();
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let point = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..desc
    };
    let make = |desc: &D3D11_TEXTURE2D_DESC| -> ID3D11Texture2D {
        let mut made = None;
        // SAFETY: a structure that outlives the call and a valid out pointer.
        unsafe { device.CreateTexture2D(desc, None, Some(&mut made)) }.unwrap();
        made.unwrap()
    };
    let (onto, point) = (make(&desc), make(&point));
    let shown = Shown::still(Working::Working);
    let block = shown.block(size, part, 28.0, Theme::Dark);
    let mut all: Vec<f32> = Vec::new();
    for _ in 0..frames {
        let since = Instant::now();
        d.aurora().unwrap().draw(&onto, size, &block).unwrap();
        let one = D3D11_BOX {
            right: 1,
            bottom: 1,
            back: 1,
            ..Default::default()
        };
        // SAFETY: live objects of one device, on this thread. Nobody can read
        // a point before the picture is finished.
        unsafe {
            let context = device.GetImmediateContext().unwrap();
            context.CopySubresourceRegion(&point, 0, 0, 0, 0, &onto, 0, Some(&one));
            context
                .Map(&point, 0, D3D11_MAP_READ, 0, Some(&mut Default::default()))
                .unwrap();
            context.Unmap(&point, 0);
        }
        all.push(since.elapsed().as_secs_f32() * 1000.0);
    }
    all.sort_by(f32::total_cmp);
    all[all.len() / 2]
}

#[test]
fn a_frame_is_painted_long_before_the_next_one() {
    if std::env::var("FREEFALL_WINDOWS_E2E").as_deref() != Ok("1") {
        return;
    }
    let letters = Letters::new().unwrap();
    let pages = pages(&letters);
    for (kind, frames) in [(Device::Hardware, 200), (Device::Software, 30)] {
        let Ok(d) = Devices::of(kind) else { continue };
        for (name, page) in &pages {
            for dpi in [96, 144] {
                // The first ones make what is kept.
                cost(&d, &letters, page, dpi, 5, None);
                let lit = touched(page);
                let light = light(&d, page, dpi, frames);
                println!("{kind:?}, {name}, {dpi} DPI: the light on the edge {light:.2} ms");
                assert!(kind != Device::Hardware || light < 4.0, "{name}: {light} ms");
                for (how, store) in [("at rest", None), ("touched", Some(&lit))] {
                    let (told, done) = cost(&d, &letters, page, dpi, frames, store);
                    println!("{kind:?}, {name}, {how}, {dpi} DPI: {told:.2} ms, with the graphics card {done:.2} ms");
                    // Without a graphics card nothing moves.
                    assert!(kind != Device::Hardware || done < 16.7, "{name}, {how}: {done} ms");
                }
            }
        }
    }
}
