use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1, ID2D1Bitmap1,
};
use windows::Win32::Graphics::Direct3D11::{ID3D11RenderTargetView, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionAnimation, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGISurface, IDXGISwapChain2,
};
use windows_core::Interface;

use crate::Gpu;

/// Uma janela desenhada por DirectComposition: swapchain com transparência
/// (alfa pré-multiplicado), sem o bitmap de redirecionamento do Windows.
pub struct Surface {
    pub dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    pub swapchain: IDXGISwapChain2,
    waitable: HANDLE,
    pub width: u32,
    pub height: u32,
    rtv: Option<ID3D11RenderTargetView>,
    d2d_target: Option<ID2D1Bitmap1>,
    /// Para descontar da conta de memória de vídeo quando a superfície some.
    mem: std::sync::Arc<crate::GpuMemory>,
}

const SWAP_FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

fn bytes(w: u32, h: u32) -> i64 {
    // 2 buffers BGRA
    2 * w as i64 * h as i64 * 4
}

impl Surface {
    pub fn new(gpu: &Gpu, hwnd: HWND, width: u32, height: u32) -> windows_core::Result<Self> {
        unsafe {
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width.max(1),
                Height: height.max(1),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: SWAP_FLAGS.0 as u32,
            };
            let sc1 = gpu.dxgi_factory.CreateSwapChainForComposition(&gpu.device, &desc, None)?;
            let swapchain: IDXGISwapChain2 = sc1.cast()?;
            swapchain.SetMaximumFrameLatency(1)?;
            let waitable = swapchain.GetFrameLatencyWaitableObject();

            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&gpu.dxgi_device)?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let visual = dcomp.CreateVisual()?;
            visual.SetContent(&swapchain)?;
            target.SetRoot(&visual)?;
            dcomp.Commit()?;

            gpu.mem.add(bytes(desc.Width, desc.Height));
            let mut s = Self {
                mem: gpu.mem.clone(),
                dcomp,
                _target: target,
                _visual: visual,
                swapchain,
                waitable,
                width: desc.Width,
                height: desc.Height,
                rtv: None,
                d2d_target: None,
            };
            s.create_views(gpu)?;
            Ok(s)
        }
    }

    fn create_views(&mut self, gpu: &Gpu) -> windows_core::Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.swapchain.GetBuffer(0)?;
            let mut rtv = None;
            gpu.device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
            self.rtv = rtv;

            let surface: IDXGISurface = self.swapchain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            self.d2d_target = Some(gpu.d2d.CreateBitmapFromDxgiSurface(&surface, Some(&props))?);
            Ok(())
        }
    }

    /// Muda o tamanho do swapchain (ex.: mudança de DPI ou de monitor).
    pub fn resize(&mut self, gpu: &Gpu, width: u32, height: u32) -> windows_core::Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        if width == self.width && height == self.height {
            return Ok(());
        }
        unsafe {
            gpu.d2d.SetTarget(None);
            self.rtv = None;
            self.d2d_target = None;
            gpu.context.ClearState();
            gpu.context.Flush();
            self.swapchain.ResizeBuffers(0, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, SWAP_FLAGS)?;
        }
        gpu.mem.add(bytes(width, height) - bytes(self.width, self.height));
        self.width = width;
        self.height = height;
        self.create_views(gpu)
    }

    pub fn rtv(&self) -> &ID3D11RenderTargetView {
        self.rtv.as_ref().expect("rtv")
    }

    pub fn d2d_target(&self) -> &ID2D1Bitmap1 {
        self.d2d_target.as_ref().expect("d2d target")
    }

    /// Objeto que fica sinalizado quando o swapchain aceita um novo quadro
    /// (ritmo do monitor).
    pub fn waitable(&self) -> HANDLE {
        self.waitable
    }

    /// Entrada suave: a janela esmaece de 0 a 1 e cresce de `from_scale` até o tamanho certo,
    /// a partir do ponto (`ox`, `oy`) dado em fração da largura/altura. Quem anima é o
    /// compositor do Windows (DWM), na taxa do monitor e sem nenhum quadro nosso.
    /// `rise`: de quantos pixels abaixo ela vem subindo enquanto cresce.
    pub fn animate_in(&self, ox: f32, oy: f32, from_scale: f32, rise: f32, secs: f32) -> windows_core::Result<()> {
        unsafe {
            let d = &self.dcomp;
            let fade = d.CreateAnimation()?;
            // Fica visível antes de terminar de crescer: parece mais rápido e mais macio.
            ease_out_cubic(&fade, 0.0, 1.0, secs * 0.7)?;
            let effect = d.CreateEffectGroup()?;
            effect.SetOpacity(&fade)?;
            let grow = d.CreateAnimation()?;
            ease_out_cubic(&grow, from_scale, 1.0, secs)?;
            let scale = d.CreateScaleTransform()?;
            scale.SetCenterX2(ox * self.width as f32)?;
            scale.SetCenterY2(oy * self.height as f32)?;
            scale.SetScaleX(&grow)?;
            scale.SetScaleY(&grow)?;
            self._visual.SetEffect(&effect)?;
            if rise != 0.0 {
                let up = d.CreateAnimation()?;
                ease_out_cubic(&up, rise, 0.0, secs)?;
                let slide = d.CreateTranslateTransform()?;
                slide.SetOffsetY(&up)?;
                let parts: [Option<windows::Win32::Graphics::DirectComposition::IDCompositionTransform>; 2] = [Some(scale.cast()?), Some(slide.cast()?)];
                self._visual.SetTransform(&d.CreateTransformGroup(&parts)?)?;
            } else {
                self._visual.SetTransform(&scale)?;
            }
            d.Commit()
        }
    }

    /// Saída feita pelo compositor do Windows (sem quadros nossos): esmaece e encolhe até
    /// `to_scale` em volta do ponto (`ox`, `oy`), em `secs` segundos, acelerando no fim.
    pub fn animate_out(&self, ox: f32, oy: f32, to_scale: f32, secs: f32) -> windows_core::Result<()> {
        unsafe {
            let d = &self.dcomp;
            let fade = d.CreateAnimation()?;
            ease_in_cubic(&fade, 1.0, 0.0, secs)?;
            let effect = d.CreateEffectGroup()?;
            effect.SetOpacity(&fade)?;
            let shrink = d.CreateAnimation()?;
            ease_in_cubic(&shrink, 1.0, to_scale, secs)?;
            let scale = d.CreateScaleTransform()?;
            scale.SetCenterX2(ox * self.width as f32)?;
            scale.SetCenterY2(oy * self.height as f32)?;
            scale.SetScaleX(&shrink)?;
            scale.SetScaleY(&shrink)?;
            self._visual.SetEffect(&effect)?;
            self._visual.SetTransform(&scale)?;
            d.Commit()
        }
    }

    /// Apresenta sincronizado com o monitor.
    pub fn present(&self) -> windows_core::Result<()> {
        unsafe { self.swapchain.Present(1, DXGI_PRESENT(0)).ok() }
    }

}

/// Curva que sai rápido e chega devagar: v(t) = v0 + (v1 - v0) · (1 - (1 - t/T)³).
fn ease_out_cubic(a: &IDCompositionAnimation, v0: f32, v1: f32, secs: f32) -> windows_core::Result<()> {
    let (d, t) = (v1 - v0, secs.max(0.01));
    unsafe {
        a.AddCubic(0.0, v0, 3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t))?;
        a.End(t as f64, v1)
    }
}

/// Curva que começa devagar e acelera: v(t) = v0 + (v1 - v0) · (t/T)².
fn ease_in_cubic(a: &IDCompositionAnimation, v0: f32, v1: f32, secs: f32) -> windows_core::Result<()> {
    let (d, t) = (v1 - v0, secs.max(0.01));
    unsafe {
        a.AddCubic(0.0, v0, 0.0, d / (t * t), 0.0)?;
        a.End(t as f64, v1)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.mem.add(-bytes(self.width, self.height));
        if !self.waitable.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.waitable);
            }
        }
    }
}
