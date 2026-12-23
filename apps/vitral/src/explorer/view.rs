//! O desenho do explorador e o menu do botão direito.
//!
//! Primeiro monta a lista do que vai aparecer (só o que está à vista) e depois desenha tudo de
//! uma vez. Os nomes de arquivos passam por aqui sem tradução.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR};
use windows_numerics::Vector2;

use vitral_core::i18n::tr;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use super::model::{self, By, Entry, Place};
use super::work::{self, Op, PicJob, PicKey};
use super::*;
use crate::draw::{Ctx, rect};
use crate::hoverfx;

#[derive(Clone, Copy)]
enum Ink {
    Text(f32),
    Accent(f32),
    Rgb(f32, f32, f32, f32),
}

enum Cmd {
    Fill(D2D_RECT_F, f32, Ink),
    Stroke(D2D_RECT_F, f32, f32, Ink),
    Text(IDWriteTextLayout, f32, f32, Ink),
    Glyph(&'static str, bool, D2D_RECT_F, Ink),
    Image(ID2D1Bitmap1, D2D_RECT_F, f32),
    Edit(Box<TextEdit>, D2D_RECT_F, bool, bool, Which),
    Clip(D2D_RECT_F),
    Unclip,
    /// Opacidade de tudo o que vem depois.
    Alpha(f32),
}

#[derive(Clone, Copy, PartialEq)]
enum Which {
    Rename(u32),
    Path,
    Filter,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Font {
    Body,
    Small,
    SmallRight,
    Center,
    /// Nome embaixo do ícone: duas linhas.
    Under,
}

fn inset(r: D2D_RECT_F, x: f32, y: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left + x, top: r.top + y, right: r.right - x, bottom: r.bottom - y }
}

const PICTURES: [&str; 13] = ["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif", "jxr", "dds", "svg"];
const VIDEOS: [&str; 10] = ["mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "mpg", "mpeg", "3gp"];

fn has_thumb(ext: &str) -> bool {
    PICTURES.contains(&ext) || VIDEOS.contains(&ext) || ext == "pdf"
}

/// Data e hora curtas, no formato escolhido no Windows.
fn date_text(filetime: u64) -> String {
    use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    if filetime == 0 {
        return String::new();
    }
    let ft = FILETIME { dwLowDateTime: filetime as u32, dwHighDateTime: (filetime >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut d, mut t) = ([0u16; 64], [0u16; 64]);
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return String::new();
        }
        let nd = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&local), PCWSTR::null(), Some(&mut d), PCWSTR::null());
        let nt = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&local), PCWSTR::null(), Some(&mut t));
        let s = |b: &[u16], n: i32| String::from_utf16_lossy(&b[..(n - 1).max(0) as usize]);
        format!("{}  {}", s(&d, nd), s(&t, nt))
    }
}

pub(super) fn store_pic(e: &mut Explorer, key: PicKey, px: u32, image: Option<(u32, u32, Vec<u8>)>) {
    e.new_pics.push((key, px, image));
}

impl Explorer {
    fn text(&mut self, text: &str, font: Font, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        let mut k = DefaultHasher::new();
        (text, font, w as i32, h as i32).hash(&mut k);
        let k = k.finish();
        if let Some(l) = self.layouts.get(&k) {
            return Some(l.clone());
        }
        // Só o que apareceu há pouco fica guardado.
        if self.layouts.len() > 900 {
            self.layouts.clear();
        }
        let f = &self.win.fonts;
        let fmt = match font {
            Font::Body => &f.body,
            Font::Small | Font::Under => &f.small,
            Font::SmallRight => &f.small_right,
            Font::Center => &f.body_center,
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let l = unsafe { self.dwrite.CreateTextLayout(&wide, fmt, w.max(1.0), h.max(1.0)).ok()? };
        unsafe {
            if font == Font::Under {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK);
                let _ = l.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            } else if font == Font::SmallRight {
                let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 });
            }
        }
        self.layouts.insert(k, l.clone());
        Some(l)
    }

    fn width(&mut self, text: &str, font: Font) -> f32 {
        let h = 20.0 * self.s();
        self.text(text, font, 4000.0, h).map_or(0.0, |l| {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe {
                let _ = l.GetMetrics(&mut m);
            }
            m.widthIncludingTrailingWhitespace
        })
    }

    fn put(&mut self, out: &mut Vec<Cmd>, text: &str, font: Font, r: D2D_RECT_F, ink: Ink) {
        if let Some(l) = self.text(text, font, r.right - r.left, r.bottom - r.top) {
            out.push(Cmd::Text(l, r.left, r.top, ink));
        }
    }

    /// Botão com um símbolo; aceso com o mouse em cima, apagado quando não dá para usar.
    fn button(&mut self, out: &mut Vec<Cmd>, h: Hit, glyph: &'static str, r: D2D_RECT_F, enabled: bool, on: bool) {
        let hover = enabled && self.hover == Some(h);
        let down = matches!(self.press, Some(Press::Button(p)) if p == h);
        let a = hoverfx::mix(&r, hover, if on { 0.10 } else { 0.0 }, 0.13) + if down { 0.05 } else { 0.0 };
        if a > 0.0 {
            out.push(Cmd::Fill(r, 7.0 * self.s(), Ink::Text(a)));
        }
        out.push(Cmd::Glyph(glyph, false, r, Ink::Text(if enabled { 0.86 } else { 0.28 })));
        if enabled {
            self.hits.push((h, r));
        }
    }

    pub(super) fn frame(&mut self, gpu: &Gpu, quality: Quality) -> windows_core::Result<()> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;
        self.tick += 1;
        self.dirty = false;
        for (key, px, image) in std::mem::take(&mut self.new_pics) {
            let bmp = image.and_then(|(w, h, data)| crate::apps::bitmap_from_bgra_raw(gpu, w, h, &data));
            self.pics.insert(key, PicSlot { bmp, px, used: self.tick });
        }
        if self.pics.len() > MAX_PICS {
            let mut used: Vec<u32> = self.pics.values().map(|p| p.used).collect();
            used.sort_unstable();
            let cut = used[self.pics.len() - MAX_PICS * 3 / 4];
            self.pics.retain(|_, p| p.used >= cut);
        }
        // Rolagem: corre para o destino e chega devagar, igual em qualquer taxa de atualização.
        let d = self.target - self.scroll;
        if d.abs() > 0.5 {
            self.scroll += d * (1.0 - (-dt.max(0.004) * 17.0).exp());
            self.dirty = true;
        } else {
            self.scroll = self.target;
        }

        self.hits.clear();
        let mut out = Vec::with_capacity(256);
        self.frame_side(&mut out);
        self.frame_list(&mut out);
        self.frame_status(&mut out);
        self.frame_tools(&mut out);
        self.frame_tabs(&mut out);

        let (w, h) = self.win.size_px();
        let shape = ShapeRect { x: 0.0, y: 0.0, w, h };
        let cursor = self.mouse;
        let dwrite = self.dwrite.clone();
        let mut edits: Vec<(Which, Box<TextEdit>)> = Vec::new();
        let r = self.win.draw(gpu, None, quality, shape, cursor, |c0| paint(c0, &dwrite, out, &mut edits));
        for (which, t) in edits {
            match which {
                Which::Rename(i) => self.rename = Some((i, *t)),
                Which::Path => self.path_edit = Some(*t),
                Which::Filter => self.filter = *t,
            }
        }
        self.dirty |= hoverfx::busy();
        r
    }

    // ---------- abas ----------

    fn frame_tabs(&mut self, out: &mut Vec<Cmd>) {
        let s = self.s();
        let (w, _) = self.win.size_px();
        let bw = 42.0 * s;
        for (i, (h, g)) in [(Hit::Close, "\u{E8BB}"), (Hit::Max, if self.restore.is_some() { "\u{E923}" } else { "\u{E922}" }), (Hit::Min, "\u{E921}")].into_iter().enumerate() {
            let r = rect(w - 6.0 * s - bw * (i + 1) as f32, 6.0 * s, bw - 2.0 * s, 28.0 * s);
            let on = hoverfx::level(&r, self.hover == Some(h));
            if on > 0.0 {
                out.push(Cmd::Fill(r, 7.0 * s, if h == Hit::Close { Ink::Rgb(0.89, 0.22, 0.24, 0.9 * on) } else { Ink::Text(0.13 * on) }));
            }
            let ink = if h == Hit::Close && on > 0.5 { Ink::Rgb(1.0, 1.0, 1.0, 1.0) } else { Ink::Text(0.8) };
            out.push(Cmd::Glyph(g, true, r, ink));
            self.hits.push((h, r));
        }
        let room = w - 6.0 * s - bw * 3.0 - 10.0 * s - 34.0 * s - 40.0 * s;
        let n = self.tabs.len();
        let tw = (room / n as f32).clamp(44.0 * s, 210.0 * s);
        for i in 0..n {
            let r = rect(10.0 * s + tw * i as f32, 7.0 * s, tw - 4.0 * s, 30.0 * s);
            let now = i == self.tab;
            let hover = matches!(self.hover, Some(Hit::Tab(t) | Hit::TabClose(t)) if t == i);
            let drop = self.drop_on.as_ref().is_some_and(|d| d.1 == Hit::Tab(i));
            let a = if now { 0.13 } else { hoverfx::mix(&r, hover, 0.0, 0.07) };
            out.push(Cmd::Fill(r, 8.0 * s, if drop { Ink::Accent(0.45) } else { Ink::Text(a) }));
            let glyph = if self.tabs[i].place == Place::Home { "\u{E7F4}" } else { "\u{E8B7}" };
            out.push(Cmd::Glyph(glyph, false, rect(r.left + 6.0 * s, r.top, 22.0 * s, 30.0 * s), Ink::Text(if now { 0.85 } else { 0.5 })));
            let title = self.tabs[i].place.title();
            let close = (now || hover) && tw > 90.0 * s;
            let right = if close { 28.0 } else { 8.0 } * s;
            self.put(out, &title, Font::Body, D2D_RECT_F { left: r.left + 32.0 * s, right: r.right - right, ..r }, Ink::Text(if now { 0.96 } else { 0.62 }));
            self.hits.push((Hit::Tab(i), r));
            if close {
                self.button_small(out, Hit::TabClose(i), rect(r.right - 26.0 * s, r.top + 5.0 * s, 20.0 * s, 20.0 * s));
            }
        }
        let plus = rect(10.0 * s + tw * n as f32 + 2.0 * s, 8.0 * s, 28.0 * s, 28.0 * s);
        self.button(out, Hit::NewTab, "\u{E710}", plus, n < MAX_TABS, false);
    }

    fn button_small(&mut self, out: &mut Vec<Cmd>, h: Hit, r: D2D_RECT_F) {
        let a = hoverfx::mix(&r, self.hover == Some(h), 0.0, 0.18);
        out.push(Cmd::Fill(r, 6.0 * self.s(), Ink::Text(a)));
        out.push(Cmd::Glyph("\u{E8BB}", true, r, Ink::Text(0.75)));
        self.hits.push((h, r));
    }

    // ---------- barra do caminho ----------

    fn frame_tools(&mut self, out: &mut Vec<Cmd>) {
        let s = self.s();
        let (w, _) = self.win.size_px();
        let y = TABS_H * s + 4.0 * s;
        let bh = 32.0 * s;
        let (back, forward, up) = (!self.tabs[self.tab].back.is_empty(), !self.tabs[self.tab].forward.is_empty(), self.dir().is_some());
        let mut x = 10.0 * s;
        for (h, g, on) in [(Hit::Back, "\u{E72B}", back), (Hit::Forward, "\u{E72A}", forward), (Hit::Up, "\u{E74A}", up), (Hit::Refresh, "\u{E72C}", true)] {
            self.button(out, h, g, rect(x, y, 32.0 * s, bh), on, false);
            x += 34.0 * s;
        }
        let views = w - 10.0 * s - 68.0 * s;
        let search_w = (w * 0.24).clamp(150.0 * s, 260.0 * s);
        let home = self.dir().is_none();
        self.button(out, Hit::AsList, "\u{E8FD}", rect(views, y, 32.0 * s, bh), !home, !home && !self.grid);
        self.button(out, Hit::AsGrid, "\u{F0E2}", rect(views + 34.0 * s, y, 32.0 * s, bh), !home, !home && self.grid);
        let sr = rect(views - 8.0 * s - search_w, y, search_w, bh);
        let hover = self.hover == Some(Hit::Search);
        let filter = std::mem::replace(&mut self.filter, TextEdit::new("", false));
        out.push(Cmd::Edit(Box::new(filter), sr, self.filtering, hover, Which::Filter));
        self.hits.push((Hit::Search, sr));

        let bar = D2D_RECT_F { left: x + 4.0 * s, top: y, right: sr.left - 8.0 * s, bottom: y + bh };
        if let Some(t) = self.path_edit.take() {
            out.push(Cmd::Edit(Box::new(t), bar, true, true, Which::Path));
            return;
        }
        let a = hoverfx::mix(&bar, matches!(self.hover, Some(Hit::PathBox | Hit::Crumb(_))), 0.06, 0.09);
        out.push(Cmd::Fill(bar, 8.0 * s, Ink::Text(a)));
        self.hits.push((Hit::PathBox, bar));
        let Some(dir) = self.dir().map(Path::to_path_buf) else {
            let t = self.place().title();
            self.put(out, &t, Font::Body, inset(bar, 12.0 * s, 0.0), Ink::Text(0.9));
            return;
        };
        let parts = model::crumbs(&dir);
        let widths: Vec<f32> = parts.iter().map(|(n, _)| (self.width(n, Font::Body) + 14.0 * s).min(220.0 * s)).collect();
        let gap = 14.0 * s;
        // Não coube: some o começo, a pasta atual sempre aparece.
        let room = bar.right - bar.left - 40.0 * s;
        let mut first = parts.len() - 1;
        let mut used = widths[first];
        while first > 0 && used + widths[first - 1] + gap <= room {
            first -= 1;
            used += widths[first] + gap;
        }
        let mut x = bar.left + 4.0 * s;
        if first > 0 {
            self.put(out, "…", Font::Body, rect(x + 6.0 * s, bar.top, 14.0 * s, bh), Ink::Text(0.5));
            x += 20.0 * s;
        }
        for (i, (name, _)) in parts.iter().enumerate().skip(first) {
            let last = i + 1 == parts.len();
            let r = rect(x, bar.top + 3.0 * s, widths[i].min(bar.right - x - 4.0 * s), bh - 6.0 * s);
            let drop = self.drop_on.as_ref().is_some_and(|d| d.1 == Hit::Crumb(i));
            let on = hoverfx::level(&r, self.hover == Some(Hit::Crumb(i)));
            if drop || on > 0.0 {
                out.push(Cmd::Fill(r, 6.0 * s, if drop { Ink::Accent(0.45) } else { Ink::Text(0.12 * on) }));
            }
            self.put(out, name, Font::Body, D2D_RECT_F { left: r.left + 7.0 * s, right: r.right - 4.0 * s, ..r }, Ink::Text(if last { 0.96 } else { 0.62 }));
            self.hits.push((Hit::Crumb(i), r));
            x += widths[i];
            if !last {
                out.push(Cmd::Glyph("\u{E76C}", true, rect(x, bar.top, gap, bh), Ink::Text(0.4)));
                x += gap;
            }
        }
    }

    // ---------- lateral ----------

    fn frame_side(&mut self, out: &mut Vec<Cmd>) {
        let s = self.s();
        let (_, h) = self.win.size_px();
        let top = (TABS_H + TOOLS_H) * s;
        let area = rect(0.0, top, (SIDE_W - 6.0) * s, h - STATUS_H * s - top);
        let sections = self.side.iter().filter(|x| x.section.is_some()).count() as f32;
        let full = self.side.len() as f32 * 33.0 * s + sections * 30.0 * s + 8.0 * s;
        self.side_scroll = self.side_scroll.min((full - (area.bottom - area.top)).max(0.0));
        out.push(Cmd::Clip(area));
        let mut y = top + 2.0 * s - self.side_scroll;
        for i in 0..self.side.len() {
            if let Some(t) = self.side[i].section {
                self.put(out, &tr(t), Font::Small, rect(20.0 * s, y + 8.0 * s, 150.0 * s, 20.0 * s), Ink::Text(0.45));
                y += 30.0 * s;
            }
            let r = rect(10.0 * s, y, (SIDE_W - 20.0) * s, 31.0 * s);
            y += 33.0 * s;
            if r.bottom < area.top || r.top > area.bottom {
                continue;
            }
            let here = !self.side[i].trash && self.side[i].place == *self.place();
            let drop = self.drop_on.as_ref().is_some_and(|d| d.1 == Hit::Side(i));
            let a = hoverfx::mix(&r, self.hover == Some(Hit::Side(i)), if here { 0.11 } else { 0.0 }, if here { 0.14 } else { 0.07 });
            out.push(Cmd::Fill(r, 8.0 * s, if drop { Ink::Accent(0.45) } else { Ink::Text(a) }));
            if here {
                out.push(Cmd::Fill(rect(r.left, r.top + 8.0 * s, 3.0 * s, 15.0 * s), 1.5 * s, Ink::Accent(1.0)));
            }
            out.push(Cmd::Glyph(self.side[i].glyph, false, rect(r.left + 8.0 * s, r.top, 24.0 * s, 31.0 * s), if here { Ink::Accent(1.0) } else { Ink::Text(0.72) }));
            let name = self.side[i].name.clone();
            self.put(out, &name, Font::Body, D2D_RECT_F { left: r.left + 38.0 * s, right: r.right - 6.0 * s, ..r }, Ink::Text(if here { 0.98 } else { 0.8 }));
            let seen = D2D_RECT_F { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
            self.hits.push((Hit::Side(i), seen));
        }
        out.push(Cmd::Unclip);
        out.push(Cmd::Fill(rect((SIDE_W - 3.0) * s, top, s.max(1.0), h - top), 0.0, Ink::Text(0.07)));
    }

    // ---------- lista ----------

    /// Colunas da lista: onde cada uma começa (nome, data, tipo, tamanho) e o fim.
    fn columns(&self) -> [f32; 5] {
        let s = self.s();
        let a = self.area();
        let (l, r) = (a.left + 10.0 * s, a.right - 16.0 * s);
        let w = r - l;
        let size = 82.0 * s;
        // Janela estreita: some o tipo e depois a data.
        let kind = if w > 620.0 * s { 150.0 * s } else { 0.0 };
        let date = if w > 440.0 * s { 140.0 * s } else { 0.0 };
        [l, r - size - kind - date, r - size - kind, r - size, r]
    }

    fn kind_text(&self, e: &Entry) -> String {
        if e.dir {
            return tr("Pasta de arquivos").into_owned();
        }
        match self.kinds.get(e.ext()) {
            Some(k) => k.clone(),
            None if e.ext().is_empty() => tr("Arquivo").into_owned(),
            None => format!("{} {}", tr("Arquivo"), e.ext().to_uppercase()),
        }
    }

    /// A imagem deste item; pede em `jobs` o que ainda não chegou.
    fn picture(&mut self, i: u32, px: u32, big: bool, jobs: &mut Vec<PicJob>) -> Option<ID2D1Bitmap1> {
        let e = &self.entries[i as usize];
        let path = || e.full(self.dir());
        let ext = e.ext();
        let own = matches!(ext, "exe" | "lnk" | "ico" | "url" | "appref-ms" | "scr" | "msi");
        let thumb = big && has_thumb(ext) && !e.in_cloud();
        let key = if e.dir {
            if e.own_icon() || self.dir().is_none() { PicKey::File(path(), e.time) } else { PicKey::Folder }
        } else if own || thumb {
            PicKey::File(path(), e.time)
        } else {
            PicKey::Ext(ext.to_string())
        };
        let ready = self.pics.get_mut(&key).map(|p| {
            p.used = self.tick;
            (p.bmp.clone(), p.px >= px)
        });
        if ready.as_ref().is_none_or(|r| !r.1) && !jobs.iter().any(|j| j.key == key) {
            jobs.push(PicJob { path: self.entries[i as usize].full(self.dir()), key, px, thumb });
        }
        ready.and_then(|r| r.0)
    }

    fn put_picture(&mut self, out: &mut Vec<Cmd>, i: u32, bmp: Option<ID2D1Bitmap1>, r: D2D_RECT_F, faint: bool) {
        match bmp {
            Some(b) => {
                // Mantém a proporção da miniatura, no centro.
                let z = unsafe { b.GetPixelSize() };
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let k = (w / z.width.max(1) as f32).min(h / z.height.max(1) as f32);
                let (iw, ih) = (z.width as f32 * k, z.height as f32 * k);
                let (x, y) = ((r.left + (w - iw) / 2.0).round(), (r.top + (h - ih) / 2.0).round());
                out.push(Cmd::Image(b, rect(x, y, iw, ih), if faint { 0.45 } else { 1.0 }));
            }
            None => {
                let g = if self.entries[i as usize].dir { "\u{E8B7}" } else { "\u{E7C3}" };
                out.push(Cmd::Glyph(g, false, r, Ink::Text(0.35)));
            }
        }
    }

    fn frame_list(&mut self, out: &mut Vec<Cmd>) {
        let s = self.s();
        let a = self.area();
        let l = self.layout();
        // Entrada: o conteúdo aparece deslizando do lado para onde se foi.
        let t = (self.entered.elapsed().as_secs_f32() / 0.20).min(1.0);
        let k = if crate::appearance::reduced_motion() { 1.0 } else { 1.0 - (1.0 - t).powi(3) };
        self.dirty |= k < 1.0;
        let dx = (1.0 - k) * 18.0 * s * self.enter_dir;
        let dy = if self.enter_dir == 0.0 { (1.0 - k) * 8.0 * s } else { 0.0 };
        let cols = self.columns();
        if l == Layout::Details {
            let y = a.top - HEAD_H * s;
            for (c, by, name) in [(0, By::Name, "Nome"), (1, By::Date, "Modificado em"), (2, By::Kind, "Tipo"), (3, By::Size, "Tamanho")] {
                let r = D2D_RECT_F { left: cols[c], top: y + 2.0 * s, right: cols[c + 1], bottom: a.top - 2.0 * s };
                if r.right - r.left < 10.0 * s {
                    continue;
                }
                let on = hoverfx::level(&r, self.hover == Some(Hit::Header(by)));
                out.push(Cmd::Fill(r, 6.0 * s, Ink::Text(0.07 * on)));
                let now = self.by == by;
                let ink = Ink::Text(if now { 0.85 } else { 0.5 });
                if by == By::Size {
                    self.put(out, &tr(name), Font::SmallRight, inset(r, 8.0 * s, 0.0), ink);
                } else {
                    let name = tr(name);
                    self.put(out, &name, Font::Small, inset(r, 8.0 * s, 0.0), ink);
                    if now {
                        let x = r.left + 10.0 * s + self.width(&name, Font::Small);
                        out.push(Cmd::Glyph(if self.desc { "\u{E70D}" } else { "\u{E70E}" }, true, rect(x, r.top, 16.0 * s, r.bottom - r.top), Ink::Accent(1.0)));
                    }
                }
                self.hits.push((Hit::Header(by), r));
            }
            out.push(Cmd::Fill(rect(a.left + 10.0 * s, a.top - 1.0, a.right - a.left - 26.0 * s, 1.0), 0.0, Ink::Text(0.08)));
        }
        out.push(Cmd::Clip(a));
        if self.drop_on.as_ref().is_some_and(|d| d.1 == Hit::List) {
            out.push(Cmd::Stroke(inset(a, 5.0 * s, 4.0 * s), 10.0 * s, 1.5 * s, Ink::Accent(0.8)));
        }
        out.push(Cmd::Alpha(k));
        let mut jobs = Vec::new();
        let moving = (self.target - self.scroll).abs() > 0.5;
        let base = self.dir().map(Path::to_path_buf);
        for pos in self.visible_range() {
            let i = self.shown[pos];
            let mut r = self.item_rect(pos);
            r = D2D_RECT_F { left: r.left + dx, right: r.right + dx, top: r.top + dy, bottom: r.bottom + dy };
            let sel = self.sel.contains(&i);
            let hover = self.hover == Some(Hit::Item(pos)) && self.press.is_none();
            let drop = self.drop_on.as_ref().is_some_and(|d| d.1 == Hit::Item(pos));
            let cell = if l == Layout::Details { inset(r, 0.0, 1.0 * s) } else { inset(r, 3.0 * s, 3.0 * s) };
            let level = if moving || k < 1.0 { hover as u8 as f32 } else { hoverfx::level(&cell, hover) };
            let round = if l == Layout::Details { 6.0 } else { 10.0 } * s;
            if l == Layout::Tiles && !sel {
                out.push(Cmd::Fill(cell, round, Ink::Text(0.045)));
            }
            if drop || sel {
                out.push(Cmd::Fill(cell, round, Ink::Accent(if drop { 0.5 } else { 0.28 + 0.07 * level })));
            } else if level > 0.0 {
                out.push(Cmd::Fill(cell, round, Ink::Text(0.075 * level)));
            }
            if self.keys && self.focus == Some(pos) {
                out.push(Cmd::Stroke(inset(cell, 0.75 * s, 0.75 * s), round, 1.5 * s, Ink::Accent(0.95)));
            }
            let e = self.entries[i as usize].clone();
            let faint = e.hidden() || (!self.cut.is_empty() && self.cut.contains(&e.full(base.as_deref())));
            let ink = Ink::Text(if faint { 0.5 } else { 0.94 });
            let renaming = self.rename.as_ref().is_some_and(|x| x.0 == i);
            match l {
                Layout::Details => {
                    let px = ((20.0 * s) as u32).max(32);
                    let pic = self.picture(i, px, false, &mut jobs);
                    self.put_picture(out, i, pic, rect(r.left + 8.0 * s, r.top + (r.bottom - r.top - 20.0 * s) / 2.0, 20.0 * s, 20.0 * s), faint);
                    let name = D2D_RECT_F { left: r.left + 36.0 * s, top: r.top, right: cols[1] - 8.0 * s + dx, bottom: r.bottom };
                    if renaming {
                        self.put_rename(out, D2D_RECT_F { left: name.left - 7.0 * s, ..inset(name, 0.0, 2.0 * s) });
                    } else if self.deep {
                        // Na busca: o nome e, ao lado, a pasta onde está.
                        let w = (self.width(&e.name, Font::Body) + 12.0 * s).min((name.right - name.left) * 0.6);
                        self.put(out, &e.name, Font::Body, D2D_RECT_F { right: name.left + w, ..name }, ink);
                        let place = e.path.as_deref().and_then(Path::parent).map(|p| base.as_deref().and_then(|b| p.strip_prefix(b).ok()).unwrap_or(p).display().to_string()).unwrap_or_default();
                        self.put(out, &place, Font::Small, D2D_RECT_F { left: name.left + w + 6.0 * s, ..name }, Ink::Text(0.42));
                    } else {
                        self.put(out, &e.name, Font::Body, name, ink);
                    }
                    let dim = Ink::Text(if faint { 0.35 } else { 0.58 });
                    let cell = |c: usize| D2D_RECT_F { left: cols[c] + 8.0 * s + dx, top: r.top, right: cols[c + 1] - 8.0 * s + dx, bottom: r.bottom };
                    if cols[2] > cols[1] {
                        self.put(out, &date_text(e.time), Font::Small, cell(1), dim);
                    }
                    if cols[3] > cols[2] {
                        let k = self.kind_text(&e);
                        self.put(out, &k, Font::Small, cell(2), dim);
                    }
                    if !e.dir {
                        self.put(out, &crate::filetools::human(e.size), Font::SmallRight, cell(3), dim);
                    }
                }
                Layout::Grid => {
                    let thumb = has_thumb(e.ext()) && !e.in_cloud();
                    let size = if thumb { 78.0 } else { 58.0 } * s;
                    let pic = self.picture(i, size as u32, true, &mut jobs);
                    let cx = (cell.left + cell.right) / 2.0;
                    let box_w = if thumb { cell.right - cell.left - 14.0 * s } else { size };
                    self.put_picture(out, i, pic, rect(cx - box_w / 2.0, cell.top + 6.0 * s + (74.0 * s - size.min(74.0 * s)) / 2.0, box_w, size.min(74.0 * s)), faint);
                    if renaming {
                        self.put_rename(out, rect(cell.left + 2.0 * s, cell.top + 83.0 * s, cell.right - cell.left - 4.0 * s, 28.0 * s));
                    } else {
                        self.put(out, &e.name, Font::Under, rect(cell.left + 5.0 * s, cell.top + 85.0 * s, cell.right - cell.left - 10.0 * s, 31.0 * s), ink);
                    }
                }
                Layout::Tiles => {
                    let pic = self.picture(i, (40.0 * s) as u32, true, &mut jobs);
                    self.put_picture(out, i, pic, rect(cell.left + 12.0 * s, (cell.top + cell.bottom) / 2.0 - 20.0 * s, 40.0 * s, 40.0 * s), false);
                    let x = cell.left + 64.0 * s;
                    let w = cell.right - x - 12.0 * s;
                    let Some(free) = e.free else {
                        self.put(out, &e.name, Font::Body, rect(x, cell.top, w, cell.bottom - cell.top), ink);
                        continue;
                    };
                    self.put(out, &e.name, Font::Body, rect(x, cell.top + 7.0 * s, w, 18.0 * s), ink);
                    let used = 1.0 - free as f32 / e.size.max(1) as f32;
                    let bar = rect(x, cell.top + 29.0 * s, w, 5.0 * s);
                    out.push(Cmd::Fill(bar, 2.5 * s, Ink::Text(0.13)));
                    let full = used > 0.9;
                    let (dr, dg, db) = crate::appearance::DANGER;
                    out.push(Cmd::Fill(rect(bar.left, bar.top, (w * used * k).max(5.0 * s), 5.0 * s), 2.5 * s, if full { Ink::Rgb(dr, dg, db, 1.0) } else { Ink::Accent(1.0) }));
                    let t = format!("{} {}", crate::filetools::human(free), crate::text::trf("livres de {}", &crate::filetools::human(e.size)));
                    self.put(out, &t, Font::Small, rect(x, cell.top + 39.0 * s, w, 18.0 * s), Ink::Text(0.55));
                }
            }
        }
        work::want(jobs);
        if self.shown.is_empty() {
            self.frame_empty(out, a);
        }
        out.push(Cmd::Alpha(1.0));
        if let Some(b) = self.band {
            out.push(Cmd::Fill(b, 3.0 * s, Ink::Accent(0.16)));
            out.push(Cmd::Stroke(b, 3.0 * s, s, Ink::Accent(0.75)));
        }
        out.push(Cmd::Unclip);
        if self.max_scroll() > 0.0 {
            let (track, thumb) = self.bar_rects();
            let on = matches!(self.press, Some(Press::Bar { .. })) || self.hover == Some(Hit::Bar);
            let grow = hoverfx::level(&track, on);
            let w = (4.0 + 3.0 * grow) * s;
            let r = D2D_RECT_F { left: thumb.right - w - 1.0 * s, right: thumb.right - 1.0 * s, ..thumb };
            out.push(Cmd::Fill(r, w / 2.0, Ink::Text(0.22 + 0.2 * grow)));
            self.hits.push((Hit::Bar, track));
        }
    }

    fn put_rename(&mut self, out: &mut Vec<Cmd>, r: D2D_RECT_F) {
        if let Some((i, t)) = self.rename.take() {
            out.push(Cmd::Edit(Box::new(t), r, true, true, Which::Rename(i)));
        }
    }

    fn frame_empty(&mut self, out: &mut Vec<Cmd>, a: D2D_RECT_F) {
        let s = self.s();
        let slow = self.loading.is_some_and(|t| t.elapsed() > Duration::from_millis(230));
        let (glyph, title, sub) = match self.error {
            _ if self.loading.is_some() && !slow => return,
            _ if self.loading.is_some() => ("\u{E895}", if self.deep { "Procurando…" } else { "Abrindo a pasta…" }, ""),
            Some(5) => ("\u{E72E}", "Sem permissão para abrir esta pasta", "O Windows só deixa o administrador ver o que há aqui."),
            Some(2 | 3) => ("\u{E8B7}", "Esta pasta não existe mais", "Ela foi movida, renomeada ou apagada."),
            Some(_) => ("\u{E783}", "Não deu para abrir esta pasta", "O disco ou a rede não respondeu."),
            None if !self.filter.text.trim().is_empty() && !self.deep => ("\u{E721}", "Nada com esse nome nesta pasta", "Enter procura também nas subpastas."),
            None if self.deep => ("\u{E721}", "Nada encontrado", "Procurei nesta pasta e em todas as subpastas."),
            None => ("\u{E8B7}", "Pasta vazia", "Arraste arquivos para cá ou clique com o botão direito."),
        };
        let y = (a.top + a.bottom) / 2.0 - 50.0 * s;
        let r = |dy: f32, h: f32| rect(a.left, y + dy * s, a.right - a.left, h * s);
        let cx = (a.left + a.right) / 2.0;
        out.push(Cmd::Fill(rect(cx - 26.0 * s, y - 8.0 * s, 52.0 * s, 52.0 * s), 26.0 * s, Ink::Text(0.06)));
        out.push(Cmd::Glyph(glyph, false, r(-8.0, 52.0), Ink::Text(0.6)));
        self.put(out, &tr(title), Font::Center, r(54.0, 22.0), Ink::Text(0.85));
        if !sub.is_empty() {
            self.put(out, &tr(sub), Font::Center, r(76.0, 20.0), Ink::Text(0.5));
        }
    }

    fn frame_status(&mut self, out: &mut Vec<Cmd>) {
        let s = self.s();
        let (w, h) = self.win.size_px();
        let r = rect((SIDE_W + 12.0) * s, h - STATUS_H * s, w - (SIDE_W + 24.0) * s, STATUS_H * s);
        let n = self.shown.len();
        let mut t = if n == 1 { tr("1 item").into_owned() } else { crate::text::trf("{} itens", &n.to_string()) };
        let picked: Vec<&Entry> = self.sel.iter().filter_map(|i| self.entries.get(*i as usize)).collect();
        if !picked.is_empty() {
            let k = picked.len();
            t += "   ·   ";
            t += &if k == 1 { tr("1 selecionado").into_owned() } else { crate::text::trf("{} selecionados", &k.to_string()) };
            // Tamanho só quando são todos arquivos (somar pastas leria o disco inteiro).
            if picked.iter().all(|e| !e.dir) {
                t += &format!("   ·   {}", crate::filetools::human(picked.iter().map(|e| e.size).sum()));
            }
        }
        if self.deep && self.loading.is_some() {
            t += &format!("   ·   {}", tr("Procurando…"));
        }
        self.put(out, &t, Font::Small, r, Ink::Text(0.5));
    }
}

fn paint(c0: &Ctx, dwrite: &IDWriteFactory, cmds: Vec<Cmd>, edits: &mut Vec<(Which, Box<TextEdit>)>) {
    let mut c = Ctx { d2d: c0.d2d, brush: c0.brush, fonts: c0.fonts, scale: c0.scale, alpha: 1.0 };
    let set = |c: &Ctx, i: Ink| match i {
        Ink::Text(a) => c.white(a),
        Ink::Accent(a) => c.accent(a),
        Ink::Rgb(r, g, b, a) => c.color(r, g, b, a),
    };
    for cmd in cmds {
        match cmd {
            Cmd::Fill(r, radius, i) => {
                set(&c, i);
                c.fill_round(r, radius);
            }
            Cmd::Stroke(r, radius, w, i) => {
                set(&c, i);
                unsafe { c.d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, c.brush, w, None) };
            }
            Cmd::Text(l, x, y, i) => {
                set(&c, i);
                unsafe { c.d2d.DrawTextLayout(Vector2 { x, y }, &l, c.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
            }
            Cmd::Glyph(g, small, r, i) => {
                set(&c, i);
                crate::text::draw(c.d2d, if small { &c.fonts.small_icon } else { &c.fonts.icon }, c.brush, g, r);
            }
            Cmd::Image(b, r, a) => unsafe {
                c.d2d.DrawBitmap(&b, Some(&r), a * c.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            },
            Cmd::Edit(mut t, r, focused, hover, which) => {
                let k = 1.0 / c.scale;
                let dip = D2D_RECT_F { left: r.left * k, top: r.top * k, right: r.right * k, bottom: r.bottom * k };
                t.draw(&c, dwrite, &c.fonts.body, dip, focused, hover);
                edits.push((which, t));
            }
            Cmd::Clip(r) => unsafe { c.d2d.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) },
            Cmd::Unclip => unsafe { c.d2d.PopAxisAlignedClip() },
            Cmd::Alpha(a) => c.alpha = a,
        }
    }
    unsafe { c.brush.SetColor(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }) };
}

// ---------- menu do botão direito ----------

pub(super) fn properties(p: &Path) {
    use windows::Win32::UI::Shell::{SHOP_FILEPATH, SHObjectProperties};
    unsafe {
        let _ = SHObjectProperties(None, SHOP_FILEPATH, &HSTRING::from(p.as_os_str()), PCWSTR::null());
    }
}

fn open_with(p: PathBuf) {
    use windows::Win32::UI::Shell::{OAIF_EXEC, OPENASINFO, SHOpenWithDialog};
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
        let ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let f = HSTRING::from(p.as_os_str());
        let info = OPENASINFO { pcszFile: PCWSTR(f.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC };
        let _ = SHOpenWithDialog(None, &info);
        if ok {
            CoUninitialize();
        }
    });
}

/// Abre o Explorador do Windows com o item escolhido (ou só a pasta).
fn show_in_windows(p: &Path, select: bool) {
    let args = if select { format!("/select,\"{}\"", p.display()) } else { format!("\"{}\"", p.display()) };
    crate::apps::shell_async("open", "explorer.exe".into(), args, |_| {});
}

fn terminal(dir: &Path) {
    // Aspas simples dobradas: o jeito do PowerShell de dizer "é parte do nome".
    let d = dir.display().to_string().replace('\'', "''");
    crate::apps::shell_async("open", "powershell.exe".into(), format!("-NoExit -Command \"Set-Location -LiteralPath '{d}'\""), |r| {
        if r <= 32 {
            log::warn!("explorador: o terminal não abriu (código {r})");
        }
    });
}

const M_OPEN: usize = 1;
const M_TAB: usize = 2;
const M_WITH: usize = 3;
const M_CUT: usize = 4;
const M_COPY: usize = 5;
const M_PASTE: usize = 6;
const M_RENAME: usize = 7;
const M_DELETE: usize = 8;
const M_PATH: usize = 9;
const M_FAVORITE: usize = 10;
const M_CONVERT: usize = 11;
const M_WALLPAPER: usize = 12;
const M_WINDOWS: usize = 13;
const M_PROPS: usize = 14;
const M_NEW: usize = 15;
const M_UNDO: usize = 16;
const M_HIDDEN: usize = 17;
const M_LIST: usize = 18;
const M_GRID: usize = 19;
const M_TERMINAL: usize = 20;
const M_LOOK: usize = 21;
const M_SORT: usize = 30;
const ORDERS: [(By, &str); 4] = [(By::Name, "Nome"), (By::Date, "Modificado em"), (By::Kind, "Tipo"), (By::Size, "Tamanho")];

struct Menu(HMENU);

impl Menu {
    fn new() -> Option<Self> {
        unsafe { CreatePopupMenu().ok().map(Menu) }
    }

    fn add(&self, id: usize, glyph: char, text: &str, keys: &str) {
        self.item(id, glyph, text, keys, MF_STRING);
    }

    fn item(&self, id: usize, glyph: char, text: &str, keys: &str, flags: MENU_ITEM_FLAGS) {
        let t = tr(text).replace('&', "&&");
        let t = if keys.is_empty() { t } else { format!("{t}\t{keys}") };
        unsafe {
            let _ = AppendMenuW(self.0, flags, id, &HSTRING::from(t));
        }
        if glyph != ' ' {
            crate::menu::set_icon(self.0, id, glyph);
        }
    }

    fn line(&self) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_SEPARATOR, 0, PCWSTR::null());
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub(super) fn context_menu(at: POINT, on_item: bool) {
    let Some(m) = Menu::new() else { return };
    let mut hwnd = HWND::default();
    let mut files = Vec::new();
    let mut dir = None;
    with(|e| {
        hwnd = e.win.hwnd;
        files = e.selected();
        dir = e.dir().map(Path::to_path_buf);
        let grey = |on: bool| if on { MF_STRING } else { MF_STRING | MF_GRAYED };
        if on_item {
            let one = (files.len() == 1).then(|| files[0].clone());
            let folder = e.sel.iter().next().is_some_and(|i| e.entries.get(*i as usize).is_some_and(|x| x.dir));
            let ext = e.sel.iter().next().and_then(|i| e.entries.get(*i as usize)).map(|x| x.ext().to_string()).unwrap_or_default();
            if one.is_some() {
                m.add(M_OPEN, '\u{E8E5}', "Abrir", "Enter");
            }
            if one.is_some() && folder {
                m.add(M_TAB, '\u{E710}', "Abrir em nova aba", "");
            } else if one.is_some() {
                m.add(M_WITH, '\u{E7AC}', "Abrir com…", "");
                m.add(M_LOOK, '\u{E890}', "Prévia rápida", &tr("Espaço"));
            }
            if dir.is_some() {
                m.line();
                m.add(M_CUT, '\u{E8C6}', "Recortar", "Ctrl+X");
                m.add(M_COPY, '\u{E8C8}', "Copiar", "Ctrl+C");
                m.line();
                if one.is_some() {
                    m.add(M_RENAME, '\u{E8AC}', "Renomear", "F2");
                }
                m.add(M_DELETE, '\u{E74D}', "Mover para a lixeira", "Del");
            }
            m.line();
            m.add(M_PATH, '\u{E71B}', "Copiar caminho", "");
            if let Some(p) = one.as_ref().filter(|_| folder) {
                let had = crate::filetools::favorites().contains(p);
                m.add(M_FAVORITE, '\u{E734}', if had { "Tirar das favoritas" } else { "Pôr nas favoritas" }, "");
            }
            if !folder {
                m.add(M_CONVERT, '\u{E8AB}', "Converter…", "");
                if one.is_some() && (VIDEOS.contains(&ext.as_str()) || matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp" | "webp" | "gif")) {
                    m.add(M_WALLPAPER, '\u{E91B}', "Usar como papel de parede", "");
                }
            }
            m.line();
            m.add(M_WINDOWS, '\u{E838}', "Mostrar no Explorador do Windows", "");
            if one.is_some() {
                m.add(M_PROPS, '\u{E946}', "Propriedades", "Alt+Enter");
            }
        } else if dir.is_some() {
            let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
            m.item(M_LIST, ' ', "Lista", "", check(!e.grid));
            m.item(M_GRID, ' ', "Grade", "", check(e.grid));
            m.line();
            for (i, (by, name)) in ORDERS.iter().enumerate() {
                let t = format!("{}: {}", tr("Ordenar por"), tr(name));
                m.item(M_SORT + i, ' ', &t, "", check(e.by == *by));
            }
            m.line();
            m.item(M_HIDDEN, ' ', "Mostrar itens ocultos", "Ctrl+H", check(e.hidden));
            m.line();
            m.item(M_PASTE, '\u{E77F}', "Colar", "Ctrl+V", grey(work::can_paste()));
            m.item(M_UNDO, '\u{E7A7}', "Desfazer", "Ctrl+Z", grey(!e.undo.is_empty()));
            m.add(M_NEW, '\u{E8F4}', "Nova pasta", "Ctrl+Shift+N");
            m.line();
            m.add(M_PATH, '\u{E71B}', "Copiar caminho", "");
            m.add(M_TERMINAL, '\u{E756}', "Abrir o terminal aqui", "");
            m.add(M_WINDOWS, '\u{E838}', "Mostrar no Explorador do Windows", "");
            m.add(M_PROPS, '\u{E946}', "Propriedades", "");
        }
    });
    let id = crate::menu::track(m.0, TPM_LEFTALIGN | TPM_TOPALIGN, at.x, at.y, hwnd);
    // O que age sobre a pasta aberta usa a própria pasta quando não há itens.
    let target = if on_item { files.first().cloned() } else { dir.clone() };
    with(|e| {
        e.dirty = true;
        match id {
            M_OPEN | M_TAB => {
                if let Some(p) = e.shown.iter().position(|i| e.sel.contains(i)) {
                    e.open_item(p, id == M_TAB);
                }
            }
            M_WITH => files.first().cloned().into_iter().for_each(open_with),
            M_LOOK => e.out.push(Out::QuickLook(files)),
            M_CUT => e.copy(true),
            M_COPY => e.copy(false),
            M_PASTE => e.paste(),
            M_RENAME => {
                e.focus = e.shown.iter().position(|i| e.sel.contains(i));
                e.start_rename();
            }
            M_DELETE => work::start(Op::Recycle(files)),
            M_PATH => {
                let list = if on_item { files } else { target.into_iter().collect() };
                let t: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
                crate::textedit::copy(hwnd, &t.join("\n"));
            }
            M_FAVORITE => {
                if let Some(p) = target {
                    crate::filetools::toggle_favorite(&p);
                    e.build_side();
                }
            }
            M_CONVERT => e.out.push(Out::Convert(files, at)),
            M_WALLPAPER => e.out.extend(target.map(Out::Wallpaper)),
            M_WINDOWS => target.iter().for_each(|p| show_in_windows(p, on_item && p.parent().is_some())),
            M_PROPS => target.iter().for_each(|p| properties(p)),
            M_NEW => e.new_folder(),
            M_UNDO => e.undo_last(),
            M_HIDDEN => e.toggle_hidden(),
            M_LIST | M_GRID => e.press_button(if id == M_GRID { Hit::AsGrid } else { Hit::AsList }, None),
            M_TERMINAL => dir.iter().for_each(|d| terminal(d)),
            i if (M_SORT..M_SORT + ORDERS.len()).contains(&i) => e.sort_by(ORDERS[i - M_SORT].0),
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_readable() {
        // 2024-01-02 12:00 UTC.
        let t = date_text(133_486_704_000_000_000);
        assert!(t.contains("24") && t.contains(':'), "{t}");
        assert!(date_text(0).is_empty());
    }

    #[test]
    fn thumbnails_only_for_pictures() {
        assert!(has_thumb("jpg") && has_thumb("mp4") && has_thumb("pdf"));
        assert!(!has_thumb("txt") && !has_thumb(""));
    }
}
