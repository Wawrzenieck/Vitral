//! Tempo entre quadros para as animações, sem o "pulo" do primeiro quadro.
//!
//! Depois de um tempo parado, a diferença de tempo para o quadro anterior é enorme.
//! Antes ela virava 1/30 s (2 a 4 quadros de uma vez) e a animação começava com um tranco.
//! Agora, ao voltar de parado, o primeiro passo vale exatamente um quadro do monitor.

use std::cell::Cell;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
use windows::Win32::Foundation::HWND;

thread_local! {
    /// (duração de um quadro em segundos, quando foi lida)
    static PERIOD: Cell<Option<(f32, Instant)>> = const { Cell::new(None) };
}

/// Duração de um quadro do monitor (1/60, 1/144...). Relida a cada 3 s.
pub fn period() -> f32 {
    let now = Instant::now();
    if let Some((p, at)) = PERIOD.get() {
        if now.duration_since(at) < Duration::from_secs(3) {
            return p;
        }
    }
    let mut info = DWM_TIMING_INFO { cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let p = unsafe { DwmGetCompositionTimingInfo(HWND::default(), &mut info) }
        .ok()
        .filter(|_| info.rateRefresh.uiNumerator > 0 && info.rateRefresh.uiDenominator > 0)
        .map(|_| info.rateRefresh.uiDenominator as f32 / info.rateRefresh.uiNumerator as f32)
        .unwrap_or(1.0 / 60.0)
        .clamp(1.0 / 360.0, 1.0 / 24.0);
    PERIOD.set(Some((p, now)));
    p
}

/// Segundos a avançar as animações neste quadro. Atualiza `last`.
pub fn dt(last: &mut Instant, now: Instant) -> f32 {
    let gap = now.duration_since(*last).as_secs_f32();
    *last = now;
    step(gap, period())
}

fn step(gap: f32, period: f32) -> f32 {
    if gap > period * 3.5 {
        // Estava parado: começa a animação com um quadro só, sem tranco.
        period
    } else {
        gap.clamp(1.0 / 360.0, 1.0 / 30.0)
    }
}

#[cfg(test)]
mod tests {
    use super::step;

    #[test]
    fn resume_after_idle_is_one_frame() {
        let p = 1.0 / 60.0;
        assert_eq!(step(2.0, p), p);
        assert_eq!(step(0.2, 1.0 / 144.0), 1.0 / 144.0);
        assert!((step(p, p) - p).abs() < 1e-6);
        assert!((step(2.0 * p, p) - 2.0 * p).abs() < 1e-6);
    }
}
