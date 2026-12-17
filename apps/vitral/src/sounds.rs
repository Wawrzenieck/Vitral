//! Sons do vidro: toques curtos e discretos (abrir a ilha, fixar um app, soltar um ícone).
//!
//! Desligados de fábrica. Os sons são sintetizados aqui mesmo (alguns KB, sem arquivos), e o
//! `winmm.dll` só é carregado no primeiro som tocado: com a opção desligada, custo zero.

use std::sync::OnceLock;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
static ISLAND_OPEN: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sound {
    /// A ilha abriu: dois toques subindo.
    Open,
    /// Um app foi fixado: um toque claro.
    Pin,
    /// Um ícone arrastado foi solto: um toque grave e curto.
    Drop,
}

pub fn set_enabled(on: bool) {
    ON.store(on, Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Relaxed)
}

/// Avisa o estado da ilha; toca quando ela passa de fechada para aberta.
pub fn island_state(expanded: bool) {
    if ISLAND_OPEN.swap(expanded, Relaxed) != expanded && expanded {
        play(Sound::Open);
    }
}

/// Toca o som (se a opção estiver ligada). Nunca trava: o Windows toca em segundo plano.
pub fn play(s: Sound) {
    if !enabled() {
        return;
    }
    // Vários avisos no mesmo instante (fixar e soltar juntos): toca só o primeiro.
    if let Ok(mut last) = LAST.lock() {
        let now = Instant::now();
        if last.is_some_and(|t| now.duration_since(t) < Duration::from_millis(70)) {
            return;
        }
        *last = Some(now);
    }
    let Some(play_sound) = player() else { return };
    let wav = wav(s);
    // SND_ASYNC | SND_NODEFAULT | SND_MEMORY. O som fica guardado (estático) enquanto toca.
    unsafe {
        play_sound(wav.as_ptr().cast(), 0, 0x0001 | 0x0002 | 0x0004);
    }
}

type PlaySoundW = unsafe extern "system" fn(*const u16, isize, u32) -> i32;

fn player() -> Option<PlaySoundW> {
    static P: OnceLock<Option<PlaySoundW>> = OnceLock::new();
    *P.get_or_init(|| unsafe {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        let h = LoadLibraryW(windows_core::w!("winmm.dll")).ok()?;
        let f = GetProcAddress(h, windows_core::s!("PlaySoundW"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, PlaySoundW>(f))
    })
}

const RATE: u32 = 44_100;

/// Um toque de vidro: a nota e dois parciais inarmônicos (como um copo batido de leve).
struct Tink {
    start_ms: f32,
    freq: f32,
    amp: f32,
    /// Quanto tempo leva para cair a ~37% (ms).
    decay_ms: f32,
}

fn wav(s: Sound) -> &'static [u8] {
    static OPEN: OnceLock<Vec<u8>> = OnceLock::new();
    static PIN: OnceLock<Vec<u8>> = OnceLock::new();
    static DROP: OnceLock<Vec<u8>> = OnceLock::new();
    match s {
        Sound::Open => OPEN.get_or_init(|| {
            synth(
                &[
                    Tink { start_ms: 0.0, freq: 1318.5, amp: 0.15, decay_ms: 90.0 },
                    Tink { start_ms: 62.0, freq: 1975.5, amp: 0.13, decay_ms: 120.0 },
                ],
                320.0,
            )
        }),
        Sound::Pin => PIN.get_or_init(|| synth(&[Tink { start_ms: 0.0, freq: 2093.0, amp: 0.15, decay_ms: 110.0 }], 300.0)),
        Sound::Drop => DROP.get_or_init(|| synth(&[Tink { start_ms: 0.0, freq: 784.0, amp: 0.17, decay_ms: 45.0 }], 160.0)),
    }
}

/// Gera um WAV (PCM 16 bits, mono) com os toques somados.
fn synth(tinks: &[Tink], len_ms: f32) -> Vec<u8> {
    let n = (len_ms / 1000.0 * RATE as f32) as usize;
    let mut samples = vec![0f32; n];
    // Parciais de vidro: proporções inarmônicas, mais fracas e mais curtas que a nota.
    const PARTIALS: [(f32, f32, f32); 3] = [(1.0, 1.0, 1.0), (2.76, 0.32, 0.55), (5.40, 0.12, 0.3)];
    for t in tinks {
        let s0 = (t.start_ms / 1000.0 * RATE as f32) as usize;
        for (i, out) in samples.iter_mut().enumerate().skip(s0) {
            let time = (i - s0) as f32 / RATE as f32;
            // Ataque de 3 ms: sem estalo no começo.
            let attack = (time / 0.003).min(1.0);
            let mut v = 0.0;
            for (ratio, a, d) in PARTIALS {
                let decay = (-time * 1000.0 / (t.decay_ms * d)).exp();
                v += (std::f32::consts::TAU * t.freq * ratio * time).sin() * a * decay;
            }
            *out += v * t.amp * attack;
        }
    }
    // Final suave nos últimos 20 ms.
    let fade = (0.020 * RATE as f32) as usize;
    for k in 0..fade.min(n) {
        samples[n - 1 - k] *= k as f32 / fade as f32;
    }
    let data_len = (n * 2) as u32;
    let mut w = Vec::with_capacity(44 + n * 2);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data_len).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data_len.to_le_bytes());
    for v in samples {
        w.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_valid_short_wavs() {
        for s in [Sound::Open, Sound::Pin, Sound::Drop] {
            let w = wav(s);
            assert_eq!(&w[..4], b"RIFF");
            assert_eq!(&w[8..12], b"WAVE");
            assert!(w.len() < 40_000, "{s:?} grande demais");
            // Nunca satura (o volume é discreto).
            let peak = w[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap();
            assert!(peak > 1000 && peak < 20000, "{s:?}: pico {peak}");
        }
    }
}
