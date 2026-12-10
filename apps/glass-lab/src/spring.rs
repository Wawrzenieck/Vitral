//! Mola física simples para animações (posição, escala, opacidade).
//! Integração semi-implícita, estável para passos de 1/240 a 1/30 s.

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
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
        }
    }

    pub fn step(&mut self, dt: f32) {
        let force = self.stiffness * (self.target - self.value) - self.damping * self.velocity;
        self.velocity += force * dt;
        self.value += self.velocity * dt;
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < 0.0005 && self.velocity.abs() < 0.005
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
