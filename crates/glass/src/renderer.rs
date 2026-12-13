use std::sync::Arc;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use vitral_render::{Gpu, GpuMemory};

use crate::capture::MirrorMapping;
use crate::{GlassParams, Quality};

static VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_vs.cso"));
static PS_EXTRACT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_extract.cso"));
static PS_DOWN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_down.cso"));
static PS_UP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_up.cso"));
static PS_COMPOSITE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/glass_composite.cso"));

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PassCb {
    src_texel: [f32; 2],
    dst_texel: [f32; 2],
    uv_origin: [f32; 2],
    uv_axis_x: [f32; 2],
    uv_axis_y: [f32; 2],
    kawase: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct GlassCb {
    view_size: [f32; 2],
    region_origin: [f32; 2],
    region_size: [f32; 2],
    cursor: [f32; 2],
    shape: [f32; 4],
    radius: f32,
    refraction: f32,
    edge_width: f32,
    chroma: f32,
    tint: [f32; 4],
    light1: [f32; 4],
    light1_color: [f32; 4],
    light2: [f32; 4],
    light2_color: [f32; 4],
    cursor_radius: f32,
    cursor_intensity: f32,
    grain: f32,
    mode: f32,
    shadow_opacity: f32,
    shadow_radius: f32,
    shadow_offset_y: f32,
    rim_intensity: f32,
    body_alpha: f32,
    saturation: f32,
    scale: f32,
    _pad: f32,
}

const _: () = assert!(std::mem::size_of::<PassCb>() % 16 == 0);
const _: () = assert!(std::mem::size_of::<GlassCb>() == 192);

struct RenderTex {
    _tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    rtv: ID3D11RenderTargetView,
    w: u32,
    h: u32,
}

/// Forma do vidro em px da janela.
#[derive(Clone, Copy, Debug, Default)]
pub struct ShapeRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct GlassRenderer {
    vs: ID3D11VertexShader,
    ps_extract: ID3D11PixelShader,
    ps_down: ID3D11PixelShader,
    ps_up: ID3D11PixelShader,
    ps_composite: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    /// Mistura pré-multiplicada: várias formas de vidro na mesma janela.
    blend: ID3D11BlendState,
    pass_cb: ID3D11Buffer,
    glass_cb: ID3D11Buffer,
    levels: Vec<RenderTex>,
    levels_key: (u32, u32, u32),
    /// Região da área de trabalho que está na textura desfocada.
    bg_region: Option<RECT>,
    mem: Arc<GpuMemory>,
}

fn buffer(device: &ID3D11Device, size: usize) -> windows_core::Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size as u32,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..Default::default()
    };
    let mut b = None;
    unsafe { device.CreateBuffer(&desc, None, Some(&mut b))? };
    Ok(b.unwrap())
}

fn render_tex(device: &ID3D11Device, w: u32, h: u32) -> windows_core::Result<RenderTex> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    unsafe {
        let mut tex = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        let mut srv = None;
        device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        let mut rtv = None;
        device.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
        Ok(RenderTex { _tex: tex, srv: srv.unwrap(), rtv: rtv.unwrap(), w, h })
    }
}

impl GlassRenderer {
    pub fn new(gpu: &Gpu) -> windows_core::Result<Self> {
        let d = &gpu.device;
        unsafe {
            let mut vs = None;
            d.CreateVertexShader(VS, None, Some(&mut vs))?;
            let ps = |bytes: &[u8]| -> windows_core::Result<ID3D11PixelShader> {
                let mut p = None;
                d.CreatePixelShader(bytes, None, Some(&mut p))?;
                Ok(p.unwrap())
            };
            let sdesc = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            d.CreateSamplerState(&sdesc, Some(&mut sampler))?;
            Ok(Self {
                vs: vs.unwrap(),
                ps_extract: ps(PS_EXTRACT)?,
                ps_down: ps(PS_DOWN)?,
                ps_up: ps(PS_UP)?,
                ps_composite: ps(PS_COMPOSITE)?,
                sampler: sampler.unwrap(),
                blend: {
                    let mut bd = D3D11_BLEND_DESC::default();
                    bd.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                        BlendEnable: true.into(),
                        SrcBlend: D3D11_BLEND_ONE,
                        DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                        BlendOp: D3D11_BLEND_OP_ADD,
                        SrcBlendAlpha: D3D11_BLEND_ONE,
                        DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                        BlendOpAlpha: D3D11_BLEND_OP_ADD,
                        RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
                    };
                    let mut b = None;
                    d.CreateBlendState(&bd, Some(&mut b))?;
                    b.unwrap()
                },
                pass_cb: buffer(d, std::mem::size_of::<PassCb>())?,
                glass_cb: buffer(d, std::mem::size_of::<GlassCb>())?,
                levels: Vec::new(),
                levels_key: (0, 0, 0),
                bg_region: None,
                mem: gpu.mem.clone(),
            })
        }
    }

    fn levels_bytes(&self) -> i64 {
        self.levels.iter().map(|l| l.w as i64 * l.h as i64 * 4).sum()
    }

    fn ensure_levels(&mut self, gpu: &Gpu, w: u32, h: u32, passes: u32) -> windows_core::Result<()> {
        if self.levels_key == (w, h, passes) && !self.levels.is_empty() {
            return Ok(());
        }
        self.mem.add(-self.levels_bytes());
        self.levels.clear();
        let (mut lw, mut lh) = (w.max(1), h.max(1));
        for _ in 0..=passes {
            self.levels.push(render_tex(&gpu.device, lw, lh)?);
            lw = (lw / 2).max(1);
            lh = (lh / 2).max(1);
        }
        self.levels_key = (w, h, passes);
        self.mem.add(self.levels_bytes());
        Ok(())
    }

    /// Libera as texturas do desfoque (ex.: no modo Economia ou ao esconder).
    pub fn release_background(&mut self) {
        self.mem.add(-self.levels_bytes());
        self.levels.clear();
        self.levels_key = (0, 0, 0);
        self.bg_region = None;
    }

    pub fn has_background(&self) -> bool {
        self.bg_region.is_some() && !self.levels.is_empty()
    }

    fn pass(&self, gpu: &Gpu, ps: &ID3D11PixelShader, src: &ID3D11ShaderResourceView, dst: &RenderTex, cb: &PassCb) {
        let ctx = &gpu.context;
        unsafe {
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(Some(&[Some(dst.rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: dst.w as f32,
                Height: dst.h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.UpdateSubresource(&self.pass_cb, 0, None, cb as *const _ as *const _, 0, 0);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.pass_cb.clone())]));
            ctx.PSSetShader(ps, None);
            ctx.PSSetShaderResources(0, Some(&[Some(src.clone())]));
            ctx.Draw(3, 0);
        }
    }

    fn common_state(&self, gpu: &Gpu) {
        let ctx = &gpu.context;
        unsafe {
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.IASetInputLayout(None);
            ctx.VSSetShader(&self.vs, None);
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.OMSetBlendState(None, None, 0xffff_ffff);
        }
    }

    /// Recalcula o fundo desfocado da região `region` (área de trabalho) a partir do espelho.
    pub fn update_background(
        &mut self,
        gpu: &Gpu,
        mirror: &ID3D11ShaderResourceView,
        mapping: &MirrorMapping,
        region: RECT,
        quality: Quality,
    ) -> windows_core::Result<()> {
        let rw = (region.right - region.left).max(1) as u32;
        let rh = (region.bottom - region.top).max(1) as u32;
        let f = quality.downsample();
        let passes = quality.blur_passes();
        self.ensure_levels(gpu, rw.div_ceil(f), rh.div_ceil(f), passes)?;
        self.common_state(gpu);

        let (o, ax, ay) = mapping.uv_transform(region);
        let l0 = &self.levels[0];
        let cb = PassCb {
            src_texel: [1.0 / mapping.mirror_w.max(1) as f32, 1.0 / mapping.mirror_h.max(1) as f32],
            dst_texel: [1.0 / l0.w as f32, 1.0 / l0.h as f32],
            uv_origin: o,
            uv_axis_x: ax,
            uv_axis_y: ay,
            kawase: 1.0,
            _pad: 0.0,
        };
        self.pass(gpu, &self.ps_extract, mirror, l0, &cb);

        for i in 0..passes as usize {
            let (src, dst) = (&self.levels[i], &self.levels[i + 1]);
            let cb = PassCb {
                src_texel: [1.0 / src.w as f32, 1.0 / src.h as f32],
                dst_texel: [1.0 / dst.w as f32, 1.0 / dst.h as f32],
                kawase: 1.0,
                ..Default::default()
            };
            self.pass(gpu, &self.ps_down, &src.srv, dst, &cb);
        }
        for i in (0..passes as usize).rev() {
            let (src, dst) = (&self.levels[i + 1], &self.levels[i]);
            let cb = PassCb {
                src_texel: [1.0 / src.w as f32, 1.0 / src.h as f32],
                dst_texel: [1.0 / dst.w as f32, 1.0 / dst.h as f32],
                kawase: 1.0,
                ..Default::default()
            };
            self.pass(gpu, &self.ps_up, &src.srv, dst, &cb);
        }
        unsafe { gpu.context.PSSetShaderResources(0, Some(&[None])) };
        self.bg_region = Some(region);
        Ok(())
    }

    /// Desenha o vidro na janela inteira (`rtv` com `view_w` × `view_h` px).
    /// `window_origin` = canto superior esquerdo da janela na área de trabalho.
    /// `cursor` em px da janela, ou None.
    #[allow(clippy::too_many_arguments)]
    pub fn composite(
        &self,
        gpu: &Gpu,
        rtv: &ID3D11RenderTargetView,
        view_w: u32,
        view_h: u32,
        window_origin: (i32, i32),
        shape: ShapeRect,
        cursor: Option<(f32, f32)>,
        p: &GlassParams,
        live: bool,
        scale: f32,
    ) {
        self.draw_shape(gpu, rtv, view_w, view_h, window_origin, shape, cursor, p, live, scale, false);
    }

    /// Uma forma de vidro por cima do que já está desenhado em `rtv` (sem limpar antes).
    #[allow(clippy::too_many_arguments)]
    pub fn composite_over(
        &self,
        gpu: &Gpu,
        rtv: &ID3D11RenderTargetView,
        view_w: u32,
        view_h: u32,
        window_origin: (i32, i32),
        shape: ShapeRect,
        cursor: Option<(f32, f32)>,
        p: &GlassParams,
        scale: f32,
    ) {
        self.draw_shape(gpu, rtv, view_w, view_h, window_origin, shape, cursor, p, true, scale, true);
    }

    /// Várias formas de vidro na mesma janela (ex.: os grupos de ícones soltos da barra).
    #[allow(clippy::too_many_arguments)]
    pub fn composite_many(
        &self,
        gpu: &Gpu,
        rtv: &ID3D11RenderTargetView,
        view_w: u32,
        view_h: u32,
        window_origin: (i32, i32),
        shapes: &[ShapeRect],
        cursor: Option<(f32, f32)>,
        p: &GlassParams,
        live: bool,
        scale: f32,
    ) {
        unsafe {
            gpu.context.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0]);
        }
        for s in shapes {
            self.draw_shape(gpu, rtv, view_w, view_h, window_origin, *s, cursor, p, live, scale, true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_shape(
        &self,
        gpu: &Gpu,
        rtv: &ID3D11RenderTargetView,
        view_w: u32,
        view_h: u32,
        window_origin: (i32, i32),
        shape: ShapeRect,
        cursor: Option<(f32, f32)>,
        p: &GlassParams,
        live: bool,
        scale: f32,
        blend: bool,
    ) {
        let ctx = &gpu.context;
        let live = live && self.has_background();
        let (region_origin, region_size) = match self.bg_region {
            Some(r) if live => (
                [(r.left - window_origin.0) as f32, (r.top - window_origin.1) as f32],
                [(r.right - r.left) as f32, (r.bottom - r.top) as f32],
            ),
            _ => ([0.0, 0.0], [1.0, 1.0]),
        };
        let l1 = p.light1.dir();
        let l2 = p.light2.dir();
        let cb = GlassCb {
            view_size: [view_w as f32, view_h as f32],
            region_origin,
            region_size,
            cursor: cursor.map(|c| [c.0, c.1]).unwrap_or([-10000.0, -10000.0]),
            shape: [shape.x, shape.y, shape.w, shape.h],
            radius: p.corner_radius * scale,
            refraction: p.refraction * scale,
            edge_width: p.edge_width * scale,
            chroma: p.chroma,
            tint: if live { p.tint } else { [p.static_tint[0], p.static_tint[1], p.static_tint[2], 1.0] },
            light1: [l1[0], l1[1], p.light1.intensity, p.light1.sharpness],
            light1_color: [p.light1.color[0], p.light1.color[1], p.light1.color[2], 1.0],
            light2: [l2[0], l2[1], p.light2.intensity, p.light2.sharpness],
            light2_color: [p.light2.color[0], p.light2.color[1], p.light2.color[2], 1.0],
            cursor_radius: p.cursor_radius * scale,
            cursor_intensity: p.cursor_intensity,
            grain: p.grain,
            mode: if live { 0.0 } else { 1.0 },
            shadow_opacity: p.shadow_opacity,
            shadow_radius: p.shadow_radius * scale,
            shadow_offset_y: p.shadow_offset_y * scale,
            rim_intensity: p.rim_intensity,
            body_alpha: p.body_alpha,
            saturation: p.saturation,
            scale,
            _pad: 0.0,
        };
        self.common_state(gpu);
        unsafe {
            if blend {
                ctx.OMSetBlendState(&self.blend, None, 0xffff_ffff);
            }
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(Some(&[Some(rtv.clone())]), None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: view_w as f32,
                Height: view_h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.UpdateSubresource(&self.glass_cb, 0, None, &cb as *const _ as *const _, 0, 0);
            ctx.PSSetConstantBuffers(0, Some(&[Some(self.glass_cb.clone())]));
            ctx.PSSetShader(&self.ps_composite, None);
            let srv = if live { Some(self.levels[0].srv.clone()) } else { None };
            ctx.PSSetShaderResources(0, Some(&[srv]));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }
}

impl Drop for GlassRenderer {
    fn drop(&mut self) {
        self.mem.add(-self.levels_bytes());
    }
}
