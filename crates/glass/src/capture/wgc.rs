//! Captura por Windows.Graphics.Capture (usada no Windows 11, sem borda amarela).
//! No Windows 10 também funciona, mas o sistema desenha uma borda amarela no monitor.

use std::sync::Arc;

use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem,
    GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows_core::Interface;
use vitral_render::{Gpu, SendCom};

/// Janela de eco da Graphics.Capture.
const WGC_ECHO_MS: u64 = 50;

use super::{MirrorMapping, Rotation, Shared, create_mirror};

pub struct WgcCapture {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    token: i64,
}

impl WgcCapture {
    pub fn start(gpu: &Gpu, hmon: HMONITOR, shared: Arc<Shared>) -> windows_core::Result<Self> {
        let win11 = vitral_core::winver::get().is_win11();
        if win11 {
            // Pede permissão para capturar sem a borda amarela (concedida automaticamente
            // para apps desktop).
            match GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
                .and_then(|op| op.join())
            {
                Ok(status) => log::info!("WGC: acesso sem borda: {status:?}"),
                Err(e) => log::warn!("WGC: pedido de acesso sem borda falhou: {e}"),
            }
        }

        let interop = windows_core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForMonitor(hmon)? };
        let size = item.Size()?;

        let inspectable = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&gpu.dxgi_device)? };
        let d3d: IDirect3DDevice = inspectable.cast()?;

        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let _ = GetMonitorInfoW(hmon, &mut mi);
        }
        let mapping = MirrorMapping { monitor: mi.rcMonitor, mirror_w: 0, mirror_h: 0, rotation: Rotation::R0 };

        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &d3d,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        if win11 {
            if let Err(e) = session.SetIsBorderRequired(false) {
                log::warn!("WGC: não deu para tirar a borda: {e}");
            }
        }

        let device = SendCom(gpu.device.clone());
        let context = SendCom(gpu.context.clone());
        let d3d_for_recreate = SendCom(d3d.clone());
        let current_size = std::sync::Mutex::new(size);

        let handler = TypedEventHandler::<Direct3D11CaptureFramePool, windows_core::IInspectable>::new(
            move |pool, _| {
                // Captura os embrulhos inteiros (Send), não os campos internos.
                let (device, context, d3d_for_recreate) = (&device, &context, &d3d_for_recreate);
                let Some(pool) = pool.as_ref() else { return Ok(()) };
                // Trava do D3D antes de mexer na captura (ver `DeviceLock`).
                let _lock = vitral_render::DeviceLock::new(&device.0);
                let frame = match pool.TryGetNextFrame() {
                    Ok(f) => f,
                    Err(_) => return Ok(()),
                };
                shared.frames.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let content = frame.ContentSize()?;
                {
                    let mut cur = current_size.lock().unwrap();
                    if content.Width != cur.Width || content.Height != cur.Height {
                        *cur = content;
                        *shared.mirror.lock().unwrap() = None;
                        pool.Recreate(&d3d_for_recreate.0, DirectXPixelFormat::B8G8R8A8UIntNormalized, 1, content)?;
                        return Ok(());
                    }
                }
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let tex: ID3D11Texture2D = unsafe { access.GetInterface()? };
                copy_frame(&device.0, &context.0, &tex, mapping, &shared)?;
                let _ = frame.Close();
                // Sem retângulos alterados nesta API (no Windows 10): quadros que chegam
                // logo depois de um quadro nosso são tratados como eco da nossa janela
                // (o Windows 10 manda dois por apresentação).
                if shared.recently_presented(WGC_ECHO_MS) {
                    shared.self_skipped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                } else {
                    shared.touched.store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
                    shared.notify();
                }
                Ok(())
            },
        );
        let token = pool.FrameArrived(&handler)?;
        session.StartCapture()?;
        Ok(Self { pool, session, token })
    }

    pub fn stop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn copy_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    tex: &ID3D11Texture2D,
    mapping: MirrorMapping,
    shared: &Shared,
) -> windows_core::Result<()> {
    let mut guard = shared.mirror.lock().unwrap();
    if guard.is_none() {
        *guard = Some(create_mirror(device, tex, mapping)?);
    }
    let mirror = guard.as_ref().unwrap();
    unsafe { context.CopyResource(&mirror.tex.0, tex) };
    Ok(())
}
