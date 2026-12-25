//! A captured frame as pixels, for a test.

use freefall_client_core::backend::Frame;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat24bppBGR, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::SHCreateMemStream;

/// The frame's pixels, three bytes each: blue, green, red.
pub fn pixels(frame: &Frame) -> (Vec<u8>, usize) {
    // SAFETY: COM is ready on this thread; the buffer has the size given.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
        let stream = SHCreateMemStream(Some(&frame.jpeg)).unwrap();
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .unwrap();
        let bgr = factory.CreateFormatConverter().unwrap();
        bgr.Initialize(
            &decoder.GetFrame(0).unwrap(),
            &GUID_WICPixelFormat24bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .unwrap();
        let stride = frame.width as usize * 3;
        let mut out = vec![0; stride * frame.height as usize];
        bgr.CopyPixels(std::ptr::null(), stride as u32, &mut out).unwrap();
        (out, stride)
    }
}
