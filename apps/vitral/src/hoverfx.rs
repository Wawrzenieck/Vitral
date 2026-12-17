//! Realce de "mouse em cima" que acende e apaga aos poucos, em vez de piscar.
//!
//! Cada retângulo desenhado tem seu próprio nível (0 = apagado, 1 = aceso), guardado
//! pela posição dele. Enquanto algum nível está mudando, `busy()` pede mais quadros.
//! Gasto: um mapa pequeno (dezenas de itens), apagado sozinho quando cresce.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// Tempo para acender (rápido, para responder na hora) e para apagar (mais suave).
const FADE_IN: f32 = 0.08;
const FADE_OUT: f32 = 0.20;

struct Level {
    v: f32,
    at: Instant,
}

struct State {
    levels: HashMap<u64, Level>,
    busy_until: Option<Instant>,
}

thread_local! {
    static S: RefCell<State> = RefCell::new(State { levels: HashMap::new(), busy_until: None });
}

fn key(r: &D2D_RECT_F) -> u64 {
    let q = |v: f32| ((v * 2.0).round() as i32 as u16) as u64;
    q(r.left) | q(r.top) << 16 | q(r.right) << 32 | q(r.bottom) << 48
}

/// Nível do realce (0 a 1, já com curva suave) do retângulo `r`.
pub fn level(r: &D2D_RECT_F, on: bool) -> f32 {
    if crate::appearance::reduced_motion() {
        return if on { 1.0 } else { 0.0 };
    }
    let now = Instant::now();
    S.with_borrow_mut(|s| {
        if s.levels.len() > 400 {
            s.levels.retain(|_, l| now.duration_since(l.at) < Duration::from_secs(2));
        }
        let l = s.levels.entry(key(r)).or_insert(Level { v: 0.0, at: now });
        let dt = now.duration_since(l.at).as_secs_f32().min(0.1);
        l.at = now;
        let target = if on { 1.0 } else { 0.0 };
        if l.v != target {
            let speed = 1.0 / if on { FADE_IN } else { FADE_OUT };
            l.v = if on { (l.v + dt.max(1.0 / 240.0) * speed).min(1.0) } else { (l.v - dt.max(1.0 / 240.0) * speed).max(0.0) };
            if l.v != target {
                let until = now + Duration::from_millis(60);
                s.busy_until = Some(s.busy_until.map_or(until, |b| b.max(until)));
            }
        }
        let t = l.v;
        t * t * (3.0 - 2.0 * t)
    })
}

/// Nível atual (com curva suave) sem avançar a animação: para um segundo efeito no mesmo
/// retângulo, no mesmo quadro (o realce já chamou `level`).
pub fn peek(r: &D2D_RECT_F) -> f32 {
    S.with_borrow(|s| s.levels.get(&key(r)).map_or(0.0, |l| l.v * l.v * (3.0 - 2.0 * l.v)))
}

/// Valor entre `off` (sem o mouse) e `on` (com o mouse), animado.
pub fn mix(r: &D2D_RECT_F, hover: bool, off: f32, on: f32) -> f32 {
    off + (on - off) * level(r, hover)
}

/// Algum realce ainda está acendendo/apagando (precisa de mais quadros).
pub fn busy() -> bool {
    S.with_borrow(|s| s.busy_until.is_some_and(|t| Instant::now() < t))
}
