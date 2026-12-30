//! Abrir uma foto para ver: primeiro pequena (do tamanho da tela) e, com zoom, só o pedaço que
//! aparece. Assim uma foto de 50 megapixels não ocupa 200 MB só para ser olhada.
//!
//! Aplica a posição da câmera (EXIF) e o perfil de cores, toca GIF e WebP animados e desenha
//! SVG no tamanho pedido. Tudo roda na thread de quem chama (nunca a da tela).

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1CreateFactory, ID2D1DeviceContext5, ID2D1Factory1};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows_core::{GUID, HSTRING, Interface};
use windows_numerics::Matrix3x2;

use crate::image::{Pixels, factory};
use crate::{Error, Result, extra};

/// Até este tamanho a foto pode ficar inteira na memória enquanto há zoom (fica fluido);
/// acima dele cada pedaço é lido do arquivo.
const KEEP_WHOLE: u64 = 64_000_000;

/// Pixels BGRA prontos para a placa de vídeo (transparência já multiplicada).
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// Um pedaço da foto (pixels da foto já na posição certa).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Still,
    /// GIF ou WebP que se mexe.
    Moving,
    /// TIFF com várias páginas, ícone com vários tamanhos.
    Pages(u32),
    /// Desenho: nítido em qualquer zoom.
    Vector,
}

enum Source {
    /// O arquivo fica aberto por nós, deixando os outros apagarem ou mudarem o nome dele.
    Wic { decoder: IWICBitmapDecoder, frame: IWICBitmapFrameDecode, _file: Option<std::fs::File> },
    /// Formatos nossos: a imagem inteira, guardada só enquanto for usada.
    Own(&'static str),
    Svg(Vec<u8>),
}

pub struct Photo {
    wic: IWICImagingFactory,
    path: PathBuf,
    source: Source,
    /// Tamanho já na posição certa.
    pub w: u32,
    pub h: u32,
    pub kind: Kind,
    /// "JPEG", "PNG", "ARW"…
    pub format: String,
    turn: u16,
    pub alpha: bool,
    /// Perfil de cores diferente do sRGB.
    color: Option<IWICColorContext>,
    /// A foto inteira (com zoom, ou formatos nossos).
    whole: std::cell::RefCell<Option<IWICBitmap>>,
}

/// Abre a foto sem travar o arquivo: enquanto ela está na tela, ainda dá para apagar, mover ou
/// mudar o nome.
fn decoder_for(wic: &IWICImagingFactory, path: &Path) -> windows_core::Result<(IWICBitmapDecoder, Option<std::fs::File>)> {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        if let Ok(f) = std::fs::File::open(path) {
            if let Ok(d) = wic.CreateDecoderFromFileHandle(f.as_raw_handle() as usize, std::ptr::null(), WICDecodeMetadataCacheOnDemand) {
                return Ok((d, Some(f)));
            }
        }
        wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map(|d| (d, None))
    }
}

fn unreadable(ext: &str, e: impl std::fmt::Display) -> Error {
    let m = match ext {
        "heic" | "heif" | "hif" => "Para abrir fotos HEIC, o Windows precisa das extensões HEIF (gratuita) e HEVC (paga em alguns PCs).",
        "avif" => "Para abrir fotos AVIF, o Windows precisa das extensões gratuitas AV1 e HEIF.",
        "jxl" => "Fotos JPEG XL só abrem no Windows 11 (24H2 ou mais novo), com a extensão gratuita da Microsoft.",
        _ if is_raw(ext) => "Para abrir fotos de câmera (RAW), o Windows precisa de uma extensão gratuita.",
        // Tipos que todo Windows abre: se não abriu, o problema é o arquivo.
        "jpg" | "jpeg" | "jpe" | "jfif" | "png" | "gif" | "bmp" | "dib" | "tif" | "tiff" | "ico" => "Este arquivo está estragado ou incompleto.",
        _ if extensions().any(|x| x == ext) => "Não deu para abrir esta imagem (formato sem suporte no Windows).",
        _ => "Isto não é uma imagem que o Vitral abra.",
    };
    Error::new(m, e)
}

/// Página da Microsoft Store com a extensão que falta para este tipo de foto.
pub fn missing_extension(ext: &str) -> Option<&'static str> {
    let heif = || factory().is_ok_and(|w| unsafe { w.CreateDecoder(&GUID_ContainerFormatHeif, std::ptr::null()) }.is_ok());
    match ext {
        "heic" | "heif" | "hif" if heif() => Some("ms-windows-store://pdp/?productid=9NMZLZ57R3T7"),
        "heic" | "heif" | "hif" => Some("ms-windows-store://pdp/?productid=9PMMSR1CGPWG"),
        "avif" if heif() => Some("ms-windows-store://pdp/?productid=9MVZQVXJBQ9V"),
        "avif" => Some("ms-windows-store://pdp/?productid=9PMMSR1CGPWG"),
        "jxl" => Some("ms-windows-store://pdp/?productid=9MZPRTH5C0TB"),
        _ if is_raw(ext) => Some("ms-windows-store://pdp/?productid=9NCTDW2W1BH8"),
        _ => None,
    }
}

const RAW: [&str; 34] = [
    "3fr", "ari", "arw", "bay", "cap", "cr2", "cr3", "crw", "dcs", "dcr", "drf", "eip", "erf", "fff", "iiq", "k25", "kdc", "mef", "mos", "mrw", "nef", "nrw", "orf", "ori", "pef", "ptx", "pxn", "raf", "raw", "rw2", "rwl", "sr2", "srw", "dng",
];

/// Foto crua de câmera.
pub fn is_raw(ext: &str) -> bool {
    RAW.contains(&ext) || matches!(ext, "srf" | "x3f")
}

/// Os tipos comuns (sem as fotos de câmera).
pub const COMMON: [&str; 31] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "cur", "svg", "heic", "heif", "hif", "avif", "jxl", "jxr", "wdp", "hdp", "dds", "psd", "psb", "tga", "qoi", "ppm", "pgm", "pbm",
];

/// Todos os tipos que o visualizador aceita (sem o ponto, em minúsculas).
pub fn extensions() -> impl Iterator<Item = &'static str> {
    COMMON.into_iter().chain(["pnm", "pam", "vda", "srf", "x3f"]).chain(RAW)
}

pub fn can_open(path: &Path) -> bool {
    let e = crate::ext_of(path);
    !e.is_empty() && extensions().any(|x| x == e)
}

/// Número da posição guardada pela câmera (EXIF 274; 1 = como está).
fn turn_of(frame: &IWICBitmapFrameDecode) -> u16 {
    let Ok(q) = (unsafe { frame.GetMetadataQueryReader() }) else { return 1 };
    ["/app1/ifd/{ushort=274}", "/ifd/{ushort=274}", "System.Photo.Orientation"].iter().find_map(|n| crate::image::meta_u16(&q, n)).filter(|v| (1..=8).contains(v)).unwrap_or(1)
}

fn wic_turn(t: u16) -> WICBitmapTransformOptions {
    crate::image::turn_options(t)
}

/// O mesmo pedaço, na posição em que está gravado no arquivo. `w`, `h`: tamanho já virado.
fn raw_area(a: Area, w: u32, h: u32, t: u16) -> Area {
    let (fx, fy) = (w - a.x - a.w, h - a.y - a.h);
    match t {
        2 => Area { x: fx, ..a },
        3 => Area { x: fx, y: fy, ..a },
        4 => Area { y: fy, ..a },
        5 => Area { x: a.y, y: a.x, w: a.h, h: a.w },
        6 => Area { x: a.y, y: fx, w: a.h, h: a.w },
        7 => Area { x: fy, y: fx, w: a.h, h: a.w },
        8 => Area { x: fy, y: a.x, w: a.h, h: a.w },
        _ => a,
    }
}

/// Perfil de cores que precisa de conversão (o sRGB, o comum, não precisa).
fn profile(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    unsafe {
        let mut n = 0u32;
        // Primeiro só a quantidade; depois os perfis.
        let _ = frame.GetColorContexts(&mut [], &mut n);
        if n == 0 || n > 8 {
            return None;
        }
        let mut list: Vec<Option<IWICColorContext>> = (0..n).map(|_| wic.CreateColorContext().ok()).collect();
        if list.iter().any(Option::is_none) {
            return None;
        }
        frame.GetColorContexts(&mut list, &mut n).ok()?;
        list.into_iter().flatten().find(|c| {
            if c.GetType() != Ok(WICColorContextProfile) {
                return false;
            }
            let mut size = 0u32;
            let _ = c.GetProfileBytes(&mut [], &mut size);
            if !(128..=8_000_000).contains(&size) {
                return false;
            }
            let mut b = vec![0u8; size as usize];
            if c.GetProfileBytes(&mut b, &mut size).is_err() {
                return false;
            }
            !is_srgb(&b)
        })
    }
}

fn is_srgb(profile: &[u8]) -> bool {
    let head = &profile[..profile.len().min(4096)];
    head.windows(4).any(|w| w == b"sRGB") || head.windows(8).any(|w| w == [b's', 0, b'R', 0, b'G', 0, b'B', 0])
}

fn has_alpha(wic: &IWICImagingFactory, fmt: &GUID) -> bool {
    unsafe {
        wic.CreateComponentInfo(fmt)
            .and_then(|c| c.cast::<IWICPixelFormatInfo2>())
            .and_then(|i| i.SupportsTransparency())
            .is_ok_and(|b| b.as_bool())
            // Imagens de paleta (GIF, PNG de 8 bits) podem ter uma cor transparente.
            || [GUID_WICPixelFormat8bppIndexed, GUID_WICPixelFormat4bppIndexed, GUID_WICPixelFormat2bppIndexed, GUID_WICPixelFormat1bppIndexed].contains(fmt)
    }
}

impl Photo {
    pub fn open(path: &Path, page: u32) -> Result<Photo> {
        let wic = factory()?;
        let ext = crate::ext_of(path);
        let mut head = [0u8; 16];
        {
            use std::io::Read;
            let mut f = std::fs::File::open(path).map_err(|e| Error::new("Não deu para abrir este arquivo.", e))?;
            let mut n = 0;
            while let Ok(k @ 1..) = f.read(&mut head[n..]) {
                n += k;
            }
        }
        let base = |source, w, h, kind, format: String, alpha| Photo { wic: wic.clone(), path: path.to_path_buf(), source, w, h, kind, format, turn: 1, alpha, color: None, whole: Default::default() };
        if ext == "svg" {
            let bytes = std::fs::read(path).map_err(|e| Error::new("Não deu para abrir este arquivo.", e))?;
            let (w, h) = svg_size(&String::from_utf8_lossy(&bytes));
            // Um desenho não tem pixels: vale um tamanho que fique bom ao salvar.
            let k = (1024.0 / w.max(h)).ceil().max(1.0);
            let p = base(Source::Svg(bytes), (w * k).round().max(1.0) as u32, (h * k).round().max(1.0) as u32, Kind::Vector, "SVG".into(), true);
            // Confere já aqui se dá para desenhar.
            p.read(Area { x: 0, y: 0, w: p.w, h: p.h }, 8, 8)?;
            return Ok(p);
        }
        if let Some(own) = extra::sniff(&head, &ext) {
            if own == "webp" {
                let d = extra::webp_open(path)?;
                let ((w, h), alpha) = (d.dimensions(), d.has_alpha());
                if w as u64 * h as u64 > extra::MAX_PIXELS {
                    return Err(Error::new("Não há memória livre para abrir esta imagem.", format!("{w}×{h}")));
                }
                let kind = if d.is_animated() && d.num_frames() > 1 { Kind::Moving } else { Kind::Still };
                return Ok(base(Source::Own(own), w, h, kind, "WebP".into(), alpha));
            }
            let px = extra::load(path, own)?;
            let alpha = px.bgra.chunks_exact(4).any(|p| p[3] < 255);
            let name = if own == "pnm" || own == "psd" { ext.to_uppercase() } else { own.to_uppercase() };
            let p = base(Source::Own(own), px.w, px.h, Kind::Still, if name.is_empty() { own.to_uppercase() } else { name }, alpha);
            *p.whole.borrow_mut() = Some(p.keep(px)?);
            return Ok(p);
        }
        unsafe {
            let (decoder, file) = decoder_for(&wic, path).map_err(|e| unreadable(&ext, e))?;
            let container = decoder.GetContainerFormat().unwrap_or_default();
            let count = decoder.GetFrameCount().unwrap_or(1).max(1);
            // Ícone: começa pelo maior tamanho.
            let index = if container == GUID_ContainerFormatIco && page == 0 { biggest(&decoder, count) } else { page.min(count - 1) };
            let frame = decoder.GetFrame(index).map_err(|e| unreadable(&ext, e))?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            if w == 0 || h == 0 {
                return Err(unreadable(&ext, "vazia"));
            }
            let raw = is_raw(&ext);
            // As fotos cruas já saem do leitor na posição certa.
            let turn = if raw { 1 } else { turn_of(&frame) };
            let color = if raw { None } else { profile(&wic, &frame) };
            let alpha = has_alpha(&wic, &frame.GetPixelFormat()?);
            let kind = if count < 2 || raw {
                Kind::Still
            } else if container == GUID_ContainerFormatGif {
                Kind::Moving
            } else if container == GUID_ContainerFormatTiff || container == GUID_ContainerFormatIco {
                Kind::Pages(count)
            } else {
                Kind::Still
            };
            let (w, h) = if turn >= 5 { (h, w) } else { (w, h) };
            let format = match container {
                c if c == GUID_ContainerFormatJpeg => "JPEG".to_string(),
                c if c == GUID_ContainerFormatPng => "PNG".to_string(),
                c if c == GUID_ContainerFormatGif => "GIF".to_string(),
                c if c == GUID_ContainerFormatBmp => "BMP".to_string(),
                c if c == GUID_ContainerFormatTiff && !raw => "TIFF".to_string(),
                c if c == GUID_ContainerFormatIco => "ICO".to_string(),
                _ => ext.to_uppercase(),
            };
            // O GIF guarda o tamanho da tela à parte: o primeiro quadro pode ser menor.
            let (w, h) = if kind == Kind::Moving { gif_screen(&decoder).unwrap_or((w, h)) } else { (w, h) };
            Ok(Photo { turn, color, ..base(Source::Wic { decoder, frame, _file: file }, w, h, kind, format, alpha) })
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_jpeg(&self) -> bool {
        self.format == "JPEG"
    }

    /// A miniatura grande que a câmera guarda no arquivo: aparece na hora enquanto a foto de
    /// verdade é preparada (as fotos cruas demoram segundos).
    pub fn preview(&self, max: u32) -> Option<Image> {
        let Source::Wic { decoder, frame, .. } = &self.source else { return None };
        if !is_raw(&crate::ext_of(&self.path)) {
            return None;
        }
        unsafe {
            let src = decoder.GetPreview().or_else(|_| frame.GetThumbnail()).ok()?;
            let (mut w, mut h) = (0, 0);
            src.GetSize(&mut w, &mut h).ok()?;
            // Deitada onde a foto está de pé: não combina, melhor esperar.
            if w < 200 || (w > h) != (self.w > self.h) {
                return None;
            }
            let (ow, oh) = fit(w, h, max, max);
            self.finish(&src, ow, oh, 1, None).ok()
        }
    }

    /// A foto inteira, reduzida para caber em `max_w` × `max_h` (nunca aumentada).
    pub fn small(&self, max_w: u32, max_h: u32) -> Result<Image> {
        let (w, h) = match self.kind {
            Kind::Vector => {
                let k = (max_w as f32 / self.w as f32).min(max_h as f32 / self.h as f32);
                (((self.w as f32 * k) as u32).max(1), ((self.h as f32 * k) as u32).max(1))
            }
            _ => fit(self.w, self.h, max_w, max_h),
        };
        self.read(Area { x: 0, y: 0, w: self.w, h: self.h }, w, h)
    }

    /// Um pedaço da foto em `out_w` × `out_h` pixels.
    pub fn read(&self, a: Area, out_w: u32, out_h: u32) -> Result<Image> {
        let a = Area { w: a.w.clamp(1, self.w - a.x.min(self.w - 1)), h: a.h.clamp(1, self.h - a.y.min(self.h - 1)), x: a.x.min(self.w - 1), y: a.y.min(self.h - 1) };
        let (ow, oh) = (out_w.max(1), out_h.max(1));
        match &self.source {
            Source::Svg(bytes) => self.draw_svg(bytes, a, ow, oh),
            Source::Own(kind) => {
                if self.whole.borrow().is_none() {
                    let px = extra::load(&self.path, kind)?;
                    let b = self.keep(px)?;
                    *self.whole.borrow_mut() = Some(b);
                }
                let whole = self.whole.borrow().clone().ok_or_else(|| Error::new("Não deu para abrir este arquivo.", "sem imagem"))?;
                self.piece(&whole.cast()?, a, ow, oh, 1, None)
            }
            Source::Wic { frame, .. } => {
                if let Some(b) = self.whole.borrow().as_ref() {
                    return self.piece(&b.cast()?, raw_area(a, self.w, self.h, self.turn), ow, oh, self.turn, None);
                }
                self.piece(&frame.cast()?, raw_area(a, self.w, self.h, self.turn), ow, oh, self.turn, self.color.as_ref())
            }
        }
    }

    /// Deixa a foto inteira na memória (zoom fluido). Falso: grande demais, vai lendo do arquivo.
    pub fn hold(&self) -> bool {
        if self.whole.borrow().is_some() {
            return true;
        }
        let Source::Wic { frame, .. } = &self.source else { return false };
        if self.w as u64 * self.h as u64 > KEEP_WHOLE {
            return false;
        }
        let made = (|| -> Result<IWICBitmap> {
            let src = self.colored(&frame.cast()?, self.color.as_ref())?;
            unsafe {
                let c = self.wic.CreateFormatConverter()?;
                let fmt = if self.alpha { GUID_WICPixelFormat32bppPBGRA } else { GUID_WICPixelFormat24bppBGR };
                c.Initialize(&src, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
                Ok(self.wic.CreateBitmapFromSource(&c, WICBitmapCacheOnLoad)?)
            }
        })();
        let ok = made.is_ok();
        *self.whole.borrow_mut() = made.ok();
        ok
    }

    /// Solta a foto inteira (o zoom acabou).
    pub fn release(&self) {
        *self.whole.borrow_mut() = None;
    }

    pub fn holding(&self) -> bool {
        self.whole.borrow().is_some()
    }

    /// Todos os pixels, em BGRA sem multiplicar (para editar e salvar).
    pub fn full(&self) -> Result<Image> {
        if self.w as u64 * self.h as u64 > extra::MAX_PIXELS {
            return Err(Error::new("Não há memória livre para abrir esta imagem.", format!("{}×{}", self.w, self.h)));
        }
        if let Source::Own(kind) = &self.source {
            let px = extra::load(&self.path, kind)?;
            return Ok(Image { w: px.w, h: px.h, bgra: px.bgra });
        }
        let mut im = self.read(Area { x: 0, y: 0, w: self.w, h: self.h }, self.w, self.h)?;
        if self.alpha {
            unmultiply(&mut im.bgra);
        }
        Ok(im)
    }

    fn keep(&self, px: Pixels) -> Result<IWICBitmap> {
        let mut px = px;
        multiply(&mut px.bgra);
        unsafe { Ok(self.wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.bgra)?) }
    }

    fn colored(&self, src: &IWICBitmapSource, color: Option<&IWICColorContext>) -> Result<IWICBitmapSource> {
        let Some(from) = color else { return Ok(src.clone()) };
        unsafe {
            let to = self.wic.CreateColorContext()?;
            to.InitializeFromExifColorSpace(1)?;
            let t = self.wic.CreateColorTransformer()?;
            // Perfil estranho para este tipo de pixel: mostra sem converter.
            match t.Initialize(src, from, &to, &GUID_WICPixelFormat32bppBGRA) {
                Ok(()) => Ok(t.cast()?),
                Err(_) => Ok(src.clone()),
            }
        }
    }

    /// Recorta (`a` na posição do arquivo), ajusta o tamanho e vira.
    fn piece(&self, src: &IWICBitmapSource, a: Area, ow: u32, oh: u32, turn: u16, color: Option<&IWICColorContext>) -> Result<Image> {
        unsafe {
            let (mut sw, mut sh) = (0, 0);
            src.GetSize(&mut sw, &mut sh)?;
            let src = if (a.x, a.y, a.w, a.h) == (0, 0, sw, sh) {
                src.clone()
            } else {
                let c = self.wic.CreateBitmapClipper()?;
                c.Initialize(src, &WICRect { X: a.x as i32, Y: a.y as i32, Width: a.w as i32, Height: a.h as i32 })?;
                c.cast()?
            };
            self.finish(&src, ow, oh, turn, color)
        }
    }

    /// `ow`, `oh`: tamanho final, já virado.
    fn finish(&self, src: &IWICBitmapSource, ow: u32, oh: u32, turn: u16, color: Option<&IWICColorContext>) -> Result<Image> {
        unsafe {
            let (rw, rh) = if turn >= 5 { (oh, ow) } else { (ow, oh) };
            let (mut sw, mut sh) = (0, 0);
            src.GetSize(&mut sw, &mut sh)?;
            let scaled: IWICBitmapSource = if (sw, sh) == (rw, rh) {
                src.clone()
            } else {
                let s = self.wic.CreateBitmapScaler()?;
                // Reduzindo: média de verdade (sem serrilhado). Ampliando: suave.
                let mode = if rw < sw { WICBitmapInterpolationModeFant } else { WICBitmapInterpolationModeCubic };
                s.Initialize(src, rw, rh, mode)?;
                s.cast()?
            };
            let colored = self.colored(&scaled, color)?;
            let c = self.wic.CreateFormatConverter()?;
            c.Initialize(&colored, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            let out: IWICBitmapSource = if turn > 1 {
                // Virar pede linhas fora de ordem: com a imagem pronta é muito mais rápido.
                let b = self.wic.CreateBitmapFromSource(&c, WICBitmapCacheOnLoad)?;
                let r = self.wic.CreateBitmapFlipRotator()?;
                r.Initialize(&b, wic_turn(turn))?;
                r.cast()?
            } else {
                c.cast()?
            };
            let mut bgra = Vec::new();
            bgra.try_reserve_exact(ow as usize * oh as usize * 4).map_err(|e| Error::new("Não há memória livre para abrir esta imagem.", e))?;
            bgra.resize(ow as usize * oh as usize * 4, 0);
            out.CopyPixels(std::ptr::null(), ow * 4, &mut bgra)?;
            Ok(Image { w: ow, h: oh, bgra })
        }
    }

    fn draw_svg(&self, bytes: &[u8], a: Area, ow: u32, oh: u32) -> Result<Image> {
        let fail = |e: windows_core::Error| Error::new("Não deu para desenhar este SVG.", e);
        unsafe {
            let bmp = self.wic.CreateBitmap(ow, oh, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let rt = f.CreateWicBitmapRenderTarget(&bmp, &props)?;
            let dc: ID2D1DeviceContext5 = rt.cast().map_err(fail)?;
            let stream = SHCreateMemStream(Some(bytes)).ok_or_else(|| Error::new("Não deu para desenhar este SVG.", "sem memória"))?;
            let text = String::from_utf8_lossy(bytes);
            let (w, h) = svg_size(&text);
            let doc = dc.CreateSvgDocument(&stream, D2D_SIZE_F { width: w, height: h }).map_err(fail)?;
            dc.BeginDraw();
            dc.Clear(None);
            // Do tamanho do desenho para o da foto, e daí para o pedaço pedido.
            let k = self.w as f32 / w;
            let (zx, zy) = (ow as f32 / a.w as f32, oh as f32 / a.h as f32);
            dc.SetTransform(&Matrix3x2 { m11: k * zx, m12: 0.0, m21: 0.0, m22: k * zy, m31: -(a.x as f32) * zx, m32: -(a.y as f32) * zy });
            dc.DrawSvgDocument(&doc);
            dc.EndDraw(None, None).map_err(fail)?;
            let mut bgra = vec![0u8; ow as usize * oh as usize * 4];
            bmp.CopyPixels(std::ptr::null(), ow * 4, &mut bgra)?;
            Ok(Image { w: ow, h: oh, bgra })
        }
    }
}

/// Reduz `w` × `h` para caber (nunca aumenta).
pub fn fit(w: u32, h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    let k = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1))
}

pub fn multiply(b: &mut [u8]) {
    for p in b.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for v in &mut p[..3] {
                *v = ((*v as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

pub fn unmultiply(b: &mut [u8]) {
    for p in b.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for v in &mut p[..3] {
                *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// O maior tamanho dentro de um ícone.
unsafe fn biggest(d: &IWICBitmapDecoder, count: u32) -> u32 {
    (0..count)
        .max_by_key(|i| unsafe {
            let (mut w, mut h) = (0, 0);
            let _ = d.GetFrame(*i).and_then(|f| f.GetSize(&mut w, &mut h));
            // Empate de tamanho: o que tem mais cores costuma vir por último.
            (w, *i)
        })
        .unwrap_or(0)
}

/// Tamanho do desenho: `width`/`height`, ou o `viewBox`.
fn svg_size(text: &str) -> (f32, f32) {
    let tag = text.find("<svg").map(|i| &text[i..]).unwrap_or("");
    let tag = &tag[..tag.find('>').unwrap_or(tag.len())];
    let attr = |name: &str| -> Option<&str> {
        let mut from = 0;
        while let Some(i) = tag[from..].find(name) {
            let at = from + i;
            let rest = tag[at + name.len()..].trim_start();
            from = at + name.len();
            // "width" dentro de "stroke-width" não vale.
            if !tag[..at].ends_with(|c: char| c.is_whitespace()) || !rest.starts_with('=') {
                continue;
            }
            let rest = rest[1..].trim_start();
            let q = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
            return rest[1..].split(q).next();
        }
        None
    };
    let length = |v: &str| -> Option<f32> {
        let v = v.trim();
        let end = v.find(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').unwrap_or(v.len());
        let n: f32 = v[..end].parse().ok()?;
        let k = match v[end..].trim() {
            "" | "px" => 1.0,
            "pt" => 96.0 / 72.0,
            "mm" => 96.0 / 25.4,
            "cm" => 96.0 / 2.54,
            "in" => 96.0,
            "em" | "rem" => 16.0,
            _ => return None,
        };
        Some(n * k).filter(|n| *n > 0.0 && n.is_finite())
    };
    let view: Vec<f32> = attr("viewBox").map(|v| v.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
    let view = (view.len() == 4 && view[2] > 0.0 && view[3] > 0.0).then(|| (view[2], view[3]));
    let (w, h) = match (attr("width").and_then(length), attr("height").and_then(length), view) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some((vw, vh))) => (w, w * vh / vw),
        (None, Some(h), Some((vw, vh))) => (h * vw / vh, h),
        (_, _, Some(v)) => v,
        (Some(w), _, _) => (w, w),
        (_, Some(h), _) => (h, h),
        _ => (300.0, 150.0),
    };
    (w.min(20_000.0), h.min(20_000.0))
}

// ---------- animação ----------

fn gif_screen(d: &IWICBitmapDecoder) -> Option<(u32, u32)> {
    let q = unsafe { d.GetMetadataQueryReader().ok()? };
    let w = crate::image::meta_u16(&q, "/logscrdesc/Width")? as u32;
    let h = crate::image::meta_u16(&q, "/logscrdesc/Height")? as u32;
    (w > 0 && h > 0).then_some((w, h))
}

/// Quadros de um GIF ou WebP, um por vez (nunca todos na memória).
pub struct Movie {
    source: MovieSource,
    pub w: u32,
    pub h: u32,
    pub frames: u32,
    next: u32,
    screen: Vec<u8>,
    /// Como a tela estava antes do quadro atual (GIF que "volta").
    before: Option<Vec<u8>>,
    /// Lugar do quadro anterior e o que fazer com ele: 2 = apagar, 3 = voltar.
    last: (Area, u8),
}

enum MovieSource {
    /// O arquivo aberto só precisa continuar vivo enquanto o leitor existir.
    Gif(IWICImagingFactory, IWICBitmapDecoder, #[allow(dead_code)] Option<std::fs::File>),
    Webp(Box<extra::WebpFile>, bool, Vec<u8>),
}

impl Movie {
    pub fn open(path: &Path) -> Result<Movie> {
        let ext = crate::ext_of(path);
        let mut head = [0u8; 16];
        {
            use std::io::Read;
            let _ = std::fs::File::open(path).and_then(|mut f| f.read(&mut head));
        }
        let (source, w, h, frames) = if extra::sniff(&head, &ext) == Some("webp") {
            let d = extra::webp_open(path)?;
            let ((w, h), alpha, n) = (d.dimensions(), d.has_alpha(), d.num_frames());
            let raw = vec![0u8; d.output_buffer_size().unwrap_or(0)];
            (MovieSource::Webp(Box::new(d), alpha, raw), w, h, n)
        } else {
            let wic = factory()?;
            unsafe {
                let (d, file) = decoder_for(&wic, path)?;
                let n = d.GetFrameCount()?;
                let (mut w, mut h) = (0, 0);
                d.GetFrame(0)?.GetSize(&mut w, &mut h)?;
                let (w, h) = gif_screen(&d).unwrap_or((w, h));
                (MovieSource::Gif(wic, d, file), w, h, n)
            }
        };
        if w as u64 * h as u64 > 100_000_000 {
            return Err(Error::new("Não há memória livre para abrir esta imagem.", format!("{w}×{h}")));
        }
        Ok(Movie { source, w, h, frames: frames.max(1), next: 0, screen: vec![0; w as usize * h as usize * 4], before: None, last: Default::default() })
    }

    /// O próximo quadro (volta ao começo no fim): imagem inteira e quanto tempo fica na tela (ms).
    pub fn step(&mut self) -> Result<(Image, u32)> {
        let i = self.next;
        self.next = (i + 1) % self.frames;
        let (w, h) = (self.w as usize, self.h as usize);
        let delay = match &mut self.source {
            MovieSource::Webp(d, alpha, raw) => {
                if i == 0 {
                    d.reset_animation();
                }
                let ms = d.read_frame(raw).map_err(|e| Error::new("Este arquivo está estragado ou incompleto.", e))?;
                extra::rgb_to_bgra(raw, *alpha, &mut self.screen);
                let mut bgra = self.screen.clone();
                if *alpha {
                    multiply(&mut bgra);
                }
                return Ok((Image { w: self.w, h: self.h, bgra }, if ms < 11 { 100 } else { ms }));
            }
            MovieSource::Gif(wic, d, _) => unsafe {
                // Primeiro desfaz o quadro anterior, do jeito que ele pediu.
                if i == 0 {
                    self.screen.fill(0);
                    self.before = None;
                } else if self.last.1 == 2 {
                    clear(&mut self.screen, w, h, self.last.0);
                } else if self.last.1 == 3 {
                    if let Some(b) = self.before.take() {
                        self.screen = b;
                    }
                }
                let f = d.GetFrame(i)?;
                let q = f.GetMetadataQueryReader()?;
                let num = |n: &str| crate::image::meta_u16(&q, n).unwrap_or(0) as u32;
                let (x, y) = (num("/imgdesc/Left"), num("/imgdesc/Top"));
                let (mut fw, mut fh) = (0, 0);
                f.GetSize(&mut fw, &mut fh)?;
                let disposal = num("/grctlext/Disposal") as u8;
                if disposal == 3 {
                    self.before = Some(self.screen.clone());
                }
                let c = wic.CreateFormatConverter()?;
                c.Initialize(&f, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
                let mut px = vec![0u8; fw as usize * fh as usize * 4];
                c.CopyPixels(std::ptr::null(), fw * 4, &mut px)?;
                for row in 0..fh as usize {
                    let ty = y as usize + row;
                    if ty >= h {
                        break;
                    }
                    for col in 0..(fw as usize).min(w.saturating_sub(x as usize)) {
                        let s = (row * fw as usize + col) * 4;
                        if px[s + 3] > 127 {
                            let t = (ty * w + x as usize + col) * 4;
                            self.screen[t..t + 3].copy_from_slice(&px[s..s + 3]);
                            self.screen[t + 3] = 255;
                        }
                    }
                }
                self.last = (Area { x, y, w: fw, h: fh }, disposal);
                num("/grctlext/Delay") * 10
            },
        };
        // Tempo zero ou quase: os navegadores usam um décimo de segundo.
        Ok((Image { w: self.w, h: self.h, bgra: self.screen.clone() }, if delay < 20 { 100 } else { delay }))
    }
}

fn clear(screen: &mut [u8], w: usize, h: usize, a: Area) {
    let (x0, x1) = ((a.x as usize).min(w), ((a.x + a.w) as usize).min(w));
    for y in (a.y as usize).min(h)..((a.y + a.h) as usize).min(h) {
        screen[(y * w + x0) * 4..(y * w + x1) * 4].fill(0);
    }
}

/// Muda o tamanho com o filtro de alta qualidade do Windows (sem o Windows, devolve como veio).
pub fn resize(im: Image, w: u32, h: u32) -> Image {
    let px = Pixels { w: im.w, h: im.h, bgra: im.bgra };
    match factory().and_then(|wic| crate::image::resize(&wic, &px, w, h)) {
        Ok(p) => Image { w: p.w, h: p.h, bgra: p.bgra },
        Err(_) => Image { w: px.w, h: px.h, bgra: px.bgra },
    }
}

// ---------- salvar ----------

/// Formatos em que dá para salvar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveAs {
    Jpg,
    Png,
    Bmp,
    Tiff,
    Gif,
    Ico,
}

impl SaveAs {
    pub const ALL: [SaveAs; 6] = [SaveAs::Jpg, SaveAs::Png, SaveAs::Tiff, SaveAs::Bmp, SaveAs::Gif, SaveAs::Ico];

    pub fn ext(self) -> &'static str {
        match self {
            SaveAs::Jpg => "jpg",
            SaveAs::Png => "png",
            SaveAs::Bmp => "bmp",
            SaveAs::Tiff => "tiff",
            SaveAs::Gif => "gif",
            SaveAs::Ico => "ico",
        }
    }

    pub fn from_ext(e: &str) -> Option<SaveAs> {
        Some(match e {
            "jpg" | "jpeg" | "jpe" | "jfif" => SaveAs::Jpg,
            "png" => SaveAs::Png,
            "bmp" | "dib" => SaveAs::Bmp,
            "tif" | "tiff" => SaveAs::Tiff,
            "gif" => SaveAs::Gif,
            "ico" => SaveAs::Ico,
            _ => return None,
        })
    }
}

/// Grava pixels BGRA (sem multiplicar). `data_from`: foto de onde copiar os dados da câmera
/// (data, lugar, lente); `None` = sai sem eles.
pub fn save(out: &Path, px: Image, fmt: SaveAs, quality: f32, data_from: Option<&Path>) -> Result<()> {
    let wic = factory()?;
    // Grava ao lado e troca no fim: nunca deixa um arquivo pela metade no lugar do bom.
    let tmp = out.with_file_name(format!(".{}.vitral", out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
    let px = Pixels { w: px.w, h: px.h, bgra: px.bgra };
    let r = crate::image::save_with(&wic, &tmp, &px, fmt, quality, data_from);
    let r = r.and_then(|_| std::fs::rename(&tmp, out).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e)));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Junta duas posições do EXIF: primeiro a que está no arquivo, depois a pedida.
fn join_turns(a: u16, b: u16) -> u16 {
    // Cada posição como matriz 2×2 (linhas), com y para baixo.
    const M: [[i32; 4]; 8] = [[1, 0, 0, 1], [-1, 0, 0, 1], [-1, 0, 0, -1], [1, 0, 0, -1], [0, 1, 1, 0], [0, -1, 1, 0], [0, -1, -1, 0], [0, 1, -1, 0]];
    let (a, b) = (M[(a - 1) as usize & 7], M[(b - 1) as usize & 7]);
    let m = [b[0] * a[0] + b[1] * a[2], b[0] * a[1] + b[1] * a[3], b[2] * a[0] + b[3] * a[2], b[2] * a[1] + b[3] * a[3]];
    M.iter().position(|x| *x == m).map_or(1, |i| i as u16 + 1)
}

/// Gira ou espelha um JPEG só trocando a marca de posição: a foto não é gravada de novo e não
/// perde nada. `turn`: posição EXIF a somar. Falso: este arquivo não aceita.
pub fn turn_in_place(path: &Path, turn: u16) -> bool {
    let run = || -> windows_core::Result<()> {
        unsafe {
            let wic: IWICImagingFactory = windows::Win32::System::Com::CoCreateInstance(&CLSID_WICImagingFactory, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER)?;
            let d = wic.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS(GENERIC_READ.0 | windows::Win32::Foundation::GENERIC_WRITE.0), WICDecodeMetadataCacheOnDemand)?;
            let frame = d.GetFrame(0)?;
            let q = frame.GetMetadataQueryReader()?;
            let had = crate::image::meta_u16(&q, "/app1/ifd/{ushort=274}").ok_or_else(|| windows_core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))?;
            let e = wic.CreateFastMetadataEncoderFromFrameDecode(&frame)?;
            let mut v = PROPVARIANT::default();
            let inner = &mut *v.Anonymous.Anonymous;
            inner.vt = windows::Win32::System::Variant::VT_UI2;
            inner.Anonymous.uiVal = join_turns(had.clamp(1, 8), turn);
            e.GetMetadataQueryWriter()?.SetMetadataByName(&HSTRING::from("/app1/ifd/{ushort=274}"), &v)?;
            e.Commit()
        }
    };
    run().is_ok() || add_turn(path, turn)
}

/// O mesmo, para o JPEG que ainda não tem a marca (fotos de aplicativos de conversa, por exemplo).
fn add_turn(path: &Path, turn: u16) -> bool {
    use windows::Win32::Storage::FileSystem::{REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW};
    let Some(new) = std::fs::read(path).ok().and_then(|b| with_turn(&b, turn)) else { return false };
    let Some(name) = path.file_name() else { return false };
    // Ao lado e depois no lugar: se a luz cair no meio, a foto continua inteira.
    let temp = path.with_file_name(format!(".{}.vitral", name.to_string_lossy()));
    let ok = std::fs::write(&temp, new).is_ok() && unsafe { ReplaceFileW(&HSTRING::from(path.as_os_str()), &HSTRING::from(temp.as_os_str()), None, REPLACEFILE_IGNORE_MERGE_ERRORS, None, None).is_ok() };
    if !ok {
        let _ = std::fs::remove_file(&temp);
    }
    ok
}

/// Os bytes do JPEG com a marca de posição acrescentada. Nada se ele já tem uma ou é estranho.
fn with_turn(jpg: &[u8], turn: u16) -> Option<Vec<u8>> {
    if jpg.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    // Lugar para uma parte nova: logo depois da identificação (JFIF), se houver.
    let (mut i, mut spot, mut old) = (2, 2, None);
    while *jpg.get(i)? == 0xFF && *jpg.get(i + 1)? != 0xDA {
        let len = u16::from_be_bytes(jpg.get(i + 2..i + 4)?.try_into().ok()?) as usize;
        let body = jpg.get(i + 4..i + 2 + len)?;
        match jpg[i + 1] {
            0xE0 if i == spot => spot = i + 2 + len,
            0xE1 if body.starts_with(b"Exif\0\0") => {
                old = Some((i, i + 2 + len, &body[6..]));
                break;
            }
            _ => {}
        }
        i += 2 + len;
    }
    let (from, to, tiff) = match old {
        None => {
            let mut t = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
            t.extend_from_slice(&[turn as u8, 0, 0, 0, 0, 0, 0, 0]);
            (spot, spot, t)
        }
        Some((from, to, t)) => {
            let little = match t.get(..2)? {
                b"II" => true,
                b"MM" => false,
                _ => return None,
            };
            let u16_at = |i: usize| t.get(i..i + 2).map(|b| [b[0], b[1]]).map(|b| if little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) });
            let b16 = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let b32 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
            let at = t.get(4..8).map(|b| [b[0], b[1], b[2], b[3]]).map(|b| if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })? as usize;
            let n = u16_at(at)? as usize;
            let list = t.get(at + 2..at + 2 + n * 12)?;
            let next = t.get(at + 2 + n * 12..at + 6 + n * 12)?;
            let tags: Vec<u16> = (0..n).filter_map(|k| u16_at(at + 2 + k * 12)).collect();
            if tags.contains(&0x112) {
                return None;
            }
            // A lista ganha uma linha e vai para o fim; todo o resto fica onde estava.
            let place = tags.iter().position(|v| *v > 0x112).unwrap_or(n) * 12;
            let mut out = t.to_vec();
            if out.len() % 2 == 1 {
                out.push(0);
            }
            let start = out.len() as u32;
            out[4..8].copy_from_slice(&b32(start));
            out.extend_from_slice(&b16(n as u16 + 1));
            out.extend_from_slice(&list[..place]);
            out.extend_from_slice(&[b16(0x112), b16(3)].concat());
            out.extend_from_slice(&b32(1));
            out.extend_from_slice(&[b16(turn), [0, 0]].concat());
            out.extend_from_slice(&list[place..]);
            out.extend_from_slice(next);
            (from, to, out)
        }
    };
    let len = u16::try_from(tiff.len() + 8).ok()?;
    let mut out = Vec::with_capacity(jpg.len() + tiff.len() + 10);
    out.extend_from_slice(&jpg[..from]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&tiff);
    out.extend_from_slice(&jpg[to..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vitral-foto-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn at(im: &Image, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * im.w + x) * 4) as usize;
        im.bgra[i..i + 4].try_into().unwrap()
    }

    /// Cada pixel diz de onde veio: azul = x, verde = y.
    fn map(w: u32, h: u32) -> Image {
        let bgra = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 77, 255]).collect();
        Image { w, h, bgra }
    }

    #[test]
    fn a_piece_is_the_same_as_the_whole() {
        com();
        let d = dir("pedaco");
        let png = d.join("mapa.png");
        save(&png, map(120, 80), SaveAs::Png, 1.0, None).unwrap();
        let p = Photo::open(&png, 0).unwrap();
        assert_eq!((p.w, p.h, p.kind, p.format.as_str()), (120, 80, Kind::Still, "PNG"));
        for held in [false, true] {
            assert_eq!(p.hold() || !held, true);
            let r = p.read(Area { x: 30, y: 20, w: 10, h: 5 }, 10, 5).unwrap();
            assert_eq!((at(&r, 0, 0), at(&r, 9, 4)), ([30, 20, 77, 255], [39, 24, 77, 255]));
        }
        p.release();
        assert!(!p.holding());
        // Pedido fora da foto: vale o que existe.
        let r = p.read(Area { x: 115, y: 78, w: 50, h: 50 }, 5, 2).unwrap();
        assert_eq!(at(&r, 4, 1), [119, 79, 77, 255]);
        assert_eq!({ let s = p.small(60, 60).unwrap(); (s.w, s.h) }, (60, 40));
        assert_eq!({ let s = p.small(900, 900).unwrap(); (s.w, s.h) }, (120, 80));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn every_camera_position() {
        com();
        let d = dir("posicao");
        let wic = factory().unwrap();
        let (w, h) = (24u32, 16u32);
        for t in 1..=8u16 {
            // A foto certa, depois de virada, tem de ser a mesma em pedaços e inteira.
            let file = d.join(format!("{t}.tiff"));
            crate::image::tiff_with_turn(&wic, &file, w, h, &map(w, h).bgra, t).unwrap();
            let p = Photo::open(&file, 0).unwrap();
            assert_eq!((p.w, p.h), if t >= 5 { (h, w) } else { (w, h) }, "posição {t}");
            let all = p.full().unwrap();
            let a = Area { x: 3, y: 2, w: 6, h: 5 };
            for held in [false, true] {
                if held {
                    assert!(p.hold());
                }
                let r = p.read(a, 6, 5).unwrap();
                for y in 0..5 {
                    for x in 0..6 {
                        assert_eq!(at(&r, x, y), at(&all, 3 + x, 2 + y), "posição {t} em {x},{y}");
                    }
                }
            }
            // O canto de cima à esquerda, pela descrição do EXIF.
            let corner = [[0, 0], [w - 1, 0], [w - 1, h - 1], [0, h - 1], [0, 0], [0, h - 1], [w - 1, h - 1], [w - 1, 0]][t as usize - 1];
            assert_eq!(at(&all, 0, 0)[..2], [corner[0] as u8, corner[1] as u8], "posição {t}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_open_photo_can_be_renamed_and_deleted() {
        com();
        let d = dir("solta");
        let f = d.join("a.png");
        save(&f, Image { w: 40, h: 30, bgra: [90, 90, 90, 255].repeat(40 * 30) }, SaveAs::Png, 0.9, None).unwrap();
        let p = Photo::open(&f, 0).unwrap();
        std::fs::rename(&f, d.join("b.png")).unwrap();
        // E continua dando para ver.
        assert_eq!(p.small(40, 30).unwrap().w, 40);
        std::fs::remove_file(d.join("b.png")).unwrap();
        assert_eq!(p.read(Area { x: 3, y: 3, w: 5, h: 5 }, 5, 5).unwrap().bgra[0], 90);
        drop(p);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn turning_twice_adds_up() {
        assert_eq!(join_turns(1, 6), 6);
        assert_eq!(join_turns(6, 6), 3);
        assert_eq!(join_turns(6, 8), 1);
        assert_eq!(join_turns(3, 6), 8);
        assert_eq!(join_turns(2, 2), 1);
        for t in 1..=8 {
            assert_eq!(join_turns(1, t), t);
            // Quatro giros voltam ao começo.
            assert_eq!((0..4).fold(t, |a, _| join_turns(a, 6)), t);
        }
    }

    #[test]
    fn a_jpeg_turns_without_being_written_again() {
        com();
        let d = dir("giro");
        let wic = factory().unwrap();
        let jpg = d.join("a.jpg");
        crate::image::jpg_with_turn(&wic, &jpg, 60, 20, 6).unwrap();
        let before = std::fs::read(&jpg).unwrap();
        assert!(turn_in_place(&jpg, 6));
        let after = std::fs::read(&jpg).unwrap();
        assert_eq!(before.len(), after.len());
        assert!(before.iter().zip(&after).filter(|(a, b)| a != b).count() < 4);
        let p = Photo::open(&jpg, 0).unwrap();
        assert_eq!((p.w, p.h, p.turn), (60, 20, 3));
        // Sem a marca no arquivo: ela é acrescentada, e a imagem continua a mesma, byte por byte.
        let plain = d.join("b.jpg");
        save(&plain, map(20, 10), SaveAs::Jpg, 0.9, None).unwrap();
        let before = std::fs::read(&plain).unwrap();
        assert!(turn_in_place(&plain, 6));
        let after = std::fs::read(&plain).unwrap();
        assert_eq!(before[before.len() - 200..], after[after.len() - 200..]);
        let p = Photo::open(&plain, 0).unwrap();
        assert_eq!((p.w, p.h, p.turn), (10, 20, 6));
        drop(p);
        // E desfazer volta à posição de antes.
        assert!(turn_in_place(&plain, 8));
        assert_eq!(Photo::open(&plain, 0).unwrap().w, 20);
        // Com dados da câmera (nas duas ordens de bytes), mas sem a posição: o resto dos dados fica.
        for little in [true, false] {
            let (b16, b32) = (|v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() }, |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() });
            let mut t = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
            t.extend(b32(8));
            t.extend(b16(2));
            for (tag, at) in [(0x10Fu16, 38u32), (0x131, 44)] {
                t.extend([b16(tag), b16(2)].concat());
                t.extend(b32(6));
                t.extend(b32(at));
            }
            t.extend(b32(0));
            t.extend(b"Marca\0Teste\0");
            let mut j = before[..2].to_vec();
            j.extend([0xFF, 0xE1]);
            j.extend((t.len() as u16 + 8).to_be_bytes());
            j.extend(b"Exif\0\0");
            j.extend(t);
            j.extend(&before[2..]);
            let f = d.join("c.jpg");
            std::fs::write(&f, j).unwrap();
            assert!(turn_in_place(&f, 3), "{little}");
            let p = Photo::open(&f, 0).unwrap();
            assert_eq!(p.turn, 3, "{little}");
            let data = std::fs::read(&f).unwrap();
            assert!(data.windows(12).any(|w| w == b"Marca\0Teste\0"), "{little}");
        }
        // Arquivo quebrado: não mexe.
        assert!(with_turn(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF, 1], 6).is_none() && with_turn(b"PNG", 6).is_none());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn camera_data_goes_along_only_when_asked() {
        com();
        let d = dir("dados");
        let wic = factory().unwrap();
        let src = d.join("celular.jpg");
        crate::image::jpg_with_turn(&wic, &src, 60, 20, 6).unwrap();
        let p = Photo::open(&src, 0).unwrap();
        let px = p.full().unwrap();
        assert_eq!((px.w, px.h), (20, 60));
        let copy = |keep: bool| {
            let out = d.join(format!("copia-{keep}.jpg"));
            save(&out, Image { w: px.w, h: px.h, bgra: px.bgra.clone() }, SaveAs::Jpg, 0.9, keep.then_some(src.as_path())).unwrap();
            let c = Photo::open(&out, 0).unwrap();
            // Já está de pé: a posição antiga não pode ser aplicada de novo.
            assert_eq!((c.w, c.h, c.turn), (20, 60, 1), "com dados: {keep}");
            std::fs::read(out).unwrap().windows(12).any(|w| w == b"Camera Teste")
        };
        assert!(copy(true));
        assert!(!copy(false));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn drawings_are_sharp_at_any_size() {
        com();
        let d = dir("svg");
        let f = d.join("a.svg");
        std::fs::write(&f, r##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" stroke-width="3" viewBox="0 0 20 10"><rect x="10" width="10" height="10" fill="#ff0000"/></svg>"##).unwrap();
        let p = Photo::open(&f, 0).unwrap();
        assert_eq!((p.kind, p.w, p.h), (Kind::Vector, 1040, 520));
        let s = p.small(200, 200).unwrap();
        assert_eq!((s.w, s.h), (200, 100));
        assert_eq!((at(&s, 20, 50), at(&s, 150, 50)), ([0; 4], [0, 0, 255, 255]));
        // Só a metade direita.
        let r = p.read(Area { x: 520, y: 0, w: 520, h: 520 }, 50, 50).unwrap();
        assert!(r.bgra.chunks(4).all(|c| c == [0, 0, 255, 255]));
        assert_eq!(svg_size("<svg width='2in' height=\"96\">"), (192.0, 96.0));
        assert_eq!(svg_size("<svg width=\"100%\" viewBox='0,0,40,30'>"), (40.0, 30.0));
        assert_eq!(svg_size("nada"), (300.0, 150.0));
        std::fs::write(&f, "não é svg").unwrap();
        assert!(Photo::open(&f, 0).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn moving_pictures_go_round() {
        com();
        let d = dir("gif");
        let f = d.join("a.gif");
        let mut g = crate::GifWriter::create(&f, 16, 8, 16).unwrap();
        for c in [[0u8, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]] {
            g.push(&c.repeat(16 * 8), 5).unwrap();
        }
        g.finish().unwrap();
        let p = Photo::open(&f, 0).unwrap();
        assert_eq!((p.kind, p.w, p.h), (Kind::Moving, 16, 8));
        let mut m = Movie::open(&f).unwrap();
        assert_eq!(m.frames, 3);
        let seen: Vec<[u8; 4]> = (0..4).map(|_| at(&m.step().unwrap().0, 3, 3)).collect();
        assert!(seen[0][2] > 200 && seen[1][1] > 200 && seen[2][0] > 200, "{seen:?}");
        assert_eq!(seen[0], seen[3]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn says_which_extension_is_missing() {
        assert!(missing_extension("heic").is_some() && missing_extension("cr3").is_some());
        assert!(missing_extension("jpg").is_none());
        assert!(can_open(Path::new("C:\\a.JPG")) && can_open(Path::new("x.psd")) && can_open(Path::new("x.nef")));
        assert!(!can_open(Path::new("a.txt")) && !can_open(Path::new("jpg")));
        let mut all: Vec<&str> = extensions().collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "tipo repetido");
    }
}
