//! Desenho do conteúdo da ilha (Direct2D), por cima do vidro.

use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1DeviceContext, ID2D1SolidColorBrush};
use windows_numerics::Matrix3x2;

use vitral_media::MediaInfo;

use vitral_glass::ShapeRect;

use crate::activity::TaskKind;
use crate::island::{ActKey, CHIP_W, Island, Kind, LIST_MAX, LIST_ROW, MAX_ROWS, NOTE_BOX, Popup, ROW_H, TAB_H, Tab};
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
    /// Texto sobre um fundo da cor de destaque: branco, ou quase preto se o destaque for claro
    /// (amarelo, verde-limão...). Não depende do modo claro/escuro.
    pub fn on_accent(&self, a: f32) {
        let (r, g, b) = crate::appearance::accent();
        if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.62 {
            self.color(0.07, 0.08, 0.10, a);
        } else {
            self.color(1.0, 1.0, 1.0, a);
        }
    }
    /// Cor viva (capa, estado) para texto e traços: no modo claro escurece, para dar leitura.
    pub fn vivid(&self, (r, g, b): (f32, f32, f32), a: f32) {
        let k = if crate::appearance::light() { 0.55 } else { 1.0 };
        self.color(r * k, g * k, b * k, a);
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
    /// A capa reduzida a poucos pixels: esticada, vira o fundo colorido da ilha.
    pub ambient: Option<&'a ID2D1Bitmap1>,
    pub accent: [f32; 3],
    /// Linha da letra cantada agora (se houver letra sincronizada).
    pub line: Option<&'a str>,
    /// Próxima linha da letra (aparece apagada embaixo, na ilha aberta).
    pub next_line: Option<&'a str>,
    /// Linha da letra sob o mouse (0 a de cima, 1 a de baixo): clicar leva a música até ela.
    pub lyric_over: Option<usize>,
    /// Altura das três barrinhas (0..1); None = paradas.
    pub levels: Option<[f32; 3]>,
    /// Volume do Windows (nível, mudo).
    pub volume: Option<(f32, bool)>,
    /// Capa anterior (sai devagar quando a música troca) e o fundo dela.
    pub art_prev: Option<&'a ID2D1Bitmap1>,
    pub ambient_prev: Option<&'a ID2D1Bitmap1>,
    /// Quanto já andou a troca de capa (0 começou, 1 terminou).
    pub art_t: f32,
    /// Players abertos: (é o mostrado, está tocando).
    pub players: &'a [(bool, bool)],
    /// Timer para dormir ligado: quanto falta ("28 min", "Fim da faixa").
    pub sleep: Option<String>,
    /// Volume só do player: (nome do app, nível, mudo, a barra está mexendo nele).
    pub app_vol: Option<(&'a str, f32, bool, bool)>,
    /// O som sai num fone (ícone de fone em vez de alto-falante).
    pub headphone: bool,
    /// Fase da onda do progresso (anda lisa com o relógio).
    pub wave_phase: f32,
    /// Posição mostrada no progresso (desliza; None = a do Windows).
    pub shown_pos: Option<std::time::Duration>,
    /// O marcador do progresso está sendo arrastado (fica maior).
    pub scrubbing: bool,
    /// O mini player está aberto.
    pub mini: bool,
}

/// Outras coisas para desenhar além da música.
pub struct Extra<'a> {
    pub now: std::time::Instant,
    /// Agentes de IA trabalhando: (nome, há quanto tempo).
    pub agents: &'a [crate::agents::Session],
    /// Onde o mouse está (para o realce das abas e das linhas).
    pub cursor: Option<(f32, f32)>,
    /// Linhas da aba de lista aberta (avisos, copiados, prateleira, saídas de som).
    pub list: &'a [ListItem],
    /// Volume e brilho para a aba de controles.
    pub volume: Option<(f32, bool)>,
    pub brightness: Option<u32>,
    /// Forma inteira do vidro (no notch, sobe além da tela) e o raio dos cantos, em px:
    /// o fundo colorido segue exatamente o vidro, sem sobrar borda cinza.
    pub glass: (ShapeRect, f32),
    /// Ícones dos apps que avisaram algo: (chave, desenho).
    pub icons: &'a [(String, ID2D1Bitmap1)],
}

/// Uma linha das listas da ilha.
pub struct ListItem {
    pub glyph: &'static str,
    pub title: String,
    pub sub: String,
    /// Marcada (saída de som atual).
    pub on: bool,
    /// Tem um "x" para apagar (links).
    pub close: bool,
}

/// Botão "x" de uma linha da lista.
pub fn list_close(row: &D2D_RECT_F, scale: f32) -> D2D_RECT_F {
    let w = 30.0 * scale;
    rect(row.right - w - 4.0 * scale, row.top, w, row.bottom - row.top)
}

/// Botões da fileira de abas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabBtn {
    Tab(Tab),
    Settings,
}

fn tab_glyph(b: TabBtn) -> &'static str {
    match b {
        TabBtn::Tab(Tab::Music | Tab::Auto) => glyph::MUSIC,
        TabBtn::Tab(Tab::Home) => "\u{E80F}",
        TabBtn::Tab(Tab::Links) => "\u{E774}",
        TabBtn::Tab(Tab::Notes) => "\u{E70B}",
        TabBtn::Tab(Tab::Clips) => "\u{E77F}",
        TabBtn::Tab(Tab::Shelf) => "\u{E8B7}",
        TabBtn::Tab(Tab::Controls) => "\u{E9E9}",
        TabBtn::Tab(Tab::Audio) => glyph::HEADPHONE,
        TabBtn::Settings => glyph::SETTINGS,
    }
}

/// Nome de cada aba (dica ao parar o mouse).
pub fn tab_name(b: TabBtn) -> &'static str {
    match b {
        TabBtn::Tab(Tab::Music | Tab::Auto) => "Música",
        TabBtn::Tab(Tab::Home) => "Início",
        TabBtn::Tab(Tab::Links) => "Links",
        TabBtn::Tab(Tab::Notes) => "Notas",
        TabBtn::Tab(Tab::Clips) => "Copiados",
        TabBtn::Tab(Tab::Shelf) => "Prateleira",
        TabBtn::Tab(Tab::Controls) => "Controles",
        TabBtn::Tab(Tab::Audio) => "Saída de som",
        TabBtn::Settings => "Configurações",
    }
}

/// Posições dos botões da fileira de abas.
pub fn tab_bar(island: &Island, shape: ShapeRect, scale: f32) -> Vec<(TabBtn, D2D_RECT_F)> {
    let s = |v: f32| v * scale;
    let mut tabs = Vec::with_capacity(9);
    if island.has_media {
        tabs.push(TabBtn::Tab(Tab::Music));
    }
    for t in [Tab::Home, Tab::Links, Tab::Notes, Tab::Clips, Tab::Shelf, Tab::Controls, Tab::Audio] {
        tabs.push(TabBtn::Tab(t));
    }
    let (bw, gap, sep) = (s(30.0), s(4.0), s(17.0));
    let n = tabs.len() as f32;
    let total = (n + 1.0) * bw + (n - 1.0) * gap + sep;
    let mut x = shape.x + (shape.w - total) * 0.5;
    let y = shape.y + s(6.0);
    let mut out: Vec<(TabBtn, D2D_RECT_F)> = tabs
        .into_iter()
        .map(|t| {
            let r = rect(x, y, bw, s(26.0));
            x += bw + gap;
            (t, r)
        })
        .collect();
    out.push((TabBtn::Settings, rect(x - gap + sep, y, bw, s(26.0))));
    out
}

/// Aba de notas: caixa de texto (px) e a área da lista embaixo dela.
pub fn notes_layout(body: ShapeRect, scale: f32) -> (D2D_RECT_F, ShapeRect) {
    let s = |v: f32| v * scale;
    let bx = rect(body.x + s(12.0), body.y + s(4.0), body.w - s(24.0), s(NOTE_BOX));
    let top = bx.bottom + s(4.0);
    (bx, ShapeRect { y: top, h: (body.y + body.h - top).max(0.0), ..body })
}

/// Centro (DIP, a partir da esquerda da ilha) do botão da aba mostrada: alvo do tracinho.
pub fn tab_center(island: &Island, shape: ShapeRect, scale: f32) -> Option<f32> {
    let view = island.view();
    tab_bar(island, shape, scale).into_iter().find(|(b, _)| *b == TabBtn::Tab(view)).map(|(_, r)| ((r.left + r.right) * 0.5 - shape.x) / scale)
}

/// Parte da ilha aberta abaixo da fileira de abas.
pub fn body(shape: ShapeRect, scale: f32) -> ShapeRect {
    let t = TAB_H * scale;
    ShapeRect { y: shape.y + t, h: (shape.h - t).max(0.0), ..shape }
}

/// Linhas das listas (dentro de `body`).
pub fn list_rows(body: ShapeRect, scale: f32, n: usize) -> Vec<D2D_RECT_F> {
    let s = |v: f32| v * scale;
    (0..n.min(LIST_MAX)).map(|i| rect(body.x + s(12.0), body.y + s(4.0) + i as f32 * s(LIST_ROW), body.w - s(24.0), s(LIST_ROW - 4.0))).collect()
}

/// Aba de controles: (ícone, barra, área de toque) do volume e do brilho.
pub fn controls_layout(body: ShapeRect, scale: f32) -> [(D2D_RECT_F, D2D_RECT_F, D2D_RECT_F); 2] {
    let s = |v: f32| v * scale;
    std::array::from_fn(|i| {
        let y = body.y + s(16.0) + i as f32 * s(50.0);
        let icon = rect(body.x + s(18.0), y, s(36.0), s(36.0));
        // Barra grossa em pílula (estilo central de controle): enche da esquerda para a direita.
        let bar = rect(body.x + s(66.0), y + s(3.0), body.w - s(66.0 + 70.0), s(30.0));
        let hit = rect(bar.left - s(6.0), y, bar.right - bar.left + s(12.0), s(36.0));
        (icon, bar, hit)
    })
}

fn hovered(e: &Extra, r: &D2D_RECT_F) -> bool {
    e.cursor.is_some_and(|(x, y)| hit(r, x, y))
}

fn draw_tab_bar(c: &Ctx, island: &Island, e: &Extra, shape: ShapeRect, accent: [f32; 3]) {
    let view = island.view();
    let bar = tab_bar(island, shape, c.scale);
    for (b, r) in &bar {
        let on = matches!(b, TabBtn::Tab(t) if *t == view);
        if *b == TabBtn::Settings {
            c.white(0.14);
            c.fill_round(rect(r.left - c.s(9.0), r.top + c.s(5.0), c.s(1.0), (r.bottom - r.top) - c.s(10.0)), 0.0);
        }
        let a = if on { 0.14 } else { crate::hoverfx::mix(r, hovered(e, r), 0.0, 0.07) };
        if a > 0.002 {
            c.white(a);
            c.fill_round(*r, c.s(9.0));
        }
        c.white(if on { 0.98 } else { 0.55 });
        text::draw(c.d2d, &c.fonts.icon, c.brush, tab_glyph(*b), *r);
        if on && island.tab_ind.value <= 0.0 {
            c.color(accent[0], accent[1], accent[2], 0.95);
            let cx = (r.left + r.right) * 0.5;
            c.fill_round(rect(cx - c.s(6.0), r.bottom + c.s(1.5), c.s(12.0), c.s(2.5)), c.s(1.25));
        }
    }
    // Tracinho que desliza até a aba escolhida (alonga um pouco enquanto anda).
    if island.tab_ind.value > 0.0 {
        if let Some((_, r)) = bar.first() {
            let cx = shape.x + island.tab_ind.value * c.scale;
            let stretch = (island.tab_ind.velocity.abs() * 0.02).min(10.0);
            let w = c.s(12.0 + stretch);
            c.color(accent[0], accent[1], accent[2], 0.95);
            c.fill_round(rect(cx - w * 0.5, r.bottom + c.s(1.5), w, c.s(2.5)), c.s(1.25));
        }
    }
}

/// Aba de lista: avisos, copiados, prateleira ou saídas de som.
fn draw_list(c: &Ctx, e: &Extra, body: ShapeRect, empty: &str, accent: [f32; 3]) {
    if e.list.is_empty() {
        c.white(0.45);
        text::draw(c.d2d, &c.fonts.body_center, c.brush, empty, rect(body.x, body.y + c.s(4.0), body.w, c.s(LIST_ROW - 4.0)));
        return;
    }
    for (it, r) in e.list.iter().zip(list_rows(body, c.scale, e.list.len())) {
        let h = r.bottom - r.top;
        c.white(crate::hoverfx::mix(&r, hovered(e, &r), 0.055, 0.11));
        c.fill_round(r, c.s(11.0));
        if it.on {
            c.color(accent[0], accent[1], accent[2], 0.95);
        } else {
            c.white(0.75);
        }
        text::draw(c.d2d, &c.fonts.icon, c.brush, it.glyph, rect(r.left + c.s(6.0), r.top, c.s(26.0), h));
        let tx = r.left + c.s(38.0);
        let right = if it.on || it.close { r.right - c.s(34.0) } else { r.right - c.s(10.0) };
        if it.close && hovered(e, &r) {
            let x = list_close(&r, c.scale);
            c.white(if hovered(e, &x) { 0.95 } else { 0.5 });
            text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::CLOSE, x);
        }
        if it.sub.is_empty() {
            c.white(0.93);
            text::draw(c.d2d, &c.fonts.body, c.brush, &it.title, rect(tx, r.top, right - tx, h));
        } else {
            c.white(0.93);
            text::draw(c.d2d, &c.fonts.body, c.brush, &it.title, rect(tx, r.top + c.s(3.0), right - tx, h * 0.5));
            c.white(0.5);
            text::draw(c.d2d, &c.fonts.small, c.brush, &it.sub, rect(tx, r.top + h * 0.5, right - tx, h * 0.5 - c.s(2.0)));
        }
        if it.on {
            c.color(accent[0], accent[1], accent[2], 0.95);
            text::draw(c.d2d, &c.fonts.icon, c.brush, glyph::CHECK, rect(right, r.top, c.s(24.0), h));
        }
    }
}

/// Aba das saídas de som no estilo central de controle: cada saída é uma pílula com o ícone
/// num círculo; a que está tocando fica clara, com o círculo na cor de destaque.
fn draw_outputs(c: &Ctx, e: &Extra, body: ShapeRect, accent: [f32; 3]) {
    if e.list.is_empty() {
        c.white(0.45);
        text::draw(c.d2d, &c.fonts.body_center, c.brush, "Nenhuma saída de som encontrada", rect(body.x, body.y + c.s(4.0), body.w, c.s(LIST_ROW - 4.0)));
        return;
    }
    for (it, r) in e.list.iter().zip(list_rows(body, c.scale, e.list.len())) {
        let h = r.bottom - r.top;
        let lv = crate::hoverfx::level(&r, hovered(e, &r));
        if it.on {
            c.color(0.96, 0.96, 0.97, 0.9 + 0.08 * lv);
        } else {
            c.white(0.07 + 0.06 * lv);
        }
        c.fill_round(r, h * 0.5);
        // Ícone num círculo.
        let d = h - c.s(10.0);
        let ic = rect(r.left + c.s(5.0), r.top + c.s(5.0), d, d);
        if it.on {
            c.color(accent[0], accent[1], accent[2], 0.95);
        } else {
            c.white(0.12);
        }
        c.fill_round(ic, d * 0.5);
        if it.on { c.color(1.0, 1.0, 1.0, 1.0) } else { c.white(0.9) }
        text::draw(c.d2d, &c.fonts.icon, c.brush, it.glyph, ic);
        let tx = ic.right + c.s(10.0);
        let right = r.right - c.s(if it.on { 34.0 } else { 12.0 });
        let ink = |a: f32| if it.on { c.color(0.08, 0.09, 0.11, a) } else { c.white(a) };
        if it.sub.is_empty() {
            ink(0.95);
            text::draw(c.d2d, &c.fonts.body, c.brush, &it.title, rect(tx, r.top, right - tx, h));
        } else {
            ink(0.95);
            text::draw(c.d2d, &c.fonts.body, c.brush, &it.title, rect(tx, r.top + c.s(3.0), right - tx, h * 0.5));
            ink(0.55);
            text::draw(c.d2d, &c.fonts.small, c.brush, &it.sub, rect(tx, r.top + h * 0.5, right - tx, h * 0.5 - c.s(2.0)));
        }
        if it.on {
            c.color(accent[0] * 0.85, accent[1] * 0.85, accent[2] * 0.85, 1.0);
            text::draw(c.d2d, &c.fonts.icon, c.brush, glyph::CHECK, rect(right, r.top, c.s(24.0), h));
        }
    }
}

/// Barra grossa em pílula (volume e brilho): o trilho apagado e a parte cheia clara, recortada
/// para manter as pontas redondas, como no celular.
fn slider(c: &Ctx, bar: D2D_RECT_F, frac: f32, col: [f32; 3], dim: bool) {
    let h = bar.bottom - bar.top;
    c.white(0.12);
    c.fill_round(bar, h * 0.5);
    let w = (bar.right - bar.left) * frac.clamp(0.0, 1.0);
    if w > 0.5 {
        unsafe {
            c.d2d.PushAxisAlignedClip(&D2D_RECT_F { right: bar.left + w, ..bar }, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        if dim {
            c.white(0.35);
        } else {
            c.color(col[0], col[1], col[2], 0.95);
        }
        c.fill_round(bar, h * 0.5);
        unsafe {
            c.d2d.PopAxisAlignedClip();
        }
    }
    // Tracinho de pega na ponta da parte cheia.
    if !dim && w > h * 0.6 {
        let kx = (bar.left + w - h * 0.32).max(bar.left + h * 0.3);
        c.color(1.0, 1.0, 1.0, 0.75);
        c.fill_round(rect(kx - c.s(1.5), bar.top + h * 0.3, c.s(3.0), h * 0.4), c.s(1.5));
    }
}

/// Botão redondo do volume/brilho: aceso (claro com o ícone colorido) ou apagado.
fn round_icon(c: &Ctx, e: &Extra, r: D2D_RECT_F, on: bool, g: &str, col: [f32; 3]) {
    let d = r.right - r.left;
    let lv = crate::hoverfx::level(&r, hovered(e, &r));
    if on {
        c.color(0.96, 0.96, 0.97, 0.9 + 0.1 * lv);
    } else {
        c.white(0.10 + 0.08 * lv);
    }
    c.fill_round(r, d * 0.5);
    if on {
        c.color(col[0] * 0.8, col[1] * 0.8, col[2] * 0.8, 1.0);
    } else {
        c.white(0.9);
    }
    text::draw(c.d2d, &c.fonts.icon, c.brush, g, r);
}

fn draw_controls(c: &Ctx, e: &Extra, body: ShapeRect, accent: [f32; 3]) {
    let [(vi, vb, _), (bi, bb, _)] = controls_layout(body, c.scale);
    let pct_r = |b: D2D_RECT_F| rect(b.right + c.s(10.0), b.top + c.s(2.0), c.s(50.0), b.bottom - b.top - c.s(4.0));
    // Volume
    let (v, mute) = e.volume.unwrap_or((0.0, false));
    let g = if mute { glyph::MUTE } else if v < 0.01 { glyph::VOL0 } else if v < 0.34 { glyph::VOL1 } else if v < 0.67 { glyph::VOL2 } else { glyph::VOL3 };
    round_icon(c, e, vi, !mute && e.volume.is_some(), g, accent);
    slider(c, vb, v, accent, mute || e.volume.is_none());
    c.white(0.85);
    let vt = if e.volume.is_none() { "—".into() } else if mute { vitral_core::i18n::tr("Mudo").into_owned() } else { format!("{}%", (v * 100.0).round()) };
    text::draw(c.d2d, &c.fonts.body_right, c.brush, &vt, pct_r(vb));
    // Brilho
    let b = e.brightness.map(|b| b.min(100) as f32 / 100.0);
    let sun = [1.0, 0.82, 0.35];
    round_icon(c, e, bi, b.is_some(), glyph::BRIGHTNESS, sun);
    slider(c, bb, b.unwrap_or(0.0), sun, b.is_none());
    c.white(0.85);
    text::draw(c.d2d, &c.fonts.body_right, c.brush, &b.map_or("—".into(), |b| format!("{}%", (b * 100.0).round())), pct_r(bb));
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
    /// Volume: ícone (mudo), barra e área de toque.
    pub vol_icon: D2D_RECT_F,
    pub vol_bar: D2D_RECT_F,
    pub vol_hit: D2D_RECT_F,
    /// Etiqueta que troca o volume entre o PC todo e só o player.
    pub vol_app: D2D_RECT_F,
    /// Fileira de baixo: aleatório, repetir, -10 s, velocidade, +10 s, dormir, saída, mini player.
    pub shuffle: D2D_RECT_F,
    pub repeat: D2D_RECT_F,
    pub back10: D2D_RECT_F,
    pub rate: D2D_RECT_F,
    pub fwd10: D2D_RECT_F,
    pub sleep: D2D_RECT_F,
    pub output: D2D_RECT_F,
    pub mini: D2D_RECT_F,
    /// Onde começam os pontinhos dos players (um a cada `DOT_STEP`).
    pub dots_x: f32,
    pub dots_cy: f32,
}

/// Distância entre os pontinhos dos players (px lógicos).
pub const DOT_STEP: f32 = 14.0;

impl MediaLayout {
    /// Área de toque do pontinho `i` dos players.
    pub fn dot(&self, i: usize, scale: f32) -> D2D_RECT_F {
        let st = DOT_STEP * scale;
        rect(self.dots_x + i as f32 * st, self.dots_cy - st * 0.6, st, st * 1.2)
    }
}

/// Player: capa à esquerda, nome no meio, botões à direita; embaixo o progresso ondulado,
/// os tempos nas pontas e o volume no meio. `shape` é a parte abaixo das abas.
pub fn media_layout(shape: ShapeRect, scale: f32) -> MediaLayout {
    let s = |v: f32| v * scale;
    let (x, y, w) = (shape.x, shape.y, shape.w);
    let pad = s(20.0);
    let art = rect(x + pad, y + s(6.0), s(76.0), s(76.0));
    let acy = (art.top + art.bottom) * 0.5;
    let b = s(34.0);
    let gap = s(4.0);
    let next = rect(x + w - pad - b, acy - b * 0.5, b, b);
    let play = rect(next.left - gap - b * 1.15, acy - b * 0.575, b * 1.15, b * 1.15);
    let prev = rect(play.left - gap - b, acy - b * 0.5, b, b);
    let tx = art.right + s(14.0);
    let tw = (prev.left - s(10.0) - tx).max(s(40.0));
    let row = art.bottom + s(16.0);
    let bar = rect(x + pad, row, w - 2.0 * pad, s(4.0));
    let row2 = row + s(14.0);
    let cx = x + w * 0.5;
    let vol_icon = rect(cx - s(78.0), row2 - s(2.0), s(20.0), s(20.0));
    let vol_bar = rect(cx - s(52.0), row2 + s(7.0), s(124.0), s(4.0));
    // Fileira de controles embaixo dos tempos.
    let crow = row2 + s(24.0);
    let cb = s(28.0);
    let shuffle = rect(x + pad - s(5.0), crow, cb, cb);
    let repeat = rect(shuffle.right + s(2.0), crow, cb, cb);
    let rate = rect(cx - s(24.0), crow + s(3.0), s(48.0), s(22.0));
    let back10 = rect(rate.left - s(6.0) - cb, crow, cb, cb);
    let fwd10 = rect(rate.right + s(6.0), crow, cb, cb);
    let mini = rect(x + w - pad - cb + s(5.0), crow, cb, cb);
    let output = rect(mini.left - s(2.0) - cb, crow, cb, cb);
    let sleep = rect(output.left - s(2.0) - cb, crow, cb, cb);
    MediaLayout {
        art,
        title: rect(tx, acy - s(30.0), tw, s(22.0)),
        artist: rect(tx, acy - s(8.0), tw, s(18.0)),
        source: rect(tx, acy + s(12.0), tw, s(18.0)),
        t_left: rect(x + pad, row2, s(60.0), s(16.0)),
        bar,
        t_right: rect(x + w - pad - s(60.0), row2, s(60.0), s(16.0)),
        prev,
        play,
        next,
        lyric: rect(x + pad, crow + s(34.0), w - 2.0 * pad, s(24.0)),
        next_lyric: rect(x + pad, crow + s(58.0), w - 2.0 * pad, s(20.0)),
        bar_hit: rect(x + pad - s(4.0), row - s(9.0), w - 2.0 * pad + s(8.0), s(22.0)),
        vol_icon,
        vol_bar,
        vol_hit: rect(vol_bar.left - s(6.0), row2 - s(4.0), vol_bar.right - vol_bar.left + s(12.0), s(24.0)),
        vol_app: rect(vol_bar.right + s(10.0), row2 - s(1.0), s(62.0), s(18.0)),
        shuffle,
        repeat,
        back10,
        rate,
        fwd10,
        sleep,
        output,
        mini,
        dots_x: repeat.right + s(8.0),
        dots_cy: crow + cb * 0.5,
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

pub fn fmt_time(d: std::time::Duration) -> String {
    let t = d.as_secs();
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Fundo imersivo: as cores da capa espalhadas pela ilha, andando devagar enquanto toca.
fn ambient(c: &Ctx, m: &MediaView, area: D2D_RECT_F, radius: f32, strength: f32) {
    // Um pouco maior que o vidro: a borda da janela corta, e não sobra fio cinza no contorno.
    let grow = c.s(1.5);
    let area = D2D_RECT_F { left: area.left - grow, top: area.top - grow, right: area.right + grow, bottom: area.bottom + grow };
    let radius = radius + grow;
    let fade = ease_out(m.art_t);
    let Some(bmp) = m.ambient else {
        // Sem capa: um véu suave na cor de destaque.
        if crate::appearance::light() {
            c.color(0.72 + m.accent[0] * 0.28, 0.72 + m.accent[1] * 0.28, 0.72 + m.accent[2] * 0.28, 0.6 * strength);
        } else {
            c.color(m.accent[0] * 0.3, m.accent[1] * 0.3, m.accent[2] * 0.3, 0.5 * strength);
        }
        c.fill_round(area, radius);
        if let Some(prev) = m.ambient_prev.filter(|_| fade < 1.0) {
            ambient_layer(c, m, prev, area, radius, strength * (1.0 - fade));
        }
        return;
    };
    // Troca de música: o fundo novo aparece por cima do antigo.
    if let Some(prev) = m.ambient_prev.filter(|_| fade < 1.0) {
        ambient_layer(c, m, prev, area, radius, strength * (1.0 - fade));
    }
    ambient_layer(c, m, bmp, area, radius, if m.ambient_prev.is_some() { strength * fade } else { strength });
    // Véu por cima, escuro no modo escuro e claro no claro (onde o texto é escuro): o texto
    // continua legível com qualquer capa.
    if crate::appearance::light() {
        c.color(1.0, 1.0, 1.0, 0.64 * strength);
    } else {
        c.color(0.0, 0.0, 0.0, 0.30 * strength);
    }
    c.fill_round(area, radius);
}

/// Curva de saída suave (rápida no começo, devagar no fim).
pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Uma camada do fundo imersivo (a capa reduzida, esticada e andando devagar).
fn ambient_layer(c: &Ctx, m: &MediaView, bmp: &ID2D1Bitmap1, area: D2D_RECT_F, radius: f32, strength: f32) {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    // Fase lenta tirada da posição da música (anda só tocando, sem relógio extra).
    let t = if crate::appearance::reduced_motion() { 0.0 } else { m.info.position_now().as_secs_f32() * 0.12 };
    let zoom = 1.35 + 0.08 * (t * 0.7).sin();
    let (dx, dy) = (w * 0.10 * t.sin(), h * 0.12 * (t * 0.8).cos());
    unsafe {
        if let Ok(brush) = c.d2d.CreateBitmapBrush(bmp, None, None) {
            let px = 12.0f32;
            let (kx, ky) = (w * zoom / px, h * zoom / px);
            let ox = area.left - (w * zoom - w) * 0.5 + dx;
            let oy = area.top - (h * zoom - h) * 0.5 + dy;
            brush.SetTransform(&Matrix3x2 { m11: kx, m12: 0.0, m21: 0.0, m22: ky, m31: ox, m32: oy });
            brush.SetOpacity(c.alpha * 0.92 * strength);
            c.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: area, radiusX: radius, radiusY: radius }, &brush);
        }
    }
}

/// Cor e nome curto do serviço de música (pelo nome do app ou do site).
fn service(m: &MediaView) -> Option<((f32, f32, f32), &'static str)> {
    let k = format!("{} {}", m.info.source, m.info.app_id).to_lowercase();
    if k.contains("spotify") {
        Some(((0.12, 0.84, 0.38), "Spotify"))
    } else if k.contains("deezer") {
        Some(((0.64, 0.40, 1.0), "Deezer"))
    } else if k.contains("youtube music") || k.contains("music.youtube") || k.contains("ytmusic") {
        Some(((1.0, 0.18, 0.22), "YouTube Music"))
    } else if k.contains("youtube") {
        Some(((1.0, 0.18, 0.18), "YouTube"))
    } else if k.contains("apple music") || k.contains("applemusic") {
        Some(((0.98, 0.26, 0.40), "Apple Music"))
    } else if k.contains("tidal") {
        Some(((0.85, 0.90, 1.0), "Tidal"))
    } else if k.contains("soundcloud") {
        Some(((1.0, 0.45, 0.10), "SoundCloud"))
    } else {
        None
    }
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
    // Troca de música: a capa antiga cresce um pouco e some; a nova entra girando de leve.
    let t = ease_out(m.art_t);
    let changing = t < 1.0 && !crate::appearance::reduced_motion();
    if let Some(prev) = m.art_prev.filter(|_| changing) {
        let px = unsafe { prev.GetPixelSize() }.width as f32;
        art_layer(c, prev, px, r, radius, 1.0 - t, 1.0 + 0.06 * t, 0.0);
    }
    let (op, sc, rot) = if changing { (t, 0.90 + 0.10 * t, -7.0 * (1.0 - t)) } else { (1.0, 1.0, 0.0) };
    if let Some(bmp) = m.art {
        art_layer(c, bmp, m.art_px, r, radius, op, sc, rot);
        return;
    }
    with_spin(c, r, sc, rot, || {
        c.color(m.accent[0] * 0.35, m.accent[1] * 0.35, m.accent[2] * 0.4, 0.9 * op);
        c.fill_round(r, radius);
        // Sem capa: nota musical no meio.
        c.white(0.7 * op);
        let f = if r.right - r.left > c.s(40.0) { &c.fonts.icon_big } else { &c.fonts.icon };
        text::draw(c.d2d, f, c.brush, glyph::MUSIC, r);
    });
}

/// Desenha `f` com o conteúdo de `r` em escala `sc` e girado `rot` graus em volta do centro.
pub(crate) fn with_spin(c: &Ctx, r: D2D_RECT_F, sc: f32, rot: f32, f: impl FnOnce()) {
    if (sc - 1.0).abs() < 0.001 && rot.abs() < 0.01 {
        f();
        return;
    }
    let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
    unsafe {
        let mut old = Matrix3x2::default();
        c.d2d.GetTransform(&mut old);
        let m = Matrix3x2::translation(-cx, -cy) * Matrix3x2::rotation(rot) * Matrix3x2 { m11: sc, m12: 0.0, m21: 0.0, m22: sc, m31: 0.0, m32: 0.0 } * Matrix3x2::translation(cx, cy) * old;
        c.d2d.SetTransform(&m);
        f();
        c.d2d.SetTransform(&old);
    }
}

/// Uma capa (bitmap) num retângulo arredondado, com opacidade, escala e giro.
fn art_layer(c: &Ctx, bmp: &ID2D1Bitmap1, px: f32, r: D2D_RECT_F, radius: f32, op: f32, sc: f32, rot: f32) {
    if op <= 0.001 {
        return;
    }
    with_spin(c, r, sc, rot, || unsafe {
        if let Ok(brush) = c.d2d.CreateBitmapBrush(bmp, None, None) {
            let k = (r.right - r.left) / px.max(1.0);
            brush.SetTransform(&Matrix3x2 { m11: k, m12: 0.0, m21: 0.0, m22: k, m31: r.left, m32: r.top });
            brush.SetOpacity(c.alpha * op);
            c.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, &brush);
        }
    });
}

/// Três barrinhas na cor da capa: dançam com o som (se ligado) ou ficam paradas.
fn level_bars(c: &Ctx, m: &MediaView, right: f32, cy: f32) {
    let bw = c.s(3.0);
    let gap = c.s(2.5);
    let hs = m.levels.unwrap_or([0.55, 1.0, 0.75]);
    let mut x = right - (bw * 3.0 + gap * 2.0);
    c.vivid((m.accent[0], m.accent[1], m.accent[2]), if m.info.playing { 0.95 } else { 0.45 });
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

fn compact(c: &Ctx, island: &Island, m: &MediaView, e: &Extra, shape: ShapeRect) {
    if m.info.playing {
        let (g, r) = e.glass;
        ambient(c, m, rect(g.x, g.y, g.w, g.h), r, 0.85);
    }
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

/// Linha ondulada (parte tocada do progresso): anda com a música, fica reta pausada.
fn wave(c: &Ctx, x0: f32, x1: f32, cy: f32, phase: f32, amp: f32, width: f32) {
    use windows::Win32::Graphics::Direct2D::Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN};
    use windows::Win32::Graphics::Direct2D::{D2D1_CAP_STYLE_ROUND, D2D1_STROKE_STYLE_PROPERTIES1, ID2D1Factory1};
    use windows_core::Interface;
    use windows_numerics::Vector2;
    if x1 - x0 < 1.0 {
        return;
    }
    unsafe {
        let Ok(factory) = c.d2d.GetFactory() else { return };
        let Ok(geo) = factory.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        let len = c.s(20.0);
        let y = |x: f32| cy + amp * ((x - x0) / len * std::f32::consts::TAU - phase).sin();
        sink.BeginFigure(Vector2 { x: x0, y: y(x0) }, D2D1_FIGURE_BEGIN_HOLLOW);
        let step = c.s(2.0).max(1.0);
        let mut x = x0 + step;
        while x < x1 {
            sink.AddLine(Vector2 { x, y: y(x) });
            x += step;
        }
        sink.AddLine(Vector2 { x: x1, y: y(x1) });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sink.Close();
        let style = factory.cast::<ID2D1Factory1>().ok().and_then(|f1| {
            f1.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok()
        });
        let style: Option<windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle> = style.and_then(|s| s.cast().ok());
        c.d2d.DrawGeometry(&geo, c.brush, width, style.as_ref());
    }
}

fn expanded_media(c: &Ctx, m: &MediaView, shape: ShapeRect) {
    let l = media_layout(shape, c.scale);
    // Sombra macia sob a capa: ela parece flutuar sobre o vidro.
    let sh = c.s(5.0);
    c.color(0.0, 0.0, 0.0, 0.30);
    c.fill_round(rect(l.art.left - sh * 0.3, l.art.top + sh * 0.7, l.art.right - l.art.left + sh * 0.6, l.art.bottom - l.art.top + sh * 0.5), c.s(17.0));
    draw_art(c, m, l.art, c.s(16.0));
    // Selo do app no canto da capa (cor do serviço: Spotify, Deezer, YouTube...).
    let svc = service(m);
    let col = svc.map_or((m.accent[0], m.accent[1], m.accent[2]), |(col, _)| col);
    let bs = c.s(24.0);
    let badge = rect(l.art.right - bs * 0.62, l.art.bottom - bs * 0.62, bs, bs);
    c.color(0.04, 0.05, 0.06, 0.92);
    c.fill_round(rect(badge.left - c.s(2.5), badge.top - c.s(2.5), bs + c.s(5.0), bs + c.s(5.0)), c.s(9.5));
    c.color(col.0 * 0.85, col.1 * 0.85, col.2 * 0.85, 1.0);
    c.fill_round(badge, c.s(7.5));
    c.color(0.04, 0.05, 0.06, 0.92);
    text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::MUSIC, badge);

    c.white(0.98);
    let title = if m.info.title.is_empty() { "Sem título" } else { &m.info.title };
    text::draw(c.d2d, &c.fonts.title, c.brush, title, l.title);
    c.white(0.72);
    text::draw(c.d2d, &c.fonts.body, c.brush, &m.info.artist, l.artist);
    let name = svc.map_or(m.info.source.clone(), |(_, n)| n.to_string());
    let src = if m.info.album.is_empty() { name } else { format!("{name} · {}", m.info.album) };
    c.vivid(col, 0.85);
    text::draw(c.d2d, &c.fonts.small, c.brush, &src, l.source);

    // Botões: anterior · tocar/pausar (círculo claro) · próximo, em fila à direita.
    let btn = |r: D2D_RECT_F, g: &str, on: bool| {
        c.white(if on { 0.92 } else { 0.28 });
        text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, r);
    };
    btn(l.prev, glyph::PREV, m.info.can_prev);
    btn(l.next, glyph::NEXT, m.info.can_next);
    let d = l.play.right - l.play.left;
    c.white(0.96);
    c.fill_round(l.play, d * 0.5);
    // Símbolo na cor oposta à do círculo (no tema claro o círculo fica escuro).
    if crate::appearance::light() { c.color(1.0, 1.0, 1.0, 0.97) } else { c.color(0.05, 0.05, 0.07, 0.95) }
    text::draw(c.d2d, &c.fonts.icon_big, c.brush, if m.info.playing { glyph::PAUSE } else { glyph::PLAY }, l.play);

    // Progresso ondulado: a parte tocada ondula na cor da capa; o resto é uma linha fina.
    let cy = (l.bar.top + l.bar.bottom) * 0.5;
    let known = m.info.duration.as_secs() > 0;
    let pos = m.shown_pos.unwrap_or_else(|| m.info.position_now());
    let frac = if known { (pos.as_secs_f32() / m.info.duration.as_secs_f32()).clamp(0.0, 1.0) } else { 0.0 };
    let kx = l.bar.left + (l.bar.right - l.bar.left) * frac;
    c.white(0.16);
    c.fill_round(rect(kx, cy - c.s(1.5), (l.bar.right - kx).max(0.0), c.s(3.0)), c.s(1.5));
    if known {
        let calm = crate::appearance::reduced_motion() || !m.info.playing;
        c.vivid((m.accent[0], m.accent[1], m.accent[2]), 0.95);
        let calm = calm || m.scrubbing;
        wave(c, l.bar.left, kx - c.s(3.0), cy, m.wave_phase, if calm { 0.0 } else { c.s(2.6) }, c.s(3.0));
        // Bolinha na posição atual (maior enquanto é arrastada), com uma sombra leve.
        let kr = c.s(if m.scrubbing { 8.5 } else { 6.5 });
        c.color(0.0, 0.0, 0.0, 0.25);
        c.fill_round(rect(kx - kr - c.s(1.0), cy - kr - c.s(0.2), 2.0 * kr + c.s(2.0), 2.0 * kr + c.s(2.0)), kr + c.s(1.0));
        c.white(0.98);
        c.fill_round(rect(kx - kr, cy - kr, 2.0 * kr, 2.0 * kr), kr);
        c.white(0.62);
        text::draw(c.d2d, &c.fonts.body, c.brush, &fmt_time(pos), l.t_left);
        text::draw(c.d2d, &c.fonts.body_right, c.brush, &format!("-{}", fmt_time(m.info.duration.saturating_sub(pos))), l.t_right);
    }

    // Volume no meio, embaixo do progresso: do PC todo ou só do player (etiqueta ao lado troca).
    let vol_now = match m.app_vol {
        Some((_, lv, mt, true)) => Some((lv, mt)),
        _ => m.volume,
    };
    if let Some((name, _, _, on)) = m.app_vol {
        let r = l.vol_app;
        let h = r.bottom - r.top;
        if on { c.color(m.accent[0], m.accent[1], m.accent[2], 0.30) } else { c.white(0.10) };
        c.fill_round(r, h * 0.5);
        c.white(if on { 0.95 } else { 0.6 });
        let label = if on { name.to_string() } else { vitral_core::i18n::tr("Tudo").into_owned() };
        text::draw(c.d2d, &c.fonts.small_center, c.brush, &label, r);
    }
    if let Some((v, mute)) = vol_now {
        c.white(0.75);
        let g = if mute { glyph::MUTE } else if v < 0.01 { glyph::VOL0 } else if v < 0.34 { glyph::VOL1 } else if v < 0.67 { glyph::VOL2 } else { glyph::VOL3 };
        text::draw(c.d2d, &c.fonts.icon, c.brush, g, l.vol_icon);
        let h = l.vol_bar.bottom - l.vol_bar.top;
        c.white(0.16);
        c.fill_round(l.vol_bar, h * 0.5);
        c.white(if mute { 0.35 } else { 0.92 });
        let w = (l.vol_bar.right - l.vol_bar.left) * v.clamp(0.0, 1.0);
        c.fill_round(D2D_RECT_F { right: l.vol_bar.left + w.max(h), ..l.vol_bar }, h * 0.5);
    }

    media_controls(c, m, &l);

    // Letra: linha atual na cor da capa; a próxima, apagada, logo abaixo.
    if let Some(line) = m.line {
        c.color(m.accent[0], m.accent[1], m.accent[2], 0.95);
        let t = if line.is_empty() { "♪" } else { line };
        // Sob o mouse a linha ganha um fundo claro: dá para clicar.
        for (i, r) in [l.lyric, l.next_lyric].iter().enumerate() {
            let hv = crate::hoverfx::level(r, m.lyric_over == Some(i));
            if hv > 0.002 {
                c.white(0.10 * hv);
                c.fill_round(*r, c.s(9.0));
            }
        }
        c.color(m.accent[0], m.accent[1], m.accent[2], 0.95);
        text::draw(c.d2d, &c.fonts.lyric, c.brush, t, l.lyric);
        if let Some(next) = m.next_line.map(|n| if n.is_empty() { "♪" } else { n }) {
            c.white(0.38 + 0.4 * crate::hoverfx::peek(&l.next_lyric));
            text::draw(c.d2d, &c.fonts.lyric_next, c.brush, next, l.next_lyric);
        }
    }
}

/// Fileira de baixo do player: aleatório, repetir, players, -10 s, velocidade, +10 s,
/// timer para dormir, saída de som e mini player.
fn media_controls(c: &Ctx, m: &MediaView, l: &MediaLayout) {
    let acc = (m.accent[0], m.accent[1], m.accent[2]);
    // Botão redondinho: aceso (cor da capa), normal ou apagado (o player não deixa).
    let btn = |r: D2D_RECT_F, g: &str, state: Option<bool>| {
        let d = r.right - r.left;
        if state == Some(true) {
            c.color(acc.0, acc.1, acc.2, 0.24);
            c.fill_round(r, d * 0.5);
            c.color(acc.0, acc.1, acc.2, 1.0);
        } else {
            c.white(if state.is_some() { 0.78 } else { 0.24 });
        }
        text::draw(c.d2d, &c.fonts.icon, c.brush, g, r);
    };
    btn(l.shuffle, "\u{E8B1}", m.info.shuffle);
    let rep = m.info.repeat;
    btn(l.repeat, if rep == Some(1) { "\u{E8ED}" } else { "\u{E8EE}" }, rep.map(|r| r > 0));
    // Players abertos: um pontinho cada; o mostrado na cor da capa.
    if m.players.len() > 1 {
        for (i, (cur, playing)) in m.players.iter().enumerate().take(6) {
            let r = l.dot(i, c.scale);
            let (cx, cy) = ((r.left + r.right) * 0.5, l.dots_cy);
            let d = if *cur { c.s(7.0) } else if *playing { c.s(6.0) } else { c.s(5.0) };
            if *cur { c.color(acc.0, acc.1, acc.2, 1.0) } else { c.white(if *playing { 0.7 } else { 0.35 }) };
            c.fill_round(rect(cx - d * 0.5, cy - d * 0.5, d, d), d * 0.5);
        }
    }
    let seek = m.info.can_seek && m.info.duration.as_secs() > 0;
    c.white(if seek { 0.82 } else { 0.24 });
    skip_icon(c, l.back10, false);
    skip_icon(c, l.fwd10, true);
    // Velocidade: 1×, 1.25×...
    let h = l.rate.bottom - l.rate.top;
    let fast = m.info.rate.is_some_and(|r| (r - 1.0).abs() > 0.01);
    if fast { c.color(acc.0, acc.1, acc.2, 0.26) } else { c.white(0.09) };
    c.fill_round(l.rate, h * 0.5);
    c.white(if m.info.rate.is_some() { 0.9 } else { 0.3 });
    let rate = m.info.rate.unwrap_or(1.0);
    let txt = if (rate - rate.round()).abs() < 0.01 { format!("{}×", rate.round()) } else { format!("{}×", (rate * 100.0).round() / 100.0) };
    text::draw(c.d2d, &c.fonts.small_center, c.brush, &txt, l.rate);
    // Timer para dormir: lua acesa e quanto falta ao lado.
    btn(l.sleep, "\u{E708}", Some(m.sleep.is_some()));
    if let Some(left) = &m.sleep {
        c.color(acc.0, acc.1, acc.2, 0.95);
        let lab = rect(l.sleep.left - c.s(70.0), l.sleep.top, c.s(66.0), l.sleep.bottom - l.sleep.top);
        text::draw(c.d2d, &c.fonts.small_right, c.brush, left, lab);
    }
    btn(l.output, if m.headphone { glyph::HEADPHONE } else { glyph::VOLUME }, Some(false));
    btn(l.mini, "\u{E8A7}", Some(m.mini));
}

/// Ícone de voltar/avançar 10 s (desenho nosso): círculo aberto no alto, com uma setinha
/// apontando para o lado do salto, e o "10" dentro.
fn skip_icon(c: &Ctx, r: D2D_RECT_F, fwd: bool) {
    use windows::Win32::Graphics::Direct2D::Common::{D2D_SIZE_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN};
    use windows::Win32::Graphics::Direct2D::{D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE};
    use windows_numerics::Vector2 as D2D_POINT_2F;
    let (cx, cy) = ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
    let rad = c.s(9.5);
    let dir = if fwd { 1.0 } else { -1.0 };
    // Ponto do círculo pelo ângulo (0 = alto, positivo = sentido horário).
    let pt = |deg: f32| {
        let a = deg.to_radians();
        D2D_POINT_2F { x: cx + rad * a.sin(), y: cy - rad * a.cos() }
    };
    unsafe {
        let Ok(factory) = c.d2d.GetFactory() else { return };
        // Arco: começa um pouco depois do alto e dá a volta até o alto.
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                sink.BeginFigure(pt(dir * 55.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(0.0),
                    size: D2D_SIZE_F { width: rad, height: rad },
                    rotationAngle: 0.0,
                    sweepDirection: if fwd { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_LARGE,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sink.Close();
                c.d2d.DrawGeometry(&geo, c.brush, c.s(1.7), None);
            }
        }
        // Setinha cheia no alto, apontando para o lado do salto.
        if let Ok(geo) = factory.CreatePathGeometry() {
            if let Ok(sink) = geo.Open() {
                let (tx, ty) = (cx + dir * c.s(4.0), cy - rad);
                sink.BeginFigure(D2D_POINT_2F { x: tx, y: ty }, D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(D2D_POINT_2F { x: cx - dir * c.s(1.0), y: ty - c.s(3.6) });
                sink.AddLine(D2D_POINT_2F { x: cx - dir * c.s(1.0), y: ty + c.s(3.6) });
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sink.Close();
                c.d2d.FillGeometry(&geo, c.brush, None);
            }
        }
    }
    text::draw(c.d2d, &c.fonts.tiny_center, c.brush, "10", rect(cx - c.s(9.0), cy - c.s(5.5), c.s(18.0), c.s(12.0)));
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
            c.vivid(v.col, 0.95);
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
        c.vivid(v.col, 0.98);
        text::draw(c.d2d, &c.fonts.title, c.brush, &v.value, rect(tx, shape.y, right - tx, shape.h));
        return;
    }
    let vw = if v.value.is_empty() { 0.0 } else { c.s(12.0 + 7.0 * v.short.chars().count() as f32).min((right - tx) * 0.45) };
    c.white(0.95);
    text::draw(c.d2d, &c.fonts.body, c.brush, &v.label, rect(tx, shape.y, right - tx - vw, shape.h));
    if vw > 0.0 {
        c.vivid(v.col, 0.98);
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
    c.vivid(v.col, 0.95);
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

/// O botão principal, na cor de destaque.
fn strong_button(c: &Ctx, r: D2D_RECT_F, label: &str) {
    c.accent(0.95);
    c.fill_round(r, (r.bottom - r.top) * 0.5);
    c.on_accent(1.0);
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
    if !island.agents_active() || island.agents_panel || island.tucked {
        return None;
    }
    match island.kind {
        Kind::Idle | Kind::Compact => {
            let preceding = island.camera as u32 + island.mic as u32;
            let right = shape.x + shape.w - (12.0 + preceding as f32 * 22.0) * s;
            Some(rect(right - 22.0 * s, shape.y, 22.0 * s, shape.h))
        }
        Kind::Expanded if island.view() == Tab::Home => {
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
        (Kind::Idle, _) if island.tucked => {}
        (Kind::Idle, _) => indicators(c, island, shape),
        (Kind::Compact, _) => {
            match (island.activities().first().copied(), media) {
                (Some(ActKey::Media), Some(m)) => compact(c, island, m, e, shape),
                (Some(ActKey::Media), None) | (None, _) => {}
                (Some(k), _) => compact_activity(c, island, k, e, shape),
            }
            activity_chip(c, island, media, e, shape);
            indicators(c, island, shape);
        }
        (Kind::Popup, _) => {
            if let Some((p, _)) = &island.popup {
                popup(c, p, shape, e.icons);
            }
        }
        (Kind::Expanded, _) if island.agents_panel => agent_panel(c, island, e, shape),
        (Kind::Expanded, _) => {
            // Fundo imersivo com as cores da capa em todas as abas enquanto há música.
            if let Some(m) = media.filter(|_| island.has_media) {
                let (g, r) = e.glass;
                ambient(c, m, rect(g.x, g.y, g.w, g.h), r, if m.info.playing { 1.0 } else { 0.7 });
            }
            let accent = media.filter(|_| island.has_media).map_or_else(
                || {
                    let (r, g, b) = crate::appearance::accent();
                    [r, g, b]
                },
                |m| m.accent,
            );
            draw_tab_bar(c, island, e, shape, accent);
            let body = body(shape, c.scale);
            match (island.view(), media) {
                (Tab::Music, Some(m)) => {
                    expanded_media(c, m, body);
                    activity_list(c, island, media, e, body);
                }
                (Tab::Links, _) => draw_list(c, e, body, "", accent),
                (Tab::Notes, _) => {
                    let (_, below) = notes_layout(body, c.scale);
                    draw_list(c, e, below, "Ligue a Produtividade nas Configurações para usar as notas", accent);
                }
                (Tab::Clips, _) => draw_list(c, e, body, "Nada copiado ainda", accent),
                (Tab::Shelf, _) => draw_list(c, e, body, "Arraste arquivos para a ilha para guardá-los aqui", accent),
                (Tab::Audio, _) => draw_outputs(c, e, body, accent),
                (Tab::Controls, _) => draw_controls(c, e, body, accent),
                _ => {
                    home(c, island, e, body);
                    activity_list(c, island, media, e, body);
                }
            }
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
    // Só com algum app usando o microfone: mudo e parado, não há o que mostrar.
    if island.mic && island.mic_muted {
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

/// Botões "Agora não" e "Entrar" da reunião.
pub fn meeting_buttons(shape: ShapeRect, scale: f32) -> [D2D_RECT_F; 2] {
    let [a, b] = reminder_buttons(shape, scale);
    let extra = 12.0 * scale;
    [D2D_RECT_F { left: a.left, right: a.right - extra, ..a }, D2D_RECT_F { left: b.left - extra, ..b }]
}

/// Botões do pedido de permissão: "Ver no terminal", "Negar" e "Permitir". Quando o pedido não
/// coube (`cut`), não há "Permitir" e o "Ver no terminal" fica no lugar dele.
pub fn ask_buttons(shape: ShapeRect, scale: f32, cut: bool) -> (D2D_RECT_F, D2D_RECT_F, Option<D2D_RECT_F>) {
    let s = |v: f32| v * scale;
    let (bh, gap) = (s(28.0), s(8.0));
    let (left, right) = (shape.x + s(16.0), shape.x + shape.w - s(16.0));
    let y = shape.y + shape.h - s(12.0) - bh;
    if cut {
        let see = rect(right - s(132.0), y, s(132.0), bh);
        return (see, rect(see.left - gap - s(84.0), y, s(84.0), bh), None);
    }
    let allow = rect(right - s(96.0), y, s(96.0), bh);
    (rect(left, y, s(132.0), bh), rect(allow.left - gap - s(84.0), y, s(84.0), bh), Some(allow))
}

/// Cartão "o agente quer fazer isto": quem pede, o pedido inteiro e os botões.
fn ask_card(c: &Ctx, name: &str, project: &str, kind: crate::ask::Kind, lines: &[String], cut: bool, shape: ShapeRect) {
    let pad = c.s(16.0);
    let (left, right) = (shape.x + pad, shape.x + shape.w - pad);
    let top = shape.y + c.s(11.0);
    let head = c.s(22.0);
    c.color(1.0, 0.78, 0.35, 1.0);
    text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::ROBOT, rect(left, top, c.s(22.0), head));
    let label = crate::agents::project_label(project);
    let label_w = if label.is_empty() { 0.0 } else { c.s(120.0) };
    c.white(0.95);
    let tx = left + c.s(30.0);
    text::draw_raw(c.d2d, &c.fonts.title, c.brush, &crate::text::trf(kind.phrase(), name), rect(tx, top, right - label_w - tx, head));
    c.white(0.55);
    text::draw_raw(c.d2d, &c.fonts.small_right, c.brush, label, rect(right - label_w, top, label_w, head));

    let line = c.s(crate::island::ASK_LINE);
    let by = top + head + c.s(7.0);
    let r = rect(left, by, right - left, line * lines.len() as f32 + c.s(12.0));
    c.color(0.0, 0.0, 0.0, if crate::appearance::light() { 0.10 } else { 0.30 });
    c.fill_round(r, c.s(9.0));
    c.white(0.92);
    for (i, l) in lines.iter().enumerate() {
        text::draw_raw(c.d2d, &c.fonts.mono, c.brush, l, rect(r.left + c.s(9.0), by + c.s(6.0) + line * i as f32, r.right - r.left - c.s(12.0), line));
    }

    let (see, deny, allow) = ask_buttons(shape, c.scale, cut);
    if cut {
        c.color(1.0, 0.78, 0.35, 0.95);
        text::draw(c.d2d, &c.fonts.small, c.brush, "Longo demais para mostrar inteiro", rect(left, see.top, deny.left - left - c.s(8.0), see.bottom - see.top));
    }
    pill_button(c, see, "Ver no terminal");
    pill_button(c, deny, "Negar");
    if let Some(a) = allow {
        let (r, g, b) = crate::appearance::accent();
        c.color(r, g, b, 0.95);
        c.fill_round(a, (a.bottom - a.top) * 0.5);
        // Letra clara ou escura, conforme a cor de destaque.
        let k = if 0.299 * r + 0.587 * g + 0.114 * b > 0.62 { 0.05 } else { 1.0 };
        c.color(k, k, k, 1.0);
        text::draw(c.d2d, &c.fonts.button, c.brush, "Permitir", a);
    }
}

/// Botões "Converter" e "Organizar" do aviso de imagem baixada.
pub fn offer_buttons(shape: ShapeRect, scale: f32) -> [D2D_RECT_F; 2] {
    let s = |v: f32| v * scale;
    let (bw, bh, gap) = (s(92.0), s(28.0), s(6.0));
    let right = shape.x + shape.w - s(16.0);
    let y = shape.y + (shape.h - bh) * 0.5;
    [rect(right - 2.0 * bw - gap, y, bw, bh), rect(right - bw, y, bw, bh)]
}

fn popup(c: &Ctx, p: &Popup, shape: ShapeRect, icons: &[(String, ID2D1Bitmap1)]) {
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
        Popup::Ask { name, project, kind, lines, cut, .. } => ask_card(c, name, project, *kind, lines, *cut, shape),
        Popup::Meeting { title, when, .. } => {
            c.vivid((0.45, 0.88, 0.62), 1.0);
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::VIDEO, rect(x0, y0, icon_w, h));
            let tx = x0 + icon_w + c.s(10.0);
            let [later, join] = meeting_buttons(shape, c.scale);
            let line = h * 0.5 - c.s(4.0);
            let top = y0 + c.s(6.0);
            let tw = later.left - tx - c.s(6.0);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, title, rect(tx, top, tw, line));
            c.white(0.7);
            text::draw(c.d2d, &c.fonts.body, c.brush, when, rect(tx, top + line, tw, line));
            pill_button(c, later, "Agora não");
            strong_button(c, join, "Entrar");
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
        Popup::Notice { app, title, body, mic, icon } => {
            let own = icons.iter().find(|(k, _)| k == icon).map(|(_, b)| b);
            let mut right = shape.x + shape.w - pad;
            let g = if *mic { glyph::MIC } else { glyph::BELL };
            let tint = || if *mic { c.color(1.0, 0.70, 0.30, 0.95) } else { c.color(0.55, 0.78, 1.0, 0.95) };
            if let Some(b) = own {
                let r = rect(x0, y0 + (h - icon_w) * 0.5, icon_w, icon_w);
                unsafe {
                    c.d2d.DrawBitmap(b, Some(&r), c.alpha, windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                }
                if *mic {
                    // O microfone vai para a direita, com o ícone do app à esquerda.
                    tint();
                    text::draw(c.d2d, &c.fonts.icon, c.brush, g, rect(right - c.s(18.0), y0, c.s(18.0), h));
                    right -= c.s(24.0);
                }
            } else {
                tint();
                text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, rect(x0, y0, icon_w, h));
            }
            let tx = x0 + icon_w + c.s(10.0);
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
        let e = Extra { now, agents: &[], cursor: None, list: &[], volume: None, brightness: None, glass: (ShapeRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, 0.0), icons: &[] };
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
        let v = act_view(&i, ActKey::Stopwatch(1), None, &Extra { now: now + std::time::Duration::from_secs(65), agents: &[], cursor: None, list: &[], volume: None, brightness: None, glass: (ShapeRect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }, 0.0), icons: &[] }).unwrap();
        assert_eq!(v.value, "1:05");
        assert_eq!(pct(4), "1%");
    }
}
