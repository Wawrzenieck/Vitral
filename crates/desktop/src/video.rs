//! Vídeo como papel de parede, pelo Media Foundation do Windows (decodificação na placa de
//! vídeo, sem bibliotecas extras). Mudo, em repetição, pausado quando ninguém está vendo.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11Texture2D};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::{BSTR, implement};

#[implement(IMFMediaEngineNotify)]
struct Notify {
    failed: &'static AtomicBool,
}

impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> windows_core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            log::warn!("papel de parede: o vídeo não abriu (erro {param1}, {param2:#x})");
            self.failed.store(true, Ordering::Relaxed);
        }
        Ok(())
    }
}

pub struct Video {
    engine: IMFMediaEngine,
    _manager: IMFDXGIDeviceManager,
    failed: &'static AtomicBool,
    last: i64,
    size: (u32, u32),
    pub playing: bool,
}

impl Video {
    pub fn open(device: &ID3D11Device, path: &Path) -> windows_core::Result<Self> {
        unsafe {
            MFStartup(0x0002_0070, MFSTARTUP_LITE)?;
            let mut token = 0u32;
            let mut manager = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.unwrap();
            manager.ResetDevice(device, token)?;
            // Um aviso por vídeo aberto; a sobra (1 byte) some quando o processo termina.
            let failed: &'static AtomicBool = Box::leak(Box::new(AtomicBool::new(false)));
            let notify: IMFMediaEngineNotify = Notify { failed }.into();
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 3)?;
            let attrs = attrs.unwrap();
            attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
            attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            // Tempo real: menos quadros guardados à frente (menos memória).
            let engine = factory.CreateInstance((MF_MEDIA_ENGINE_FORCEMUTE.0 | MF_MEDIA_ENGINE_REAL_TIME_MODE.0) as u32, &attrs)?;
            engine.SetMuted(true)?;
            engine.SetLoop(true)?;
            engine.SetAutoPlay(true)?;
            engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
            Ok(Self { engine, _manager: manager, failed, last: -1, size: (0, 0), playing: true })
        }
    }

    /// Tamanho do vídeo, quando já se sabe.
    pub fn size(&self) -> Option<(u32, u32)> {
        (self.size.0 > 0).then_some(self.size)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Toca ou pausa (sem custo de decodificação enquanto pausado).
    pub fn set_playing(&mut self, on: bool) {
        if on != self.playing {
            self.playing = on;
            unsafe {
                let _ = if on { self.engine.Play() } else { self.engine.Pause() };
            }
        }
    }

    /// Há um quadro novo desde a última vez?
    pub fn tick(&mut self) -> bool {
        let Ok(pts) = (unsafe { self.engine.OnVideoStreamTick() }) else { return false };
        if pts < 0 || pts == self.last {
            return false;
        }
        self.last = pts;
        if self.size.0 == 0 {
            let (mut w, mut h) = (0, 0);
            unsafe {
                let _ = self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h));
            }
            self.size = (w, h);
        }
        self.size.0 > 0
    }

    /// Copia o quadro atual para `dst`, cortando as sobras para preencher a tela sem distorcer.
    pub fn draw(&self, dst: &ID3D11Texture2D, w: u32, h: u32) {
        let (vw, vh) = (self.size.0.max(1) as f32, self.size.1.max(1) as f32);
        let (sa, da) = (vw / vh, w as f32 / h.max(1) as f32);
        let src = if sa > da {
            let k = da / sa;
            MFVideoNormalizedRect { left: (1.0 - k) / 2.0, top: 0.0, right: (1.0 + k) / 2.0, bottom: 1.0 }
        } else {
            let k = sa / da;
            MFVideoNormalizedRect { left: 0.0, top: (1.0 - k) / 2.0, right: 1.0, bottom: (1.0 + k) / 2.0 }
        };
        let rect = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
        let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
        unsafe {
            let _ = self.engine.TransferVideoFrame(dst, Some(&src), &rect, Some(&black));
        }
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
            let _ = MFShutdown();
        }
    }
}
