//! Materiais, cores de estado e preferências visuais compartilhadas.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use vitral_core::settings::Settings;
use vitral_glass::GlassParams;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::BOOL;

pub const SUCCESS: (f32, f32, f32) = (0.40, 0.85, 0.63);
pub const ATTENTION: (f32, f32, f32) = (1.0, 0.67, 0.34);
pub const DANGER: (f32, f32, f32) = (1.0, 0.43, 0.46);

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);
static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);
static THEME: AtomicU8 = AtomicU8::new(0);
static LIGHT: AtomicBool = AtomicBool::new(false);
/// Cor de destaque em 0xRRGGBB.
static ACCENT_RGB: AtomicU32 = AtomicU32::new(0x4A8FFF);
/// Superfícies com o vidro ao vivo desligado (um bit por `Surface`).
static GLASS_OFF: AtomicU8 = AtomicU8::new(0);

/// Partes do Vitral cujo vidro ao vivo (com o fundo capturado) pode ser desligado.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Surface {
    Dock = 0,
    Bar = 1,
    Island = 2,
    Panels = 3,
    Widgets = 4,
}

impl Surface {
    pub const ALL: [Surface; 5] = [Surface::Dock, Surface::Bar, Surface::Island, Surface::Panels, Surface::Widgets];
    pub fn key(self) -> &'static str {
        match self {
            Surface::Dock => "vidro_dock",
            Surface::Bar => "vidro_barra",
            Surface::Island => "vidro_ilha",
            Surface::Panels => "vidro_paineis",
            Surface::Widgets => "vidro_widgets",
        }
    }
}

/// O vidro desta parte usa o fundo ao vivo? (Desligado: vidro estático, sem captura.)
pub fn live_glass(s: Surface) -> bool {
    GLASS_OFF.load(Relaxed) & (1 << s as u8) == 0
}

/// Temas do vidro. A ordem é a do botão nas configurações.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Theme {
    LiquidGlass = 0,
    Glass = 1,
    Acrylic = 2,
    Soft = 3,
    Black = 4,
}

impl Theme {
    pub const ALL: [Theme; 5] = [Theme::LiquidGlass, Theme::Glass, Theme::Acrylic, Theme::Soft, Theme::Black];

    /// Nome salvo na configuração.
    pub fn key(self) -> &'static str {
        match self {
            Theme::LiquidGlass => "vidro_liquido",
            Theme::Glass => "vidro",
            Theme::Acrylic => "acrilico",
            Theme::Soft => "suave",
            Theme::Black => "preto",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::LiquidGlass => "Vidro Líquido",
            Theme::Glass => "Vidro",
            Theme::Acrylic => "Acrílico",
            Theme::Soft => "Suave",
            Theme::Black => "Preto",
        }
    }

    pub fn from_key(k: Option<&str>) -> Theme {
        Theme::ALL.into_iter().find(|t| Some(t.key()) == k).unwrap_or(Theme::LiquidGlass)
    }
}

pub fn theme() -> Theme {
    Theme::ALL[THEME.load(Relaxed) as usize % Theme::ALL.len()]
}

/// Modo claro (texto escuro sobre vidro claro).
pub fn light() -> bool {
    LIGHT.load(Relaxed)
}

/// Cor de destaque atual (azul padrão, a do Windows ou tirada do papel de parede).
pub fn accent() -> (f32, f32, f32) {
    let c = ACCENT_RGB.load(Relaxed);
    (((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0)
}

/// O Windows está em modo claro para apps?
fn windows_light() -> bool {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut v: u32 = 0;
    let mut n = 4u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows_core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            windows_core::w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut v as *mut u32).cast()),
            Some(&mut n),
        )
    };
    ok.is_ok() && v != 0
}

/// Cor de destaque do Windows (a das bordas e do menu Iniciar).
fn windows_accent() -> Option<u32> {
    let (mut c, mut opaque) = (0u32, BOOL(0));
    unsafe { windows::Win32::Graphics::Dwm::DwmGetColorizationColor(&mut c, &mut opaque).ok()? };
    Some(c & 0xFFFFFF)
}

/// Cor média do papel de parede do Windows, viva o bastante para servir de destaque.
fn wallpaper_accent() -> Option<u32> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    let mut buf = [0u16; 260];
    unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    let path = windows_core::HSTRING::from_wide(&buf[..len]);
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&path, None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, 16, 16, WICBitmapInterpolationModeFant).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = [0u8; 16 * 16 * 4];
        conv.CopyPixels(std::ptr::null(), 16 * 4, &mut px).ok()?;
        // Média ponderada pela saturação: as cores vivas mandam mais que o cinza.
        let (mut r, mut g, mut b, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for p in px.chunks_exact(4) {
            let (pb, pg, pr) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
            let (mx, mn) = (pr.max(pg).max(pb), pr.min(pg).min(pb));
            let w = (mx - mn) + 0.02;
            r += pr * w;
            g += pg * w;
            b += pb * w;
            wsum += w;
        }
        Some(vivid(r / wsum, g / wsum, b / wsum))
    }
}

/// Deixa uma cor clara e saturada o bastante para ler sobre o vidro escuro.
fn vivid(r: f32, g: f32, b: f32) -> u32 {
    let mx = r.max(g).max(b).max(0.001);
    let mn = r.min(g).min(b);
    // Estica a saturação e leva o brilho para perto de 1.
    let k = 1.0 / mx;
    let (r, g, b) = (r * k, g * k, b * k);
    let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
    let boost = if sat < 0.35 { 0.35 / sat.max(0.05) } else { 1.0 };
    let pull = |c: f32| (1.0 - (1.0 - c) * boost.min(3.0)).clamp(0.25, 1.0);
    let (r, g, b) = (pull(r), pull(g), pull(b));
    ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8 | (b * 255.0) as u32
}

/// Lê tema, modo e destaque das configurações (chamar ao abrir e quando mudarem).
pub fn refresh_look(settings: &Settings) {
    THEME.store(Theme::from_key(settings.get("tema")) as u8, Relaxed);
    let off = Surface::ALL.iter().filter(|s| !settings.get_bool(s.key(), true)).fold(0u8, |m, s| m | 1 << *s as u8);
    GLASS_OFF.store(off, Relaxed);
    LIGHT.store(
        match settings.get("modo") {
            Some("claro") => true,
            Some("auto") => windows_light(),
            _ => false,
        },
        Relaxed,
    );
    let accent = match settings.get("destaque") {
        Some("windows") => windows_accent().map(|c| vivid(((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0)),
        Some("papel") => wallpaper_accent(),
        _ => None,
    };
    ACCENT_RGB.store(accent.unwrap_or(0x4A8FFF), Relaxed);
}

pub fn refresh(settings: &Settings) {
    let mut contrast = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let mut motion = BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&mut contrast as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let _ = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut motion as *mut BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    HIGH_CONTRAST.store(
        settings.get_bool("contraste_alto", false) || contrast.dwFlags.contains(HCF_HIGHCONTRASTON),
        Relaxed,
    );
    REDUCED_MOTION.store(settings.get_bool("movimento_reduzido", false) || !motion.as_bool(), Relaxed);
}

pub fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Relaxed)
}

pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Relaxed)
}

pub fn rendered(mut p: GlassParams) -> GlassParams {
    match theme() {
        Theme::LiquidGlass => {}
        // Vidro fosco simples: sem refração nem cores na borda.
        Theme::Glass => {
            p.refraction = 0.0;
            p.chroma = 0.0;
            p.cursor_intensity = 0.0;
            p.rim_intensity *= 0.7;
        }
        // Acrílico: mais cor por cima e textura de grão.
        Theme::Acrylic => {
            p.refraction = 0.0;
            p.chroma = 0.0;
            p.grain = 0.05;
            p.tint = [0.10, 0.11, 0.14, 0.42];
            p.saturation = 1.6;
            p.cursor_intensity = 0.0;
        }
        // Suave: bordas e luzes discretas, cantos mais redondos.
        Theme::Soft => {
            p.refraction *= 0.35;
            p.chroma *= 0.2;
            p.rim_intensity *= 0.45;
            p.light1.intensity *= 0.5;
            p.light2.intensity *= 0.5;
            p.corner_radius += 4.0;
            p.shadow_opacity *= 0.6;
        }
        // Preto: corpo quase opaco.
        Theme::Black => {
            p.refraction = 0.0;
            p.chroma = 0.0;
            p.tint = [0.0, 0.0, 0.0, 0.88];
            p.static_tint = [0.02, 0.02, 0.025];
            p.body_alpha = 0.97;
            p.cursor_intensity = 0.0;
            p.light1.intensity *= 0.4;
            p.light2.intensity *= 0.3;
        }
    }
    if light() {
        p.tint = [1.0, 1.0, 1.0, if theme() == Theme::Black { 0.92 } else { p.tint[3].max(0.10) + 0.42 }];
        p.static_tint = [0.92, 0.93, 0.95];
        p.shadow_opacity *= 0.6;
    }
    if high_contrast() {
        p.static_tint = [0.012, 0.016, 0.024];
        p.body_alpha = 1.0;
        p.cursor_intensity = 0.0;
        p.grain = 0.0;
        p.rim_intensity = 0.24;
    }
    if reduced_motion() {
        p.cursor_intensity = 0.0;
    }
    p
}
