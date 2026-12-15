//! Desenho do conteúdo da ilha (Direct2D), por cima do vidro.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush};
use windows_numerics::Matrix3x2;

use vitral_media::MediaInfo;

use vitral_glass::ShapeRect;

use crate::activity::TaskKind;
use crate::island::{ActKey, CHIP_W, Island, Kind, MAX_ROWS, Popup, ROW_H};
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
    /// Botão de começar um cronômetro (ao lado dos botões do temporizador).
    pub stopwatch: D2D_RECT_F,
    pub agents_top: f32,
}

pub fn home_layout(shape: ShapeRect, scale: f32, timer_running: bool) -> HomeLayout {
    let s = |v: f32| v * scale;
    let (x, y, w) = (shape.x, shape.y, shape.w);
    let pad = s(18.0);
    let row = y + s(70.0);
    let bw = s(46.0);
    let gap = s(6.0);
    let right = x + w - pad;
    let first = right - 4.0 * bw - 3.0 * gap;
    let presets = std::array::from_fn(|i| rect(first + i as f32 * (bw + gap), row, bw, s(28.0)));
    let cancel = rect(right - s(86.0), row, s(86.0), s(28.0));
    let sw_right = if timer_running { cancel.left } else { first };
    let stopwatch = rect(sw_right - gap - s(40.0), row, s(40.0), s(28.0));
    HomeLayout {
        clock: rect(x + pad, y + s(12.0), s(96.0), s(46.0)),
        date: rect(x + pad + s(100.0), y + s(12.0), w - 2.0 * pad - s(100.0), s(46.0)),
        timer_label: rect(x + pad, row, stopwatch.left - x - pad - gap, s(28.0)),
        presets,
        cancel,
        stopwatch,
        agents_top: row + s(40.0),
    }
}

/// Linhas de atividades na ilha aberta: (atividade, linha, botão de fechar do cronômetro).
pub fn activity_rows(island: &Island, shape: ShapeRect, scale: f32) -> Vec<(ActKey, D2D_RECT_F, Option<D2D_RECT_F>)> {
    let s = |v: f32| v * scale;
    let rows = island.rows();
    let n = rows.len().min(MAX_ROWS);
    let top = shape.y + shape.h - s(n as f32 * ROW_H + 8.0);
    rows.into_iter()
        .take(n)
        .enumerate()
        .map(|(i, k)| {
            let r = rect(shape.x + s(14.0), top + s(i as f32 * ROW_H), shape.w - s(28.0), s(ROW_H - 4.0));
            let close = matches!(k, ActKey::Stopwatch(_)).then(|| rect(r.right - s(30.0), r.top, s(30.0), r.bottom - r.top));
            (k, r, close)
        })
        .collect()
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
    // Com as barrinhas animadas ligadas, a capa pulsa com o som e ganha um brilho na cor dela.
    let r = match m.levels.filter(|_| m.info.playing) {
        Some(l) => {
            let p = ((l[0] + l[1] + l[2]) / 3.0 - 0.18).max(0.0) / 0.82;
            let grow = (r.right - r.left) * 0.06 * p;
            let glow = c.s(2.0) + c.s(3.0) * p;
            c.color(m.accent[0], m.accent[1], m.accent[2], 0.12 + 0.3 * p);
            c.fill_round(rect(r.left - glow, r.top - glow, r.right - r.left + glow * 2.0, r.bottom - r.top + glow * 2.0), radius + glow);
            rect(r.left - grow * 0.5, r.top - grow * 0.5, r.right - r.left + grow, r.bottom - r.top + grow)
        }
        None => r,
    };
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

/// Largura reservada à direita da pílula: ícones pequenos e a etiqueta da segunda atividade.
fn reserved(c: &Ctx, island: &Island) -> f32 {
    let chip = if island.activities().len() > 1 { c.s(CHIP_W) } else { 0.0 };
    island.indicators() as f32 * c.s(22.0) + chip
}

fn compact(c: &Ctx, island: &Island, m: &MediaView, shape: ShapeRect) {
    let cy = shape.y + shape.h * 0.5;
    let a = c.s(24.0);
    draw_art(c, m, rect(shape.x + c.s(6.0), cy - a * 0.5, a, a), a * 0.5);
    let ind_w = reserved(c, island);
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

pub const STOPWATCH_COLOR: (f32, f32, f32) = (0.45, 0.82, 1.0);
const EVENT_COLOR: (f32, f32, f32) = (1.0, 0.56, 0.64);
const DOWNLOAD_COLOR: (f32, f32, f32) = (0.45, 0.88, 0.62);

/// Como desenhar uma atividade (na pílula, na etiqueta ou numa linha da ilha aberta).
struct ActView {
    glyph: &'static str,
    col: (f32, f32, f32),
    label: String,
    /// Texto à direita na linha (porcentagem, tamanho, horário).
    value: String,
    /// Texto curto da etiqueta na pílula.
    short: String,
    /// Fração para o anel/barra; None = sem progresso.
    frac: Option<f32>,
}

fn pct(permille: u16) -> String {
    format!("{}%", ((permille as u32 + 5) / 10).clamp(1, 100))
}

fn act_view(island: &Island, key: ActKey, media: Option<&MediaView>, e: &Extra) -> Option<ActView> {
    use vitral_core::i18n::tr;
    let now = e.now;
    Some(match key {
        ActKey::Media => {
            let m = media?;
            let pos = if m.info.duration.as_secs() > 0 { fmt_time(m.info.position_now()) } else { String::new() };
            let title = if m.info.title.is_empty() { tr("Música").into_owned() } else { m.info.title.clone() };
            ActView { glyph: glyph::MUSIC, col: (m.accent[0], m.accent[1], m.accent[2]), label: title, value: pos.clone(), short: pos, frac: None }
        }
        ActKey::Timer => {
            let (_, total) = island.timer?;
            let left = island.timer_left(now)?;
            let t = fmt_left(left);
            let frac = left.as_secs_f32() / total.as_secs_f32().max(1.0);
            ActView { glyph: glyph::TIMER, col: TIMER_COLOR, label: tr(island.timer_label).into_owned(), value: t.clone(), short: t, frac: Some(frac) }
        }
        ActKey::Stopwatch(id) => {
            let (_, start) = island.stopwatches.iter().find(|(x, _)| *x == id)?;
            let t = fmt_time(now.saturating_duration_since(*start));
            let label = tr(&format!("Cronômetro {}", island.stopwatch_number(id))).into_owned();
            ActView { glyph: glyph::STOPWATCH, col: STOPWATCH_COLOR, label, value: t.clone(), short: t, frac: None }
        }
        ActKey::Call => {
            let (start, app) = island.call.as_ref()?;
            let t = fmt_time(now.saturating_duration_since(*start));
            let label = if app.is_empty() { tr("Chamada").into_owned() } else { format!("{} · {app}", tr("Chamada")) };
            let col = if island.mic_muted { (1.0, 0.42, 0.38) } else { (0.40, 0.86, 0.55) };
            ActView { glyph: glyph::PHONE, col, label, value: t.clone(), short: t, frac: None }
        }
        ActKey::Event => {
            let (title, when) = island.event.as_ref()?;
            ActView { glyph: glyph::CALENDAR, col: EVENT_COLOR, label: title.clone(), value: when.clone(), short: when.clone(), frac: None }
        }
        ActKey::Conv(job) => {
            let conv = island.conversion(job)?;
            let base = tr(conv.label).into_owned();
            let label = if conv.verb { base } else { format!("→ {base}") };
            let (value, frac) = if conv.permille > 0 { (pct(conv.permille), Some(conv.permille as f32 / 1000.0)) } else { (String::new(), None) };
            let short = if value.is_empty() { tr("Convertendo").into_owned() } else { value.clone() };
            ActView { glyph: glyph::CONVERT, col: crate::appearance::accent(), label, value, short, frac }
        }
        ActKey::Task(kind, id) => {
            let t = island.task(kind, id)?;
            let (g, col) = match kind {
                TaskKind::Copy => (glyph::COPY, crate::appearance::accent()),
                TaskKind::Install => (glyph::INSTALL, (0.75, 0.62, 1.0)),
                TaskKind::Download => (glyph::DOWNLOAD, DOWNLOAD_COLOR),
                TaskKind::Phone => (glyph::PHONE, (0.45, 0.85, 0.6)),
            };
            let frac = (t.permille > 0).then(|| t.permille as f32 / 1000.0);
            let (value, short) = match (t.permille > 0, t.detail.is_empty()) {
                (true, true) => (pct(t.permille), pct(t.permille)),
                (true, false) => (format!("{} · {}", pct(t.permille), t.detail), pct(t.permille)),
                (false, _) => (t.detail.clone(), t.detail.split(" · ").next().unwrap_or("").to_string()),
            };
            ActView { glyph: g, col, label: t.label.clone(), value, short, frac }
        }
        ActKey::Agents => {
            use crate::agents::State;
            let busy: Vec<&crate::agents::Session> = e.agents.iter().filter(|a| matches!(a.state, State::Working | State::Waiting)).collect();
            let first = busy.first()?;
            let label = if busy.len() == 1 { first.name.clone() } else { busy.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ") };
            let value = if busy.len() == 1 { first.state.label().to_string() } else { island.agent_summary() };
            ActView { glyph: glyph::ROBOT, col: agent_color(first.state), label, value: value.clone(), short: value, frac: None }
        }
    })
}

/// Pílula de uma atividade sem música: anel (ou ícone) + nome/tempo.
fn compact_activity(c: &Ctx, island: &Island, key: ActKey, e: &Extra, shape: ShapeRect) {
    let Some(v) = act_view(island, key, None, e) else { return };
    let cy = shape.y + shape.h * 0.5;
    let r = c.s(9.0);
    let cx = shape.x + c.s(12.0) + r;
    match v.frac {
        Some(f) => ring(c, cx, cy, r, f, v.col),
        None if matches!(key, ActKey::Conv(_)) => ring(c, cx, cy, r, INDETERMINATE_ARC, v.col),
        None => {
            c.color(v.col.0, v.col.1, v.col.2, 0.95);
            text::draw(c.d2d, &c.fonts.icon, c.brush, v.glyph, rect(cx - r - c.s(2.0), shape.y, 2.0 * r + c.s(4.0), shape.h));
        }
    }
    let tx = cx + r + c.s(10.0);
    let right = shape.x + shape.w - c.s(14.0) - reserved(c, island);
    if right <= tx + c.s(8.0) {
        return;
    }
    // Temporizador e cronômetro: só o tempo, grande. Os outros: nome + valor.
    if matches!(key, ActKey::Timer | ActKey::Stopwatch(_)) {
        c.color(v.col.0, v.col.1, v.col.2, 0.98);
        text::draw(c.d2d, &c.fonts.title, c.brush, &v.value, rect(tx, shape.y, right - tx, shape.h));
        return;
    }
    let vw = if v.value.is_empty() { 0.0 } else { c.s(12.0 + 7.0 * v.short.chars().count() as f32).min((right - tx) * 0.45) };
    c.white(0.95);
    text::draw(c.d2d, &c.fonts.body, c.brush, &v.label, rect(tx, shape.y, right - tx - vw, shape.h));
    if vw > 0.0 {
        c.color(v.col.0, v.col.1, v.col.2, 0.98);
        text::draw(c.d2d, &c.fonts.body_right, c.brush, &v.short, rect(right - vw, shape.y, vw, shape.h));
    }
}

/// Etiqueta da segunda atividade, à direita da pílula ("⬇ 68%", "+2" se houver mais).
fn activity_chip(c: &Ctx, island: &Island, media: Option<&MediaView>, e: &Extra, shape: ShapeRect) {
    let acts = island.activities();
    let Some(&key) = acts.get(1) else { return };
    let Some(v) = act_view(island, key, media, e) else { return };
    let c = &Ctx { alpha: c.alpha * island.appear(key, e.now), ..*c };
    let w = c.s(CHIP_W - 6.0);
    let right = shape.x + shape.w - c.s(10.0) - island.indicators() as f32 * c.s(22.0);
    let r = rect(right - w, shape.y + c.s(5.0), w, shape.h - c.s(10.0));
    c.white(0.09);
    c.fill_round(r, (r.bottom - r.top) * 0.5);
    let ix = r.left + c.s(6.0);
    c.color(v.col.0, v.col.1, v.col.2, 0.95);
    text::draw(c.d2d, &c.fonts.small_icon, c.brush, v.glyph, rect(ix, r.top, c.s(14.0), r.bottom - r.top));
    let more = acts.len().saturating_sub(2);
    let label = match (v.short.is_empty(), more) {
        (true, 0) => String::new(),
        (true, n) => format!("+{n}"),
        (false, 0) => v.short,
        (false, n) => format!("{} +{n}", v.short),
    };
    c.white(0.9);
    let tx = ix + c.s(17.0);
    text::draw(c.d2d, &c.fonts.small, c.brush, &label, rect(tx, r.top, r.right - c.s(4.0) - tx, r.bottom - r.top));
}

/// Linhas de atividades na ilha aberta (download, cópia, cronômetros, compromisso…).
fn activity_list(c: &Ctx, island: &Island, media: Option<&MediaView>, e: &Extra, shape: ShapeRect) {
    for (key, r, close) in activity_rows(island, shape, c.scale) {
        let Some(v) = act_view(island, key, media, e) else { continue };
        let a = island.appear(key, e.now);
        let c = &Ctx { alpha: c.alpha * a, ..*c };
        let dx = (1.0 - a) * c.s(10.0);
        let r = D2D_RECT_F { left: r.left + dx, right: r.right + dx, ..r };
        let close = close.map(|x| D2D_RECT_F { left: x.left + dx, right: x.right + dx, ..x });
        let h = r.bottom - r.top;
        c.white(0.06);
        c.fill_round(r, c.s(10.0));
        c.color(v.col.0, v.col.1, v.col.2, 0.95);
        text::draw(c.d2d, &c.fonts.icon, c.brush, v.glyph, rect(r.left + c.s(8.0), r.top, c.s(20.0), h));
        let mut right = close.map_or(r.right - c.s(10.0), |x| x.left);
        if let Some(x) = close {
            c.white(0.55);
            text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::CLOSE, x);
        }
        let vw = if v.value.is_empty() { 0.0 } else { c.s(14.0 + 7.0 * v.value.chars().count() as f32).min((r.right - r.left) * 0.5) };
        if vw > 0.0 {
            c.color(v.col.0, v.col.1, v.col.2, 0.98);
            text::draw(c.d2d, &c.fonts.body_right, c.brush, &v.value, rect(right - vw, r.top, vw, h));
            right -= vw + c.s(6.0);
        }
        if island.pin == Some(key) {
            c.white(0.7);
            text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::PIN, rect(right - c.s(16.0), r.top, c.s(16.0), h));
            right -= c.s(20.0);
        }
        let tx = r.left + c.s(34.0);
        c.white(0.92);
        text::draw(c.d2d, &c.fonts.body, c.brush, &v.label, rect(tx, r.top, (right - tx).max(0.0), h));
        if let Some(f) = v.frac {
            let bw = r.right - r.left - c.s(20.0);
            let by = r.bottom - c.s(4.0);
            c.white(0.12);
            c.fill_round(rect(r.left + c.s(10.0), by, bw, c.s(2.0)), c.s(1.0));
            c.color(v.col.0, v.col.1, v.col.2, 0.95);
            c.fill_round(rect(r.left + c.s(10.0), by, (bw * f.clamp(0.0, 1.0)).max(c.s(2.0)), c.s(2.0)), c.s(1.0));
        }
    }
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
    let l = home_layout(shape, c.scale, island.timer.is_some());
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
            let label = if island.timer_label == "Temporizador" {
                format!("{} restantes", fmt_left(left))
            } else {
                format!("{} · {}", vitral_core::i18n::tr(island.timer_label), fmt_left(left))
            };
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
    // Novo cronômetro (até 5 ao mesmo tempo).
    if island.stopwatches.len() < crate::island::MAX_STOPWATCHES {
        let r = l.stopwatch;
        let h = r.bottom - r.top;
        c.white(0.10);
        c.fill_round(r, h * 0.5);
        c.color(STOPWATCH_COLOR.0, STOPWATCH_COLOR.1, STOPWATCH_COLOR.2, 0.95);
        text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::STOPWATCH, rect(r.left + c.s(5.0), r.top, c.s(16.0), h));
        c.white(0.88);
        text::draw(c.d2d, &c.fonts.button, c.brush, "+", rect(r.left + c.s(20.0), r.top, c.s(16.0), h));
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
            let top = home_layout(shape, s, island.timer.is_some()).agents_top;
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
        (Kind::Compact, _) => {
            match (island.activities().first().copied(), media) {
                (Some(ActKey::Media), Some(m)) => compact(c, island, m, shape),
                (Some(ActKey::Media), None) | (None, _) => {}
                (Some(k), _) => compact_activity(c, island, k, e, shape),
            }
            activity_chip(c, island, media, e, shape);
            indicators(c, island, shape);
        }
        (Kind::Popup, _) => {
            if let Some((p, _)) = &island.popup {
                popup(c, p, shape);
            }
        }
        (Kind::Expanded, _) if island.agents_panel => agent_panel(c, island, e, shape),
        (Kind::Expanded, Some(m)) if island.has_media => {
            expanded_media(c, m, shape);
            activity_list(c, island, media, e, shape);
        }
        (Kind::Expanded, _) => {
            home(c, island, e, shape);
            activity_list(c, island, media, e, shape);
        }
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
    if island.caps {
        put(glyph::KEYBOARD, (1.0, 0.85, 0.4));
    }
}


/// Botões "Adiar 10 min" e "Feito" do lembrete.
pub fn reminder_buttons(shape: ShapeRect, scale: f32) -> [D2D_RECT_F; 2] {
    let s = |v: f32| v * scale;
    let (bw0, bw1, bh, gap) = (s(96.0), s(64.0), s(28.0), s(6.0));
    let right = shape.x + shape.w - s(16.0);
    let y = shape.y + (shape.h - bh) * 0.5;
    [rect(right - bw1 - gap - bw0, y, bw0, bh), rect(right - bw1, y, bw1, bh)]
}

/// Botões "Converter" e "Organizar" do aviso de imagem baixada.
pub fn offer_buttons(shape: ShapeRect, scale: f32) -> [D2D_RECT_F; 2] {
    let s = |v: f32| v * scale;
    let (bw, bh, gap) = (s(92.0), s(28.0), s(6.0));
    let right = shape.x + shape.w - s(16.0);
    let y = shape.y + (shape.h - bh) * 0.5;
    [rect(right - 2.0 * bw - gap, y, bw, bh), rect(right - bw, y, bw, bh)]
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
        Popup::Reminder { text: msg, .. } => {
            c.color(1.0, 0.78, 0.35, 1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::BELL, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let [snooze, done] = reminder_buttons(shape, c.scale);
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            let tw = snooze.left - tx - c.s(6.0);
            c.white(0.6);
            text::draw(c.d2d, &c.fonts.body, c.brush, "Lembrete", rect(tx, top, tw, line));
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, msg, rect(tx, top + line, tw, line));
            pill_button(c, snooze, "Adiar 10 min");
            pill_button(c, done, "Feito");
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
        Popup::Lock { caps, on } => {
            if *on {
                c.color(1.0, 0.85, 0.4, 1.0);
            } else {
                c.white(0.7);
            }
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::KEYBOARD, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, if *caps { "Caps Lock" } else { "Num Lock" }, rect(tx, y0, right - tx - c.s(110.0), h));
            c.white(0.7);
            text::draw(c.d2d, &c.fonts.title_right, c.brush, if *on { "Ligado" } else { "Desligado" }, rect(right - c.s(110.0), y0, c.s(110.0), h));
        }
        Popup::Drive { letter, label, connected } => {
            if *connected {
                c.color(0.45, 0.88, 0.62, 1.0);
            } else {
                c.white(0.7);
            }
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::USB, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            let name = if label.is_empty() { vitral_core::i18n::tr("Pendrive").into_owned() } else { label.clone() };
            c.white(0.95);
            let bw = c.s(86.0);
            text::draw(c.d2d, &c.fonts.title, c.brush, &format!("{name} ({letter}:)"), rect(tx, y0, right - tx - bw - c.s(6.0), h));
            if *connected {
                pill_button(c, rect(right - bw, y0 + (h - c.s(28.0)) * 0.5, bw, c.s(28.0)), "Abrir");
            } else {
                c.white(0.6);
                text::draw(c.d2d, &c.fonts.body_right, c.brush, "Removido", rect(right - bw, y0, bw, h));
            }
        }
        Popup::Flow { title, text: msg, .. } => {
            c.accent(1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::BOLT, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let right = shape.x + shape.w - pad;
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            let (ly, lh) = if msg.is_empty() { (y0, h) } else { (top, line) };
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, title, rect(tx, ly, right - tx, lh));
            if !msg.is_empty() {
                c.white(0.75);
                text::draw(c.d2d, &c.fonts.body, c.brush, msg, rect(tx, top + line, right - tx, line));
            }
        }
        Popup::Offer { name, .. } => {
            c.color(0.55, 0.78, 1.0, 0.95);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::PICTURE, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let [conv, org] = offer_buttons(shape, c.scale);
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, "Imagem baixada", rect(tx, top, conv.left - tx - c.s(6.0), line));
            c.white(0.7);
            text::draw(c.d2d, &c.fonts.body, c.brush, name, rect(tx, top + line, conv.left - tx - c.s(6.0), line));
            pill_button(c, conv, "Converter");
            pill_button(c, org, "Organizar");
        }
        Popup::LowBattery { name, percent } => {
            let col = (1.0, 0.42, 0.38);
            battery_icon(c, x0, y0 + h * 0.5, *percent as f32 / 100.0, col, false);
            let tx = x0 + c.s(40.0);
            let right = shape.x + shape.w - pad;
            let pw = c.s(52.0);
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, name, rect(tx, top, right - tx - pw, line));
            c.white(0.7);
            text::draw(c.d2d, &c.fonts.body, c.brush, "Bateria fraca", rect(tx, top + line, right - tx - pw, line));
            c.color(col.0, col.1, col.2, 0.95);
            text::draw(c.d2d, &c.fonts.title_right, c.brush, &format!("{percent}%"), rect(right - pw, y0, pw, h));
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
    use crate::island::ConvProgress;

    #[test]
    fn activity_views_show_progress_size_and_names() {
        let mut i = Island::new();
        let now = std::time::Instant::now();
        let e = Extra { now, agents: &[] };
        i.start_conversion(ConvProgress { job: 1, label: "Extrair", verb: true, permille: 0 });
        i.start_conversion(ConvProgress { job: 2, label: "MP4", verb: false, permille: 420 });
        let v = act_view(&i, ActKey::Conv(2), None, &e).unwrap();
        assert_eq!((v.label.as_str(), v.value.as_str(), v.frac), ("→ MP4", "42%", Some(0.42)));
        let v = act_view(&i, ActKey::Conv(1), None, &e).unwrap();
        assert_eq!(v.label, vitral_core::i18n::tr("Extrair"));
        assert!(v.frac.is_none());
        i.tasks = vec![
            crate::activity::Task { kind: TaskKind::Download, id: 7, label: "a.zip".into(), detail: "34 MB · 5.0 MB/s".into(), permille: 0 },
            crate::activity::Task { kind: TaskKind::Copy, id: 8, label: "Copiando arquivos".into(), detail: String::new(), permille: 680 },
        ];
        let v = act_view(&i, ActKey::Task(TaskKind::Download, 7), None, &e).unwrap();
        assert_eq!((v.value.as_str(), v.short.as_str()), ("34 MB · 5.0 MB/s", "34 MB"));
        let v = act_view(&i, ActKey::Task(TaskKind::Copy, 8), None, &e).unwrap();
        assert_eq!((v.value.as_str(), v.short.as_str()), ("68%", "68%"));
        assert!(i.add_stopwatch(now));
        let v = act_view(&i, ActKey::Stopwatch(1), None, &Extra { now: now + std::time::Duration::from_secs(65), agents: &[] }).unwrap();
        assert_eq!(v.value, "1:05");
        assert_eq!(pct(4), "1%");
    }
}
