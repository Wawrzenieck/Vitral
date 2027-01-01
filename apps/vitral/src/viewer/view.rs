//! O desenho da janela do visualizador: foto, barra de botões, painel de edição, miniaturas.
//!
//! Cada quadro monta de novo a lista do que pode ser clicado (`hits`).

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows_numerics::{Matrix3x2, Vector2};

use vitral_core::i18n::tr;

use super::edit::{Filter, Mat, Pt, Rc, Tone, Tool};
use super::paint::{Shot, on_screen, overlap};
use super::*;
use crate::draw::{Ctx, rect};
use crate::text::{draw as put, draw_raw as raw, glyph};

pub(super) const TITLE: f32 = 44.0;
pub(super) const BAR: f32 = 60.0;
pub(super) const STRIP: f32 = 78.0;
pub(super) const THUMB: f32 = 62.0;
pub(super) const PANEL: f32 = 292.0;
const BTN: f32 = 36.0;

mod icon {
    pub const MORE: &str = "\u{E712}";
    pub const INFO: &str = "\u{E946}";
    pub const MIN: &str = "\u{E921}";
    pub const MAX: &str = "\u{E922}";
    pub const RESTORE: &str = "\u{E923}";
    pub const CLOSE: &str = "\u{E8BB}";
    pub const PLUS: &str = "\u{E710}";
    pub const MINUS: &str = "\u{E738}";
    pub const TURN: &str = "\u{E7AD}";
    pub const EDIT: &str = "\u{E70F}";
    pub const SLIDES: &str = "\u{E786}";
    pub const FULL: &str = "\u{E740}";
    pub const WINDOWED: &str = "\u{E73F}";
    pub const UNDO: &str = "\u{E7A7}";
    pub const REDO: &str = "\u{E7A6}";
    pub const CROP: &str = "\u{E7A8}";
    pub const LIGHT: &str = "\u{E706}";
    pub const DRAW: &str = "\u{E76D}";
    pub const SIZE: &str = "\u{E744}";
    pub const DOWN: &str = "\u{E70D}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const SELECT: &str = "\u{E8B0}";
    pub const LOCK: &str = "\u{E72E}";
    pub const UNLOCK: &str = "\u{E785}";
    pub const SWAP: &str = "\u{E8AB}";
    pub const OPEN: &str = "\u{E8E5}";
}

pub(super) const COLORS: [[f32; 3]; 8] = [[0.94, 0.23, 0.24], [1.0, 0.60, 0.12], [1.0, 0.86, 0.22], [0.28, 0.78, 0.40], [0.20, 0.55, 1.0], [0.62, 0.36, 0.94], [1.0, 1.0, 1.0], [0.07, 0.08, 0.10]];

/// Proporções do corte: nome e largura ÷ altura (0 = livre, −1 = a da foto).
pub(super) const ASPECTS: [(&str, f32); 9] = [("Livre", 0.0), ("Original", -1.0), ("1:1", 1.0), ("4:3", 4.0 / 3.0), ("3:4", 0.75), ("3:2", 1.5), ("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("4:5", 0.8)];

/// Medidas prontas: (nome, porcentagem) ou (nome, lado maior em pixels).
pub(super) const SIZES: [(&str, f32); 6] = [("75%", 0.75), ("50%", 0.5), ("25%", 0.25), ("3840", 3840.0), ("1920", 1920.0), ("1080", 1080.0)];

pub(super) const TOOLS: [(Option<Tool>, &str); 11] = [
    (None, "Mover"),
    (Some(Tool::Pen), "Caneta"),
    (Some(Tool::Marker), "Marcador"),
    (Some(Tool::Line), "Linha"),
    (Some(Tool::Arrow), "Seta"),
    (Some(Tool::Box), "Retângulo"),
    (Some(Tool::Oval), "Círculo"),
    (Some(Tool::Text), "Texto"),
    (Some(Tool::Number), "Número"),
    (Some(Tool::Mosaic), "Pixelar"),
    (Some(Tool::Cover), "Tarja"),
];

fn inside(r: D2D_RECT_F, x: f32, y: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left + x, top: r.top + y, right: r.right - x, bottom: r.bottom - y }
}

fn line(c: &Ctx, a: Pt, b: Pt, w: f32) {
    unsafe { c.d2d.DrawLine(Vector2 { x: a.0, y: a.1 }, Vector2 { x: b.0, y: b.1 }, c.brush, w, None) };
}

fn stroke(c: &Ctx, r: D2D_RECT_F, radius: f32, w: f32) {
    unsafe { c.d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, c.brush, w, None) };
}

/// Onde fica cada parte da janela (pixels).
#[derive(Clone, Copy, Default)]
pub(super) struct Layout {
    pub canvas: D2D_RECT_F,
    pub panel: Option<D2D_RECT_F>,
    pub strip: Option<D2D_RECT_F>,
}

impl Viewer {
    pub(super) fn layout(&self) -> Layout {
        let (w, h) = self.size;
        let s = self.s;
        // Em tela cheia a foto usa tudo, e os botões ficam por cima.
        let full = self.full.is_some();
        let side = if self.panel.is_some() || self.show_info { PANEL * s } else { 0.0 };
        let panel = (side > 0.0).then(|| D2D_RECT_F { left: w - side, top: if full { 0.0 } else { TITLE * s }, right: w, bottom: h });
        let strip_h = if self.strip && self.files.len() > 1 && !self.slides_on() { STRIP * s } else { 0.0 };
        let right = if full && self.panel.is_none() { w } else { w - side };
        let strip = (strip_h > 0.0).then(|| D2D_RECT_F { left: 0.0, top: h - strip_h, right: w - side, bottom: h });
        let canvas = if full && self.panel.is_none() { rect(0.0, 0.0, w, h) } else { D2D_RECT_F { left: 0.0, top: if full { 0.0 } else { TITLE * s }, right, bottom: h - strip_h - BAR * s } };
        Layout { canvas, panel, strip }
    }

    /// O retângulo de cada lado da comparação (sem ela, só o primeiro).
    pub(super) fn canvas_of(&self, slot: usize) -> D2D_RECT_F {
        let c = self.layout().canvas;
        match &self.compare {
            Some(k) if !k.slider => {
                let mid = (c.left + c.right) / 2.0;
                let gap = self.s * 1.5;
                if slot == 0 { D2D_RECT_F { right: mid - gap, ..c } } else { D2D_RECT_F { left: mid + gap, ..c } }
            }
            _ => c,
        }
    }

    fn hot(&self, h: Hit) -> bool {
        self.hover == Some(h) && !matches!(self.press, Press::Canvas { moved: true, .. })
    }

    fn down(&self, h: Hit) -> bool {
        matches!((&self.press, h), (Press::Button(p), h) if *p == h) || matches!((&self.press, h), (Press::Slide(a), Hit::Slide(b)) if *a == b)
    }

    fn hit(&mut self, h: Hit, r: D2D_RECT_F) {
        self.hits.push((h, r));
    }

    /// Botão com símbolo.
    fn button(&mut self, c: &Ctx, h: Hit, g: &str, r: D2D_RECT_F, enabled: bool, on: bool) {
        let a = hoverfx::mix(&r, enabled && self.hot(h), 0.0, 0.13) + if enabled && self.down(h) { 0.06 } else { 0.0 };
        if on {
            c.accent(0.34);
            c.fill_round(r, 9.0 * c.scale);
        }
        if a > 0.0 {
            c.white(a);
            c.fill_round(r, 9.0 * c.scale);
        }
        c.white(if enabled { 0.90 } else { 0.28 });
        put(c.d2d, &c.fonts.icon, c.brush, g, r);
        if enabled {
            self.hit(h, r);
        }
    }

    /// Botão com texto. `strong`: na cor de destaque.
    fn pill(&mut self, c: &Ctx, h: Hit, text: &str, r: D2D_RECT_F, strong: bool, on: bool) {
        let a = hoverfx::mix(&r, self.hot(h), 0.0, 0.10) + if self.down(h) { 0.06 } else { 0.0 };
        let radius = ((r.bottom - r.top) / 2.0).min(9.0 * c.scale);
        if strong {
            c.accent(0.85 + a * 0.6);
        } else if on {
            c.accent(0.40);
        } else {
            c.white(0.08 + a);
        }
        c.fill_round(r, radius);
        if strong { c.on_accent(0.98) } else { c.white(0.92) }
        put(c.d2d, &c.fonts.body_center, c.brush, text, inside(r, 6.0 * c.scale, 0.0));
        self.hit(h, r);
    }

    fn slider(&mut self, c: &Ctx, k: Sl, name: &str, r: D2D_RECT_F) {
        let s = c.scale;
        let v = self.slider_value(k);
        let (lo, hi) = k.range();
        c.white(0.80);
        put(c.d2d, &c.fonts.body, c.brush, name, D2D_RECT_F { bottom: r.top + 18.0 * s, ..r });
        c.white(if v == k.rest() { 0.45 } else { 0.92 });
        raw(c.d2d, &c.fonts.body_right, c.brush, &k.text(v), D2D_RECT_F { bottom: r.top + 18.0 * s, ..r });
        let y = r.top + 27.0 * s;
        let (x0, x1) = (r.left + 7.0 * s, r.right - 7.0 * s);
        let at = |v: f32| x0 + (v - lo) / (hi - lo) * (x1 - x0);
        c.white(0.16);
        c.fill_round(D2D_RECT_F { left: x0, top: y - 1.5 * s, right: x1, bottom: y + 1.5 * s }, 1.5 * s);
        let (a, b) = (at(k.rest()).min(at(v)), at(k.rest()).max(at(v)));
        c.accent(0.95);
        c.fill_round(D2D_RECT_F { left: a, top: y - 1.5 * s, right: b, bottom: y + 1.5 * s }, 1.5 * s);
        let area = D2D_RECT_F { left: r.left, top: r.top + 16.0 * s, right: r.right, bottom: r.bottom };
        let grow = hoverfx::mix(&area, self.hot(Hit::Slide(k)) || self.down(Hit::Slide(k)), 6.0, 7.5) * s;
        c.color(1.0, 1.0, 1.0, 1.0);
        c.fill_round(rect(at(v) - grow, y - grow, grow * 2.0, grow * 2.0), grow);
        c.color(0.0, 0.0, 0.0, 0.18);
        stroke(c, rect(at(v) - grow, y - grow, grow * 2.0, grow * 2.0), grow, s * 0.8);
        self.tracks.push((k, x0, x1));
        self.hit(Hit::Slide(k), area);
    }

    fn title(&self, c: &Ctx, text: &str, x: f32, y: f32, w: f32) {
        c.white(0.52);
        put(c.d2d, &c.fonts.small, c.brush, text, rect(x, y, w, 18.0 * c.scale));
    }

    // ---------- tudo ----------

    pub(super) fn paint(&mut self, c: &Ctx) {
        self.hits.clear();
        self.tracks.clear();
        let l = self.layout();
        let (w, h) = self.size;
        let full = self.full.is_some();
        // Fundo da foto.
        let back = if full && self.prefs.back == Back::Glass { Back::Black } else { self.prefs.back };
        if let Some(v) = back.gray() {
            c.color(v, v, v, 1.0);
            let r = if full { rect(0.0, 0.0, w, h) } else { l.canvas };
            unsafe { c.d2d.FillRectangle(&r, c.brush) };
        }
        self.photos(c);
        if self.panel == Some(Tab::Crop) {
            self.crop_frame(c);
        }
        if self.panel == Some(Tab::Draw) {
            self.selection(c);
        }
        self.messages(c, &l);
        let ui = self.ui;
        if ui > 0.01 {
            let u = Ctx { alpha: ui, ..*c };
            self.bar(&u, &l);
            if let Some(r) = l.strip {
                if full {
                    u.color(0.0, 0.0, 0.0, 0.45);
                    unsafe { u.d2d.FillRectangle(&r, u.brush) };
                }
                self.thumbs_row(&u, r);
            }
            self.arrows(&u, &l);
        }
        if !full {
            self.head(c);
        }
        if let Some(r) = l.panel {
            if self.panel.is_some() || !full || ui > 0.01 {
                let u = Ctx { alpha: if self.panel.is_some() || !full { 1.0 } else { ui }, ..*c };
                self.side(&u, r);
            }
        }
        self.toast_box(c, &l);
        if self.leave.is_some() {
            self.ask_box(c);
        }
        if self.help {
            self.help_box(c);
        }
    }

    // ---------- a foto ----------

    fn photos(&mut self, c: &Ctx) {
        let Some(mut painter) = self.painter.take() else { return };
        // A de antes some enquanto a nova aparece.
        let (t, coming) = match &self.fade {
            Some(f) => match f.started {
                Some(at) => ((at.elapsed().as_secs_f32() / f.secs).min(1.0), false),
                None => (0.0, true),
            },
            None => (1.0, false),
        };
        let ease = t * t * (3.0 - 2.0 * t);
        if let Some(f) = &self.fade {
            let shot = Shot { proxy: &f.bmp, patch: None, size: f.size, to_frame: f.to_frame, to_screen: f.to_screen, view: f.view, inner: f.view, tone: Tone::default(), marks: &[], alpha: false, crisp: false, opacity: (1.0 - ease) * c.alpha, canvas: self.canvas_of(0), side: 0 };
            if let Err(e) = painter.shot(c, &shot) {
                log::debug!("visualizador: {e}");
            }
        }
        let slider = self.compare.as_ref().filter(|k| k.slider).map(|k| k.at);
        for slot in 0..2 {
            let mut canvas = self.canvas_of(slot);
            if let Some(at) = slider {
                let x = canvas.left + (canvas.right - canvas.left) * at;
                if slot == 0 { canvas.right = x } else { canvas.left = x }
            }
            let Some(p) = &self.pics[slot] else { continue };
            let (Some(m), Some(proxy)) = (&p.meta, &p.proxy) else { continue };
            if slot == 0 && coming {
                continue;
            }
            let size = (m.w as f32, m.h as f32);
            let plain = Edit::default();
            let e = if slot == 0 { &self.edit } else { &plain };
            let (to_frame, to_screen) = (e.matrix(size.0, size.1), self.to_screen(slot));
            let inner = e.view(size.0, size.1);
            let cropping = slot == 0 && self.panel == Some(Tab::Crop);
            let view = if cropping { self.whole_frame() } else { inner };
            let marks: &[Mark] = if slot == 0 && !self.before { &e.marks } else { &[] };
            let mut all;
            // O desenho que está sendo feito agora entra na lista só para aparecer.
            let marks = match (&self.drawing, slot, self.before) {
                (Some(d), 0, false) => {
                    all = marks.to_vec();
                    all.push(d.clone());
                    &all[..]
                }
                _ => marks,
            };
            let shot = Shot {
                proxy,
                patch: p.patch.as_ref().map(|(a, b)| (Rc { x: a.x as f32, y: a.y as f32, w: a.w as f32, h: a.h as f32 }, b)),
                size,
                to_frame,
                to_screen,
                view,
                inner,
                tone: if slot == 0 && !self.before { e.tone } else { Tone::default() },
                marks,
                alpha: m.alpha,
                crisp: self.zoom_of(slot) >= 4.0 && m.kind != Kind::Vector,
                opacity: if slot == 0 { ease } else { 1.0 } * c.alpha,
                canvas,
                side: slot,
            };
            if let Err(e) = painter.shot(c, &shot) {
                log::warn!("visualizador: a foto não foi desenhada ({e})");
            }
        }
        self.painter = Some(painter);
        if let Some(at) = slider {
            let r = self.canvas_of(0);
            let x = r.left + (r.right - r.left) * at;
            c.color(1.0, 1.0, 1.0, 0.95);
            line(c, (x, r.top), (x, r.bottom), 2.0 * c.scale);
            let (y, k) = ((r.top + r.bottom) / 2.0, 15.0 * c.scale);
            c.fill_round(rect(x - k, y - k, k * 2.0, k * 2.0), k);
            c.color(0.07, 0.08, 0.1, 0.9);
            put(c.d2d, &c.fonts.small_icon, c.brush, glyph::LEFT, rect(x - k, y - k, k, k * 2.0));
            put(c.d2d, &c.fonts.small_icon, c.brush, glyph::RIGHT, rect(x, y - k, k, k * 2.0));
        }
        if self.compare.is_some() {
            self.names(c);
        }
        if self.before && self.edit.changed() {
            self.label(c, &tr("Original"), self.canvas_of(0), false);
        }
    }

    /// O nome de cada foto da comparação.
    fn names(&mut self, c: &Ctx) {
        let whole = self.layout().canvas;
        for slot in 0..2 {
            let Some(p) = &self.pics[slot] else { continue };
            let name = p.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let slider = self.compare.as_ref().is_some_and(|k| k.slider);
            let r = if slider { whole } else { self.canvas_of(slot) };
            self.label(c, &name, r, slider && slot == 1);
        }
    }

    fn label(&self, c: &Ctx, text: &str, r: D2D_RECT_F, right: bool) {
        let s = c.scale;
        let w = (self.text_w(&c.fonts.body, text) + 24.0 * s).min((r.right - r.left) * 0.45);
        let x = if right { r.right - w - 12.0 * s } else { r.left + 12.0 * s };
        let b = rect(x, r.top + 12.0 * s, w, 26.0 * s);
        c.color(0.0, 0.0, 0.0, 0.55);
        c.fill_round(b, 13.0 * s);
        c.color(1.0, 1.0, 1.0, 0.95);
        raw(c.d2d, &c.fonts.body_center, c.brush, text, inside(b, 8.0 * s, 0.0));
    }

    pub(super) fn text_w(&self, f: &IDWriteTextFormat, text: &str) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            self.gpu
                .dwrite
                .CreateTextLayout(&wide, f, 4000.0, 100.0)
                .and_then(|l| {
                    let mut m = Default::default();
                    l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
                })
                .unwrap_or(0.0)
        }
    }

    /// Carregando, sem foto, ou o motivo de não abrir.
    fn messages(&mut self, c: &Ctx, l: &Layout) {
        let s = c.scale;
        for slot in 0..2 {
            let r = self.canvas_of(slot);
            let (mx, my) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            let Some(p) = &self.pics[slot] else {
                if slot == 0 && self.files.is_empty() {
                    c.white(0.35);
                    put(c.d2d, &c.fonts.big, c.brush, "", r);
                    put(c.d2d, &c.fonts.icon_big, c.brush, glyph::PICTURE, rect(mx - 30.0 * s, my - 62.0 * s, 60.0 * s, 40.0 * s));
                    c.white(0.75);
                    put(c.d2d, &c.fonts.body_center, c.brush, "Arraste uma foto para cá", rect(r.left, my - 18.0 * s, r.right - r.left, 22.0 * s));
                    self.pill(c, Hit::Open, "Abrir foto…", rect(mx - 70.0 * s, my + 14.0 * s, 140.0 * s, 34.0 * s), true, false);
                }
                continue;
            };
            if let Some((why, store)) = p.error.clone() {
                c.white(0.40);
                put(c.d2d, &c.fonts.icon_big, c.brush, "\u{E7BA}", rect(mx - 30.0 * s, my - 66.0 * s, 60.0 * s, 34.0 * s));
                c.white(0.85);
                // O aviso pode precisar de duas linhas.
                let text = tr(&why).into_owned();
                let wide: Vec<u16> = text.encode_utf16().collect();
                let bw = (r.right - r.left - 60.0 * s).min(460.0 * s);
                if let Ok(t) = unsafe { self.gpu.dwrite.CreateTextLayout(&wide, &c.fonts.body_center, bw, 60.0 * s) } {
                    unsafe {
                        let _ = t.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP);
                        c.d2d.DrawTextLayout(Vector2 { x: mx - bw / 2.0, y: my - 30.0 * s }, &t, c.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                    }
                }
                if store.is_some() {
                    self.pill(c, Hit::Store(slot as u8), "Abrir na Microsoft Store", rect(mx - 100.0 * s, my + 38.0 * s, 200.0 * s, 34.0 * s), true, false);
                }
                continue;
            }
            let waiting = (p.proxy.is_none() || p.rough) && p.since.elapsed().as_millis() > 220;
            if waiting {
                self.wake_soon = true;
                let y = if p.rough { r.bottom - 26.0 * s } else { my };
                let t = p.since.elapsed().as_secs_f32();
                for i in 0..3 {
                    let k = ((t * 5.0 - i as f32 * 0.7).sin() * 0.5 + 0.5) * 0.65 + 0.2;
                    c.color(0.0, 0.0, 0.0, 0.25 * k);
                    c.fill_round(rect(mx + (i as f32 - 1.0) * 16.0 * s - 5.0 * s, y - 5.0 * s, 10.0 * s, 10.0 * s), 5.0 * s);
                    c.color(1.0, 1.0, 1.0, k);
                    c.fill_round(rect(mx + (i as f32 - 1.0) * 16.0 * s - 4.0 * s, y - 4.0 * s, 8.0 * s, 8.0 * s), 4.0 * s);
                }
            }
        }
        // Mudou alguma coisa fora do painel de edição (girou, por exemplo): salvar ou voltar.
        if self.panel.is_none() && self.dirty_edit() && self.compare.is_none() && !self.slides_on() {
            let over = self.can_overwrite();
            let room = |t: &str, min: f32| (self.text_w(&c.fonts.body, &tr(t)) / s + 28.0).max(min);
            let widths = [room("Desfazer", 92.0), if over { room("Salvar na foto", 118.0) } else { 0.0 }, room("Salvar cópia", 118.0)];
            let w = widths.iter().sum::<f32>() * s + if over { 16.0 } else { 8.0 } * s + 12.0 * s;
            let (mx, y) = ((l.canvas.left + l.canvas.right) / 2.0, l.canvas.top + 12.0 * s);
            let b = rect(mx - w / 2.0, y, w, 42.0 * s);
            self.glass(c, b, 21.0 * s);
            let mut x = b.left + 6.0 * s;
            let (top, h) = (y + 6.0 * s, 30.0 * s);
            self.pill(c, Hit::Reset, "Desfazer", rect(x, top, widths[0] * s, h), false, false);
            x += (widths[0] + 8.0) * s;
            if over {
                self.pill(c, Hit::SaveOver, "Salvar na foto", rect(x, top, widths[1] * s, h), false, false);
                x += (widths[1] + 8.0) * s;
            }
            self.pill(c, Hit::SaveCopy, "Salvar cópia", rect(x, top, widths[2] * s, h), true, false);
        }
    }

    /// Fundo de vidro escuro para o que fica por cima da foto.
    fn glass(&self, c: &Ctx, r: D2D_RECT_F, radius: f32) {
        let s = c.scale;
        // Sombra suave em volta.
        for i in 1..=3 {
            let k = i as f32 * 1.6 * s;
            c.color(0.0, 0.0, 0.0, 0.05);
            c.fill_round(D2D_RECT_F { left: r.left - k, top: r.top - k + s, right: r.right + k, bottom: r.bottom + k + s }, radius + k);
        }
        if crate::appearance::light() { c.color(0.96, 0.965, 0.975, 0.94) } else { c.color(0.10, 0.105, 0.125, 0.90) }
        c.fill_round(r, radius);
        c.white(0.14);
        stroke(c, inside(r, 0.5, 0.5), radius, s.max(1.0));
    }

    // ---------- cabeçalho ----------

    fn head(&mut self, c: &Ctx) {
        let s = c.scale;
        let (w, _) = self.size;
        let h = TITLE * s;
        let bw = 44.0 * s;
        let mut x = w - bw;
        for (hit, g) in [(Hit::Close, icon::CLOSE), (Hit::Max, if self.zoomed { icon::RESTORE } else { icon::MAX }), (Hit::Min, icon::MIN)] {
            let r = rect(x, 0.0, bw, h - 6.0 * s);
            let a = hoverfx::mix(&r, self.hot(hit), 0.0, 1.0);
            if a > 0.0 {
                if hit == Hit::Close { c.color(0.90, 0.20, 0.22, 0.95 * a) } else { c.white(0.12 * a) }
                c.fill_round(inside(r, 3.0 * s, 4.0 * s), 8.0 * s);
            }
            if hit == Hit::Close && a > 0.4 { c.color(1.0, 1.0, 1.0, 1.0) } else { c.white(0.88) }
            put(c.d2d, &c.fonts.small_icon, c.brush, g, r);
            self.hit(hit, r);
            x -= bw;
        }
        x -= 2.0 * s;
        let y = (h - BTN * s) / 2.0;
        self.button(c, Hit::Menu, icon::MORE, rect(x, y, BTN * s, BTN * s), true, false);
        x -= 38.0 * s;
        let has = self.pics[0].as_ref().is_some_and(|p| p.meta.is_some());
        self.button(c, Hit::Info, icon::INFO, rect(x, y, BTN * s, BTN * s), has && self.panel.is_none(), self.show_info && self.panel.is_none());
        let end = x - 10.0 * s;
        let left = 16.0 * s;
        let Some(p) = &self.pics[0] else {
            c.white(0.85);
            put(c.d2d, &c.fonts.body, c.brush, "Fotos", D2D_RECT_F { left, top: 0.0, right: end, bottom: h });
            return;
        };
        let mut name = p.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if self.dirty_edit() {
            name = format!("● {name}");
        }
        let mut more = Vec::new();
        if self.files.len() > 1 && self.index < self.files.len() {
            more.push(format!("{} / {}", self.index + 1, self.files.len()));
        }
        if let Some(m) = &p.meta {
            let (ow, oh) = self.edit.output(m.w, m.h);
            if m.kind != Kind::Vector {
                more.push(format!("{ow} × {oh}"));
            }
            if let Kind::Pages(n) = m.kind {
                more.push(crate::text::trf("Página {}", &format!("{} / {n}", p.page + 1)));
            }
            more.push(m.format.clone());
        }
        if p.bytes > 0 {
            more.push(size_text(p.bytes));
        }
        let nw = self.text_w(&c.fonts.body, &name).min((end - left) * 0.62);
        c.white(0.94);
        raw(c.d2d, &c.fonts.body, c.brush, &name, D2D_RECT_F { left, top: 0.0, right: left + nw + 2.0, bottom: h });
        c.white(0.48);
        raw(c.d2d, &c.fonts.small, c.brush, &more.join("   ·   "), D2D_RECT_F { left: left + nw + 14.0 * s, top: 0.0, right: end, bottom: h });
    }

    // ---------- barra de botões ----------

    fn bar(&mut self, c: &Ctx, l: &Layout) {
        if self.pics[0].is_none() {
            return;
        }
        let s = c.scale;
        let full = self.full.is_some();
        let bottom = l.strip.map_or(self.size.1, |r| r.top);
        let mid = (l.canvas.left + l.canvas.right) / 2.0;
        let ok = self.pics[0].as_ref().is_some_and(|p| p.meta.is_some());
        let kind = self.pics[0].as_ref().and_then(|p| p.meta.as_ref()).map(|m| m.kind);
        let comparing = self.compare.is_some();
        // (botão, símbolo, ligado, aceso); vazio = separador.
        let mut v: Vec<Option<(Hit, &str, bool, bool)>> = vec![Some((Hit::Prev, glyph::LEFT, self.files.len() > 1, false)), Some((Hit::Next, glyph::RIGHT, self.files.len() > 1, false)), None];
        v.extend([Some((Hit::ZoomOut, icon::MINUS, ok, false)), Some((Hit::ZoomText, "", ok, false)), Some((Hit::ZoomIn, icon::PLUS, ok, false)), None]);
        if let Some(k) = &self.compare {
            v.extend([Some((Hit::Slider, "comparar", true, k.slider)), Some((Hit::Swap, icon::SWAP, true, false)), Some((Hit::Other, icon::OPEN, true, false)), None, Some((Hit::Compare, icon::CLOSE, true, false))]);
        } else {
            match kind {
                Some(Kind::Moving) => v.extend([Some((Hit::Play, if self.paused { glyph::PLAY } else { glyph::PAUSE }, ok, false)), None]),
                Some(Kind::Pages(_)) => v.extend([Some((Hit::PageUp, "\u{E70E}", ok, false)), Some((Hit::PageDown, icon::DOWN, ok, false)), None]),
                _ => {}
            }
            v.extend([Some((Hit::TurnLeft, "esquerda", ok, false)), Some((Hit::TurnRight, icon::TURN, ok, false)), Some((Hit::Mirror, "espelhar", ok, false)), None]);
            v.extend([Some((Hit::Edit, icon::EDIT, ok, self.panel.is_some())), Some((Hit::Compare, "comparar", ok && self.files.len() > 1, comparing)), Some((Hit::Slides, icon::SLIDES, self.files.len() > 1, self.slides_on())), None]);
            v.extend([Some((Hit::Trash, glyph::DELETE, ok || self.pics[0].as_ref().is_some_and(|p| p.error.is_some()), false))]);
        }
        v.push(Some((Hit::Full, if full { icon::WINDOWED } else { icon::FULL }, true, false)));
        let (bw, gap, sep, zw) = (BTN * s, 2.0 * s, 11.0 * s, 52.0 * s);
        let width = |v: &[Option<(Hit, &str, bool, bool)>]| v.iter().map(|b| match b { None => sep, Some((Hit::ZoomText, ..)) => zw + gap, _ => bw + gap }).sum::<f32>() - gap + 12.0 * s;
        // Janela estreita: saem os menos usados (continuam no menu).
        let room = l.canvas.right - l.canvas.left - 16.0 * s;
        for drop in [Hit::Slides, Hit::Compare, Hit::Mirror, Hit::TurnLeft, Hit::Trash, Hit::ZoomIn, Hit::ZoomOut, Hit::TurnRight, Hit::ZoomText] {
            if width(&v) > room && !comparing {
                v.retain(|b| b.is_none_or(|b| b.0 != drop));
                // Um grupo que ficou vazio leva o seu separador junto.
                v.dedup_by(|b, a| a.is_none() && b.is_none());
            }
        }
        let w = width(&v);
        let b = rect(mid - w / 2.0, bottom - 54.0 * s, w, 46.0 * s);
        self.glass(c, b, 15.0 * s);
        self.hit(Hit::Nothing, b);
        let (mut x, y) = (b.left + 6.0 * s, b.top + 5.0 * s);
        for item in v {
            let Some((h, g, enabled, on)) = item else {
                c.white(0.13);
                line(c, (x + sep / 2.0 - gap / 2.0, y + 8.0 * s), (x + sep / 2.0 - gap / 2.0, y + bw - 8.0 * s), s.max(1.0));
                x += sep;
                continue;
            };
            if h == Hit::ZoomText {
                let r = rect(x, y, zw, bw);
                let a = hoverfx::mix(&r, self.hot(h), 0.0, 0.13);
                if a > 0.0 {
                    c.white(a);
                    c.fill_round(r, 9.0 * s);
                }
                c.white(if enabled { 0.90 } else { 0.28 });
                raw(c.d2d, &c.fonts.body_center, c.brush, &format!("{}%", (self.zoom_of(0) * 100.0).round() as i64), r);
                if enabled {
                    self.hit(h, r);
                }
                x += zw + gap;
                continue;
            }
            let r = rect(x, y, bw, bw);
            let own = matches!(g, "esquerda" | "espelhar" | "comparar");
            self.button(c, h, if own { "" } else { g }, r, enabled, on);
            if own {
                c.white(if enabled { 0.90 } else { 0.28 });
                self.own_icon(c, g, r);
            }
            x += bw + gap;
        }
        if let Some(h) = self.hover {
            self.tip(c, h, &b);
        }
    }

    /// Símbolos que a fonte do Windows não tem.
    fn own_icon(&self, c: &Ctx, name: &str, r: D2D_RECT_F) {
        let s = c.scale;
        let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let w = 1.3 * s;
        match name {
            "esquerda" => unsafe {
                // O de girar para a direita, espelhado.
                c.d2d.SetTransform(&Matrix3x2 { m11: -1.0, m12: 0.0, m21: 0.0, m22: 1.0, m31: x * 2.0, m32: 0.0 });
                put(c.d2d, &c.fonts.icon, c.brush, icon::TURN, r);
                c.d2d.SetTransform(&Matrix3x2::identity());
            },
            "espelhar" => {
                for i in 0..4 {
                    let t = y - 7.0 * s + i as f32 * 4.0 * s;
                    line(c, (x, t), (x, t + 2.2 * s), w);
                }
                for k in [-1.0, 1.0] {
                    let (a, b, d) = ((x + k * 2.8 * s, y - 6.0 * s), (x + k * 2.8 * s, y + 6.0 * s), (x + k * 8.5 * s, y + 6.0 * s));
                    line(c, a, b, w);
                    line(c, b, d, w);
                    line(c, d, a, w);
                }
            }
            _ => {
                stroke(c, rect(x - 8.0 * s, y - 6.0 * s, 16.0 * s, 12.0 * s), 2.0 * s, w);
                line(c, (x, y - 8.5 * s), (x, y + 8.5 * s), w);
                c.fill_round(rect(x + 1.8 * s, y - 4.2 * s, 4.6 * s, 8.4 * s), s);
            }
        }
    }

    /// O nome do botão com o mouse em cima.
    fn tip(&mut self, c: &Ctx, h: Hit, bar: &D2D_RECT_F) {
        let Some(text) = h.tip() else { return };
        let Some((_, r)) = self.hits.iter().find(|(k, _)| *k == h).copied() else { return };
        if r.top < bar.top || r.bottom > bar.bottom {
            return;
        }
        let a = hoverfx::peek(&r);
        let s = c.scale;
        let text = tr(text).into_owned();
        let w = self.text_w(&c.fonts.small, &text) + 20.0 * s;
        let x = ((r.left + r.right) / 2.0 - w / 2.0).clamp(4.0 * s, (self.size.0 - w - 4.0 * s).max(4.0 * s));
        let b = rect(x, bar.top - 32.0 * s, w, 24.0 * s);
        let c = &Ctx { alpha: c.alpha * a, ..*c };
        c.color(0.06, 0.065, 0.08, 0.92);
        c.fill_round(b, 7.0 * s);
        c.color(1.0, 1.0, 1.0, 0.95);
        raw(c.d2d, &c.fonts.small_center, c.brush, &text, b);
    }

    /// Setas grandes nos lados, com o mouse perto.
    fn arrows(&mut self, c: &Ctx, l: &Layout) {
        if self.files.len() < 2 || self.compare.is_some() || self.panel.is_some() || self.slides_on() || self.pics[0].is_none() {
            return;
        }
        let s = c.scale;
        let my = (l.canvas.top + l.canvas.bottom) / 2.0;
        let k = 21.0 * s;
        let mouse = self.mouse;
        let near = |x: f32| mouse.is_some_and(|m| (m.0 - x).abs() < 110.0 * s && (m.1 - my).abs() < 200.0 * s);
        for (h, g, x) in [(Hit::SidePrev, glyph::LEFT, l.canvas.left + 34.0 * s), (Hit::SideNext, glyph::RIGHT, l.canvas.right - 34.0 * s)] {
            let r = rect(x - k, my - k, k * 2.0, k * 2.0);
            let a = hoverfx::mix(&r, near(x) && matches!(self.press, Press::None | Press::Button(_)), 0.0, 1.0);
            if a < 0.02 {
                continue;
            }
            let c = &Ctx { alpha: c.alpha * a, ..*c };
            self.glass(c, r, k);
            if self.hot(h) {
                c.white(0.10);
                c.fill_round(r, k);
            }
            c.white(0.92);
            put(c.d2d, &c.fonts.icon, c.brush, g, r);
            self.hit(h, r);
        }
    }

    // ---------- miniaturas ----------

    fn thumbs_row(&mut self, c: &Ctx, r: D2D_RECT_F) {
        let s = c.scale;
        let step = (THUMB + 6.0) * s;
        let k = THUMB * s;
        let top = r.top + (r.bottom - r.top - k) / 2.0;
        let mid = (r.left + r.right) / 2.0;
        // A foto atual fica no meio; perto das pontas, encosta.
        let total = self.files.len() as f32 * step - 6.0 * s;
        let x0 = mid - self.strip_at * step - k / 2.0;
        let x0 = if total <= r.right - r.left - 16.0 * s { mid - total / 2.0 } else { x0.min(r.left + 8.0 * s).max(r.right - 8.0 * s - total) };
        self.strip_x0 = x0;
        unsafe { c.d2d.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        let first = (((r.left - x0) / step).floor().max(0.0)) as usize;
        let last = ((((r.right - x0) / step).ceil().max(0.0)) as usize).min(self.files.len());
        self.tick += 1;
        let mut jobs = Vec::new();
        for i in first..last {
            let b = rect(x0 + i as f32 * step, top, k, k);
            let current = i == self.index;
            let right = self.compare.is_some() && self.pics[1].as_ref().is_some_and(|p| self.files.get(i) == Some(&p.path));
            let path = self.files[i].clone();
            let a = hoverfx::mix(&b, self.hot(Hit::Thumb(i as u32)), if current { 1.0 } else { 0.62 }, 1.0);
            c.white(0.06);
            c.fill_round(b, 6.0 * s);
            match self.thumbs.get_mut(&path) {
                Some((Some(im), used)) => {
                    *used = self.tick;
                    // Preenche o quadrado, cortando o que sobra.
                    let z = (k / im.w).max(k / im.h);
                    let (sw, sh) = (k / z, k / z);
                    let src = rect((im.w - sw) / 2.0, (im.h - sh) / 2.0, sw, sh);
                    unsafe { c.d2d.DrawBitmap(&im.b, Some(&inside(b, s, s)), a * c.alpha, D2D1_INTERPOLATION_MODE_LINEAR, Some(&src), None) };
                }
                Some((None, used)) => {
                    *used = self.tick;
                    c.white(0.35);
                    put(c.d2d, &c.fonts.icon, c.brush, glyph::PICTURE, b);
                }
                None => jobs.push(PicJob { key: PicKey::File(path.clone(), 0), path, px: (k * 1.4) as u32, thumb: true, virt: false }),
            }
            if current || right {
                if right { c.white(0.75) } else { c.accent(1.0) }
                stroke(c, b, 6.0 * s, 2.2 * s);
            }
            self.hit(Hit::Thumb(i as u32), D2D_RECT_F { left: b.left - 3.0 * s, right: b.right + 3.0 * s, ..b });
        }
        unsafe { c.d2d.PopAxisAlignedClip() };
        // As do meio primeiro.
        jobs.sort_by_key(|j| self.files.iter().position(|f| *f == j.path).map_or(0, |i| i.abs_diff(self.index)));
        files::want(jobs);
        if self.thumbs.len() > 160 {
            let old = self.tick.saturating_sub(4);
            self.thumbs.retain(|_, t| t.1 >= old);
        }
    }

    // ---------- lado direito ----------

    fn side(&mut self, c: &Ctx, r: D2D_RECT_F) {
        let s = c.scale;
        if self.full.is_some() {
            if crate::appearance::light() { c.color(0.96, 0.965, 0.975, 0.96) } else { c.color(0.07, 0.075, 0.09, 0.94) }
            unsafe { c.d2d.FillRectangle(&r, c.brush) };
        }
        c.white(0.09);
        line(c, (r.left, r.top), (r.left, r.bottom), s.max(1.0));
        self.hit(Hit::Nothing, r);
        if self.panel.is_some() { self.edit_panel(c, r) } else { self.info_panel(c, r) }
    }

    fn info_panel(&mut self, c: &Ctx, r: D2D_RECT_F) {
        let s = c.scale;
        let Some(p) = &self.pics[0] else { return };
        let (x, w) = (r.left + 18.0 * s, r.right - r.left - 36.0 * s);
        let mut rows: Vec<(String, String)> = vec![("Nome".into(), p.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())];
        if let Some(m) = &p.meta {
            let mp = m.w as f64 * m.h as f64 / 1e6;
            rows.push(("Tamanho".into(), if mp >= 0.1 { format!("{} × {}  ({} MP)", m.w, m.h, format!("{mp:.1}").replace('.', if comma() { "," } else { "." })) } else { format!("{} × {}", m.w, m.h) }));
            rows.push(("Tipo".into(), m.format.clone()));
        }
        rows.push(("Arquivo".into(), size_text(p.bytes)));
        rows.push(("Pasta".into(), p.path.parent().map(|d| d.display().to_string()).unwrap_or_default()));
        let hist = p.hist.clone();
        let info = self.info.as_ref().filter(|i| i.0 == p.path);
        if let Some(i) = info {
            rows.extend(i.1.iter().cloned());
        }
        let place = info.and_then(|i| i.2);
        let mut y = r.top + 14.0 * s - self.side_scroll;
        unsafe { c.d2d.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
        if let Some(h) = hist {
            self.title(c, "Luz da foto", x, y, w);
            y += 24.0 * s;
            self.graph(c, &h, rect(x, y, w, 64.0 * s));
            y += 78.0 * s;
        }
        for (k, v) in &rows {
            self.title(c, k, x, y, w);
            let wide: Vec<u16> = v.encode_utf16().collect();
            let mut tall = 18.0 * s;
            if let Ok(t) = unsafe { self.gpu.dwrite.CreateTextLayout(&wide, &c.fonts.body, w, 200.0 * s) } {
                let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                c.white(0.92);
                unsafe {
                    let _ = t.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_EMERGENCY_BREAK);
                    let _ = t.SetParagraphAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                    let _ = t.GetMetrics(&mut m);
                    c.d2d.DrawTextLayout(Vector2 { x, y: y + 17.0 * s }, &t, c.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
                }
                tall = m.height;
            }
            y += tall + 28.0 * s;
        }
        if place.is_some() {
            self.pill(c, Hit::Map, "Ver no mapa", rect(x, y, w, 32.0 * s), false, false);
            y += 44.0 * s;
        }
        unsafe { c.d2d.PopAxisAlignedClip() };
        self.side_tall = y + self.side_scroll - r.top;
    }

    /// Quanto há de cada brilho, do escuro ao claro.
    fn graph(&self, c: &Ctx, h: &[u32; 256], r: D2D_RECT_F) {
        c.white(0.06);
        c.fill_round(r, 7.0 * c.scale);
        // As pontas (preto e branco puros) não achatam o resto.
        let top = h[2..254].iter().copied().max().unwrap_or(1).max(1) as f32;
        let n = 64;
        let w = (r.right - r.left - 8.0 * c.scale) / n as f32;
        for i in 0..n {
            let v = h[i * 4..i * 4 + 4].iter().copied().max().unwrap_or(0) as f32 / top;
            let t = v.min(1.0).sqrt() * (r.bottom - r.top - 8.0 * c.scale);
            c.accent(0.35 + 0.5 * i as f32 / n as f32);
            let x = r.left + 4.0 * c.scale + i as f32 * w;
            unsafe { c.d2d.FillRectangle(&D2D_RECT_F { left: x, top: r.bottom - 4.0 * c.scale - t, right: x + w * 0.86, bottom: r.bottom - 4.0 * c.scale }, c.brush) };
        }
    }

    fn edit_panel(&mut self, c: &Ctx, r: D2D_RECT_F) {
        let s = c.scale;
        let Some(tab) = self.panel else { return };
        let (x, w) = (r.left + 16.0 * s, r.right - r.left - 32.0 * s);
        // Abas.
        let tw = (w - 12.0 * s) / 4.0;
        for (i, (t, g, name)) in [(Tab::Crop, icon::CROP, "Cortar"), (Tab::Light, icon::LIGHT, "Luz e cor"), (Tab::Draw, icon::DRAW, "Desenhar"), (Tab::Size, icon::SIZE, "Tamanho")].into_iter().enumerate() {
            let b = rect(x + i as f32 * (tw + 4.0 * s), r.top + 8.0 * s, tw, 50.0 * s);
            let on = tab == t;
            let a = hoverfx::mix(&b, self.hot(Hit::Tab(t)), 0.0, 0.10);
            if on {
                c.accent(0.32);
                c.fill_round(b, 9.0 * s);
            }
            c.white(a);
            c.fill_round(b, 9.0 * s);
            c.white(if on { 0.98 } else { 0.70 });
            put(c.d2d, &c.fonts.icon, c.brush, g, D2D_RECT_F { bottom: b.top + 31.0 * s, ..b });
            put(c.d2d, &c.fonts.small_center, c.brush, name, D2D_RECT_F { top: b.top + 28.0 * s, bottom: b.bottom - 3.0 * s, ..b });
            self.hit(Hit::Tab(t), b);
        }
        // Rodapé fixo: desfazer, ver o original, salvar.
        let foot = r.bottom - 92.0 * s;
        let body = D2D_RECT_F { left: r.left, top: r.top + 66.0 * s, right: r.right, bottom: foot };
        unsafe { c.d2d.PushAxisAlignedClip(&body, D2D1_ANTIALIAS_MODE_ALIASED) };
        let before = self.hits.len();
        let y = body.top + 6.0 * s - self.side_scroll;
        let end = match tab {
            Tab::Crop => self.tab_crop(c, x, y, w),
            Tab::Light => self.tab_light(c, x, y, w),
            Tab::Draw => self.tab_draw(c, x, y, w),
            Tab::Size => self.tab_size(c, x, y, w),
        };
        self.side_tall = end + self.side_scroll - body.top + 98.0 * s;
        unsafe { c.d2d.PopAxisAlignedClip() };
        // O que rolou para fora não recebe clique.
        let mut kept = self.hits.split_off(before);
        kept.retain_mut(|(_, b)| match overlap(b, &body) {
            Some(o) => {
                *b = o;
                true
            }
            None => false,
        });
        self.hits.extend(kept);
        c.white(0.09);
        line(c, (r.left, foot), (r.right, foot), s.max(1.0));
        let y = foot + 9.0 * s;
        let b = BTN * s;
        self.button(c, Hit::Undo, icon::UNDO, rect(x, y, b, b), !self.undo.is_empty(), false);
        self.button(c, Hit::Redo, icon::REDO, rect(x + b + 4.0 * s, y, b, b), !self.redo.is_empty(), false);
        let changed = self.edit.changed();
        let left = x + (b + 4.0 * s) * 2.0 + 4.0 * s;
        let half = (x + w - left - 6.0 * s) / 2.0;
        if changed {
            self.pill(c, Hit::Before, "Ver original", rect(left, y + 3.0 * s, half, 30.0 * s), false, self.before);
            self.pill(c, Hit::Reset, "Zerar", rect(left + half + 6.0 * s, y + 3.0 * s, half, 30.0 * s), false, false);
        }
        let y = y + b + 6.0 * s;
        let more = 34.0 * s;
        self.pill(c, Hit::Done, "Fechar", rect(x, y, 82.0 * s, 32.0 * s), false, false);
        let sx = x + 88.0 * s;
        let save = rect(sx, y, x + w - sx - more - 2.0 * s, 32.0 * s);
        if self.dirty_edit() && !self.saving {
            self.pill(c, Hit::SaveCopy, "Salvar cópia", save, true, false);
            let m = rect(x + w - more, y, more, 32.0 * s);
            self.pill(c, Hit::SaveMenu, "", m, true, false);
            c.on_accent(0.95);
            put(c.d2d, &c.fonts.small_icon, c.brush, icon::DOWN, m);
        } else {
            c.white(0.05);
            c.fill_round(D2D_RECT_F { right: x + w, ..save }, 9.0 * s);
            c.white(0.35);
            put(c.d2d, &c.fonts.body_center, c.brush, if self.saving { "Salvando…" } else { "Nada para salvar" }, D2D_RECT_F { right: x + w, ..save });
        }
    }

    /// Botões iguais lado a lado; devolve onde termina.
    #[allow(clippy::too_many_arguments)]
    fn grid(&mut self, c: &Ctx, items: &[(Hit, &str, bool)], per: usize, x: f32, y: f32, w: f32, h: f32) -> f32 {
        let gap = 6.0 * c.scale;
        let bw = (w - gap * (per - 1) as f32) / per as f32;
        for (i, (hit, name, on)) in items.iter().enumerate() {
            self.pill(c, *hit, name, rect(x + (i % per) as f32 * (bw + gap), y + (i / per) as f32 * (h + gap), bw, h), false, *on);
        }
        y + items.len().div_ceil(per) as f32 * (h + gap)
    }

    fn tab_crop(&mut self, c: &Ctx, x: f32, y: f32, w: f32) -> f32 {
        let s = c.scale;
        self.title(c, "Proporção", x, y, w);
        let items: Vec<_> = ASPECTS.iter().enumerate().map(|(i, a)| (Hit::Aspect(i as u8), a.0, self.aspect == i as u8)).collect();
        let mut y = self.grid(c, &items, 3, x, y + 22.0 * s, w, 30.0 * s) + 10.0 * s;
        self.slider(c, Sl::Angle, "Endireitar", rect(x, y, w, 40.0 * s));
        y += 50.0 * s;
        self.title(c, "Girar e espelhar", x, y, w);
        y += 22.0 * s;
        let k = (w - 18.0 * s) / 4.0;
        for (i, (h, g)) in [(Hit::TurnLeft, "esquerda"), (Hit::TurnRight, ""), (Hit::Mirror, "espelhar"), (Hit::MirrorDown, "")].into_iter().enumerate() {
            let b = rect(x + i as f32 * (k + 6.0 * s), y, k, 38.0 * s);
            self.pill(c, h, "", b, false, false);
            c.white(0.92);
            match (h, g) {
                (Hit::TurnRight, _) => put(c.d2d, &c.fonts.icon, c.brush, icon::TURN, b),
                (Hit::MirrorDown, _) => unsafe {
                    // O de espelhar, deitado.
                    let (cx, cy) = ((b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0);
                    c.d2d.SetTransform(&Matrix3x2 { m11: 0.0, m12: 1.0, m21: 1.0, m22: 0.0, m31: cx - cy, m32: cy - cx });
                    self.own_icon(c, "espelhar", b);
                    c.d2d.SetTransform(&Matrix3x2::identity());
                },
                _ => self.own_icon(c, g, b),
            }
        }
        y += 50.0 * s;
        if let Some(m) = self.pics[0].as_ref().and_then(|p| p.meta.as_ref()) {
            let (a, b) = self.edit.natural(m.w, m.h);
            c.white(0.55);
            raw(c.d2d, &c.fonts.small, c.brush, &format!("{a} × {b}"), rect(x, y, w, 18.0 * s));
        }
        y + 24.0 * s
    }

    fn tab_light(&mut self, c: &Ctx, x: f32, y: f32, w: f32) -> f32 {
        let s = c.scale;
        self.pill(c, Hit::Auto, "Melhorar sozinho", rect(x, y, w, 32.0 * s), true, false);
        let mut y = y + 44.0 * s;
        self.title(c, "Estilo", x, y, w);
        let items: Vec<_> = Filter::ALL.iter().enumerate().map(|(i, f)| (Hit::Filter(i as u8), f.name(), self.edit.tone.filter == *f)).collect();
        y = self.grid(c, &items, 2, x, y + 22.0 * s, w, 28.0 * s) + 8.0 * s;
        for (k, name) in [
            (Sl::Light, "Brilho"),
            (Sl::Contrast, "Contraste"),
            (Sl::Highlights, "Partes claras"),
            (Sl::Shadows, "Sombras"),
            (Sl::Whites, "Brancos"),
            (Sl::Blacks, "Pretos"),
            (Sl::Warmth, "Temperatura"),
            (Sl::Tint, "Matiz"),
            (Sl::Saturation, "Cor"),
            (Sl::Sharp, "Nitidez"),
            (Sl::Vignette, "Cantos escuros"),
        ] {
            self.slider(c, k, name, rect(x, y, w, 40.0 * s));
            y += 44.0 * s;
        }
        y + 6.0 * s
    }

    fn tab_draw(&mut self, c: &Ctx, x: f32, y: f32, w: f32) -> f32 {
        let s = c.scale;
        self.title(c, "Ferramenta", x, y, w);
        let mut y = y + 22.0 * s;
        let per = 4;
        let gap = 6.0 * s;
        let bw = (w - gap * (per - 1) as f32) / per as f32;
        for (i, (t, name)) in TOOLS.iter().enumerate() {
            let b = rect(x + (i % per) as f32 * (bw + gap), y + (i / per) as f32 * (54.0 * s), bw, 48.0 * s);
            self.pill(c, Hit::Tool(i as u8), "", b, false, self.tool == *t);
            c.white(0.92);
            self.tool_icon(c, *t, rect(b.left, b.top + 2.0 * s, bw, 28.0 * s));
            c.white(0.70);
            put(c.d2d, &c.fonts.small_center, c.brush, name, D2D_RECT_F { top: b.top + 28.0 * s, bottom: b.bottom - 2.0 * s, left: b.left + s, right: b.right - s });
        }
        y += TOOLS.len().div_ceil(per) as f32 * 54.0 * s + 6.0 * s;
        let picked = self.picked.and_then(|i| self.edit.marks.get(i)).cloned();
        let tool = picked.as_ref().map(|m| m.tool).or(self.tool);
        if tool != Some(Tool::Mosaic) {
            self.title(c, "Cor", x, y, w);
            y += 24.0 * s;
            let k = 26.0 * s;
            let step = (w - k) / 7.0;
            for (i, col) in COLORS.iter().enumerate() {
                let b = rect(x + i as f32 * step, y, k, k);
                let on = self.ink == *col;
                let r = if on { b } else { inside(b, 3.0 * s, 3.0 * s) };
                c.color(col[0], col[1], col[2], 1.0);
                c.fill_round(r, (r.right - r.left) / 2.0);
                c.white(if on { 0.95 } else { 0.22 });
                stroke(c, r, (r.right - r.left) / 2.0, if on { 2.2 } else { 1.0 } * s);
                self.hit(Hit::Color(i as u8), b);
            }
            y += 38.0 * s;
        }
        if tool != Some(Tool::Cover) {
            let name = match tool {
                Some(Tool::Text) => "Tamanho da letra",
                Some(Tool::Mosaic) => "Tamanho dos quadradinhos",
                _ => "Grossura",
            };
            self.slider(c, if tool == Some(Tool::Text) { Sl::Letter } else { Sl::Thick }, name, rect(x, y, w, 40.0 * s));
            y += 50.0 * s;
        }
        if matches!(tool, Some(Tool::Box | Tool::Oval | Tool::Text)) {
            self.pill(c, Hit::Fill, if tool == Some(Tool::Text) { "Fundo colorido" } else { "Preenchido" }, rect(x, y, w, 30.0 * s), false, self.fill);
            y += 40.0 * s;
        }
        if tool == Some(Tool::Text) {
            self.title(c, "Texto", x, y, w);
            y += 20.0 * s;
            let r = rect(x, y, w, 64.0 * s);
            let k = 1.0 / s;
            let dip = D2D_RECT_F { left: r.left * k, top: r.top * k, right: r.right * k, bottom: r.bottom * k };
            let (focus, hot) = (self.typing == Some(Field::Text), self.hot(Hit::Field(Field::Text)));
            self.words.draw(c, &self.gpu.dwrite, &c.fonts.body, dip, focus, hot);
            self.hit(Hit::Field(Field::Text), r);
            y += 74.0 * s;
        }
        if picked.is_some() {
            self.pill(c, Hit::Unmark, "Apagar este desenho", rect(x, y, w, 30.0 * s), false, false);
            y += 40.0 * s;
        }
        let hint = match (tool, picked.is_some()) {
            (_, true) => "Arraste para mover; puxe as pontas para mudar o tamanho.",
            (None, _) => "Clique num desenho para mudar ou apagar.",
            (Some(Tool::Text), _) => "Escreva acima e clique na foto.",
            (Some(Tool::Number), _) => "Cada clique põe o próximo número.",
            (Some(Tool::Mosaic | Tool::Cover), _) => "O que ficar embaixo não vai para a foto salva.",
            _ => "Arraste na foto. Shift deixa reto.",
        };
        c.white(0.48);
        let text = tr(hint).into_owned();
        let wide: Vec<u16> = text.encode_utf16().collect();
        if let Ok(t) = unsafe { self.gpu.dwrite.CreateTextLayout(&wide, &c.fonts.small, w, 40.0 * s) } {
            unsafe {
                let _ = t.SetWordWrapping(windows::Win32::Graphics::DirectWrite::DWRITE_WORD_WRAPPING_WRAP);
                let _ = t.SetParagraphAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
                c.d2d.DrawTextLayout(Vector2 { x, y }, &t, c.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            }
        }
        y + 42.0 * s
    }

    fn tool_icon(&self, c: &Ctx, t: Option<Tool>, r: D2D_RECT_F) {
        let s = c.scale;
        let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let w = 1.6 * s;
        match t {
            None => put(c.d2d, &c.fonts.icon, c.brush, icon::SELECT, r),
            Some(Tool::Pen) => put(c.d2d, &c.fonts.icon, c.brush, icon::EDIT, r),
            Some(Tool::Marker) => put(c.d2d, &c.fonts.icon, c.brush, "\u{E7E6}", r),
            Some(Tool::Line) => line(c, (x - 7.0 * s, y + 6.0 * s), (x + 7.0 * s, y - 6.0 * s), w),
            Some(Tool::Arrow) => {
                line(c, (x - 7.0 * s, y + 6.0 * s), (x + 7.0 * s, y - 6.0 * s), w);
                line(c, (x + 7.0 * s, y - 6.0 * s), (x + 0.5 * s, y - 6.0 * s), w);
                line(c, (x + 7.0 * s, y - 6.0 * s), (x + 7.0 * s, y + 0.5 * s), w);
            }
            Some(Tool::Box) => stroke(c, rect(x - 8.0 * s, y - 6.0 * s, 16.0 * s, 12.0 * s), 2.0 * s, w),
            Some(Tool::Oval) => stroke(c, rect(x - 7.0 * s, y - 7.0 * s, 14.0 * s, 14.0 * s), 7.0 * s, w),
            Some(Tool::Text) => put(c.d2d, &c.fonts.icon, c.brush, icon::TEXT, r),
            Some(Tool::Number) => {
                stroke(c, rect(x - 7.5 * s, y - 7.5 * s, 15.0 * s, 15.0 * s), 7.5 * s, w);
                raw(c.d2d, &c.fonts.small_center, c.brush, "1", r);
            }
            Some(Tool::Mosaic) => {
                for i in 0..9 {
                    if i % 2 == 0 {
                        let k = 5.0 * s;
                        unsafe { c.d2d.FillRectangle(&rect(x - 7.5 * s + (i % 3) as f32 * k, y - 7.5 * s + (i / 3) as f32 * k, k, k), c.brush) };
                    }
                }
            }
            Some(Tool::Cover) => c.fill_round(rect(x - 9.0 * s, y - 4.0 * s, 18.0 * s, 8.0 * s), s),
        }
    }

    fn tab_size(&mut self, c: &Ctx, x: f32, y: f32, w: f32) -> f32 {
        let s = c.scale;
        let half = (w - 40.0 * s) / 2.0;
        self.title(c, "Largura", x, y, half);
        self.title(c, "Altura", x + half + 40.0 * s, y, half);
        let y = y + 20.0 * s;
        for (i, f) in [Field::Wide, Field::Tall].into_iter().enumerate() {
            let r = rect(x + i as f32 * (half + 40.0 * s), y, half, 32.0 * s);
            let k = 1.0 / s;
            let dip = D2D_RECT_F { left: r.left * k, top: r.top * k, right: r.right * k, bottom: r.bottom * k };
            let (focus, hot) = (self.typing == Some(f), self.hot(Hit::Field(f)));
            let edit = if i == 0 { &mut self.wide } else { &mut self.tall };
            edit.draw(c, &self.gpu.dwrite, &c.fonts.body, dip, focus, hot);
            self.hit(Hit::Field(f), r);
        }
        self.button(c, Hit::Lock, if self.locked { icon::LOCK } else { icon::UNLOCK }, rect(x + half + 4.0 * s, y, 32.0 * s, 32.0 * s), true, self.locked);
        let mut y = y + 46.0 * s;
        self.title(c, "Medidas prontas", x, y, w);
        let items: Vec<_> = SIZES.iter().enumerate().map(|(i, z)| (Hit::Size(i as u8), z.0, false)).collect();
        y = self.grid(c, &items, 3, x, y + 22.0 * s, w, 30.0 * s) + 8.0 * s;
        if let Some(m) = self.pics[0].as_ref().and_then(|p| p.meta.as_ref()) {
            let (a, b) = self.edit.output(m.w, m.h);
            c.white(0.55);
            raw(c.d2d, &c.fonts.small, c.brush, &crate::text::trf("A foto salva terá {} pixels.", &format!("{a} × {b}")), rect(x, y, w, 18.0 * s));
        }
        y + 26.0 * s
    }

    // ---------- por cima da foto ----------

    fn crop_frame(&mut self, c: &Ctx) {
        let Some(m) = self.pics[0].as_ref().and_then(|p| p.meta.as_ref()) else { return };
        let s = c.scale;
        let v = self.edit.view(m.w as f32, m.h as f32);
        let to = self.to_screen(0);
        let canvas = self.canvas_of(0);
        let r = on_screen(&to, &v);
        // Escurece o que vai sair.
        c.color(0.0, 0.0, 0.0, 0.56);
        let a = canvas;
        let (x, y) = (|v: f32| crate::sys::limit(v, a.left, a.right), |v: f32| crate::sys::limit(v, a.top, a.bottom));
        let inner = D2D_RECT_F { left: x(r.left), top: y(r.top), right: x(r.right), bottom: y(r.bottom) };
        unsafe {
            for b in [
                D2D_RECT_F { bottom: inner.top, ..a },
                D2D_RECT_F { top: inner.bottom, ..a },
                D2D_RECT_F { left: a.left, top: inner.top, right: inner.left, bottom: inner.bottom },
                D2D_RECT_F { left: inner.right, top: inner.top, right: a.right, bottom: inner.bottom },
            ] {
                c.d2d.FillRectangle(&b, c.brush);
            }
            c.d2d.PushAxisAlignedClip(&a, D2D1_ANTIALIAS_MODE_ALIASED);
        }
        // Terços: ajudam a enquadrar.
        let active = matches!(self.press, Press::Crop { .. }) || self.down(Hit::Slide(Sl::Angle));
        c.color(1.0, 1.0, 1.0, if active { 0.55 } else { 0.24 });
        let n = if self.down(Hit::Slide(Sl::Angle)) { 9 } else { 3 };
        for i in 1..n {
            let k = i as f32 / n as f32;
            let (x, y) = (r.left + (r.right - r.left) * k, r.top + (r.bottom - r.top) * k);
            line(c, (x, r.top), (x, r.bottom), s.max(1.0));
            line(c, (r.left, y), (r.right, y), s.max(1.0));
        }
        c.color(1.0, 1.0, 1.0, 0.95);
        stroke(c, r, 0.0, 1.5 * s);
        let (k, t) = (18.0 * s, 4.0 * s);
        for (px, dx) in [(r.left, 1.0), (r.right, -1.0)] {
            for (py, dy) in [(r.top, 1.0), (r.bottom, -1.0)] {
                line(c, (px - dx * t / 2.0, py), (px + dx * k, py), t);
                line(c, (px, py - dy * t / 2.0), (px, py + dy * k), t);
            }
        }
        let (mx, my) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        line(c, (mx - k / 2.0, r.top), (mx + k / 2.0, r.top), t);
        line(c, (mx - k / 2.0, r.bottom), (mx + k / 2.0, r.bottom), t);
        line(c, (r.left, my - k / 2.0), (r.left, my + k / 2.0), t);
        line(c, (r.right, my - k / 2.0), (r.right, my + k / 2.0), t);
        unsafe { c.d2d.PopAxisAlignedClip() };
    }

    /// Contorno e pontas do desenho escolhido.
    fn selection(&mut self, c: &Ctx) {
        let Some(m) = self.picked.and_then(|i| self.edit.marks.get(i)) else { return };
        let to = self.to_screen(0);
        let s = c.scale;
        let mut b = m.bounds();
        if m.tool == Tool::Text {
            b = self.text_box(m);
        }
        let r = on_screen(&to, &b);
        c.accent(0.95);
        stroke(c, inside(r, -6.0 * s, -6.0 * s), 4.0 * s, 1.4 * s);
        if Mark::two_points(m.tool) {
            for p in [m.pts[0], m.pts[m.pts.len() - 1]] {
                let p = to.at(p);
                let k = 6.0 * s;
                c.color(1.0, 1.0, 1.0, 1.0);
                c.fill_round(rect(p.0 - k, p.1 - k, k * 2.0, k * 2.0), k);
                c.accent(1.0);
                stroke(c, rect(p.0 - k, p.1 - k, k * 2.0, k * 2.0), k, 2.0 * s);
            }
        }
    }

    fn toast_box(&mut self, c: &Ctx, l: &Layout) {
        let Some(t) = &self.toast else { return };
        let s = c.scale;
        let age = t.at.elapsed().as_secs_f32();
        let left = t.secs - age;
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        let a = (age / 0.16).min(1.0) * (left / 0.25).min(1.0);
        if a < 1.0 {
            self.wake_soon = true;
        }
        let (text, action) = (t.text.clone(), t.act.as_ref().map(|a| a.name()));
        let c = &Ctx { alpha: a, ..*c };
        let aw = action.map_or(0.0, |n| self.text_w(&c.fonts.body, &tr(n)) + 26.0 * s);
        let tw = self.text_w(&c.fonts.body, &text).min(l.canvas.right - l.canvas.left - 80.0 * s - aw);
        let w = tw + 36.0 * s + aw;
        let mid = (l.canvas.left + l.canvas.right) / 2.0;
        let bottom = l.strip.map_or(self.size.1, |r| r.top) - if self.ui > 0.01 { 66.0 } else { 24.0 } * s;
        let b = rect(mid - w / 2.0, bottom - 40.0 * s + (1.0 - a) * 8.0 * s, w, 38.0 * s);
        self.glass(c, b, 19.0 * s);
        c.white(0.94);
        raw(c.d2d, &c.fonts.body, c.brush, &text, D2D_RECT_F { left: b.left + 18.0 * s, right: b.left + 20.0 * s + tw, ..b });
        if let Some(n) = action {
            self.pill(c, Hit::Toast, n, D2D_RECT_F { left: b.right - aw - 5.0 * s, top: b.top + 5.0 * s, right: b.right - 5.0 * s, bottom: b.bottom - 5.0 * s }, true, false);
        }
    }

    fn shade_all(&mut self, c: &Ctx) {
        let (w, h) = self.size;
        c.color(0.0, 0.0, 0.0, 0.45);
        unsafe { c.d2d.FillRectangle(&rect(0.0, 0.0, w, h), c.brush) };
        // Nada atrás recebe clique.
        self.hits.clear();
        self.hit(Hit::Outside, rect(0.0, 0.0, w, h));
    }

    fn ask_box(&mut self, c: &Ctx) {
        self.shade_all(c);
        let s = c.scale;
        let (w, h) = self.size;
        const ANSWERS: [(Hit, &str, bool); 3] = [(Hit::LeaveStay, "Voltar", false), (Hit::LeaveLose, "Não salvar", false), (Hit::LeaveSave, "Salvar cópia", true)];
        // Os três botões iguais, com lugar para o texto maior (há idiomas bem compridos).
        let bw = ANSWERS.iter().map(|a| self.text_w(&c.fonts.body, &tr(a.1)) + 28.0 * s).fold(332.0 / 3.0 * s, f32::max);
        let bx = bw * 3.0 + 48.0 * s;
        let b = rect((w - bx) / 2.0, h / 2.0 - 72.0 * s, bx, 144.0 * s);
        self.glass(c, b, 16.0 * s);
        self.hit(Hit::Nothing, b);
        c.white(0.96);
        put(c.d2d, &c.fonts.lyric, c.brush, "Salvar as mudanças?", rect(b.left, b.top + 18.0 * s, bx, 26.0 * s));
        c.white(0.60);
        put(c.d2d, &c.fonts.body_center, c.brush, "A foto original continua como está.", rect(b.left, b.top + 46.0 * s, bx, 20.0 * s));
        for (i, (hit, t, strong)) in ANSWERS.into_iter().enumerate() {
            self.pill(c, hit, t, rect(b.left + 16.0 * s + i as f32 * (bw + 8.0 * s), b.bottom - 50.0 * s, bw, 34.0 * s), strong, false);
        }
    }

    fn help_box(&mut self, c: &Ctx) {
        const KEYS: [(&str, &str); 18] = [
            ("← →", "Foto anterior e próxima"),
            ("+  −", "Aproximar e afastar"),
            ("0", "Caber na janela"),
            ("1", "Tamanho real"),
            ("R  /  L", "Girar para a direita ou esquerda"),
            ("H  /  V", "Espelhar"),
            ("E", "Editar"),
            ("C", "Cortar"),
            ("O", "Ver o original (segurar)"),
            ("I", "Dados da foto"),
            ("T", "Miniaturas"),
            ("F11", "Tela cheia"),
            ("F5", "Apresentação"),
            ("Del", "Mandar para a lixeira"),
            ("Ctrl+S", "Salvar cópia"),
            ("Ctrl+C", "Copiar a imagem"),
            ("Ctrl+Z  /  Ctrl+Y", "Desfazer e refazer"),
            ("Ctrl+P", "Imprimir"),
        ];
        self.shade_all(c);
        let s = c.scale;
        let (w, h) = self.size;
        let (bw, row) = (620.0 * s, 27.0 * s);
        let bh = 9.0 * row + 72.0 * s;
        let b = rect(w / 2.0 - bw / 2.0, h / 2.0 - bh / 2.0, bw, bh);
        self.glass(c, b, 16.0 * s);
        c.white(0.96);
        put(c.d2d, &c.fonts.lyric, c.brush, "Atalhos", rect(b.left, b.top + 14.0 * s, bw, 26.0 * s));
        for (i, (k, what)) in KEYS.iter().enumerate() {
            let x = b.left + 22.0 * s + (i / 9) as f32 * (bw / 2.0 - 8.0 * s);
            let y = b.top + 52.0 * s + (i % 9) as f32 * row;
            let kw = (self.text_w(&c.fonts.small_center, k) + 14.0 * s).max(26.0 * s);
            let r = rect(x, y + 3.0 * s, kw, 20.0 * s);
            c.white(0.12);
            c.fill_round(r, 5.0 * s);
            c.white(0.92);
            raw(c.d2d, &c.fonts.small_center, c.brush, k, r);
            c.white(0.75);
            put(c.d2d, &c.fonts.body, c.brush, what, D2D_RECT_F { left: x + kw + 10.0 * s, top: y, right: x + bw / 2.0 - 26.0 * s, bottom: y + row });
        }
    }

    /// Caixa do texto medida de verdade (pixels do quadro).
    pub(super) fn text_box(&self, m: &Mark) -> Rc {
        let b = m.bounds();
        let size = self.painter.as_ref().and_then(|p| p.pens.text(&m.text, m.size).ok()).map(|l| {
            let mut t = Default::default();
            unsafe {
                let _ = l.GetMetrics(&mut t);
            }
            (t.width.max(m.size * 0.4), t.height)
        });
        size.map_or(b, |(w, h)| Rc { w, h, ..b })
    }

    // ---------- posição ----------

    /// O quadro inteiro (na hora de cortar aparece tudo).
    pub(super) fn whole_frame(&self) -> Rc {
        let Some(m) = self.pics[0].as_ref().and_then(|p| p.meta.as_ref()) else { return Rc { x: 0.0, y: 0.0, w: 1.0, h: 1.0 } };
        let (w, h) = self.edit.frame(m.w as f32, m.h as f32);
        Rc { x: 0.0, y: 0.0, w, h }
    }

    /// O que aparece de cada foto, em pixels do quadro.
    pub(super) fn view_of(&self, slot: usize) -> Rc {
        let Some(m) = self.pics[slot].as_ref().and_then(|p| p.meta.as_ref()) else { return Rc { x: 0.0, y: 0.0, w: 1.0, h: 1.0 } };
        if slot == 1 {
            return Rc { x: 0.0, y: 0.0, w: m.w as f32, h: m.h as f32 };
        }
        if self.panel == Some(Tab::Crop) { self.whole_frame() } else { self.edit.view(m.w as f32, m.h as f32) }
    }

    /// Zoom em que a foto cabe inteira.
    pub(super) fn fit_of(&self, slot: usize) -> f32 {
        let (c, v) = (self.canvas_of(slot), self.view_of(slot));
        // Um respiro em volta; em tela cheia e comparando, a foto usa tudo.
        let pad = if self.panel == Some(Tab::Crop) { 24.0 } else if self.full.is_some() || self.compare.is_some() { 0.0 } else { 10.0 } * self.s;
        let k = ((c.right - c.left - pad * 2.0) / v.w).min((c.bottom - c.top - pad * 2.0) / v.h).max(0.001);
        let vector = self.pics[slot].as_ref().and_then(|p| p.meta.as_ref()).is_some_and(|m| m.kind == Kind::Vector);
        if vector || self.compare.is_some() { k } else { k.min(1.0) }
    }

    /// Pixels da tela por pixel do quadro.
    pub(super) fn zoom_of(&self, slot: usize) -> f32 {
        if slot == 0 { self.zoom } else { self.zoom / self.fit_of(0) * self.fit_of(1) }
    }

    pub(super) fn to_screen(&self, slot: usize) -> Mat {
        let (c, v, z) = (self.canvas_of(slot), self.view_of(slot), self.zoom_of(slot));
        // As duas olham para o mesmo ponto (em proporção).
        let at = if slot == 0 {
            self.center
        } else {
            let a = self.view_of(0);
            (v.x + (self.center.0 - a.x) / a.w * v.w, v.y + (self.center.1 - a.y) / a.h * v.h)
        };
        let mut m = Mat::moved(-at.0, -at.1).then(&Mat::scaled(z)).then(&Mat::moved((c.left + c.right) / 2.0, (c.top + c.bottom) / 2.0));
        // Encaixa nos pixels da tela: sem isso a foto parada fica levemente borrada.
        if !self.moving {
            let p = m.at((v.x, v.y));
            m.e += p.0.round() - p.0;
            m.f += p.1.round() - p.1;
        }
        m
    }
}

pub(super) fn size_text(b: u64) -> String {
    let comma = |v: f64, u: &str| {
        let t = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
        format!("{} {u}", if comma() { t.replace('.', ",") } else { t })
    };
    match b {
        0..=1023 => format!("{b} B"),
        1024..=1_048_575 => comma(b as f64 / 1024.0, "KB"),
        _ => comma(b as f64 / 1_048_576.0, "MB"),
    }
}
