//! Desenho do conteúdo da ilha (Direct2D), por cima do vidro.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush};
use windows_numerics::Matrix3x2;

use vitral_media::MediaInfo;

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

/// Música para desenhar.
pub struct MediaView<'a> {
    pub info: &'a MediaInfo,
    pub art: Option<&'a ID2D1Bitmap1>,
    pub art_px: f32,
    pub accent: [f32; 3],
    /// Linha da letra cantada agora (se houver letra sincronizada).
    pub line: Option<&'a str>,
}

/// Posições dos elementos da ilha aberta com música (px).
pub struct MediaLayout {
    pub art: D2D_RECT_F,
    pub title: D2D_RECT_F,
    pub artist: D2D_RECT_F,
    pub source: D2D_RECT_F,
    pub t_left: D2D_RECT_F,
    pub bar: D2D_RECT_F,
    pub t_right: D2D_RECT_F,
    pub prev: D2D_RECT_F,
    pub play: D2D_RECT_F,
    pub next: D2D_RECT_F,
    pub lyric: D2D_RECT_F,
}

pub fn media_layout(shape: ShapeRect, scale: f32) -> MediaLayout {
    let s = |v: f32| v * scale;
    let (x, y, w) = (shape.x, shape.y, shape.w);
    let pad = s(18.0);
    let art = s(86.0);
    let tx = x + pad + art + s(16.0);
    let tw = x + w - pad - tx;
    let row = y + pad + art + s(14.0);
    let time_w = s(40.0);
    let cy = row + s(38.0);
    let cx = x + w * 0.5;
    let b = s(34.0);
    MediaLayout {
        art: rect(x + pad, y + pad, art, art),
        title: rect(tx, y + pad + s(4.0), tw, s(22.0)),
        artist: rect(tx, y + pad + s(28.0), tw, s(20.0)),
        source: rect(tx, y + pad + s(52.0), tw, s(18.0)),
        t_left: rect(x + pad, row, time_w, s(14.0)),
        bar: rect(x + pad + time_w + s(6.0), row + s(5.0), w - 2.0 * (pad + time_w + s(6.0)), s(4.0)),
        t_right: rect(x + w - pad - time_w, row, time_w, s(14.0)),
        prev: rect(cx - b * 1.5 - s(12.0), cy - b * 0.5, b, b),
        play: rect(cx - b * 0.5, cy - b * 0.5, b, b),
        next: rect(cx + b * 0.5 + s(12.0), cy - b * 0.5, b, b),
        lyric: rect(x + pad, cy + b * 0.5 + s(6.0), w - 2.0 * pad, s(24.0)),
    }
}

pub fn hit(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn fmt_time(d: std::time::Duration) -> String {
    let t = d.as_secs();
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Capa do álbum com cantos arredondados (ou um quadrado na cor de destaque).
fn draw_art(c: &Ctx, m: &MediaView, r: D2D_RECT_F, radius: f32) {
    if let Some(bmp) = m.art {
        unsafe {
            if let Ok(brush) = c.d2d.CreateBitmapBrush(bmp, None, None) {
                let k = (r.right - r.left) / m.art_px.max(1.0);
                brush.SetTransform(&Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: r.left, m32: r.top });
                brush.SetOpacity(c.alpha);
                c.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
                return;
            }
        }
    }
    c.color(m.accent[0] * 0.35, m.accent[1] * 0.35, m.accent[2] * 0.4, 0.9);
    c.fill_round(r, radius);
    // Sem capa: nota musical no meio.
    c.white(0.7);
    let f = if r.right - r.left > c.s(40.0) { &c.fonts.icon_big } else { &c.fonts.icon };
    text::draw(c.d2d, f, c.brush, glyph::MUSIC, r);
}

/// Três barrinhas paradas na cor da capa (sem animação, para não gastar CPU).
fn level_bars(c: &Ctx, m: &MediaView, right: f32, cy: f32) {
    let bw = c.s(3.0);
    let gap = c.s(2.5);
    let hs = [0.55, 1.0, 0.75];
    let mut x = right - (bw * 3.0 + gap * 2.0);
    c.color(m.accent[0], m.accent[1], m.accent[2], if m.info.playing { 0.95 } else { 0.45 });
    for h in hs {
        let hh = c.s(13.0) * h;
        c.fill_round(rect(x, cy - hh * 0.5, bw, hh), bw * 0.5);
        x += bw + gap;
    }
}

fn compact(c: &Ctx, island: &Island, m: &MediaView, shape: ShapeRect) {
    let cy = shape.y + shape.h * 0.5;
    let a = c.s(24.0);
    draw_art(c, m, rect(shape.x + c.s(6.0), cy - a * 0.5, a, a), a * 0.5);
    let ind_w = island.indicators() as f32 * c.s(22.0);
    let right = shape.x + shape.w - c.s(14.0) - ind_w;
    level_bars(c, m, right, cy);
    let tx = shape.x + c.s(6.0) + a + c.s(10.0);
    let tw = right - c.s(22.0) - tx;
    if tw > 10.0 {
        c.white(0.9);
        let label = match m.line {
            Some(l) if !l.is_empty() => l.to_string(),
            Some(_) => "♪".to_string(),
            None if m.info.artist.is_empty() => m.info.title.clone(),
            None => format!("{} · {}", m.info.title, m.info.artist),
        };
        text::draw(c.d2d, &c.fonts.body, c.brush, &label, rect(tx, shape.y, tw, shape.h));
    }
    indicators(c, island, shape);
}

fn expanded_media(c: &Ctx, m: &MediaView, shape: ShapeRect) {
    let l = media_layout(shape, c.scale);
    draw_art(c, m, l.art, c.s(14.0));
    c.white(0.97);
    let title = if m.info.title.is_empty() { "Sem título" } else { &m.info.title };
    text::draw(c.d2d, &c.fonts.title, c.brush, title, l.title);
    c.white(0.75);
    text::draw(c.d2d, &c.fonts.body, c.brush, &m.info.artist, l.artist);
    c.color(m.accent[0], m.accent[1], m.accent[2], 0.85);
    let src = if m.info.album.is_empty() { m.info.source.clone() } else { format!("{} · {}", m.info.source, m.info.album) };
    text::draw(c.d2d, &c.fonts.small, c.brush, &src, l.source);

    // Progresso.
    if m.info.duration.as_secs() > 0 {
        let pos = m.info.position_now();
        let frac = (pos.as_secs_f32() / m.info.duration.as_secs_f32()).clamp(0.0, 1.0);
        let h = l.bar.bottom - l.bar.top;
        c.white(0.2);
        c.fill_round(l.bar, h * 0.5);
        c.color(m.accent[0], m.accent[1], m.accent[2], 0.95);
        let w = (l.bar.right - l.bar.left) * frac;
        if w > 0.5 {
            c.fill_round(D2D_RECT_F { right: l.bar.left + w.max(h), ..l.bar }, h * 0.5);
        }
        c.white(0.6);
        text::draw(c.d2d, &c.fonts.small, c.brush, &fmt_time(pos), l.t_left);
        let mut tr = l.t_right;
        tr.left += c.s(6.0);
        text::draw(c.d2d, &c.fonts.small, c.brush, &fmt_time(m.info.duration), tr);
    }

    // Botões.
    let btn = |r: D2D_RECT_F, g: &str, on: bool, big: bool| {
        c.white(if on { 0.95 } else { 0.35 });
        let f = if big { &c.fonts.icon_big } else { &c.fonts.icon };
        text::draw(c.d2d, f, c.brush, g, r);
    };
    btn(l.prev, glyph::PREV, m.info.can_prev, false);
    btn(l.play, if m.info.playing { glyph::PAUSE } else { glyph::PLAY }, true, true);
    btn(l.next, glyph::NEXT, m.info.can_next, false);

    // Letra: linha atual, centralizada, na cor da capa.
    if let Some(line) = m.line {
        c.color(m.accent[0], m.accent[1], m.accent[2], 0.95);
        let t = if line.is_empty() { "♪" } else { line };
        text::draw(c.d2d, &c.fonts.lyric, c.brush, t, l.lyric);
    }
}

/// Desenha o conteúdo do estado atual da ilha.
pub fn content(c: &Ctx, island: &Island, media: Option<&MediaView>, shape: ShapeRect) {
    match (island.kind, media) {
        (Kind::Idle, _) => indicators(c, island, shape),
        (Kind::Compact, Some(m)) => compact(c, island, m, shape),
        (Kind::Compact, None) => indicators(c, island, shape),
        (Kind::Popup, _) => {
            if let Some((p, _)) = &island.popup {
                popup(c, p, shape);
            }
        }
        (Kind::Expanded, Some(m)) if island.has_media => expanded_media(c, m, shape),
        (Kind::Expanded, _) => clock(c, shape),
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
        Popup::Volume { .. } | Popup::Brightness { .. } => {
            let (level, muted, g) = match p {
                Popup::Volume { level, muted } => (level, muted, if *muted { glyph::MUTE } else { glyph::VOLUME }),
                Popup::Brightness { level } => (level, &false, glyph::BRIGHTNESS),
                _ => unreachable!(),
            };
            c.white(0.95);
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
