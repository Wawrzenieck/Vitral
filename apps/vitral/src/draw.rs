//! Desenho do conteúdo da ilha (Direct2D), por cima do vidro.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush};
use windows_numerics::Matrix3x2;

use vitral_media::MediaInfo;

use vitral_glass::ShapeRect;

use crate::island::{ConvProgress, Island, Kind, Popup};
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
    /// Cor do texto e dos ícones: branco no modo escuro, quase preto no claro.
    pub fn white(&self, a: f32) {
        if crate::appearance::light() {
            self.color(0.07, 0.08, 0.10, a);
        } else {
            self.color(1.0, 1.0, 1.0, a);
        }
    }
    /// Cor de destaque do tema.
    pub fn accent(&self, a: f32) {
        let (r, g, b) = crate::appearance::accent();
        self.color(r, g, b, a);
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


/// Música para desenhar.
pub struct MediaView<'a> {
    pub info: &'a MediaInfo,
    pub art: Option<&'a ID2D1Bitmap1>,
    pub art_px: f32,
    pub accent: [f32; 3],
    /// Linha da letra cantada agora (se houver letra sincronizada).
    pub line: Option<&'a str>,
    /// Próxima linha da letra (aparece apagada embaixo, na ilha aberta).
    pub next_line: Option<&'a str>,
    /// Altura das três barrinhas (0..1); None = paradas.
    pub levels: Option<[f32; 3]>,
}

/// Outras coisas para desenhar além da música.
pub struct Extra<'a> {
    pub now: std::time::Instant,
    /// Agentes de IA trabalhando: (nome, há quanto tempo).
    pub agents: &'a [crate::agents::Session],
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
    pub next_lyric: D2D_RECT_F,
    /// Área clicável da barra de progresso (maior que a barra, fácil de acertar).
    pub bar_hit: D2D_RECT_F,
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
        next_lyric: rect(x + pad, cy + b * 0.5 + s(30.0), w - 2.0 * pad, s(20.0)),
        bar_hit: rect(x + pad + time_w, row - s(6.0), w - 2.0 * (pad + time_w), s(26.0)),
    }
}

/// Minutos dos botões do temporizador.
pub const TIMER_PRESETS: [u32; 4] = [5, 15, 25, 45];

/// Posições da ilha aberta sem música: relógio, temporizador e agentes (px).
pub struct HomeLayout {
    pub clock: D2D_RECT_F,
    pub date: D2D_RECT_F,
    pub timer_label: D2D_RECT_F,
    pub presets: [D2D_RECT_F; 4],
    /// Botão de cancelar (só com o temporizador correndo).
    pub cancel: D2D_RECT_F,
    pub agents_top: f32,
}

pub fn home_layout(shape: ShapeRect, scale: f32) -> HomeLayout {
    let s = |v: f32| v * scale;
    let (x, y, w) = (shape.x, shape.y, shape.w);
    let pad = s(18.0);
    let row = y + s(70.0);
    let bw = s(46.0);
    let gap = s(6.0);
    let right = x + w - pad;
    let first = right - 4.0 * bw - 3.0 * gap;
    let presets = std::array::from_fn(|i| rect(first + i as f32 * (bw + gap), row, bw, s(28.0)));
    HomeLayout {
        clock: rect(x + pad, y + s(12.0), s(96.0), s(46.0)),
        date: rect(x + pad + s(100.0), y + s(12.0), w - 2.0 * pad - s(100.0), s(46.0)),
        timer_label: rect(x + pad, row, first - x - pad - gap, s(28.0)),
        presets,
        cancel: rect(right - s(86.0), row, s(86.0), s(28.0)),
        agents_top: row + s(40.0),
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

/// Três barrinhas na cor da capa: dançam com o som (se ligado) ou ficam paradas.
fn level_bars(c: &Ctx, m: &MediaView, right: f32, cy: f32) {
    let bw = c.s(3.0);
    let gap = c.s(2.5);
    let hs = m.levels.unwrap_or([0.55, 1.0, 0.75]);
    let mut x = right - (bw * 3.0 + gap * 2.0);
    c.color(m.accent[0], m.accent[1], m.accent[2], if m.info.playing { 0.95 } else { 0.45 });
    for h in hs {
        let hh = (c.s(14.0) * h.clamp(0.0, 1.0)).max(bw);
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

    // Letra: linha atual na cor da capa; a próxima, apagada, logo abaixo.
    if let Some(line) = m.line {
        c.color(m.accent[0], m.accent[1], m.accent[2], 0.95);
        let t = if line.is_empty() { "♪" } else { line };
        text::draw(c.d2d, &c.fonts.lyric, c.brush, t, l.lyric);
        if let Some(next) = m.next_line.filter(|n| !n.is_empty()) {
            c.white(0.38);
            text::draw(c.d2d, &c.fonts.lyric_next, c.brush, next, l.next_lyric);
        }
    }
}

fn fmt_left(d: std::time::Duration) -> String {
    let t = d.as_secs_f32().ceil() as u64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Anel de progresso (temporizador): fundo apagado + arco na cor `col`.
fn ring(c: &Ctx, cx: f32, cy: f32, r: f32, frac: f32, col: (f32, f32, f32)) {
    use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_F, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN};
    use windows_numerics::Vector2 as D2D_POINT_2F;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_ELLIPSE, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    };
    let sw = c.s(2.5);
    let circle = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r };
    c.white(0.18);
    unsafe { c.d2d.DrawEllipse(&circle, c.brush, sw, None) };
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.001 {
        return;
    }
    c.color(col.0, col.1, col.2, 0.95);
    if frac >= 0.999 {
        unsafe { c.d2d.DrawEllipse(&circle, c.brush, sw, None) };
        return;
    }
    let a = frac * std::f32::consts::TAU;
    let start = D2D_POINT_2F { x: cx, y: cy - r };
    let end = D2D_POINT_2F { x: cx + r * a.sin(), y: cy - r * a.cos() };
    unsafe {
        let Ok(factory) = c.d2d.GetFactory() else { return };
        let Ok(geo) = factory.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT {
            point: end,
            size: D2D_SIZE_F { width: r, height: r },
            rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
            arcSize: if frac > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        c.d2d.DrawGeometry(&geo, c.brush, sw, None);
    }
}

pub const TIMER_COLOR: (f32, f32, f32) = (1.0, 0.62, 0.25);
/// Arco estático usado quando a conversão não fornece porcentagem (sem animação/timer).
const INDETERMINATE_ARC: f32 = 0.28;

/// Rótulo localizado da pílula de conversão em segundo plano.
pub fn conversion_label(conv: ConvProgress, active_count: usize) -> String {
    format_conversion_label(&vitral_core::i18n::tr(conv.label), conv.verb, conv.permille, active_count)
}

fn format_conversion_label(base: &str, verb: bool, permille: u16, active_count: usize) -> String {
    let head = if permille > 0 {
        let pct = ((permille as u32 + 5) / 10).clamp(1, 100);
        format!("{base} {pct}%")
    } else if verb {
        base.to_string()
    } else {
        format!("→ {base}")
    };
    if active_count > 1 {
        format!("{head} +{}", active_count - 1)
    } else {
        head
    }
}

/// Pílula do temporizador (sem música): anel + tempo que falta.
fn compact_timer(c: &Ctx, island: &Island, e: &Extra, shape: ShapeRect) {
    let Some((_, total)) = island.timer else {
        indicators(c, island, shape);
        return;
    };
    let left = island.timer_left(e.now).unwrap_or_default();
    let cy = shape.y + shape.h * 0.5;
    let r = c.s(9.0);
    let cx = shape.x + c.s(12.0) + r;
    ring(c, cx, cy, r, left.as_secs_f32() / total.as_secs_f32().max(1.0), TIMER_COLOR);
    c.color(TIMER_COLOR.0, TIMER_COLOR.1, TIMER_COLOR.2, 0.98);
    let tx = cx + r + c.s(10.0);
    let right = shape.x + shape.w - c.s(14.0) - island.indicators() as f32 * c.s(22.0);
    text::draw(c.d2d, &c.fonts.title, c.brush, &fmt_left(left), rect(tx, shape.y, right - tx, shape.h));
    indicators(c, island, shape);
}

/// Pílula de conversão em segundo plano: anel de progresso (ou estático se indeterminado) + rótulo.
fn compact_conversion(c: &Ctx, island: &Island, shape: ShapeRect) {
    let Some(conv) = island.active_conversion() else {
        indicators(c, island, shape);
        return;
    };
    let cy = shape.y + shape.h * 0.5;
    let r = c.s(9.0);
    let cx = shape.x + c.s(12.0) + r;
    let col = crate::appearance::accent();
    let frac = if conv.permille > 0 { conv.permille as f32 / 1000.0 } else { INDETERMINATE_ARC };
    ring(c, cx, cy, r, frac, col);
    c.white(0.95);
    let tx = cx + r + c.s(10.0);
    let right = shape.x + shape.w - c.s(14.0) - island.indicators() as f32 * c.s(22.0);
    if right > tx + c.s(8.0) {
        let label = conversion_label(conv, island.conversion_count());
        text::draw(c.d2d, &c.fonts.title, c.brush, &label, rect(tx, shape.y, right - tx, shape.h));
    }
    indicators(c, island, shape);
}

/// Botão em forma de pílula com texto.
fn pill_button(c: &Ctx, r: D2D_RECT_F, label: &str) {
    let h = r.bottom - r.top;
    c.white(0.10);
    c.fill_round(r, h * 0.5);
    c.white(0.88);
    text::draw(c.d2d, &c.fonts.button, c.brush, label, r);
}

/// Ilha aberta sem música: relógio, data, temporizador e agentes de IA.
fn home(c: &Ctx, island: &Island, e: &Extra, shape: ShapeRect) {
    let l = home_layout(shape, c.scale);
    let t = crate::sys::local_time();
    c.white(0.96);
    text::draw(c.d2d, &c.fonts.clock, c.brush, &format!("{:02}:{:02}", t.wHour, t.wMinute), l.clock);
    let day = vitral_core::i18n::long_date(t.wDayOfWeek as usize, t.wDay as u32, t.wMonth as u32);
    c.white(0.72);
    text::draw(c.d2d, &c.fonts.body, c.brush, &day, l.date);

    // Linha fina separando o relógio do resto.
    c.white(0.08);
    c.fill_round(rect(shape.x + c.s(18.0), l.timer_label.top - c.s(9.0), shape.w - c.s(36.0), c.s(1.0)), 0.0);

    let th = l.timer_label.bottom - l.timer_label.top;
    match (island.timer, island.timer_left(e.now)) {
        (Some((_, total)), Some(left)) => {
            let cy = l.timer_label.top + th * 0.5;
            let r = c.s(9.0);
            ring(c, l.timer_label.left + r, cy, r, left.as_secs_f32() / total.as_secs_f32().max(1.0), TIMER_COLOR);
            c.color(TIMER_COLOR.0, TIMER_COLOR.1, TIMER_COLOR.2, 0.98);
            let tx = l.timer_label.left + 2.0 * r + c.s(10.0);
            let label = format!("{} restantes", fmt_left(left));
            text::draw(c.d2d, &c.fonts.title, c.brush, &label, rect(tx, l.timer_label.top, l.cancel.left - tx, th));
            pill_button(c, l.cancel, "Cancelar");
        }
        _ => {
            c.white(0.6);
            text::draw(c.d2d, &c.fonts.icon, c.brush, glyph::TIMER, rect(l.timer_label.left, l.timer_label.top, c.s(18.0), th));
            c.white(0.72);
            let tx = l.timer_label.left + c.s(24.0);
            text::draw(c.d2d, &c.fonts.body, c.brush, "Temporizador", rect(tx, l.timer_label.top, l.timer_label.right - tx, th));
            for (r, m) in l.presets.iter().zip(TIMER_PRESETS) {
                pill_button(c, *r, &format!("{m} min"));
            }
        }
    }

    // Agentes de IA trabalhando.
    let mut y = l.agents_top;
    use crate::agents::State;
    for agent in e.agents.iter().filter(|a| matches!(a.state, State::Working | State::Waiting)).take(3) {
        let name = &agent.name;
        let since = e.now.saturating_duration_since(agent.since);
        let left = shape.x + c.s(18.0);
        let w = shape.w - c.s(36.0);
        c.color(0.70, 0.75, 1.0, 0.95);
        text::draw(c.d2d, &c.fonts.icon, c.brush, glyph::ROBOT, rect(left, y, c.s(18.0), c.s(22.0)));
        c.white(0.88);
        let mins = since.as_secs() / 60;
        let when = if mins == 0 { "agora há pouco".to_string() } else { format!("há {mins} min") };
        let state = if agent.state == State::Waiting { "aguardando" } else { "trabalhando" };
        let label = format!("{name} {state} · {when}");
        text::draw(c.d2d, &c.fonts.body, c.brush, &label, rect(left + c.s(26.0), y, w - c.s(26.0), c.s(22.0)));
        y += c.s(24.0);
    }
}

fn agent_color(state: crate::agents::State) -> (f32, f32, f32) {
    use crate::{agents::State, appearance::*};
    match state {
        State::Working => crate::appearance::accent(),
        State::Waiting => ATTENTION,
        State::Error => DANGER,
        State::Done => SUCCESS,
    }
}

/// Alvo do indicador antigo e das sessões mostradas ao abrir a ilha.
pub fn agent_button(island: &Island, shape: ShapeRect, s: f32) -> Option<D2D_RECT_F> {
    if !island.agents_active() || island.agents_panel {
        return None;
    }
    match island.kind {
        Kind::Idle | Kind::Compact => {
            let preceding = island.camera as u32 + (island.mic || island.mic_muted) as u32;
            let right = shape.x + shape.w - (12.0 + preceding as f32 * 22.0) * s;
            Some(rect(right - 22.0 * s, shape.y, 22.0 * s, shape.h))
        }
        Kind::Expanded if !island.has_media => {
            let top = home_layout(shape, s).agents_top;
            Some(rect(shape.x + 18.0 * s, top, shape.w - 36.0 * s, (shape.y + shape.h - top).max(0.0)))
        }
        _ => None,
    }
}

pub fn agent_nav(shape: ShapeRect, s: f32) -> [D2D_RECT_F; 3] {
    [
        rect(shape.x + 14.0 * s, shape.y + 14.0 * s, 32.0 * s, 30.0 * s),
        rect(shape.x + shape.w - 91.0 * s, shape.y + 14.0 * s, 32.0 * s, 30.0 * s),
        rect(shape.x + shape.w - 52.0 * s, shape.y + 14.0 * s, 32.0 * s, 30.0 * s),
    ]
}

fn agent_panel(c: &Ctx, island: &Island, e: &Extra, shape: ShapeRect) {
    let s = |v| c.s(v);
    let [back, prev, next] = agent_nav(shape, c.scale);
    pill_button(c, back, "‹");
    c.white(1.0);
    text::draw(c.d2d, &c.fonts.title, c.brush, "Agentes", rect(back.right + s(10.0), back.top, s(186.0), s(30.0)));
    c.white(0.75);
    text::draw(c.d2d, &c.fonts.body, c.brush, &island.agent_summary(), rect(shape.x + s(18.0), shape.y + s(47.0), shape.w - s(36.0), s(22.0)));
    let pages = e.agents.len().div_ceil(crate::island::AGENT_PAGE);
    if pages > 1 {
        if island.agents_page > 0 { pill_button(c, prev, "‹"); }
        if island.agents_page + 1 < pages { pill_button(c, next, "›"); }
    }
    if e.agents.is_empty() {
        c.white(0.7);
        text::draw(c.d2d, &c.fonts.body, c.brush, "Nenhuma sessão recente", rect(shape.x + s(18.0), shape.y + s(74.0), shape.w - s(36.0), s(24.0)));
    }
    for (i, session) in e.agents.iter().skip(island.agents_page * crate::island::AGENT_PAGE).take(crate::island::AGENT_PAGE).enumerate() {
        let x = shape.x + s(14.0);
        let y = shape.y + s(76.0 + 46.0 * i as f32);
        let w = shape.w - s(28.0);
        c.white(0.065);
        c.fill_round(rect(x, y, w, s(40.0)), s(10.0));
        c.white(0.96);
        text::draw(c.d2d, &c.fonts.title, c.brush, &session.name, rect(x + s(10.0), y + s(2.0), (w - s(162.0)).max(0.0), s(20.0)));
        c.white(0.70);
        let project = if session.project.is_empty() { "Projeto não informado" } else { crate::agents::project_label(&session.project) };
        text::draw(c.d2d, &c.fonts.small, c.brush, project, rect(x + s(10.0), y + s(21.0), (w - s(162.0)).max(0.0), s(16.0)));
        let (r, g, b) = agent_color(session.state);
        c.color(r, g, b, 0.98);
        let duration = e.now.saturating_duration_since(session.since).as_secs();
        let since = if duration >= 3600 { format!("{} h {} min", duration / 3600, duration / 60 % 60) } else if duration >= 60 { format!("{} min", duration / 60) } else { "agora".into() };
        let label = format!("{} · {since}", session.state.label());
        text::draw(c.d2d, &c.fonts.body_right, c.brush, &label, rect(x + w - s(155.0), y, s(145.0), s(40.0)));
    }
}

/// Bateria desenhada (corpo, ponta e nível), com raio quando carregando.
pub fn battery_icon(c: &Ctx, x: f32, cy: f32, frac: f32, col: (f32, f32, f32), charging: bool) {
    let (w, h) = (c.s(26.0), c.s(13.0));
    let body = rect(x, cy - h * 0.5, w, h);
    c.white(0.75);
    unsafe {
        c.d2d.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT { rect: body, radiusX: c.s(3.5), radiusY: c.s(3.5) },
            c.brush,
            c.s(1.3),
            None,
        );
    }
    c.white(0.6);
    c.fill_round(rect(x + w + c.s(1.5), cy - c.s(2.5), c.s(2.0), c.s(5.0)), c.s(1.0));
    let inner = c.s(2.5);
    let fw = (w - 2.0 * inner) * frac.clamp(0.04, 1.0);
    c.color(col.0, col.1, col.2, 0.95);
    c.fill_round(rect(x + inner, cy - h * 0.5 + inner, fw, h - 2.0 * inner), c.s(1.8));
    if charging {
        c.white(0.98);
        text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::BOLT, body);
    }
}

/// Desenha o conteúdo do estado atual da ilha.
pub fn content(c: &Ctx, island: &Island, media: Option<&MediaView>, e: &Extra, shape: ShapeRect) {
    match (island.kind, media) {
        (Kind::Idle, _) => indicators(c, island, shape),
        (Kind::Compact, Some(m)) if island.compact_media() => compact(c, island, m, shape),
        (Kind::Compact, _) if island.timer.is_some() => compact_timer(c, island, e, shape),
        (Kind::Compact, _) if island.conversion_active() => compact_conversion(c, island, shape),
        (Kind::Compact, _) => indicators(c, island, shape),
        (Kind::Popup, _) => {
            if let Some((p, _)) = &island.popup {
                popup(c, p, shape);
            }
        }
        (Kind::Expanded, _) if island.agents_panel => agent_panel(c, island, e, shape),
        (Kind::Expanded, Some(m)) if island.has_media => expanded_media(c, m, shape),
        (Kind::Expanded, _) => home(c, island, e, shape),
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
    if island.mic_muted {
        put(glyph::MIC_OFF, (1.0, 0.42, 0.38));
    } else if island.mic {
        put(glyph::MIC, (1.0, 0.70, 0.30));
    }
    if island.agents_active() {
        put(glyph::ROBOT, (0.70, 0.75, 1.0));
    }
    if island.timer.is_some() && island.has_media {
        put(glyph::TIMER, TIMER_COLOR);
    }
    if let Some(conv) = island.active_conversion().filter(|_| island.compact_media() || island.timer.is_some()) {
        let r = c.s(6.5);
        let frac = if conv.permille > 0 { conv.permille as f32 / 1000.0 } else { INDETERMINATE_ARC };
        ring(c, x - size * 0.5, cy, r, frac, crate::appearance::accent());
    }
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
            let label = if *connected { name.clone() } else { crate::text::trf("{} desconectado", name) };
            let bat_w = if battery.is_some() { c.s(52.0) } else { 0.0 };
            text::draw(c.d2d, &c.fonts.title, c.brush, &label, rect(tx, y0, right - bat_w - tx, h));
            if let Some(b) = battery {
                let col = if *b <= 20 { (1.0, 0.45, 0.4) } else { (0.55, 0.9, 0.6) };
                c.color(col.0, col.1, col.2, 0.95);
                text::draw(c.d2d, &c.fonts.title, c.brush, &format!("{b}%"), rect(right - bat_w, y0, bat_w, h));
            }
        }
        Popup::Battery { percent, charging, low } => {
            let col = if *low { (1.0, 0.42, 0.38) } else if *charging { (0.45, 0.88, 0.55) } else { (0.95, 0.95, 0.95) };
            battery_icon(c, x0, y0 + h * 0.5, *percent as f32 / 100.0, col, *charging);
            let tx = x0 + c.s(40.0);
            let right = shape.x + shape.w - pad;
            let label = if *low { "Bateria fraca" } else if *charging { "Carregando" } else { "Na bateria" };
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, label, rect(tx, y0, right - tx - c.s(52.0), h));
            c.color(col.0, col.1, col.2, 0.95);
            text::draw(c.d2d, &c.fonts.title_right, c.brush, &format!("{percent}%"), rect(right - c.s(52.0), y0, c.s(52.0), h));
        }
        Popup::TimerDone { minutes } => {
            c.color(TIMER_COLOR.0, TIMER_COLOR.1, TIMER_COLOR.2, 1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::TIMER, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, "Tempo esgotado", rect(tx, y0, c.s(122.0), h));
            c.white(0.7);
            let mx = tx + c.s(122.0);
            let label = format!("{minutes} min");
            text::draw(c.d2d, &c.fonts.body, c.brush, &label, rect(mx, y0, shape.x + shape.w - pad - mx, h));
        }
        Popup::Pomodoro { ended, next, minutes } => {
            c.color(TIMER_COLOR.0, TIMER_COLOR.1, TIMER_COLOR.2, 1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::TIMER, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            c.white(0.95);
            let title = if *next == "Foco" { "Hora de focar".to_string() } else { format!("{ended} concluído") };
            let tw = c.s(130.0).min(right - tx);
            text::draw(c.d2d, &c.fonts.title, c.brush, &title, rect(tx, y0, tw, h));
            c.white(0.7);
            let mx = tx + tw;
            if mx < right {
                text::draw(c.d2d, &c.fonts.body, c.brush, &format!("{next} · {minutes} min"), rect(mx, y0, right - mx, h));
            }
        }
        Popup::Mic { muted, name } => {
            if *muted {
                c.color(1.0, 0.42, 0.38, 1.0);
            } else {
                c.color(0.55, 0.9, 0.6, 1.0);
            }
            let g = if *muted { glyph::MIC_OFF } else { glyph::MIC };
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            let tw = c.s(118.0).min(right - tx);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, if *muted { "Microfone mudo" } else { "Microfone ligado" }, rect(tx, y0, tw, h));
            c.white(0.6);
            if tx + tw < right {
                text::draw(c.d2d, &c.fonts.body, c.brush, name, rect(tx + tw, y0, right - tx - tw, h));
            }
        }
        Popup::Reminder { text: msg } => {
            c.color(1.0, 0.78, 0.35, 1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::BELL, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, msg, rect(tx, y0, right - tx, h));
        }
        Popup::Notice { app, title, body } => {
            c.color(0.55, 0.78, 1.0, 0.95);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::BELL, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            // Linha 1: título (e quem mandou, apagado). Linha 2: o texto.
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            let one_line = body.is_empty();
            let (ly, lh) = if one_line { (y0, h) } else { (top, line) };
            let app_w = if app.is_empty() { 0.0 } else { c.s(120.0).min((right - tx) * 0.35) };
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, title, rect(tx, ly, right - tx - app_w, lh));
            if app_w > 0.0 {
                c.white(0.5);
                text::draw(c.d2d, &c.fonts.body, c.brush, app, rect(right - app_w, ly, app_w, lh));
            }
            if !one_line {
                c.white(0.75);
                text::draw(c.d2d, &c.fonts.body, c.brush, body, rect(tx, top + line, right - tx, line));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_label_formats_known_indeterminate_and_multi_job_states() {
        assert_eq!(format_conversion_label("MP4", false, 420, 1), "MP4 42%");
        assert_eq!(format_conversion_label("ZIP", false, 0, 1), "→ ZIP");
        assert_eq!(format_conversion_label("Extract", true, 0, 1), "Extract");
        assert_eq!(format_conversion_label("MP4", false, 420, 3), "MP4 42% +2");
        // Verifica que `conversion_label` passa pela tabela de tradução ativa.
        let translated = vitral_core::i18n::tr("Extrair").into_owned();
        assert_eq!(
            conversion_label(ConvProgress { job: 1, label: "Extrair", verb: true, permille: 0 }, 1),
            translated
        );
    }
}
