//! Imagens pelo WIC (o leitor de imagens do Windows): PNG, JPG, BMP, TIFF, GIF e ICO.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream, STATFLAG_NONAME, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{GUID, HSTRING, Interface};

use crate::{Error, ImgFmt, Result};

/// Pixels BGRA sem pré-multiplicar.
pub(crate) struct Pixels {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

pub(crate) fn factory() -> Result<IWICImagingFactory> {
    Ok(unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? })
}

pub(crate) fn load(wic: &IWICImagingFactory, path: &Path) -> Result<Pixels> {
    unsafe {
        let decoder = wic
            .CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| Error::new("Não deu para abrir esta imagem (formato sem suporte no Windows).", e))?;
        let frame = decoder.GetFrame(0)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        // Fotos de celular guardam "deitada/de pé" à parte (EXIF): aplica para não sair girada.
        let turn = orientation(&frame);
        let conv: IWICBitmapSource = if turn != WICBitmapTransformRotate0 {
            let r = wic.CreateBitmapFlipRotator()?;
            r.Initialize(&conv, turn)?;
            r.cast()?
        } else {
            conv.cast()?
        };
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h)?;
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}

/// Giro pedido pela etiqueta de orientação (EXIF 274) de JPG, TIFF ou HEIC.
fn orientation(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let read = |q: &IWICMetadataQueryReader, name: &str| -> Option<u16> {
        let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
        unsafe {
            q.GetMetadataByName(&HSTRING::from(name), &mut v).ok()?;
            let inner = &v.Anonymous.Anonymous;
            (inner.vt == windows::Win32::System::Variant::VT_UI2).then(|| inner.Anonymous.uiVal)
        }
    };
    let Ok(q) = (unsafe { frame.GetMetadataQueryReader() }) else { return WICBitmapTransformRotate0 };
    let o = ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}", "System.Photo.Orientation"].iter().find_map(|n| read(&q, n)).unwrap_or(1);
    let t = |a: i32| WICBitmapTransformOptions(a);
    match o {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => t(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => t(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Sem transparência (JPG, BMP): pinta sobre branco.
fn flatten(px: &Pixels) -> (u32, Vec<u8>) {
    let stride = (px.w * 3 + 3) & !3;
    let mut out = vec![0u8; (stride * px.h) as usize];
    for y in 0..px.h as usize {
        for x in 0..px.w as usize {
            let s = (y * px.w as usize + x) * 4;
            let d = y * stride as usize + x * 3;
            let a = px.bgra[s + 3] as u32;
            for c in 0..3 {
                out[d + c] = ((px.bgra[s + c] as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
        }
    }
    (stride, out)
}

fn bitmap(wic: &IWICImagingFactory, w: u32, h: u32, fmt: &GUID, stride: u32, data: &[u8]) -> Result<IWICBitmap> {
    Ok(unsafe { wic.CreateBitmapFromMemory(w, h, fmt, stride, data)? })
}

/// Grava `src` no `stream` no formato do recipiente.
fn encode(wic: &IWICImagingFactory, container: &GUID, src: &IWICBitmapSource, stream: &IStream, palette: Option<&IWICPalette>) -> Result<()> {
    unsafe {
        let enc = wic.CreateEncoder(container, std::ptr::null())?;
        enc.Initialize(stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut bag = None;
        enc.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.ok_or_else(|| Error::new("O Windows não conseguiu converter este arquivo.", "sem quadro"))?;
        frame.Initialize(bag.as_ref())?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut fmt = src.GetPixelFormat()?;
        frame.SetPixelFormat(&mut fmt)?;
        if let Some(p) = palette {
            frame.SetPalette(p)?;
        }
        frame.WriteSource(src, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
        Ok(())
    }
}

pub(crate) fn file_stream(wic: &IWICImagingFactory, out: &Path) -> Result<IStream> {
    unsafe {
        let s = wic.CreateStream()?;
        s.InitializeFromFilename(&HSTRING::from(out.as_os_str()), windows::Win32::Foundation::GENERIC_WRITE.0)
            .map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
        Ok(s.cast()?)
    }
}

fn stream_bytes(s: &IStream) -> Result<Vec<u8>> {
    unsafe {
        let mut st = Default::default();
        s.Stat(&mut st, STATFLAG_NONAME)?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let mut buf = vec![0u8; st.cbSize as usize];
        let mut read = 0u32;
        s.Read(buf.as_mut_ptr() as *mut _, buf.len() as u32, Some(&mut read)).ok()?;
        buf.truncate(read as usize);
        Ok(buf)
    }
}

/// Imagem em memória no formato pedido (PNG ou JPG).
pub(crate) fn encode_bytes(wic: &IWICImagingFactory, px: &Pixels, fmt: ImgFmt) -> Result<Vec<u8>> {
    let stream = unsafe { SHCreateMemStream(None) }.ok_or_else(|| Error::new("O Windows não conseguiu converter este arquivo.", "sem memória"))?;
    write(wic, px, fmt, &stream)?;
    stream_bytes(&stream)
}

/// Grava pixels BGRA num arquivo PNG.
pub(crate) fn save_png(out: &Path, w: u32, h: u32, bgra: Vec<u8>) -> Result<()> {
    let wic = factory()?;
    let px = Pixels { w, h, bgra };
    let r = file_stream(&wic, out).and_then(|s| write(&wic, &px, ImgFmt::Png, &s));
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
}

fn write(wic: &IWICImagingFactory, px: &Pixels, fmt: ImgFmt, stream: &IStream) -> Result<()> {
    match fmt {
        ImgFmt::Jpg | ImgFmt::Bmp => {
            let (stride, rgb) = flatten(px);
            let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat24bppBGR, stride, &rgb)?;
            let c = if fmt == ImgFmt::Jpg { GUID_ContainerFormatJpeg } else { GUID_ContainerFormatBmp };
            encode(wic, &c, &b.cast()?, stream, None)
        }
        ImgFmt::Png | ImgFmt::Tiff => {
            let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
            let c = if fmt == ImgFmt::Png { GUID_ContainerFormatPng } else { GUID_ContainerFormatTiff };
            encode(wic, &c, &b.cast()?, stream, None)
        }
        ImgFmt::Gif => unsafe {
            // GIF tem no máximo 256 cores: paleta tirada da própria imagem.
            let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
            let pal = wic.CreatePalette()?;
            pal.InitializeFromBitmap(&b, 256, true)?;
            let conv = wic.CreateFormatConverter()?;
            conv.Initialize(&b, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeErrorDiffusion, &pal, 0.0, WICBitmapPaletteTypeCustom)?;
            encode(wic, &GUID_ContainerFormatGif, &conv.cast()?, stream, Some(&pal))
        },
        ImgFmt::Ico => {
            let bytes = ico(wic, px)?;
            unsafe {
                let mut written = 0u32;
                stream.Write(bytes.as_ptr() as *const _, bytes.len() as u32, Some(&mut written)).ok()?;
            }
            Ok(())
        }
    }
}

/// Reduz para caber num quadrado `side` × `side`, centralizado e com fundo transparente.
fn square(wic: &IWICImagingFactory, px: &Pixels, side: u32) -> Result<Pixels> {
    let k = (side as f32 / px.w as f32).min(side as f32 / px.h as f32);
    let (w, h) = (((px.w as f32 * k).round() as u32).max(1), ((px.h as f32 * k).round() as u32).max(1));
    let src = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
    let mut small = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let sc = wic.CreateBitmapScaler()?;
        sc.Initialize(&src, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
        sc.CopyPixels(std::ptr::null(), w * 4, &mut small)?;
    }
    let mut out = vec![0u8; (side * side * 4) as usize];
    let (ox, oy) = ((side - w.min(side)) / 2, (side - h.min(side)) / 2);
    for y in 0..h.min(side) {
        let d = (((oy + y) * side + ox) * 4) as usize;
        let s = (y * w * 4) as usize;
        let n = (w.min(side) * 4) as usize;
        out[d..d + n].copy_from_slice(&small[s..s + n]);
    }
    Ok(Pixels { w: side, h: side, bgra: out })
}

/// Ícone do Windows com 16, 32, 48 e 256 pixels (cada tamanho guardado como PNG).
fn ico(wic: &IWICImagingFactory, px: &Pixels) -> Result<Vec<u8>> {
    let sizes = [16u32, 32, 48, 256];
    let mut images = Vec::new();
    for s in sizes {
        images.push(encode_bytes(wic, &square(wic, px, s)?, ImgFmt::Png)?);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let b = if *s >= 256 { 0 } else { *s as u8 };
        out.extend_from_slice(&[b, b, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(img.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend_from_slice(&img);
    }
    Ok(out)
}

pub(crate) fn convert(src: &Path, fmt: ImgFmt) -> Result<PathBuf> {
    let wic = factory()?;
    let px = load(&wic, src)?;
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(fmt.ext()));
    let r = file_stream(&wic, &out).and_then(|s| write(&wic, &px, fmt, &s));
    if r.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    r.map(|_| out)
}

/// Lado maior da foto reduzida (bom para mandar por mensagem e e-mail).
pub const SHRINK_SIDE: u32 = 1920;

/// Foto menor: no máximo 1920 px no lado maior, em JPG (PNG se tiver transparência).
pub(crate) fn shrink(src: &Path) -> Result<PathBuf> {
    let wic = factory()?;
    let px = load(&wic, src)?;
    let k = (SHRINK_SIDE as f32 / px.w.max(px.h) as f32).min(1.0);
    let (w, h) = (((px.w as f32 * k).round() as u32).max(1), ((px.h as f32 * k).round() as u32).max(1));
    let small = if k < 1.0 {
        let b = bitmap(&wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
        let mut out = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let sc = wic.CreateBitmapScaler()?;
            sc.Initialize(&b, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
            sc.CopyPixels(std::ptr::null(), w * 4, &mut out)?;
        }
        Pixels { w, h, bgra: out }
    } else {
        px
    };
    let alpha = small.bgra.chunks(4).any(|p| p[3] < 250);
    let fmt = if alpha { ImgFmt::Png } else { ImgFmt::Jpg };
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(fmt.ext()));
    let r = file_stream(&wic, &out).and_then(|s| write(&wic, &small, fmt, &s));
    if r.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    r.map(|_| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_between_formats() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("vitral-img-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wic = factory().unwrap();
        // 40×20, metade transparente.
        let mut bgra = vec![0u8; 40 * 20 * 4];
        for (i, p) in bgra.chunks_mut(4).enumerate() {
            p.copy_from_slice(&[200, 100, (i % 40) as u8 * 6, if i % 40 < 20 { 255 } else { 0 }]);
        }
        let px = Pixels { w: 40, h: 20, bgra };
        let png = dir.join("a.png");
        std::fs::write(&png, encode_bytes(&wic, &px, ImgFmt::Png).unwrap()).unwrap();
        for f in [ImgFmt::Jpg, ImgFmt::Bmp, ImgFmt::Tiff, ImgFmt::Gif, ImgFmt::Ico] {
            let out = convert(&png, f).unwrap();
            assert_eq!(out.extension().unwrap(), f.ext());
            let back = load(&wic, &out).unwrap();
            if f == ImgFmt::Ico {
                assert_eq!(back.w, 16); // primeiro tamanho do ícone
            } else {
                assert_eq!((back.w, back.h), (40, 20), "{f:?}");
            }
        }
        // Reduzir: imagem grande cai para 1920 no lado maior; com transparência fica PNG.
        let big = Pixels { w: 4000, h: 1000, bgra: vec![255u8; 4000 * 1000 * 4] };
        let bigp = dir.join("grande.png");
        std::fs::write(&bigp, encode_bytes(&wic, &big, ImgFmt::Png).unwrap()).unwrap();
        let s = shrink(&bigp).unwrap();
        assert_eq!(s.extension().unwrap(), "jpg");
        let sp = load(&wic, &s).unwrap();
        assert_eq!((sp.w, sp.h), (1920, 480));
        assert_eq!(shrink(&png).unwrap().extension().unwrap(), "png");
        // JPG sem transparência: o fundo vira branco.
        let jpg = load(&wic, &dir.join("a.jpg")).unwrap();
        assert!(jpg.bgra[(10 * 40 + 35) * 4] > 230);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn applies_exif_orientation() {
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("vitral-exif-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wic = factory().unwrap();
        // JPG 60×20 marcado como "girar 90°" (orientação 6), como sai de muitos celulares.
        let (w, h) = (60u32, 20u32);
        let rgb = vec![128u8; (w * 3 * h) as usize];
        let src = bitmap(&wic, w, h, &GUID_WICPixelFormat24bppBGR, w * 3, &rgb).unwrap();
        let out = dir.join("celular.jpg");
        unsafe {
            let st = file_stream(&wic, &out).unwrap();
            let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).unwrap();
            enc.Initialize(&st, WICBitmapEncoderNoCache).unwrap();
            let (mut f, mut bag) = (None, None);
            enc.CreateNewFrame(&mut f, &mut bag).unwrap();
            let f = f.unwrap();
            f.Initialize(bag.as_ref()).unwrap();
            f.SetSize(w, h).unwrap();
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            f.SetPixelFormat(&mut fmt).unwrap();
            let q = f.GetMetadataQueryWriter().unwrap();
            let mut v = PROPVARIANT::default();
            (*v.Anonymous.Anonymous).vt = windows::Win32::System::Variant::VT_UI2;
            (*v.Anonymous.Anonymous).Anonymous.uiVal = 6;
            q.SetMetadataByName(&HSTRING::from("/app1/ifd/{ushort=274}"), &v).unwrap();
            f.WriteSource(&src, std::ptr::null()).unwrap();
            f.Commit().unwrap();
            enc.Commit().unwrap();
        }
        let px = load(&wic, &out).unwrap();
        assert_eq!((px.w, px.h), (20, 60));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
