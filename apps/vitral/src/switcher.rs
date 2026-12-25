//! Alt+Tab do Vitral: as janelas abertas com miniaturas ao vivo, ícone e título.
//!
//! As miniaturas são desenhadas pelo próprio Windows (DWM), sem copiar imagem para a nossa
//! memória. A janela só existe enquanto o Alt está apertado; um Alt+Tab rápido nem chega a
//! desenhar nada (só troca para a janela anterior, como no Windows).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::WindowsAndMessaging::*;

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::apps::{self, AppRef};
use crate::draw::rect;
use crate::glasswin::{GlassWin, panel_params};
use crate::{sys, text};

const PAD: f32 = 16.0;
const GAP: f32 = 12.0;
const CELL_W: f32 = 236.0;
const CELL_H: f32 = 176.0;
const TITLE_H: f32 = 30.0;
/// Alt+Tab rápido (soltou antes disso): troca sem mostrar nada.
const SHOW_AFTER: Duration = Duration::from_millis(110);

struct Cell {
    hwnd: HWND,
    thumb: isize,
    title: String,
    icon_key: isize,
    rect: D2D_RECT_F,
}

/// Janelas abertas, da mais recente para a mais antiga (ordem do Windows).
pub fn windows_now() -> Vec<HWND> {
    struct S {
        own: u32,
        out: Vec<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows_core::BOOL {
        let s = unsafe { &mut *(lp.0 as *mut S) };
        if apps::is_app_window(h, s.own) {
            s.out.push(h);
        }
        TRUE
    }
    let mut s = S { own: std::process::id(), out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
    }
    s.out
}

pub struct Switcher {
    win: Option<GlassWin>,
    cells: Vec<Cell>,
    pub sel: usize,
    cols: usize,
    opened: Instant,
    hmon: HMONITOR,
    prints: bool,
    pub mouse: Option<(f32, f32)>,
    pub dirty: bool,
    size: (f32, f32),
    shown: Option<Instant>,
}

impl Switcher {
    /// Começa (ainda sem janela). `back`: Shift+Alt+Tab (vai para a última).
    pub fn new(hmon: HMONITOR, prints: bool, back: bool) -> Option<Self> {
        let list = windows_now();
        if list.is_empty() {
            return None;
        }
        let n = list.len();
        let sel = if back { n - 1 } else if n > 1 { 1 } else { 0 };
        let cells = list
            .into_iter()
            .map(|h| Cell { hwnd: h, thumb: 0, title: apps::window_title(h), icon_key: h.0 as isize, rect: rect(0.0, 0.0, 0.0, 0.0) })
            .collect();
        Some(Self { win: None, cells, sel, cols: 1, opened: Instant::now(), hmon, prints, mouse: None, dirty: true, size: (0.0, 0.0), shown: None })
    }

    pub fn hwnd(&self) -> Option<HWND> {
        self.win.as_ref().map(|w| w.hwnd)
    }

    pub fn screen_rect(&self) -> Option<RECT> {
        self.win.as_ref().map(|w| w.rect)
    }

    pub fn win_mut(&mut self) -> Option<&mut GlassWin> {
        self.win.as_mut()
    }

    /// Quando a janela deve aparecer (se ainda não apareceu).
    pub fn show_at(&self) -> Option<Instant> {
        if self.win.is_none() { Some(self.opened + SHOW_AFTER) } else { None }
    }

    pub fn selected(&self) -> Option<HWND> {
        self.cells.get(self.sel).map(|c| c.hwnd)
    }

    pub fn step(&mut self, cmd: usize) {
        use crate::keyhook::*;
        let n = self.cells.len();
        if n == 0 {
            return;
        }
        let c = self.cols.max(1);
        self.sel = match cmd {
            CMD_NEXT | CMD_RIGHT => (self.sel + 1) % n,
            CMD_PREV | CMD_LEFT => (self.sel + n - 1) % n,
            CMD_DOWN => {
                if self.sel + c < n { self.sel + c } else { self.sel % c }
            }
            CMD_UP => {
                if self.sel >= c {
                    self.sel - c
                } else {
                    let last_row = (n - 1) / c * c;
                    (last_row + self.sel).min(n - 1)
                }
            }
            _ => self.sel,
        };
        self.dirty = true;
    }

    /// Fecha a janela escolhida (pede para ela fechar) e tira da lista.
    pub fn close_selected(&mut self) {
        if let Some(c) = self.cells.get(self.sel) {
            apps::close(c.hwnd);
            if c.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(c.thumb);
                }
            }
            self.cells.remove(self.sel);
            if self.sel >= self.cells.len() {
                self.sel = self.cells.len().saturating_sub(1);
            }
            if let Some(w) = &self.win {
                // Refaz a grade com uma janela a menos.
                let (s, h) = (w.scale, w.hwnd);
                self.layout(s);
                self.register(h);
            }
            self.dirty = true;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Calcula a grade e o tamanho da janela (DIP).
    fn layout(&mut self, scale: f32) {
        let m = sys::monitor_info(self.hmon).rcWork;
        let (mw, mh) = ((m.right - m.left) as f32 / scale, (m.bottom - m.top) as f32 / scale);
        let n = self.cells.len().max(1);
        let max_cols = (((mw * 0.9) - PAD * 2.0 + GAP) / (CELL_W + GAP)).floor().max(1.0) as usize;
        let mut cols = n.min(max_cols);
        let mut k = 1.0f32;
        // Muitas janelas: diminui as células até caber na altura.
        loop {
            let rows = n.div_ceil(cols) as f32;
            let h = PAD * 2.0 + rows * CELL_H * k + (rows - 1.0) * GAP;
            if h <= mh * 0.85 || k < 0.5 {
                break;
            }
            k -= 0.08;
            cols = n.min((((mw * 0.9) - PAD * 2.0 + GAP) / (CELL_W * k + GAP)).floor().max(1.0) as usize);
        }
        self.cols = cols;
        let (cw, ch) = (CELL_W * k, CELL_H * k);
        let rows = n.div_ceil(cols);
        let w = PAD * 2.0 + cols as f32 * cw + (cols - 1) as f32 * GAP;
        let h = PAD * 2.0 + rows as f32 * ch + (rows - 1) as f32 * GAP;
        for (i, c) in self.cells.iter_mut().enumerate() {
            let (r, col) = (i / cols, i % cols);
            // A última linha fica centralizada.
            let in_row = if r == rows - 1 { n - r * cols } else { cols };
            let off = (cols - in_row) as f32 * (cw + GAP) * 0.5;
            c.rect = rect(PAD + off + col as f32 * (cw + GAP), PAD + r as f32 * (ch + GAP), cw, ch);
        }
        self.size = (w, h);
    }

    fn register(&mut self, host: HWND) {
        let s = self.win.as_ref().map_or(1.0, |w| w.scale);
        for c in &mut self.cells {
            if c.thumb == 0 {
                c.thumb = unsafe { DwmRegisterThumbnail(host, c.hwnd).unwrap_or(0) };
            }
            if c.thumb == 0 {
                continue;
            }
            let src = unsafe { DwmQueryThumbnailSourceSize(c.thumb).unwrap_or(SIZE { cx: 16, cy: 9 }) };
            let (sw, sh) = (src.cx.max(1) as f32, src.cy.max(1) as f32);
            let area = rect(c.rect.left + 8.0, c.rect.top + TITLE_H, c.rect.right - c.rect.left - 16.0, c.rect.bottom - c.rect.top - TITLE_H - 8.0);
            let (aw, ah) = (area.right - area.left, area.bottom - area.top);
            let f = (aw / sw).min(ah / sh);
            let (dw, dh) = (sw * f, sh * f);
            let dx = area.left + (aw - dw) * 0.5;
            let dy = area.top + (ah - dh) * 0.5;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: (dx * s) as i32, top: (dy * s) as i32, right: ((dx + dw) * s) as i32, bottom: ((dy + dh) * s) as i32 },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(c.thumb, &props);
            }
        }
    }

    /// Cria a janela (na primeira vez que precisa aparecer).
    fn ensure_window(&mut self, gpu: &Gpu) -> windows_core::Result<()> {
        if self.win.is_some() {
            return Ok(());
        }
        let scale = sys::monitor_scale(self.hmon);
        self.layout(scale);
        let m = sys::monitor_info(self.hmon).rcWork;
        let (wp, hp) = ((self.size.0 * scale) as i32, (self.size.1 * scale) as i32);
        let left = m.left + ((m.right - m.left) - wp) / 2;
        let top = m.top + ((m.bottom - m.top) - hp) / 2;
        let rc = RECT { left, top, right: left + wp, bottom: top + hp };
        let mut params = panel_params(22.0);
        params.tint = [0.04, 0.045, 0.06, 0.62];
        let win = GlassWin::new(gpu, rc, scale, false, self.prints, params)?;
        let h = win.hwnd;
        self.win = Some(win);
        self.register(h);
        if let Some(w) = &self.win {
            w.show(false);
        }
        self.shown = Some(Instant::now());
        Ok(())
    }

    pub fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality, icons: &mut HashMap<isize, Option<ID2D1Bitmap1>>) -> windows_core::Result<()> {
        if self.opened.elapsed() < SHOW_AFTER {
            return Ok(());
        }
        self.ensure_window(gpu)?;
        let Some(win) = self.win.as_mut() else { return Ok(()) };
        let s = win.scale;
        // Ícones das janelas (pegos da própria janela, que é rápido).
        let px = (24.0 * s) as u32;
        for c in &self.cells {
            icons.entry(c.icon_key).or_insert_with(|| window_icon(gpu, c.hwnd, px));
        }
        let (w, h) = win.size_px();
        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        let hover = self.mouse.and_then(|(x, y)| self.cells.iter().position(|c| x >= c.rect.left && x < c.rect.right && y >= c.rect.top && y < c.rect.bottom));
        let sel = self.sel;
        let cells: Vec<(D2D_RECT_F, String, Option<ID2D1Bitmap1>)> = self.cells.iter().map(|c| (c.rect, c.title.clone(), icons.get(&c.icon_key).cloned().flatten())).collect();
        win.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, cursor, |c| {
            let sr = |r: D2D_RECT_F| D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) };
            for (i, (r, title, icon)) in cells.iter().enumerate() {
                if i == sel {
                    c.white(0.2);
                    c.fill_round(sr(*r), c.s(14.0));
                    c.color(0.55, 0.75, 1.0, 0.9);
                    unsafe {
                        let rr = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: sr(*r), radiusX: c.s(14.0), radiusY: c.s(14.0) };
                        c.d2d.DrawRoundedRectangle(&rr, c.brush, c.s(2.0), None);
                    }
                } else if hover == Some(i) {
                    c.white(0.1);
                    c.fill_round(sr(*r), c.s(14.0));
                }
                let mut tx = r.left + 10.0;
                if let Some(b) = icon {
                    let ir = sr(rect(r.left + 9.0, r.top + 5.0, 20.0, 20.0));
                    unsafe {
                        c.d2d.DrawBitmap(b, Some(&ir), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    }
                    tx += 26.0;
                }
                c.white(0.92);
                let t: Vec<u16> = title.encode_utf16().collect();
                unsafe {
                    c.d2d.DrawText(
                        &t,
                        &c.fonts.small,
                        &sr(rect(tx, r.top + 7.0, r.right - tx - 8.0, 18.0)),
                        c.brush,
                        windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
            let _ = text::draw;
        })?;
        // Logo ao aparecer a captura do fundo ainda está chegando: redesenha por um instante.
        let fresh = self.shown.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
        self.dirty = fresh;
        if fresh {
            win.bg_dirty = true;
        }
        Ok(())
    }

    /// Mensagens da janela (mouse). Devolve a janela clicada, se houver.
    pub fn handle(&mut self, msg: u32, lp: LPARAM) -> (Option<LRESULT>, Option<HWND>, bool) {
        let s = self.win.as_ref().map_or(1.0, |w| w.scale);
        let pt = ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        let at = |me: &Self| me.cells.iter().position(|c| pt.0 >= c.rect.left && pt.0 < c.rect.right && pt.1 >= c.rect.top && pt.1 < c.rect.bottom);
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_NOACTIVATE as isize)), None, false),
            WM_MOUSEMOVE => {
                self.mouse = Some(pt);
                self.dirty = true;
                (Some(LRESULT(0)), None, false)
            }
            WM_LBUTTONUP => match at(self) {
                Some(i) => (Some(LRESULT(0)), Some(self.cells[i].hwnd), false),
                None => (Some(LRESULT(0)), None, false),
            },
            WM_MBUTTONUP => {
                if let Some(i) = at(self) {
                    self.sel = i;
                    self.close_selected();
                }
                (Some(LRESULT(0)), None, self.cells.is_empty())
            }
            _ => (None, None, false),
        }
    }
}

impl Drop for Switcher {
    fn drop(&mut self) {
        for c in &self.cells {
            if c.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(c.thumb);
                }
            }
        }
    }
}

/// Ícone da janela: o que ela mesma informa; apps da loja, pelo ID do app.
pub fn window_icon(gpu: &Gpu, h: HWND, px: u32) -> Option<ID2D1Bitmap1> {
    let w = apps::describe(h);
    let store = w.exe.as_deref().is_some_and(|e| e.ends_with("applicationframehost.exe"));
    if !store {
        unsafe {
            let mut r = 0usize;
            let _ = SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 40, Some(&mut r));
            if r == 0 {
                r = GetClassLongPtrW(h, GCLP_HICON);
            }
            if r != 0 {
                if let Some(b) = apps::bitmap_from_hicon(gpu, HICON(r as *mut _)) {
                    return Some(b);
                }
            }
        }
    }
    apps::load_icon(gpu, &AppRef::from_window(&w), px)
}
