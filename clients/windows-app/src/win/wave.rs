//! Paints the wave (`crate::wave`) with Direct3D: the old page and the new
//! one are pictures, and one shader makes every frame out of both. Its text is
//! `shaders/wave.hlsl`; it is built into the app, and `tests/wave_shader.rs`
//! builds it.

use std::mem::size_of;

use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_BORDER_MODE_HARD, D2D1_COMPOSITE_MODE_SOURCE_COPY};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1GaussianBlur, D2D1_BITMAP_OPTIONS_TARGET, D2D1_GAUSSIANBLUR_PROP_BORDER_MODE,
    D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_PROPERTY_TYPE_ENUM,
    D2D1_PROPERTY_TYPE_FLOAT, ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_10_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BUFFER_DESC,
    D3D11_COMPARISON_NEVER, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR,
    D3D11_MAP_WRITE_DISCARD, D3D11_RASTERIZER_DESC, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::Interface;

use super::glass::properties;
use crate::wave::Block;

const VERTEX: &[u8] = include_bytes!("../../shaders/wave_vs.cso");
const PIXEL: &[u8] = include_bytes!("../../shaders/wave_ps.cso");
/// How far the two weaker pictures of a page are out of focus.
const BLURS: [f32; 2] = [3.0, 12.0];

type Done = windows::core::Result<()>;

/// What every wave is painted with, for one graphics device.
pub struct Pass {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    smooth: ID3D11SamplerState,
    block: ID3D11Buffer,
    both_sides: ID3D11RasterizerState,
}

/// The pages of one wave: the old one and the new one, each sharp and twice
/// out of focus.
pub struct Pictures {
    pages: [[ID2D1Bitmap1; 3]; 2],
    /// In the order of the shader.
    views: [Option<ID3D11ShaderResourceView>; 6],
    pub size: (u32, u32),
}

impl Pass {
    /// An error when this device cannot.
    pub fn new(dxgi: &IDXGIDevice) -> windows::core::Result<Pass> {
        let device: ID3D11Device = dxgi.cast()?;
        let sampler = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let numbers = D3D11_BUFFER_DESC {
            ByteWidth: size_of::<Block>() as u32,
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            ..Default::default()
        };
        let raster = D3D11_RASTERIZER_DESC {
            FillMode: D3D11_FILL_SOLID,
            CullMode: D3D11_CULL_NONE,
            DepthClipEnable: true.into(),
            ..Default::default()
        };
        let (mut vertex, mut pixel, mut smooth, mut block, mut both_sides) = (None, None, None, None, None);
        // SAFETY: structures and bytes that outlive the calls, and valid out
        // pointers.
        unsafe {
            if device.GetFeatureLevel().0 < D3D_FEATURE_LEVEL_10_0.0 {
                return Err(E_NOTIMPL.into());
            }
            device.CreateVertexShader(VERTEX, None, Some(&mut vertex))?;
            device.CreatePixelShader(PIXEL, None, Some(&mut pixel))?;
            device.CreateSamplerState(&sampler, Some(&mut smooth))?;
            device.CreateBuffer(&numbers, None, Some(&mut block))?;
            device.CreateRasterizerState(&raster, Some(&mut both_sides))?;
            let made = |there: bool| if there { Ok(()) } else { Err(E_NOTIMPL) };
            made(vertex.is_some() && pixel.is_some() && smooth.is_some() && block.is_some() && both_sides.is_some())?;
            Ok(Pass {
                context: device.GetImmediateContext()?,
                vertex: vertex.unwrap(),
                pixel: pixel.unwrap(),
                smooth: smooth.unwrap(),
                block: block.unwrap(),
                both_sides: both_sides.unwrap(),
                device,
            })
        }
    }

    /// Room for both pages, in pixels. `dc` is what paints them.
    pub fn pictures(&self, dc: &ID2D1DeviceContext, size: (u32, u32), dpi: u32) -> windows::core::Result<Pictures> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
            ..Default::default()
        };
        let mut views = [const { None }; 6];
        let mut page = |n: usize| -> windows::core::Result<[ID2D1Bitmap1; 3]> {
            let mut one = |k: usize| {
                let mut texture: Option<ID3D11Texture2D> = None;
                // SAFETY: structures that outlive the calls, valid out
                // pointers, and a context of the same device.
                unsafe {
                    self.device.CreateTexture2D(&desc, None, Some(&mut texture))?;
                    let texture = texture.ok_or(E_NOTIMPL)?;
                    self.device
                        .CreateShaderResourceView(&texture, None, Some(&mut views[n * 3 + k]))?;
                    let surface: IDXGISurface = texture.cast()?;
                    dc.CreateBitmapFromDxgiSurface(&surface, Some(&properties(D2D1_BITMAP_OPTIONS_TARGET, dpi as f32)))
                }
            };
            Ok([one(0)?, one(1)?, one(2)?])
        };
        Ok(Pictures {
            pages: [page(0)?, page(1)?],
            views,
            size,
        })
    }

    /// One frame. Nothing stays set: a view that is held would keep a window
    /// from changing its size, and Direct2D uses the same device.
    pub fn draw(&self, onto: &ID3D11Texture2D, pictures: &Pictures, block: &Block) -> Done {
        let view = D3D11_VIEWPORT {
            Width: pictures.size.0 as f32,
            Height: pictures.size.1 as f32,
            MaxDepth: 1.0,
            ..Default::default()
        };
        let c = &self.context;
        // SAFETY: live objects of one device, used on this thread only. The
        // block is as large as the buffer.
        unsafe {
            let mut target = None;
            self.device.CreateRenderTargetView(onto, None, Some(&mut target))?;
            let mut map = Default::default();
            c.Map(&self.block, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut map))?;
            map.pData.cast::<Block>().write_unaligned(*block);
            c.Unmap(&self.block, 0);

            c.OMSetRenderTargets(Some(&[target]), None);
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.RSSetState(&self.both_sides);
            c.RSSetViewports(Some(&[view]));
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.GSSetShader(None, None);
            c.PSSetShader(&self.pixel, None);
            c.PSSetSamplers(0, Some(&[Some(self.smooth.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.block.clone())]));
            c.PSSetShaderResources(0, Some(&pictures.views));
            c.Draw(3, 0);
            c.PSSetShaderResources(0, Some(&[const { None }; 6]));
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

impl Pictures {
    /// Paint a page: 0 is the old one, 1 the new one. All of the picture has
    /// to be covered; the shader cuts the corners.
    pub fn paint(&self, dc: &ID2D1DeviceContext, page: usize, draw: impl FnOnce(&ID2D1DeviceContext) -> Done) -> Done {
        let [sharp, weaker @ ..] = &self.pages[page];
        // SAFETY: a context of this thread and its own bitmaps.
        unsafe {
            dc.SetTarget(sharp);
            dc.BeginDraw();
            dc.Clear(None);
            // Finished before the blur reads it, see `glass::blurred`.
            let drawn = draw(dc).and_then(|()| dc.Flush(None, None)).and_then(|()| {
                weaker
                    .iter()
                    .zip(BLURS)
                    .try_for_each(|(to, by)| blur(dc, sharp, to, by))
            });
            let ended = dc.EndDraw(None, None);
            dc.SetTarget(None);
            drawn.and(ended)
        }
    }
}

fn blur(dc: &ID2D1DeviceContext, from: &ID2D1Bitmap1, to: &ID2D1Bitmap1, by: f32) -> Done {
    // SAFETY: a context of this thread, its own bitmaps, and values as long as
    // the properties want them.
    unsafe {
        dc.SetTarget(to);
        let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur)?;
        blur.SetInput(0, from, true);
        let deviation = D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32;
        blur.SetValue(deviation, D2D1_PROPERTY_TYPE_FLOAT, &by.to_ne_bytes())?;
        let border = D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32;
        blur.SetValue(border, D2D1_PROPERTY_TYPE_ENUM, &D2D1_BORDER_MODE_HARD.0.to_ne_bytes())?;
        let mode = D2D1_COMPOSITE_MODE_SOURCE_COPY;
        dc.DrawImage(&blur.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, mode);
        dc.Flush(None, None)
    }
}
