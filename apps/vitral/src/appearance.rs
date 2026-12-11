//! Materiais, cores de estado e preferências visuais compartilhadas.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use vitral_core::settings::Settings;
use vitral_glass::GlassParams;
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::BOOL;

pub const ACCENT: (f32, f32, f32) = (0.45, 0.72, 1.0);
pub const ACTION_FILL: (f32, f32, f32) = (0.19, 0.36, 0.68);
pub const SUCCESS: (f32, f32, f32) = (0.40, 0.85, 0.63);
pub const ATTENTION: (f32, f32, f32) = (1.0, 0.67, 0.34);
pub const DANGER: (f32, f32, f32) = (1.0, 0.43, 0.46);

static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);
static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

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

#[derive(Clone, Copy)]
pub enum Material {
    Chrome,
    Dock,
    Panel,
}

pub fn glass(material: Material, radius: f32) -> GlassParams {
    let (tint, alpha, rim, bend) = match material {
        Material::Chrome => (0.69, 0.94, 0.11, 8.0),
        Material::Dock => (0.48, 0.93, 0.15, 12.0),
        Material::Panel => (0.91, 0.99, 0.10, 5.0),
    };
    let mut p = GlassParams::default();
    p.corner_radius = radius;
    p.tint = [0.055, 0.066, 0.087, tint];
    p.static_tint = [0.074, 0.086, 0.112];
    p.body_alpha = alpha;
    p.shadow_opacity = 0.0;
    p.rim_intensity = rim;
    p.refraction = bend;
    p.edge_width = 10.0;
    p.chroma = 0.07;
    p.saturation = 0.85;
    p.light1.intensity = 0.13;
    p.light2.intensity = 0.05;
    p.cursor_intensity = 0.025;
    p.grain = 0.007;
    p
}

pub fn rendered(mut p: GlassParams) -> GlassParams {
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
