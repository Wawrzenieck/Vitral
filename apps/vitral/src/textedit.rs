//! Caixa de texto simples (uma ou várias linhas), desenhada com DirectWrite no vidro.
//!
//! Teclas: setas (Ctrl = palavra), Home/End, Backspace/Delete (Ctrl = palavra),
//! Ctrl+A/C/X/V, Enter (nova linha nas notas; confirma nas caixas de uma linha).
//! O cursor não pisca (piscar custaria redesenhos o tempo todo).

use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows_numerics::Vector2 as D2D_POINT_2F;
use windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use crate::draw::{Ctx, rect};

const CF_UNICODETEXT: u32 = 13;
const PAD: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyResult {
    /// Tecla não usada.
    Ignored,
    /// Só o cursor andou.
    Moved,
    /// O texto mudou.
    Changed,
    /// Enter numa caixa de uma linha.
    Enter,
}

pub struct TextEdit {
    pub text: String,
    caret: usize,
    anchor: usize,
    pub multiline: bool,
    pub placeholder: &'static str,
    pub max_len: usize,
    /// Último lugar desenhado (pixels) e deslocamento da rolagem.
    last: Option<D2D_RECT_F>,
    scroll: f32,
    /// Senha: mostra bolinhas e não deixa copiar.
    secret: bool,
}

impl TextEdit {
    pub fn new(placeholder: &'static str, multiline: bool) -> Self {
        Self { text: String::new(), caret: 0, anchor: 0, multiline, placeholder, max_len: if multiline { 20_000 } else { 600 }, last: None, scroll: 0.0, secret: false }
    }

    pub fn password(placeholder: &'static str) -> Self {
        Self { secret: true, max_len: 64, ..Self::new(placeholder, false) }
    }

    pub fn set(&mut self, s: &str) {
        self.text = s.to_string();
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.scroll = 0.0;
    }

    /// Deixa escolhido o pedaço `a..b` (bytes).
    pub fn select(&mut self, a: usize, b: usize) {
        self.anchor = a.min(self.text.len());
        self.caret = b.min(self.text.len());
    }

    pub fn take(&mut self) -> String {
        let t = std::mem::take(&mut self.text);
        self.caret = 0;
        self.anchor = 0;
        self.scroll = 0.0;
        t
    }

    fn sel(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    fn prev(&self, i: usize) -> usize {
        self.text[..i].char_indices().next_back().map(|(k, _)| k).unwrap_or(0)
    }

    fn next(&self, i: usize) -> usize {
        self.text[i..].chars().next().map(|c| i + c.len_utf8()).unwrap_or(i)
    }

    fn word_left(&self, mut i: usize) -> usize {
        while i > 0 && self.text[..i].ends_with(char::is_whitespace) {
            i = self.prev(i);
        }
        while i > 0 && !self.text[..i].ends_with(char::is_whitespace) {
            i = self.prev(i);
        }
        i
    }

    fn word_right(&self, mut i: usize) -> usize {
        let n = self.text.len();
        while i < n && !self.text[i..].starts_with(char::is_whitespace) {
            i = self.next(i);
        }
        while i < n && self.text[i..].starts_with(char::is_whitespace) {
            i = self.next(i);
        }
        i
    }

    fn line_start(&self, i: usize) -> usize {
        self.text[..i].rfind('\n').map(|k| k + 1).unwrap_or(0)
    }

    fn line_end(&self, i: usize) -> usize {
        self.text[i..].find('\n').map(|k| i + k).unwrap_or(self.text.len())
    }

    fn replace_sel(&mut self, s: &str) {
        let (a, b) = self.sel();
        let room = self.max_len.saturating_sub(self.text.len() - (b - a));
        let mut s: String = s.chars().filter(|c| self.multiline || *c != '\n').collect();
        while s.len() > room {
            s.pop();
        }
        self.text.replace_range(a..b, &s);
        self.caret = a + s.len();
        self.anchor = self.caret;
    }

    /// Um caractere digitado (WM_CHAR).
    pub fn char(&mut self, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        let mut b = [0u8; 4];
        self.replace_sel(ch.encode_utf8(&mut b));
        true
    }

    /// Uma tecla (WM_KEYDOWN).
    pub fn key(&mut self, vk: u16, hwnd: HWND) -> KeyResult {
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        let mv = |s: &mut Self, to: usize| {
            s.caret = to;
            if !shift {
                s.anchor = to;
            }
            KeyResult::Moved
        };
        match VIRTUAL_KEY(vk) {
            VK_LEFT => {
                let (a, _) = self.sel();
                let to = if ctrl { self.word_left(self.caret) } else if !shift && self.caret != self.anchor { a } else { self.prev(self.caret) };
                mv(self, to)
            }
            VK_RIGHT => {
                let (_, b) = self.sel();
                let to = if ctrl { self.word_right(self.caret) } else if !shift && self.caret != self.anchor { b } else { self.next(self.caret) };
                mv(self, to)
            }
            VK_HOME => {
                let to = if ctrl { 0 } else { self.line_start(self.caret) };
                mv(self, to)
            }
            VK_END => {
                let to = if ctrl { self.text.len() } else { self.line_end(self.caret) };
                mv(self, to)
            }
            VK_UP | VK_DOWN if self.multiline => {
                let ls = self.line_start(self.caret);
                let col = self.text[ls..self.caret].chars().count();
                let to = if VIRTUAL_KEY(vk) == VK_UP {
                    if ls == 0 {
                        0
                    } else {
                        let ps = self.line_start(ls - 1);
                        self.nth_char(ps, col, ls - 1)
                    }
                } else {
                    let le = self.line_end(self.caret);
                    if le >= self.text.len() {
                        self.text.len()
                    } else {
                        self.nth_char(le + 1, col, self.line_end(le + 1))
                    }
                };
                mv(self, to)
            }
            VK_BACK => {
                if self.caret == self.anchor {
                    self.anchor = if ctrl { self.word_left(self.caret) } else { self.prev(self.caret) };
                }
                self.replace_sel("");
                KeyResult::Changed
            }
            VK_DELETE => {
                if self.caret == self.anchor {
                    self.anchor = if ctrl { self.word_right(self.caret) } else { self.next(self.caret) };
                }
                self.replace_sel("");
                KeyResult::Changed
            }
            VK_RETURN => {
                if self.multiline && !ctrl {
                    self.replace_sel("\n");
                    KeyResult::Changed
                } else {
                    KeyResult::Enter
                }
            }
            VK_TAB => KeyResult::Ignored,
            v if ctrl && v == VIRTUAL_KEY(b'A' as u16) => {
                self.anchor = 0;
                self.caret = self.text.len();
                KeyResult::Moved
            }
            v if ctrl && (v == VIRTUAL_KEY(b'C' as u16) || v == VIRTUAL_KEY(b'X' as u16)) => {
                let (a, b) = self.sel();
                if a < b && !self.secret {
                    copy(hwnd, &self.text[a..b]);
                    if v == VIRTUAL_KEY(b'X' as u16) {
                        self.replace_sel("");
                        return KeyResult::Changed;
                    }
                }
                KeyResult::Moved
            }
            v if ctrl && v == VIRTUAL_KEY(b'V' as u16) => {
                if let Some(t) = paste(hwnd) {
                    self.replace_sel(&t.replace("\r\n", "\n").replace('\r', "\n").replace('\t', " "));
                    return KeyResult::Changed;
                }
                KeyResult::Moved
            }
            _ => KeyResult::Ignored,
        }
    }

    fn nth_char(&self, from: usize, n: usize, limit: usize) -> usize {
        let mut i = from;
        for _ in 0..n {
            if i >= limit {
                break;
            }
            i = self.next(i);
        }
        i.min(limit)
    }

    fn u16_index(&self, byte: usize) -> u32 {
        if self.secret {
            // Uma bolinha por letra.
            return self.text[..byte].chars().count() as u32;
        }
        self.text[..byte].encode_utf16().count() as u32
    }

    fn byte_index(&self, u16i: u32) -> usize {
        let mut n = 0u32;
        for (k, c) in self.text.char_indices() {
            if n >= u16i {
                return k;
            }
            n += if self.secret { 1 } else { c.len_utf16() as u32 };
        }
        self.text.len()
    }

    fn layout(&self, dw: &IDWriteFactory, fmt: &IDWriteTextFormat, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = if self.secret { self.text.chars().map(|_| 0x25CF).collect() } else { self.text.encode_utf16().collect() };
        unsafe {
            let l = dw.CreateTextLayout(&wide, fmt, w.max(1.0), h.max(1.0)).ok()?;
            if self.multiline {
                let _ = l.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            }
            let none = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_NONE, delimiter: 0, delimiterCount: 0 };
            let _ = l.SetTrimming(&none, None);
            Some(l)
        }
    }

    /// Clique (pixels da janela). Devolve se acertou a caixa.
    pub fn click(&mut self, x: f32, y: f32, shift: bool, dw: &IDWriteFactory, fmt: &IDWriteTextFormat, scale: f32) -> bool {
        let Some(r) = self.last else { return false };
        if !(x >= r.left && x < r.right && y >= r.top && y < r.bottom) {
            return false;
        }
        let pad = PAD * scale;
        let (w, h) = self.inner(r, scale);
        if let Some(l) = self.layout(dw, fmt, w, h) {
            let (lx, ly) = self.origin(r, pad);
            let mut trailing = false.into();
            let mut inside = false.into();
            let mut m = DWRITE_HIT_TEST_METRICS::default();
            if unsafe { l.HitTestPoint(x - lx, y - ly, &mut trailing, &mut inside, &mut m) }.is_ok() {
                let pos = m.textPosition + if trailing.as_bool() { m.length } else { 0 };
                self.caret = self.byte_index(pos);
                if !shift {
                    self.anchor = self.caret;
                }
            }
        }
        true
    }

    fn inner(&self, r: D2D_RECT_F, scale: f32) -> (f32, f32) {
        let pad = PAD * scale;
        if self.multiline {
            (r.right - r.left - pad * 2.0, 100_000.0)
        } else {
            (100_000.0, r.bottom - r.top)
        }
    }

    fn origin(&self, r: D2D_RECT_F, pad: f32) -> (f32, f32) {
        if self.multiline {
            (r.left + pad, r.top + pad * 0.75 - self.scroll)
        } else {
            (r.left + pad - self.scroll, r.top)
        }
    }

    /// Desenha a caixa em `r` (DIP).
    pub fn draw(&mut self, c: &Ctx, dw: &IDWriteFactory, fmt: &IDWriteTextFormat, r: D2D_RECT_F, focused: bool, hover: bool) {
        let px = D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) };
        self.last = Some(px);
        c.white(if focused { 0.16 } else if hover { 0.13 } else { 0.09 });
        c.fill_round(px, c.s(8.0));
        if focused {
            c.color(0.29, 0.56, 1.0, 0.9);
            unsafe {
                c.d2d.DrawRoundedRectangle(
                    &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: px, radiusX: c.s(8.0), radiusY: c.s(8.0) },
                    c.brush,
                    c.s(1.2),
                    None,
                );
            }
        }
        let pad = c.s(PAD);
        let clip = D2D_RECT_F { left: px.left + pad * 0.5, top: px.top + 1.0, right: px.right - pad * 0.5, bottom: px.bottom - 1.0 };
        if self.text.is_empty() {
            c.white(0.4);
            let pr = if self.multiline { rect(px.left + pad, px.top + pad * 0.75, px.right - px.left - pad * 2.0, c.s(18.0)) } else { rect(px.left + pad, px.top, px.right - px.left - pad * 2.0, px.bottom - px.top) };
            crate::text::draw(c.d2d, fmt, c.brush, self.placeholder, pr);
        }
        let (w, h) = self.inner(px, c.scale);
        let Some(l) = self.layout(dw, fmt, w, h) else { return };
        // Cursor visível: rola se preciso.
        let (mut cx, mut cy) = (0.0f32, 0.0f32);
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            let _ = l.HitTestTextPosition(self.u16_index(self.caret), false, &mut cx, &mut cy, &mut m);
        }
        let line_h = if m.height > 0.0 { m.height } else { c.s(16.0) };
        if self.multiline {
            let view = px.bottom - px.top - pad * 1.5;
            if cy - self.scroll + line_h > view {
                self.scroll = cy + line_h - view;
            }
            if cy < self.scroll {
                self.scroll = cy;
            }
        } else {
            let view = px.right - px.left - pad * 2.0;
            if cx - self.scroll > view {
                self.scroll = cx - view;
            }
            if cx < self.scroll {
                self.scroll = cx;
            }
        }
        let (ox, oy) = self.origin(px, pad);
        unsafe {
            c.d2d.PushAxisAlignedClip(&clip, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // Seleção.
            let (a, b) = self.sel();
            if focused && a < b {
                let (ua, ub) = (self.u16_index(a), self.u16_index(b));
                let mut count = 0u32;
                let _ = l.HitTestTextRange(ua, ub - ua, ox, oy, None, &mut count);
                if count > 0 {
                    let mut ms = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
                    if l.HitTestTextRange(ua, ub - ua, ox, oy, Some(&mut ms), &mut count).is_ok() {
                        c.color(0.29, 0.56, 1.0, 0.45);
                        for s in &ms[..count as usize] {
                            c.fill_round(rect(s.left, s.top, s.width.max(2.0), s.height), 0.0);
                        }
                    }
                }
            }
            c.white(0.95);
            c.d2d.DrawTextLayout(D2D_POINT_2F { x: ox, y: oy }, &l, c.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP);
            if focused {
                c.white(0.95);
                c.fill_round(rect(ox + cx - 0.5, oy + cy, c.s(1.3).max(1.0), line_h), 0.0);
            }
            c.d2d.PopAxisAlignedClip();
        }
    }
}

pub(crate) fn copy(hwnd: HWND, s: &str) {
    let wide: Vec<u16> = s.replace('\n', "\r\n").encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        // Outro programa pode estar com a área aberta por um instante: tenta algumas vezes.
        let mut ok = false;
        for _ in 0..6 {
            if OpenClipboard(Some(hwnd)).is_ok() {
                ok = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !ok {
            log::warn!("não deu para copiar: a área de transferência está ocupada");
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                let _ = GlobalUnlock(h);
                let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn paste(hwnd: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let out = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0usize;
            while *p.add(n) != 0 && n < 1_000_000 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut t = TextEdit::new("", false);
        for ch in "olá mundo".chars() {
            t.char(ch);
        }
        assert_eq!(t.text, "olá mundo");
        assert_eq!(t.word_left(t.text.len()), 5);
        assert_eq!(t.prev(4), 2); // 'á' tem 2 bytes
        t.anchor = 0;
        t.replace_sel("x\ny");
        assert_eq!(t.text, "xy"); // uma linha: sem quebra
        assert_eq!(t.u16_index(2), 2);
        let mut n = TextEdit::new("", true);
        n.set("ab\ncdef\ng");
        n.caret = 6; // "cde|f"
        assert_eq!(n.line_start(6), 3);
        assert_eq!(n.nth_char(0, 3, 2), 2);
    }
}
