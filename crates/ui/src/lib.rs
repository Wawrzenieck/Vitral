//! Peças de interface compartilhadas.

pub mod spring;

pub use spring::Spring;

/// Interpolação linear.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
