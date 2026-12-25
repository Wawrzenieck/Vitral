//! Vidro leve por janela: decide se o fundo desfocado vem do Windows e ajusta a tinta.
//! Uma falha numa janela a deixa no vidro estático, sem tentar de novo a cada quadro.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use vitral_glass::{GlassParams, ShapeRect};
use vitral_render::Backdrop;
use windows::Win32::Foundation::HWND;

/// Opção "Motor do vidro": `leve` = desenhado pelo Windows; senão, captura (com refração).
pub const KEY: &str = "vidro_motor";

static ON: AtomicBool = AtomicBool::new(false);
/// A transparência do Windows está ligada (lida ao aplicar as preferências).
static ALLOWED: AtomicBool = AtomicBool::new(true);

pub fn refresh(settings: &vitral_core::settings::Settings) {
    let on = settings.get(KEY) == Some("leve");
    if ON.swap(on, Relaxed) && !on {
        vitral_render::backdrop_release();
    }
    ALLOWED.store(vitral_render::transparency_on(), Relaxed);
}

/// O vidro leve está escolhido para tudo?
pub fn on() -> bool {
    ON.load(Relaxed)
}

/// Fundo leve de uma janela (criado só quando precisa).
#[derive(Default)]
pub struct Slot {
    back: Option<Backdrop>,
    failed: bool,
}

impl Slot {
    /// Põe (ou tira) o fundo nas formas e devolve se ele está lá. `want`: esta parte pode usar
    /// o vidro leve agora. `fade`: segundos da entrada (junto com a animação da janela).
    pub fn update(&mut self, hwnd: HWND, want: bool, shapes: &[ShapeRect], radius: f32, fade: f32) -> bool {
        let want = want && ALLOWED.load(Relaxed) && !crate::appearance::high_contrast() && crate::appearance::theme() != crate::appearance::Theme::Black;
        if !want {
            self.back = None;
            self.failed = false;
            return false;
        }
        if self.failed {
            return false;
        }
        let list: Vec<_> = shapes.iter().map(|s| (s.x, s.y, s.w, s.h, radius)).collect();
        let r = match &mut self.back {
            Some(b) => b.set(&list),
            None => Backdrop::new(hwnd).and_then(|mut b| {
                b.set(&list)?;
                if fade > 0.0 {
                    b.fade(0.0, 1.0, fade)?;
                }
                self.back = Some(b);
                Ok(())
            }),
        };
        if let Err(e) = r {
            log::info!("vidro leve indisponível nesta janela ({e}); usando o estático");
            self.back = None;
            self.failed = true;
        }
        !self.failed
    }

    /// A janela está sumindo: o fundo some junto.
    pub fn fade_out(&self, secs: f32) {
        if let Some(b) = &self.back {
            let _ = b.fade(1.0, 0.0, secs);
        }
    }
}

/// Com o fundo do Windows atrás, o corpo do vidro vira uma tinta fina por cima dele.
pub fn tint(p: &mut GlassParams) {
    let a = p.tint[3].clamp(0.0, 1.0);
    p.static_tint = [p.tint[0], p.tint[1], p.tint[2]];
    // O texto precisa continuar legível: nunca menos que 30% de tinta.
    p.body_alpha = (0.18 + a * 0.75).clamp(0.30, 0.92);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tinta_deixa_ver_o_fundo_sem_perder_a_leitura() {
        let mut clear = GlassParams::default();
        clear.tint = [0.05, 0.06, 0.08, 0.10];
        tint(&mut clear);
        assert!(clear.body_alpha >= 0.30 && clear.body_alpha < 0.4);
        let mut dark = GlassParams::default();
        dark.tint = [0.0, 0.0, 0.0, 0.9];
        tint(&mut dark);
        assert!(dark.body_alpha > 0.8);
        assert_eq!(dark.static_tint, [0.0, 0.0, 0.0]);
    }
}
