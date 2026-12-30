//! Imagens pelo WIC (o leitor de imagens do Windows): PNG, JPG, BMP, TIFF, GIF e ICO.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::{VT_UI1, VT_UI2};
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
    // WebP, Photoshop, TGA…: o Windows não abre (ou só com extensão), nós abrimos.
    let mut head = [0u8; 16];
    let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    if let Some(own) = crate::extra::sniff(&head[..read], &crate::ext_of(path)) {
        return crate::extra::load(path, own);
    }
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

/// Número curto guardado nos dados da imagem.
pub(crate) fn meta_u16(q: &IWICMetadataQueryReader, name: &str) -> Option<u16> {
    let mut v = PROPVARIANT::default();
    unsafe {
        q.GetMetadataByName(&HSTRING::from(name), &mut v).ok()?;
        let inner = &v.Anonymous.Anonymous;
        let n = match inner.vt {
            VT_UI2 => Some(inner.Anonymous.uiVal),
            VT_UI1 => Some(inner.Anonymous.bVal as u16),
            _ => None,
        };
        let _ = windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut v);
        n
    }
}

/// Giro pedido pela etiqueta de orientação (EXIF 274) de JPG, TIFF ou HEIC.
fn orientation(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let Ok(q) = (unsafe { frame.GetMetadataQueryReader() }) else { return WICBitmapTransformRotate0 };
    turn_options(["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}", "System.Photo.Orientation"].iter().find_map(|n| meta_u16(&q, n)).unwrap_or(1))
}

/// O giro do Windows para cada posição do EXIF (1 a 8). Com os dois juntos, o Windows espelha
/// antes de girar.
pub(crate) fn turn_options(o: u16) -> WICBitmapTransformOptions {
    let t = |a: i32| WICBitmapTransformOptions(a);
    match o {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => t(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => t(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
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
    encode_quality(wic, container, src, stream, palette, None)
}

/// Igual a `encode`, com a qualidade do JPG (0 a 1; `None` = a padrão do Windows).
fn encode_quality(wic: &IWICImagingFactory, container: &GUID, src: &IWICBitmapSource, stream: &IStream, palette: Option<&IWICPalette>, quality: Option<f32>) -> Result<()> {
    encode_with(wic, container, src, stream, palette, quality, None)
}

/// Copia os dados da câmera (data, lugar, lente) de `from` e marca a foto como "já de pé".
fn copy_camera_data(wic: &IWICImagingFactory, container: &GUID, from: &Path, frame: &IWICBitmapFrameEncode) -> windows_core::Result<()> {
    unsafe {
        let d = wic.CreateDecoderFromFilename(&HSTRING::from(from.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        if d.GetContainerFormat()? != *container {
            return Ok(());
        }
        let reader: IWICMetadataBlockReader = d.GetFrame(0)?.cast()?;
        frame.cast::<IWICMetadataBlockWriter>()?.InitializeFromBlockReader(&reader)?;
        let q = frame.GetMetadataQueryWriter()?;
        let base = if *container == GUID_ContainerFormatJpeg { "/app1/ifd" } else { "/ifd" };
        if q.GetMetadataByName(&HSTRING::from(format!("{base}/{{ushort=274}}")), std::ptr::null_mut()).is_ok() {
            let mut v = PROPVARIANT::default();
            (*v.Anonymous.Anonymous).vt = VT_UI2;
            (*v.Anonymous.Anonymous).Anonymous.uiVal = 1;
            q.SetMetadataByName(&HSTRING::from(format!("{base}/{{ushort=274}}")), &v)?;
        }
        // A miniatura guardada mostraria a foto de antes da edição.
        let _ = q.RemoveMetadataByName(&HSTRING::from("/app1/thumb"));
        Ok(())
    }
}

/// Grava pixels BGRA no formato pedido, com qualidade (JPG) e, se pedido, os dados da foto `from`.
pub(crate) fn save_with(wic: &IWICImagingFactory, out: &Path, px: &Pixels, fmt: crate::photo::SaveAs, quality: f32, from: Option<&Path>) -> Result<()> {
    use crate::photo::SaveAs as S;
    let stream = file_stream(wic, out)?;
    let plain = match fmt {
        S::Jpg => {
            let (stride, rgb) = flatten(px);
            let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat24bppBGR, stride, &rgb)?;
            return encode_with(wic, &GUID_ContainerFormatJpeg, &b.cast()?, &stream, None, Some(quality), from);
        }
        S::Tiff => {
            let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
            return encode_with(wic, &GUID_ContainerFormatTiff, &b.cast()?, &stream, None, None, None);
        }
        S::Png => ImgFmt::Png,
        S::Bmp => ImgFmt::Bmp,
        S::Gif => ImgFmt::Gif,
        S::Ico => ImgFmt::Ico,
    };
    write(wic, px, plain, &stream)
}

#[allow(clippy::too_many_arguments)]
fn encode_with(wic: &IWICImagingFactory, container: &GUID, src: &IWICBitmapSource, stream: &IStream, palette: Option<&IWICPalette>, quality: Option<f32>, from: Option<&Path>) -> Result<()> {
    unsafe {
        let enc = wic.CreateEncoder(container, std::ptr::null())?;
        enc.Initialize(stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut bag = None;
        enc.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.ok_or_else(|| Error::new("O Windows não conseguiu converter este arquivo.", "sem quadro"))?;
        if let (Some(q), Some(bag)) = (quality, bag.as_ref()) {
            use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
            use windows::Win32::System::Variant::VARIANT;
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let opt = PROPBAG2 { pstrName: windows_core::PWSTR(name.as_mut_ptr()), ..Default::default() };
            bag.Write(1, &opt, &VARIANT::from(q.clamp(0.0, 1.0)))?;
        }
        frame.Initialize(bag.as_ref())?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h)?;
        frame.SetSize(w, h)?;
        let mut fmt = src.GetPixelFormat()?;
        frame.SetPixelFormat(&mut fmt)?;
        if let Some(p) = palette {
            frame.SetPalette(p)?;
        }
        // Sem os dados da câmera a foto vale do mesmo jeito.
        if let Some(from) = from {
            let _ = copy_camera_data(wic, container, from, &frame);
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

/// Muda o tamanho (com o filtro de alta qualidade do Windows).
pub(crate) fn resize(wic: &IWICImagingFactory, px: &Pixels, w: u32, h: u32) -> Result<Pixels> {
    let src = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &px.bgra)?;
    let mut out = vec![0u8; w as usize * h as usize * 4];
    unsafe {
        let sc = wic.CreateBitmapScaler()?;
        sc.Initialize(&src, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
        sc.CopyPixels(std::ptr::null(), w * 4, &mut out)?;
    }
    Ok(Pixels { w, h, bgra: out })
}

fn mem_stream() -> Result<IStream> {
    unsafe { SHCreateMemStream(None) }.ok_or_else(|| Error::new("O Windows não conseguiu converter este arquivo.", "sem memória"))
}

/// JPG em memória com a qualidade pedida (0 a 1). A transparência vira branco.
pub(crate) fn jpg_bytes(wic: &IWICImagingFactory, px: &Pixels, quality: f32) -> Result<Vec<u8>> {
    let (stride, rgb) = flatten(px);
    let b = bitmap(wic, px.w, px.h, &GUID_WICPixelFormat24bppBGR, stride, &rgb)?;
    let stream = mem_stream()?;
    encode_quality(wic, &GUID_ContainerFormatJpeg, &b.cast()?, &stream, None, Some(quality))?;
    stream_bytes(&stream)
}

/// Abre uma imagem que está na memória.
pub(crate) fn decode(wic: &IWICImagingFactory, bytes: &[u8]) -> Result<Pixels> {
    unsafe {
        let stream = SHCreateMemStream(Some(bytes)).ok_or_else(|| Error::new("O Windows não conseguiu converter este arquivo.", "sem memória"))?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&dec.GetFrame(0)?, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Pixels { w, h, bgra })
    }
}

/// Melhor e pior qualidade aceitas antes de diminuir a imagem.
const BEST: f32 = 0.92;
const WORST: f32 = 0.50;

/// JPG com no máximo `limit` bytes: primeiro baixa a qualidade; se não bastar, diminui a
/// imagem aos poucos (nunca abaixo de 64 pixels no lado maior).
pub(crate) fn jpg_within(wic: &IWICImagingFactory, px: Pixels, limit: usize) -> Result<Vec<u8>> {
    let mut px = px;
    for _ in 0..12 {
        let best = jpg_bytes(wic, &px, BEST)?;
        if best.len() <= limit {
            return Ok(best);
        }
        let worst = jpg_bytes(wic, &px, WORST)?;
        if worst.len() <= limit {
            // Procura a maior qualidade que cabe.
            let (mut lo, mut hi, mut out) = (WORST, BEST, worst);
            for _ in 0..5 {
                let q = (lo + hi) * 0.5;
                let t = jpg_bytes(wic, &px, q)?;
                if t.len() <= limit {
                    lo = q;
                    out = t;
                } else {
                    hi = q;
                }
            }
            return Ok(out);
        }
        let k = ((limit as f32 / worst.len() as f32).sqrt() * 0.96).clamp(0.2, 0.92);
        let (w, h) = (((px.w as f32 * k) as u32).max(1), ((px.h as f32 * k) as u32).max(1));
        if w.max(h) < 64 {
            break;
        }
        px = resize(wic, &px, w, h)?;
    }
    Err(Error::new("Não deu para chegar a esse tamanho.", format!("limite {limit}")))
}

/// Comprime a imagem até caber em `kb` (JPG ao lado do original: "foto 200 KB.jpg").
pub(crate) fn fit(src: &Path, kb: u32) -> Result<PathBuf> {
    let wic = factory()?;
    let limit = kb as usize * 1000;
    let bytes = jpg_within(&wic, load(&wic, src)?, limit)?;
    let out = crate::free_path(&crate::parent(src), &format!("{} {}", crate::stem(src), crate::size_label(kb)), Some("jpg"));
    std::fs::write(&out, bytes).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
    Ok(out)
}

/// Lado maior da foto reduzida (bom para mandar por mensagem e e-mail).
pub const SHRINK_SIDE: u32 = 1920;

/// Foto menor: no máximo 1920 px no lado maior, em JPG (PNG se tiver transparência).
pub(crate) fn shrink(src: &Path) -> Result<PathBuf> {
    let wic = factory()?;
    let px = load(&wic, src)?;
    let k = (SHRINK_SIDE as f32 / px.w.max(px.h) as f32).min(1.0);
    let (w, h) = (((px.w as f32 * k).round() as u32).max(1), ((px.h as f32 * k).round() as u32).max(1));
    let small = if k < 1.0 { resize(&wic, &px, w, h)? } else { px };
    let alpha = small.bgra.chunks(4).any(|p| p[3] < 250);
    let fmt = if alpha { ImgFmt::Png } else { ImgFmt::Jpg };
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(fmt.ext()));
    let r = file_stream(&wic, &out).and_then(|s| write(&wic, &small, fmt, &s));
    if r.is_err() {
        let _ = std::fs::remove_file(&out);
    }
    r.map(|_| out)
}

/// Para os testes: JPG com a marca de posição e o nome da câmera, como sai de um celular.
#[cfg(test)]
pub(crate) fn jpg_with_turn(wic: &IWICImagingFactory, out: &Path, w: u32, h: u32, turn: u16) -> Result<()> {
    let rgb = vec![128u8; (w * 3 * h) as usize];
    let src = bitmap(wic, w, h, &GUID_WICPixelFormat24bppBGR, w * 3, &rgb)?;
    unsafe {
        let st = file_stream(wic, out)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        enc.Initialize(&st, WICBitmapEncoderNoCache)?;
        let (mut f, mut bag) = (None, None);
        enc.CreateNewFrame(&mut f, &mut bag)?;
        let f = f.unwrap();
        f.Initialize(bag.as_ref())?;
        f.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat24bppBGR;
        f.SetPixelFormat(&mut fmt)?;
        let q = f.GetMetadataQueryWriter()?;
        let mut v = PROPVARIANT::default();
        (*v.Anonymous.Anonymous).vt = VT_UI2;
        (*v.Anonymous.Anonymous).Anonymous.uiVal = turn;
        q.SetMetadataByName(&HSTRING::from("/app1/ifd/{ushort=274}"), &v)?;
        let mut name = b"Camera Teste\0".to_vec();
        let mut v = PROPVARIANT::default();
        (*v.Anonymous.Anonymous).vt = windows::Win32::System::Variant::VT_LPSTR;
        (*v.Anonymous.Anonymous).Anonymous.pszVal = windows_core::PSTR(name.as_mut_ptr());
        q.SetMetadataByName(&HSTRING::from("/app1/ifd/{ushort=271}"), &v)?;
        // O texto é nosso: não deixa o Windows soltar.
        std::mem::forget(v);
        f.WriteSource(&src, std::ptr::null())?;
        f.Commit()?;
        enc.Commit()?;
    }
    Ok(())
}

/// Para os testes: TIFF (sem perda) com a marca de posição.
#[cfg(test)]
pub(crate) fn tiff_with_turn(wic: &IWICImagingFactory, out: &Path, w: u32, h: u32, bgra: &[u8], turn: u16) -> Result<()> {
    let src = bitmap(wic, w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, bgra)?;
    unsafe {
        let st = file_stream(wic, out)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatTiff, std::ptr::null())?;
        enc.Initialize(&st, WICBitmapEncoderNoCache)?;
        let (mut f, mut bag) = (None, None);
        enc.CreateNewFrame(&mut f, &mut bag)?;
        let f = f.unwrap();
        f.Initialize(bag.as_ref())?;
        f.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        f.SetPixelFormat(&mut fmt)?;
        let mut v = PROPVARIANT::default();
        (*v.Anonymous.Anonymous).vt = VT_UI2;
        (*v.Anonymous.Anonymous).Anonymous.uiVal = turn;
        f.GetMetadataQueryWriter()?.SetMetadataByName(&HSTRING::from("/ifd/{ushort=274}"), &v)?;
        f.WriteSource(&src, std::ptr::null())?;
        f.Commit()?;
        enc.Commit()?;
    }
    Ok(())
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
        // Comprimir até um tamanho: imagem com ruído (difícil de comprimir) cabe no limite.
        let mut seed = 1u32;
        let noise: Vec<u8> = (0..1200 * 800 * 4)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                if i % 4 == 3 { 255 } else { (seed >> 24) as u8 }
            })
            .collect();
        let hard = dir.join("ruido.png");
        std::fs::write(&hard, encode_bytes(&wic, &Pixels { w: 1200, h: 800, bgra: noise }, ImgFmt::Png).unwrap()).unwrap();
        for kb in [200u32, 500] {
            let f = fit(&hard, kb).unwrap();
            let n = std::fs::metadata(&f).unwrap().len();
            assert!(n <= kb as u64 * 1000 && n > kb as u64 * 400, "{kb} KB: {n} bytes");
            let back = load(&wic, &f).unwrap();
            assert!((back.w as f32 / back.h as f32 - 1.5).abs() < 0.02);
        }
        // Já cabe: sai na melhor qualidade, sem diminuir.
        let easy = load(&wic, &fit(&png, 200).unwrap()).unwrap();
        assert_eq!((easy.w, easy.h), (40, 20));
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
