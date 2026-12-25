//! Mola física simples para animações (posição, escala, opacidade).
//! Integração semi-implícita, estável para passos de 1/240 a 1/30 s.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Velocidade (1 = normal) e amortecimento (1 = normal; menos = mais elástico) de todas as molas.
static SPEED: AtomicU32 = AtomicU32::new(0x3F80_0000);
static DAMPING: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// Ajuste global das animações (editor visual). Vale na hora, até para molas já em movimento.
pub fn set_motion(speed: f32, damping: f32) {
    SPEED.store(speed.clamp(0.25, 4.0).to_bits(), Relaxed);
    DAMPING.store(damping.clamp(0.3, 3.0).to_bits(), Relaxed);
}

/// Velocidade escolhida para as animações (para quem anima sem mola).
pub fn speed() -> f32 {
    f32::from_bits(SPEED.load(Relaxed))
}

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
    /// Distância do alvo considerada "chegou" (na unidade do valor).
    pub epsilon: f32,
}

impl Spring {
    /// `response` ≈ tempo (s) para chegar perto do alvo; `damping_ratio` 1.0 = sem sobra.
    pub fn new(value: f32, response: f32, damping_ratio: f32) -> Self {
        let omega = std::f32::consts::TAU / response.max(0.01);
        Self {
            value,
            velocity: 0.0,
            target: value,
            stiffness: omega * omega,
            damping: 2.0 * damping_ratio * omega,
            epsilon: 0.0005,
        }
    }

    /// Mesma mola, com outra tolerância de chegada (ex.: 0.05 para pixels).
    pub fn with_epsilon(mut self, epsilon: f32) -> Self {
        self.epsilon = epsilon;
        self
    }

    /// Pula direto para o valor, sem animar.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn step(&mut self, dt: f32) {
        let (speed, damp) = (f32::from_bits(SPEED.load(Relaxed)), f32::from_bits(DAMPING.load(Relaxed)));
        // Mais rápido = mais tempo de mola por quadro (limitado para continuar estável).
        let dt = (dt * speed).min(1.0 / 30.0);
        // Passos finos (até 1/480 s): o movimento fica igual em 60 Hz e em 144 Hz,
        // sem molas duras "tremendo" quando um quadro atrasa.
        let n = (dt * 480.0).ceil().max(1.0);
        let h = dt / n;
        for _ in 0..n as u32 {
            let force = self.stiffness * (self.target - self.value) - self.damping * damp * self.velocity;
            self.velocity += force * h;
            self.value += self.velocity * h;
        }
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < self.epsilon && self.velocity.abs() < self.epsilon * 10.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaches_target_and_settles() {
        let mut s = Spring::new(1.0, 0.3, 0.85);
        s.target = 1.8;
        let mut t = 0.0;
        while !s.is_settled() && t < 3.0 {
            s.step(1.0 / 60.0);
            t += 1.0 / 60.0;
        }
        assert!(s.is_settled(), "mola não parou em 3 s");
        assert!((s.value - 1.8).abs() < 1e-3);
        assert!(t < 1.5, "mola lenta demais: {t}s");
    }

    #[test]
    fn stable_with_big_steps() {
        let mut s = Spring::new(0.0, 0.25, 0.8);
        s.target = 100.0;
        for _ in 0..300 {
            s.step(1.0 / 30.0);
            assert!(s.value.is_finite() && s.value < 200.0);
        }
        assert!(s.is_settled());
    }
}
