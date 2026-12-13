//! Gravação de tela: MP4 (H.264 pelo Media Foundation do Windows) e GIF animado (pelo WIC).
//! Os quadros chegam em BGRA de cima para baixo, já do tamanho final.

use std::path::{Path, PathBuf};

use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::IStream;
use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromBuffer, PROPVARIANT, PropVariantClear};
use windows::Win32::System::Variant::VT_UI2;
use windows_core::{HSTRING, Interface, w};

use crate::{Error, Result};

/// MP4 com vídeo H.264, sem som.
pub struct Mp4Writer {
    writer: IMFSinkWriter,
    stream: u32,
    w: u32,
    h: u32,
    fps: u32,
    out: PathBuf,
    done: bool,
}

impl Mp4Writer {
    /// `w` e `h` precisam ser pares (o H.264 exige).
    pub fn create(out: &Path, w: u32, h: u32, fps: u32) -> Result<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)
                .map_err(|e| Error::new("Este Windows não tem o Media Foundation (edições N precisam do Media Feature Pack).", e))?;
            let r = (|| -> windows_core::Result<(IMFSinkWriter, u32)> {
                let writer = MFCreateSinkWriterFromURL(&HSTRING::from(out.as_os_str()), None::<&IMFByteStream>, None::<&IMFAttributes>)?;
                let size = ((w as u64) << 32) | h as u64;
                let rate = ((fps as u64) << 32) | 1;
                let par = (1u64 << 32) | 1;
                let bitrate = ((w as u64 * h as u64 * fps as u64) / 8).clamp(1_000_000, 16_000_000) as u32;
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                t.SetUINT32(&MF_MT_AVG_BITRATE, bitrate)?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
                t.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par)?;
                let stream = writer.AddStream(&t)?;
                let i = MFCreateMediaType()?;
                i.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                i.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
                i.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                i.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
                i.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
                i.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, par)?;
                // Passo positivo: linhas de cima para baixo.
                i.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
                writer.SetInputMediaType(stream, &i, None)?;
                writer.BeginWriting()?;
                Ok((writer, stream))
            })();
            match r {
                Ok((writer, stream)) => Ok(Self { writer, stream, w, h, fps, out: out.to_path_buf(), done: false }),
                Err(e) => {
                    let _ = MFShutdown();
                    let _ = std::fs::remove_file(out);
                    Err(Error::new("O Windows não conseguiu começar o vídeo.", e))
                }
            }
        }
    }

    /// Um quadro; `time` em décimos de microssegundo desde o começo.
    pub fn push(&mut self, bgra: &[u8], time: i64) -> Result<()> {
        let len = self.w * self.h * 4;
        if bgra.len() < len as usize {
            return Err(Error::new("Quadro do tamanho errado.", "tamanho"));
        }
        unsafe {
            let buf = MFCreateMemoryBuffer(len)?;
            let mut p = std::ptr::null_mut();
            buf.Lock(&mut p, None, None)?;
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), p, len as usize);
            buf.Unlock()?;
            buf.SetCurrentLength(len)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buf)?;
            s.SetSampleTime(time)?;
            s.SetSampleDuration(10_000_000 / self.fps as i64)?;
            self.writer.WriteSample(self.stream, &s)?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<PathBuf> {
        self.done = true;
        let r = unsafe { self.writer.Finalize() };
        unsafe {
            let _ = MFShutdown();
        }
        r.map_err(|e| Error::new("O Windows não conseguiu terminar o vídeo.", e))?;
        Ok(self.out.clone())
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        if !self.done {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}

/// GIF animado que repete para sempre. Quadros maiores que `max_w` são reduzidos.
pub struct GifWriter {
    wic: IWICImagingFactory,
    enc: IWICBitmapEncoder,
    _stream: IStream,
    src: (u32, u32),
    dst: (u32, u32),
    out: PathBuf,
}

impl GifWriter {
    pub fn create(out: &Path, w: u32, h: u32, max_w: u32) -> Result<Self> {
        let wic = crate::image::factory()?;
        let stream = crate::image::file_stream(&wic, out)?;
        let k = (max_w as f32 / w as f32).min(1.0);
        let dst = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        unsafe {
            let enc = wic.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            if let Ok(m) = enc.GetMetadataQueryWriter() {
                let app = b"NETSCAPE2.0";
                if let Ok(mut v) = InitPropVariantFromBuffer(app.as_ptr() as *const _, app.len() as u32) {
                    let _ = m.SetMetadataByName(w!("/appext/Application"), &v);
                    let _ = PropVariantClear(&mut v);
                }
                // Bloco de repetição: sub-bloco 1, 0 = repetir sempre.
                let data = [3u8, 1, 0, 0, 0];
                if let Ok(mut v) = InitPropVariantFromBuffer(data.as_ptr() as *const _, data.len() as u32) {
                    let _ = m.SetMetadataByName(w!("/appext/Data"), &v);
                    let _ = PropVariantClear(&mut v);
                }
            }
            Ok(Self { wic, enc, _stream: stream, src: (w, h), dst, out: out.to_path_buf() })
        }
    }

    /// Um quadro que fica `delay_cs` centésimos de segundo na tela.
    pub fn push(&mut self, bgr: &[u8], delay_cs: u16) -> Result<()> {
        let (w, h) = self.src;
        unsafe {
            let b = self.wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, bgr)?;
            let source: IWICBitmapSource = if self.dst != self.src {
                let s = self.wic.CreateBitmapScaler()?;
                s.Initialize(&b, self.dst.0, self.dst.1, WICBitmapInterpolationModeFant)?;
                s.cast()?
            } else {
                b.cast()?
            };
            let pal = self.wic.CreatePalette()?;
            pal.InitializeFromBitmap(&source, 256, false)?;
            let conv = self.wic.CreateFormatConverter()?;
            conv.Initialize(&source, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeNone, &pal, 0.0, WICBitmapPaletteTypeCustom)?;
            let mut frame = None;
            let mut bag = None;
            self.enc.CreateNewFrame(&mut frame, &mut bag)?;
            let frame = frame.ok_or_else(|| Error::new("O Windows não conseguiu gravar o GIF.", "sem quadro"))?;
            frame.Initialize(bag.as_ref())?;
            frame.SetSize(self.dst.0, self.dst.1)?;
            let mut fmt = GUID_WICPixelFormat8bppIndexed;
            frame.SetPixelFormat(&mut fmt)?;
            frame.SetPalette(&pal)?;
            if let Ok(m) = frame.GetMetadataQueryWriter() {
                let mut v = PROPVARIANT::default();
                (*v.Anonymous.Anonymous).vt = VT_UI2;
                (*v.Anonymous.Anonymous).Anonymous.uiVal = delay_cs.max(2);
                let _ = m.SetMetadataByName(w!("/grctlext/Delay"), &v);
            }
            frame.WriteSource(&conv, std::ptr::null())?;
            frame.Commit()?;
        }
        Ok(())
    }

    pub fn finish(self) -> Result<PathBuf> {
        unsafe { self.enc.Commit() }.map_err(|e| Error::new("O Windows não conseguiu terminar o GIF.", e))?;
        Ok(self.out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    fn frames(w: u32, h: u32, n: u32) -> Vec<Vec<u8>> {
        (0..n)
            .map(|i| {
                let mut v = vec![0u8; (w * h * 4) as usize];
                for (j, px) in v.chunks_exact_mut(4).enumerate() {
                    let x = j as u32 % w;
                    px[0] = ((x + i * 9) % 255) as u8;
                    px[1] = (i * 20 % 255) as u8;
                    px[2] = 120;
                }
                v
            })
            .collect()
    }

    #[test]
    fn writes_gif() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let out = std::env::temp_dir().join("vitral-teste-gravacao.gif");
        let _ = std::fs::remove_file(&out);
        let mut g = GifWriter::create(&out, 320, 200, 160).unwrap();
        for f in frames(320, 200, 5) {
            g.push(&f, 10).unwrap();
        }
        let p = g.finish().unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert!(bytes.starts_with(b"GIF89a"));
        assert!(bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
        // Reduzido para 160 de largura.
        assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), 160);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn writes_mp4() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let out = std::env::temp_dir().join("vitral-teste-gravacao.mp4");
        let _ = std::fs::remove_file(&out);
        let mut m = Mp4Writer::create(&out, 320, 240, 20).unwrap();
        for (i, f) in frames(320, 240, 20).iter().enumerate() {
            m.push(f, i as i64 * 500_000).unwrap();
        }
        let p = m.finish().unwrap();
        let bytes = std::fs::read(&p).unwrap();
        assert!(bytes.len() > 1000);
        assert_eq!(&bytes[4..8], b"ftyp");
        let _ = std::fs::remove_file(&p);
    }
}
