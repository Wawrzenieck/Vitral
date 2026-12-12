//! Captura por DXGI Desktop Duplication (usada no Windows 10: nÃ£o tem borda amarela).
//!
//! Uma thread espera quadros novos do Windows, copia sÃ³ os retÃ¢ngulos que mudaram
//! para o espelho e avisa a janela quando a mudanÃ§a cruza uma regiÃ£o de interesse.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{D3D11_BOX, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE180, DXGI_MODE_ROTATION_ROTATE270,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_MOVE_RECT,
    IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows_core::Interface;
use vitral_render::{DeviceLock, Gpu, SendCom};

use super::{MirrorMapping, Rotation, Shared, create_mirror};

/// Intervalo entre consultas por quadro novo (â‰ˆ 60 Hz).
const POLL_MS: u64 = 16;
/// Depois de um quadro que nÃ£o mexeu atrÃ¡s das nossas janelas (um vÃ­deo ou texto rolando em outra
/// parte da tela), espera mais antes do prÃ³ximo. O Windows junta as mudanÃ§as desse meio-tempo
/// no quadro seguinte (`AccumulatedFrames`), entÃ£o nada se perde; sÃ³ gasta menos CPU.
const IDLE_POLL_MS: u64 = 66;

pub struct DdaCapture {
    thread: Option<JoinHandle<()>>,
}

struct Ctx {
    device: SendCom<ID3D11Device>,
    context: SendCom<ID3D11DeviceContext>,
    output: SendCom<IDXGIOutput1>,
    mapping: MirrorMapping,
}

impl DdaCapture {
    pub fn start(gpu: &Gpu, _hmon: HMONITOR, shared: Arc<Shared>) -> windows_core::Result<Self> {
        let output = gpu
            .output
            .as_ref()
            .ok_or_else(|| windows_core::Error::new(windows::Win32::Foundation::E_FAIL, "monitor sem saÃ­da DXGI nesta placa"))?;
        let output1: IDXGIOutput1 = output.cast()?;
        let desc = unsafe { output.GetDesc()? };
        let rotation = match desc.Rotation {
            r if r == DXGI_MODE_ROTATION_ROTATE90 => Rotation::R90,
            r if r == DXGI_MODE_ROTATION_ROTATE180 => Rotation::R180,
            r if r == DXGI_MODE_ROTATION_ROTATE270 => Rotation::R270,
            _ => Rotation::R0,
        };
        let mapping = MirrorMapping { monitor: desc.DesktopCoordinates, mirror_w: 0, mirror_h: 0, rotation };
        // Cria jÃ¡ aqui para reportar erro cedo (ex.: placa errada, tela segura).
        let dupl = unsafe { output1.DuplicateOutput(&gpu.device)? };
        log::info!("DDA: monitor {:?}, rotaÃ§Ã£o {:?}", desc.DesktopCoordinates, rotation);

        let ctx = Ctx {
            device: SendCom(gpu.device.clone()),
            context: SendCom(gpu.context.clone()),
            output: SendCom(output1),
            mapping,
        };
        let dupl = SendCom(dupl);
        let thread = std::thread::Builder::new()
            .name("vitral-captura-dda".into())
            .stack_size(256 * 1024)
            .spawn(move || run(ctx, Some(dupl.0), shared))
            .map_err(|e| windows_core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string()))?;
        Ok(Self { thread: Some(thread) })
    }

    pub fn stop(&mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(ctx: Ctx, mut dupl: Option<IDXGIOutputDuplication>, shared: Arc<Shared>) {
    let mut first = true;
    let mut dirty: Vec<RECT> = Vec::new();
    let mut moves: Vec<DXGI_OUTDUPL_MOVE_RECT> = Vec::new();

    while !shared.stop.load(Relaxed) {
        let Some(d) = dupl.as_ref() else {
            std::thread::sleep(Duration::from_millis(500));
            let recreated = {
                let _lock = DeviceLock::new(&ctx.device.0);
                unsafe { ctx.output.0.DuplicateOutput(&ctx.device.0) }
            };
            match recreated {
                Ok(nd) => {
                    log::info!("DDA: duplicaÃ§Ã£o recriada");
                    dupl = Some(nd);
                    first = true;
                }
                Err(e) => log::debug!("DDA: ainda sem duplicaÃ§Ã£o: {e}"),
            }
            continue;
        };

        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        // Trava do D3D primeiro, sempre (ver `DeviceLock`); solta antes de dormir.
        let lock = DeviceLock::new(&ctx.device.0);
        match unsafe { d.AcquireNextFrame(0, &mut info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                // Espera fora da trava da placa: AcquireNextFrame com tempo de espera
                // segura a trava do dispositivo e deixa a thread da interface parada.
                drop(lock);
                std::thread::sleep(Duration::from_millis(POLL_MS));
                continue;
            }
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                log::info!("DDA: acesso perdido (troca de modo/tela segura); recriando");
                dupl = None;
                continue;
            }
            Err(e) => {
                log::warn!("DDA: erro em AcquireNextFrame: {e}");
                dupl = None;
                continue;
            }
        }

        // SÃ³ o ponteiro do mouse mudou: nada a fazer.
        if info.LastPresentTime == 0 && !first {
            unsafe {
                let _ = d.ReleaseFrame();
            }
            drop(lock);
            std::thread::sleep(Duration::from_millis(POLL_MS));
            continue;
        }
        shared.frames.fetch_add(1, Relaxed);

        let relevant = (|| -> windows_core::Result<bool> {
            let tex: ID3D11Texture2D = res.as_ref().unwrap().cast()?;
            let mut guard = shared.mirror.lock().unwrap();
            if guard.is_none() {
                *guard = Some(create_mirror(&ctx.device.0, &tex, ctx.mapping)?);
                first = true;
            }
            let mirror = guard.as_ref().unwrap();
            let mapping = mirror.mapping;

            if first || info.TotalMetadataBufferSize == 0 {
                unsafe { ctx.context.0.CopyResource(&mirror.tex.0, &tex) };
                first = false;
                shared.touched.store(u64::MAX, Relaxed);
                return Ok(true);
            }

            // RetÃ¢ngulos que se moveram (ex.: rolagem): cÃ³pia completa, Ã© raro.
            let cap = (info.TotalMetadataBufferSize as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()).max(1);
            moves.resize(cap, Default::default());
            let mut needed = 0u32;
            let move_bytes = (moves.len() * std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32;
            unsafe { d.GetFrameMoveRects(move_bytes, moves.as_mut_ptr(), &mut needed)? };
            let n_moves = needed as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>();
            if n_moves > 0 {
                unsafe { ctx.context.0.CopyResource(&mirror.tex.0, &tex) };
                shared.touched.store(u64::MAX, Relaxed);
                return Ok(true);
            }

            let cap = (info.TotalMetadataBufferSize as usize / std::mem::size_of::<RECT>()).max(1);
            dirty.resize(cap, RECT::default());
            let dirty_bytes = (dirty.len() * std::mem::size_of::<RECT>()) as u32;
            unsafe { d.GetFrameDirtyRects(dirty_bytes, dirty.as_mut_ptr(), &mut needed)? };
            let n_dirty = needed as usize / std::mem::size_of::<RECT>();
            let mut relevant = false;
            let mut echo = false;
            for r in &dirty[..n_dirty] {
                let b = D3D11_BOX {
                    left: r.left.max(0) as u32,
                    top: r.top.max(0) as u32,
                    front: 0,
                    right: r.right.max(0) as u32,
                    bottom: r.bottom.max(0) as u32,
                    back: 1,
                };
                if b.right <= b.left || b.bottom <= b.top {
                    continue;
                }
                unsafe {
                    ctx.context.0.CopySubresourceRegion(&mirror.tex.0, 0, b.left, b.top, 0, &tex, 0, Some(&b));
                }
                if shared.touches(r, &mapping) {
                    if shared.is_self_change(r, &mapping) {
                        echo = true;
                    } else {
                        relevant = true;
                        shared.mark_touched(r, &mapping);
                    }
                }
            }
            if shared.regions.lock().unwrap().is_empty() {
                relevant = n_dirty > 0;
            }
            if echo {
                // NÃ£o "gasta" o eco: com vÃ¡rias janelas nossas (ilha, dock, barra) o Windows
                // pode entregar os ecos em quadros separados. O prazo curto jÃ¡ limita.
                if !relevant {
                    shared.self_skipped.fetch_add(1, Relaxed);
                }
            }
            Ok(relevant)
        })();

        unsafe {
            let _ = d.ReleaseFrame();
        }
        drop(res);
        drop(lock);

        match relevant {
            Ok(true) => {
                shared.notify();
                // No máximo ~30 leituras por segundo; o Windows junta o que mudou nesse meio-tempo.
                std::thread::sleep(Duration::from_millis(POLL_MS * 2));
            }
            Ok(false) => std::thread::sleep(Duration::from_millis(IDLE_POLL_MS)),
            Err(e) => log::warn!("DDA: erro ao copiar quadro: {e}"),
        }
    }
    log::debug!("DDA: thread encerrada");
}
