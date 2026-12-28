//! Lays the aurora (`crate::aurora`) over a finished frame with Direct3D, and
//! the ghost (`crate::ghost`) behind one. Their texts are `shaders/aurora.hlsl`
//! and `shaders/ghost.hlsl`; they are built into the app, and
//! `tests/wave_shader.rs` builds them.

use std::mem::size_of;

use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::Direct3D::{D3D_FEATURE_LEVEL_10_0, D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BLEND, D3D11_BLEND_DESC, D3D11_BLEND_DEST_ALPHA, D3D11_BLEND_INV_DEST_ALPHA,
    D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD, D3D11_BLEND_ZERO, D3D11_BUFFER_DESC,
    D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE, D3D11_FILL_SOLID, D3D11_MAP_WRITE_DISCARD,
    D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT, ID3D11BlendState,
    ID3D11Buffer, ID3D11Device, ID3D11DeviceContext, ID3D11PixelShader, ID3D11RasterizerState, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::Interface;

use super::glass::{Brush, Shape};
use crate::aurora::{self, Block, Shown};
use crate::theme::{Glass, Theme};

/// The wave's: one triangle that covers all of the picture.
const VERTEX: &[u8] = include_bytes!("../../shaders/wave_vs.cso");
const PIXEL: &[u8] = include_bytes!("../../shaders/aurora_ps.cso");
const GHOST: &[u8] = include_bytes!("../../shaders/ghost_ps.cso");

/// One for a device.
pub struct Pass {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    block: ID3D11Buffer,
    both_sides: ID3D11RasterizerState,
    over: ID3D11BlendState,
    /// Of the numbers.
    bytes: usize,
}

impl Pass {
    /// An error when this device cannot.
    pub fn new(dxgi: &IDXGIDevice) -> windows::core::Result<Pass> {
        // Only where the card is, and the card stays as solid as it is.
        let blend = [
            D3D11_BLEND_DEST_ALPHA,
            D3D11_BLEND_INV_SRC_ALPHA,
            D3D11_BLEND_ZERO,
            D3D11_BLEND_ONE,
        ];
        Pass::of(dxgi, PIXEL, size_of::<Block>(), blend)
    }

    /// The ghost's: it is painted behind what is there.
    pub fn ghost(dxgi: &IDXGIDevice) -> windows::core::Result<Pass> {
        let behind = [D3D11_BLEND_INV_DEST_ALPHA, D3D11_BLEND_ONE];
        let blend = [behind[0], behind[1], behind[0], behind[1]];
        Pass::of(dxgi, GHOST, size_of::<crate::ghost::Block>(), blend)
    }

    /// `blend`: new and old colour, new and old alpha.
    fn of(
        dxgi: &IDXGIDevice,
        shader: &[u8],
        bytes: usize,
        [new, old, new_alpha, old_alpha]: [D3D11_BLEND; 4],
    ) -> windows::core::Result<Pass> {
        let device: ID3D11Device = dxgi.cast()?;
        let numbers = D3D11_BUFFER_DESC {
            ByteWidth: bytes as u32,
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
        let mut blend = D3D11_BLEND_DESC::default();
        blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: new,
            DestBlend: old,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: new_alpha,
            DestBlendAlpha: old_alpha,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
        let (mut vertex, mut pixel, mut block, mut both_sides, mut over) = (None, None, None, None, None);
        // SAFETY: structures and bytes that outlive the calls, and valid out
        // pointers.
        unsafe {
            if device.GetFeatureLevel().0 < D3D_FEATURE_LEVEL_10_0.0 {
                return Err(E_NOTIMPL.into());
            }
            device.CreateVertexShader(VERTEX, None, Some(&mut vertex))?;
            device.CreatePixelShader(shader, None, Some(&mut pixel))?;
            device.CreateBuffer(&numbers, None, Some(&mut block))?;
            device.CreateRasterizerState(&raster, Some(&mut both_sides))?;
            device.CreateBlendState(&blend, Some(&mut over))?;
            Ok(Pass {
                context: device.GetImmediateContext()?,
                vertex: vertex.ok_or(E_NOTIMPL)?,
                pixel: pixel.ok_or(E_NOTIMPL)?,
                block: block.ok_or(E_NOTIMPL)?,
                both_sides: both_sides.ok_or(E_NOTIMPL)?,
                over: over.ok_or(E_NOTIMPL)?,
                device,
                bytes,
            })
        }
    }

    /// Lay it over all of `onto`, which has this size in pixels. Nothing stays
    /// set, as in [`super::wave::Pass::draw`].
    pub fn draw<T: Copy>(&self, onto: &ID3D11Texture2D, size: (u32, u32), block: &T) -> windows::core::Result<()> {
        assert_eq!(size_of::<T>(), self.bytes);
        let view = D3D11_VIEWPORT {
            Width: size.0 as f32,
            Height: size.1 as f32,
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
            map.pData.cast::<T>().write_unaligned(*block);
            c.Unmap(&self.block, 0);

            c.OMSetRenderTargets(Some(&[target]), None);
            c.OMSetBlendState(&self.over, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.RSSetState(&self.both_sides);
            c.RSSetViewports(Some(&[view]));
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.GSSetShader(None, None);
            c.PSSetShader(&self.pixel, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.block.clone())]));
            c.Draw(3, 0);
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

/// The same colours with one brush: on a pill, where it turns, and wherever
/// they stand still. `full`: with some light inside the line.
pub fn border(
    dc: &ID2D1DeviceContext,
    shape: Shape,
    shown: &Shown,
    theme: Theme,
    full: bool,
) -> windows::core::Result<()> {
    let (b, Shape([x, y, w, h], _)) = (Brush(dc), shape);
    let (sin, cos) = (shown.turn * std::f32::consts::TAU).sin_cos();
    // Both ends are where the shape ends in this direction.
    let long = ((cos * w).abs() + (sin * h).abs()) / 2.0;
    let (mx, my) = (x + w / 2.0, y + h / 2.0);
    let ends = [-long, long].map(|far| (mx + far * cos, my + far * sin));
    let strength = shown.strength * aurora::peak(theme);
    let line = |wide: f32, part: f32| -> windows::core::Result<()> {
        let stops = aurora::stops(&Glass::get(theme).aurora, shown.green, strength * part);
        b.line(shape, wide, &b.linear(ends[0], ends[1], &stops)?);
        Ok(())
    };
    if full {
        line(6.0, 0.20)?;
    }
    line(1.5, 1.0)
}
