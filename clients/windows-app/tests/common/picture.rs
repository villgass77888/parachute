//! Something drawn with Direct2D, as pixels in memory: no window and no
//! screen, so it runs anywhere Windows runs.

use freefall_windows_app::win::glass::Devices;
use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_MAP_OPTIONS_READ, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// Blue, green, red, how solid; the colours are multiplied by it.
    pub points: Vec<[u8; 4]>,
}

impl Picture {
    /// `size` in pixels.
    pub fn draw(
        devices: &Devices,
        size: (u32, u32),
        dpi: u32,
        draw: impl FnOnce(&ID2D1DeviceContext) -> windows::core::Result<()>,
    ) -> Picture {
        let dc = devices.context().unwrap();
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
        let whole = D2D_SIZE_U {
            width: size.0,
            height: size.1,
        };
        // SAFETY: structures that outlive the calls; the picture is read
        // before it is unmapped, as many rows and bytes as it has.
        let points = unsafe {
            let sheet = dc
                .CreateBitmap(whole, None, 0, &of(D2D1_BITMAP_OPTIONS_TARGET))
                .unwrap();
            dc.SetTarget(&sheet);
            dc.SetDpi(dpi as f32, dpi as f32);
            dc.BeginDraw();
            dc.Clear(None);
            draw(&dc).unwrap();
            dc.EndDraw(None, None).unwrap();
            let readable = D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
            let copy = dc.CreateBitmap(whole, None, 0, &of(readable)).unwrap();
            copy.CopyFromBitmap(None, &sheet, None).unwrap();
            let map = copy.Map(D2D1_MAP_OPTIONS_READ).unwrap();
            let row = |y: u32| {
                let at = map.bits.add((y * map.pitch) as usize).cast::<[u8; 4]>();
                std::slice::from_raw_parts(at, size.0 as usize).to_vec()
            };
            let points = (0..size.1).flat_map(row).collect();
            copy.Unmap().unwrap();
            points
        };
        Picture {
            width: size.0 as usize,
            height: size.1 as usize,
            points,
        }
    }

    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.points[y * self.width + x]
    }
}
