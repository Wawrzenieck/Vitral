//! Desenho do conteúdo da ilha (Direct2D), por cima do vidro.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1SolidColorBrush};

use vitral_glass::ShapeRect;

use crate::island::{Island, Kind, Popup};
use crate::text::{self, Fonts, glyph};

pub struct Ctx<'a> {
    pub d2d: &'a ID2D1DeviceContext,
    pub brush: &'a ID2D1SolidColorBrush,
    pub fonts: &'a Fonts,
    pub scale: f32,
    /// Opacidade do conteúdo (esmaecimento entre estados).
    pub alpha: f32,
}

impl Ctx<'_> {
    pub fn color(&self, r: f32, g: f32, b: f32, a: f32) {
        unsafe { self.brush.SetColor(&D2D1_COLOR_F { r, g, b, a: a * self.alpha }) };
    }
    pub fn white(&self, a: f32) {
        self.color(1.0, 1.0, 1.0, a);
    }
    pub fn s(&self, v: f32) -> f32 {
        v * self.scale
    }
    pub fn fill_round(&self, r: D2D_RECT_F, radius: f32) {
        unsafe {
            self.d2d.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius },
                self.brush,
            )
        };
    }
}

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

const WEEKDAYS: [&str; 7] = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];
const MONTHS: [&str; 12] = [
    "janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro",
    "dezembro",
];

/// Desenha o conteúdo do estado atual da ilha.
pub fn content(c: &Ctx, island: &Island, shape: ShapeRect) {
    match island.kind {
        Kind::Idle => indicators(c, island, shape),
        Kind::Compact => indicators(c, island, shape),
        Kind::Popup => {
            if let Some((p, _)) = &island.popup {
                popup(c, p, shape);
            }
        }
        Kind::Expanded => clock(c, shape),
    }
}

/// Ícones pequenos à direita da pílula: câmera, microfone, agente trabalhando.
fn indicators(c: &Ctx, island: &Island, shape: ShapeRect) {
    let mut x = shape.x + shape.w - c.s(14.0);
    let cy = shape.y + shape.h * 0.5;
    let size = c.s(18.0);
    let mut put = |g: &str, col: (f32, f32, f32)| {
        x -= size;
        c.color(col.0, col.1, col.2, 0.95);
        text::draw(c.d2d, &c.fonts.icon, c.brush, g, rect(x, cy - size * 0.5, size, size));
        x -= c.s(4.0);
    };
    if island.camera {
        put(glyph::CAMERA, (0.45, 0.85, 0.55));
    }
    if island.mic {
        put(glyph::MIC, (1.0, 0.70, 0.30));
    }
    if island.agent_busy {
        put(glyph::ROBOT, (0.70, 0.75, 1.0));
    }
}

fn clock(c: &Ctx, shape: ShapeRect) {
    let t = crate::sys::local_time();
    let pad = c.s(18.0);
    c.white(0.96);
    let hhmm = format!("{:02}:{:02}", t.wHour, t.wMinute);
    text::draw(c.d2d, &c.fonts.clock, c.brush, &hhmm, rect(shape.x + pad, shape.y, c.s(90.0), shape.h));
    let day = format!(
        "{}, {} de {}",
        WEEKDAYS[t.wDayOfWeek as usize % 7],
        t.wDay,
        MONTHS[(t.wMonth as usize + 11) % 12]
    );
    c.white(0.72);
    let x = shape.x + pad + c.s(96.0);
    text::draw(c.d2d, &c.fonts.body, c.brush, &day, rect(x, shape.y, shape.x + shape.w - pad - x, shape.h));
}

fn popup(c: &Ctx, p: &Popup, shape: ShapeRect) {
    let pad = c.s(16.0);
    let icon_w = c.s(26.0);
    let (x0, y0, h) = (shape.x + pad, shape.y, shape.h);
    match p {
        Popup::Volume { level, muted } => {
            c.white(0.95);
            let g = if *muted { glyph::MUTE } else { glyph::VOLUME };
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, rect(x0, y0, icon_w, h));
            let pct_w = c.s(40.0);
            let bar_x = x0 + icon_w + c.s(10.0);
            let bar_w = shape.x + shape.w - pad - pct_w - c.s(8.0) - bar_x;
            let bar_h = c.s(6.0);
            let by = y0 + (h - bar_h) * 0.5;
            c.white(0.22);
            c.fill_round(rect(bar_x, by, bar_w, bar_h), bar_h * 0.5);
            let v = if *muted { 0.0 } else { level.clamp(0.0, 1.0) };
            if v > 0.0 {
                c.white(0.95);
                c.fill_round(rect(bar_x, by, (bar_w * v).max(bar_h), bar_h), bar_h * 0.5);
            }
            c.white(0.85);
            let txt = if *muted { "mudo".to_string() } else { format!("{}%", (v * 100.0).round() as i32) };
            text::draw(c.d2d, &c.fonts.body, c.brush, &txt, rect(shape.x + shape.w - pad - pct_w, y0, pct_w, h));
        }
        Popup::Device { name, battery, connected } => {
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::HEADPHONE, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            let label = if *connected { name.clone() } else { format!("{name} desconectado") };
            let bat_w = if battery.is_some() { c.s(52.0) } else { 0.0 };
            text::draw(c.d2d, &c.fonts.title, c.brush, &label, rect(tx, y0, right - bat_w - tx, h));
            if let Some(b) = battery {
                let col = if *b <= 20 { (1.0, 0.45, 0.4) } else { (0.55, 0.9, 0.6) };
                c.color(col.0, col.1, col.2, 0.95);
                text::draw(c.d2d, &c.fonts.title, c.brush, &format!("{b}%"), rect(right - bat_w, y0, bat_w, h));
            }
        }
        Popup::Agent { name, working, text: msg } => {
            if *working {
                c.color(0.70, 0.75, 1.0, 0.95);
            } else {
                c.color(0.55, 0.9, 0.6, 0.95);
            }
            let g = if *working { glyph::ROBOT } else { glyph::CHECK };
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            c.white(0.95);
            let name_w = c.s(110.0).min(right - tx);
            text::draw(c.d2d, &c.fonts.title, c.brush, name, rect(tx, y0, name_w, h));
            c.white(0.75);
            let mx = tx + name_w + c.s(6.0);
            if mx < right {
                text::draw(c.d2d, &c.fonts.body, c.brush, msg, rect(mx, y0, right - mx, h));
            }
        }
    }
}
