//! Dock de teste: ícones coloridos com ampliação em onda animada por molas.
//! Serve para provar o ritmo de quadros e o custo das animações na Fase 0.

use vitral_glass::ShapeRect;

use crate::spring::Spring;

/// Medidas em DIP (multiplicadas pela escala de DPI).
const ICON: f32 = 50.0;
const GAP: f32 = 10.0;
const PAD: f32 = 12.0;
const BOTTOM_MARGIN: f32 = 18.0;
const MAX_SCALE: f32 = 1.75;
/// Alcance da onda, em larguras de ícone.
const RANGE_ICONS: f32 = 2.6;

pub const COLORS: [[f32; 3]; 9] = [
    [0.20, 0.55, 0.98],
    [0.98, 0.42, 0.33],
    [0.27, 0.80, 0.45],
    [0.99, 0.75, 0.20],
    [0.62, 0.40, 0.95],
    [0.15, 0.78, 0.82],
    [0.96, 0.35, 0.62],
    [0.55, 0.60, 0.68],
    [0.98, 0.58, 0.18],
];

pub struct IconRect {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub color: [f32; 3],
    pub running: bool,
}

pub struct Layout {
    pub pill: ShapeRect,
    pub icons: Vec<IconRect>,
}

pub struct Dock {
    scales: Vec<Spring>,
}

impl Dock {
    pub fn new() -> Self {
        Self { scales: (0..COLORS.len()).map(|_| Spring::new(1.0, 0.32, 0.82)).collect() }
    }

    fn base(&self, win_w: f32, scale: f32) -> (f32, f32, f32) {
        let n = self.scales.len() as f32;
        let (s, g, p) = (ICON * scale, GAP * scale, PAD * scale);
        let total = n * s + (n - 1.0) * g + 2.0 * p;
        ((win_w - total) * 0.5, s, g)
    }

    fn pill_height(scale: f32) -> f32 {
        (ICON + 2.0 * PAD) * scale
    }

    /// Atualiza os alvos de ampliação a partir do cursor (px da janela).
    pub fn set_cursor(&mut self, cursor: Option<(f32, f32)>, win_w: f32, win_h: f32, scale: f32) {
        let (x0, s, g) = self.base(win_w, scale);
        let p = PAD * scale;
        let pill_top = win_h - BOTTOM_MARGIN * scale - Self::pill_height(scale);
        let active = cursor.filter(|&(_, y)| y >= pill_top - s * 0.8);
        let range = RANGE_ICONS * s;
        for (i, sp) in self.scales.iter_mut().enumerate() {
            let center = x0 + p + i as f32 * (s + g) + s * 0.5;
            sp.target = match active {
                Some((cx, _)) => {
                    let d = (cx - center).abs();
                    if d < range {
                        1.0 + (MAX_SCALE - 1.0) * (0.5 + 0.5 * (std::f32::consts::PI * d / range).cos())
                    } else {
                        1.0
                    }
                }
                None => 1.0,
            };
        }
    }

    /// Avança as molas. Devolve `true` se ainda está animando.
    pub fn step(&mut self, dt: f32) -> bool {
        let mut anim = false;
        for s in &mut self.scales {
            if !s.is_settled() {
                s.step(dt);
                anim |= !s.is_settled();
            }
        }
        anim
    }

    pub fn is_animating(&self) -> bool {
        self.scales.iter().any(|s| !s.is_settled())
    }

    pub fn layout(&self, win_w: f32, win_h: f32, scale: f32) -> Layout {
        let (s, g, p) = (ICON * scale, GAP * scale, PAD * scale);
        let widths: Vec<f32> = self.scales.iter().map(|sp| s * sp.value).collect();
        let total = widths.iter().sum::<f32>() + g * (widths.len() as f32 - 1.0) + 2.0 * p;
        let h = Self::pill_height(scale);
        let pill = ShapeRect { x: (win_w - total) * 0.5, y: win_h - BOTTOM_MARGIN * scale - h, w: total, h };
        let bottom = pill.y + pill.h - p;
        let mut x = pill.x + p;
        let icons = widths
            .iter()
            .enumerate()
            .map(|(i, &w)| {
                let r = IconRect { x, y: bottom - w, size: w, color: COLORS[i % COLORS.len()], running: i % 3 == 0 };
                x += w + g;
                r
            })
            .collect();
        Layout { pill, icons }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_layout_is_centered() {
        let d = Dock::new();
        let l = d.layout(1000.0, 200.0, 1.0);
        let center = l.pill.x + l.pill.w * 0.5;
        assert!((center - 500.0).abs() < 0.01);
        assert!(l.icons.iter().all(|i| (i.size - ICON).abs() < 0.01));
    }

    #[test]
    fn hover_magnifies_nearest_icon_most() {
        let mut d = Dock::new();
        let l = d.layout(1000.0, 200.0, 1.0);
        let target = &l.icons[4];
        let cx = target.x + target.size * 0.5;
        d.set_cursor(Some((cx, 170.0)), 1000.0, 200.0, 1.0);
        for _ in 0..240 {
            d.step(1.0 / 120.0);
        }
        let l = d.layout(1000.0, 200.0, 1.0);
        let biggest = l.icons.iter().enumerate().max_by(|a, b| a.1.size.total_cmp(&b.1.size)).unwrap().0;
        assert_eq!(biggest, 4);
        assert!((l.icons[4].size - ICON * MAX_SCALE).abs() < 0.5);
        assert!(!d.is_animating());
    }
}
