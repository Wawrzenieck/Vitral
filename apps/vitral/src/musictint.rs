//! Cores da música: enquanto toca, o vidro do dock e da Central de controle ganha um tom leve
//! da capa (no corpo e no filete de luz da borda). A cor só muda quando a música troca ou
//! para; a troca leva menos de 1 s, e fora dela nada é redesenhado por causa disto.

use std::cell::Cell;
use std::time::Instant;

use vitral_glass::GlassParams;

const FADE_S: f32 = 0.8;

#[derive(Clone, Copy)]
struct State {
    /// Cor (r, g, b) e força (0 = sem tom, 1 = tom inteiro), de onde veio e para onde vai.
    from: [f32; 4],
    to: [f32; 4],
    at: Option<Instant>,
}

thread_local! {
    static S: Cell<State> = const { Cell::new(State { from: [0.0; 4], to: [0.0; 4], at: None }) };
}

fn value(s: &State, now: Instant) -> [f32; 4] {
    let Some(at) = s.at else { return s.to };
    let t = (now.saturating_duration_since(at).as_secs_f32() / FADE_S).clamp(0.0, 1.0);
    let e = crate::draw::ease_out(t);
    std::array::from_fn(|i| s.from[i] + (s.to[i] - s.from[i]) * e)
}

/// Nova cor (`None` = sem música tocando ou opção desligada). Devolve se mudou.
pub fn set(color: Option<[f32; 3]>) -> bool {
    let now = Instant::now();
    S.with(|c| {
        let mut s = c.get();
        let cur = value(&s, now);
        let to = match color {
            Some(rgb) => [rgb[0], rgb[1], rgb[2], 1.0],
            // Apagando: mantém a cor e só tira a força.
            None => [cur[0], cur[1], cur[2], 0.0],
        };
        if to == s.to || (to[3] == 0.0 && s.to[3] == 0.0) {
            return false;
        }
        // Primeira cor: entra só pela força, sem passar por preto.
        s.from = if cur[3] <= 0.001 { [to[0], to[1], to[2], 0.0] } else { cur };
        s.to = to;
        s.at = (!crate::appearance::reduced_motion()).then_some(now);
        c.set(s);
        true
    })
}

/// A cor está mudando agora (quem usa redesenha a cada quadro até acabar).
pub fn busy() -> bool {
    S.with(|c| c.get().at.is_some_and(|t| t.elapsed().as_secs_f32() < FADE_S))
}

/// Tinge o vidro (já com o tema aplicado) com a cor da música.
pub fn apply(p: &mut GlassParams) {
    if crate::appearance::high_contrast() {
        return;
    }
    let v = S.with(|c| value(&c.get(), Instant::now()));
    let k = v[3];
    if k <= 0.001 {
        return;
    }
    // Corpo: igual à ilha (puxa o tom para a cor da capa escurecida).
    let body = 0.24 * k;
    for i in 0..3 {
        p.tint[i] += (v[i] * 0.5 - p.tint[i]) * body;
    }
    // Borda: as duas luzes ficam com um pouco da cor (clareada, para continuar brilhando).
    let m = v[0].max(v[1]).max(v[2]).max(0.05);
    let lit: [f32; 3] = std::array::from_fn(|i| (v[i] / m).min(1.0));
    let rim = 0.38 * k;
    for l in [&mut p.light1, &mut p.light2] {
        for i in 0..3 {
            l.color[i] += (lit[i] - l.color[i]) * rim;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cor_entra_e_sai_sem_redesenhar_a_toa() {
        // Sem música: nada muda o vidro.
        let base = GlassParams::default();
        let mut p = base;
        apply(&mut p);
        assert_eq!(p.tint, base.tint);
        // Música tocando: muda, e repetir a mesma cor não pede redesenho.
        assert!(set(Some([1.0, 0.2, 0.1])));
        assert!(!set(Some([1.0, 0.2, 0.1])));
        assert!(busy());
        // Parou: apaga; parar de novo não pede nada.
        assert!(set(None));
        assert!(!set(None));
    }
}
