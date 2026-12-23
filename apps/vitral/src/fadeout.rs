//! Janelas que estão sumindo: o compositor do Windows anima a saída (esmaece e encolhe) e
//! a janela só é destruída quando a animação acaba. Sem quadros nossos; o laço de mensagens
//! só acorda uma vez, no fim, para destruir.

use std::cell::RefCell;
use std::time::Instant;

use crate::glasswin::GlassWin;

thread_local! {
    static LIST: RefCell<Vec<(GlassWin, Instant)>> = const { RefCell::new(Vec::new()) };
}

/// Some com a janela animando a partir do ponto (`ox`, `oy`) (0..1 da janela). Sem
/// animação (movimento reduzido ou erro), ela é destruída na hora.
pub fn push(win: GlassWin, ox: f32, oy: f32) {
    let Some(d) = win.animate_out(ox, oy) else { return };
    LIST.with_borrow_mut(|l| l.push((win, Instant::now() + d)));
}

/// Destrói todas já (a placa de vídeo delas vai embora).
pub fn clear() {
    let gone = LIST.with_borrow_mut(std::mem::take);
    drop(gone);
}

/// Destrói as que já terminaram; devolve quando a próxima termina.
pub fn tick(now: Instant) -> Option<Instant> {
    LIST.with_borrow_mut(|l| {
        l.retain(|(_, t)| *t > now);
        l.iter().map(|(_, t)| *t).min()
    })
}
