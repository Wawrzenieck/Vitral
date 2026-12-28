//! Capa do álbum: decodifica com o WIC, reduz para um tamanho pequeno e tira a cor de destaque.

use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IStream};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows_core::Interface;

/// Lado da capa guardada (px). Pequena de propósito: 128×128×4 = 64 KB.
pub const ART_SIZE: u32 = 128;

/// Capa já decodificada (BGRA pré-multiplicado), pronta para virar bitmap do Direct2D.
pub struct Artwork {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Cor de destaque (RGB 0..1), tirada da capa.
    pub accent: [f32; 3],
}

impl Artwork {
    /// Parece o ícone do player, e não uma capa? Capa de álbum é um quadrado cheio; ícone de app
    /// tem os cantos transparentes.
    pub fn looks_like_icon(&self) -> bool {
        let (w, h) = (self.width as usize, self.height as usize);
        if w == 0 || h == 0 {
            return false;
        }
        [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].iter().all(|(x, y)| self.bgra.get((y * w + x) * 4 + 3).is_some_and(|a| *a < 40))
    }

    /// Impressão digital da imagem (FNV-1a), para saber se é sempre a mesma.
    pub fn fingerprint(&self) -> u64 {
        self.bgra.iter().step_by(7).fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
    }
}

/// Uma imagem que já está na memória (baixada).
pub fn from_bytes(bytes: &[u8]) -> windows_core::Result<Artwork> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        decode(&wic, &stream.cast::<IStream>()?)
    }
}

pub fn load(r: &IRandomAccessStreamReference, stage: &dyn Fn(crate::Stage)) -> windows_core::Result<Artwork> {
    stage(crate::Stage::ArtOpen);
    let stream = crate::wait(r.OpenReadAsync()?, crate::STEP_TIMEOUT)?;
    stage(crate::Stage::ArtDecode);
    unsafe {
        let istream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        decode(&wic, &istream)
    }
}

/// Decodifica, corta para quadrado e reduz.
unsafe fn decode(wic: &IWICImagingFactory, stream: &IStream) -> windows_core::Result<Artwork> {
    unsafe {
        let decoder = wic.CreateDecoderFromStream(stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h)?;
        // Corta para quadrado (capas de vídeo do navegador vêm 16:9).
        let side = w.min(h).max(1);
        let clip = wic.CreateBitmapClipper()?;
        let rect = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        clip.Initialize(&frame, &rect)?;
        let scaler = wic.CreateBitmapScaler()?;
        let out = ART_SIZE.min(side);
        scaler.Initialize(&clip, out, out, WICBitmapInterpolationModeHighQualityCubic)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0u8; (out * out * 4) as usize];
        conv.CopyPixels(std::ptr::null(), out * 4, &mut bgra)?;
        let accent = accent_color(&bgra);
        Ok(Artwork { width: out, height: out, bgra, accent })
    }
}

/// Cor de destaque: média ponderada pela saturação, depois clareada para ler sobre vidro escuro.
pub fn accent_color(bgra: &[u8]) -> [f32; 3] {
    let (mut r, mut g, mut b, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for px in bgra.chunks_exact(4).step_by(3) {
        let a = px[3] as f32 / 255.0;
        if a < 0.5 {
            continue;
        }
        let (pb, pg, pr) = (px[0] as f32 / 255.0 / a, px[1] as f32 / 255.0 / a, px[2] as f32 / 255.0 / a);
        let max = pr.max(pg).max(pb);
        let min = pr.min(pg).min(pb);
        let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
        // Prefere cores vivas e nem muito escuras nem estouradas.
        let wgt = 0.05 + sat * sat * (1.0 - (max - 0.65).abs());
        r += pr * wgt;
        g += pg * wgt;
        b += pb * wgt;
        wsum += wgt;
    }
    if wsum <= 0.0 {
        return [0.85, 0.85, 0.9];
    }
    let mut c = [r / wsum, g / wsum, b / wsum];
    // Garante brilho mínimo.
    let max = c[0].max(c[1]).max(c[2]).max(0.001);
    if max < 0.75 {
        let k = 0.75 / max;
        for v in &mut c {
            *v = (*v * k).min(1.0);
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_prefers_saturated() {
        // Metade cinza, metade vermelho vivo.
        let mut px = Vec::new();
        for i in 0..600 {
            if i % 2 == 0 { px.extend_from_slice(&[128, 128, 128, 255]) } else { px.extend_from_slice(&[0, 0, 230, 255]) }
        }
        let c = accent_color(&px);
        assert!(c[0] > c[1] + 0.2 && c[0] > c[2] + 0.2, "{c:?}");
    }

    #[test]
    fn accent_of_empty_is_neutral() {
        assert_eq!(accent_color(&[]), [0.85, 0.85, 0.9]);
    }

    #[test]
    fn icons_are_not_covers() {
        let art = |a: u8| Artwork { width: 4, height: 4, bgra: vec![a; 64], accent: [0.0; 3] };
        assert!(art(0).looks_like_icon());
        assert!(!art(255).looks_like_icon());
        assert_ne!(art(0).fingerprint(), art(255).fingerprint());
    }
}
