//! Miniaturas das janelas de um app (passar o mouse no ícone do dock).
//!
//! A imagem de cada janela é desenhada pelo próprio Windows (DWM), ao vivo e sem copiar
//! nada para a nossa memória. Nós só desenhamos o vidro, os títulos e o botão de fechar.

use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::rect;
use crate::glasswin::{GlassWin, panel_params};
use crate::{apps, sys, text};

const PAD: f32 = 10.0;
const GAP: f32 = 10.0;
const TITLE_H: f32 = 24.0;
const CELL_W: f32 = 220.0;
const CELL_H: f32 = 140.0;

struct Thumb {
    hwnd: HWND,
    thumb: isize,
    title: String,
    /// Célula inteira (título + imagem), em DIP da janela.
    cell: D2D_RECT_F,
    close: D2D_RECT_F,
}

pub enum Action {
    None,
    Activate(HWND),
    Close(HWND),
}

pub struct Preview {
    win: GlassWin,
    thumbs: Vec<Thumb>,
    /// As janelas mostradas (para saber quando refazer).
    pub windows: Vec<HWND>,
    pub item: usize,
    pub mouse: Option<(f32, f32)>,
    tracking: bool,
    pub dirty: bool,
}

impl Preview {
    /// `anchor_x`: centro do ícone na tela; `bottom`: onde a parte de baixo encosta (tela, px).
    #[allow(clippy::too_many_arguments)]
    pub fn new(gpu: &Gpu, item: usize, windows: &[HWND], anchor_x: i32, bottom: i32, hmon: HMONITOR, scale: f32, prints: bool) -> windows_core::Result<Self> {
        let n = windows.len().max(1) as f32;
        let m = sys::monitor_info(hmon).rcWork;
        // Cabe na largura do monitor: diminui as células se precisar.
        let max_w = (m.right - m.left) as f32 / scale - 40.0;
        let k = ((max_w - PAD * 2.0 - GAP * (n - 1.0)) / (n * CELL_W)).clamp(0.45, 1.0);
        let (cw, ch) = (CELL_W * k, CELL_H * k);
        let w = PAD * 2.0 + n * cw + (n - 1.0) * GAP;
        let h = PAD * 2.0 + TITLE_H + ch;
        let (wp, hp) = ((w * scale) as i32, (h * scale) as i32);
        let left = (anchor_x - wp / 2).clamp(m.left + 8, (m.right - wp - 8).max(m.left));
        let top = (bottom - hp).max(m.top);
        let rc = RECT { left, top, right: left + wp, bottom: top + hp };
        let win = GlassWin::new(gpu, rc, scale, false, prints, panel_params(14.0))?;
        let mut thumbs = Vec::new();
        for (i, &hw) in windows.iter().enumerate() {
            let x = PAD + i as f32 * (cw + GAP);
            let cell = rect(x, PAD, cw, TITLE_H + ch);
            let close = rect(x + cw - 22.0, PAD + 2.0, 20.0, 20.0);
            let thumb = unsafe { DwmRegisterThumbnail(win.hwnd, hw).unwrap_or(0) };
            thumbs.push(Thumb { hwnd: hw, thumb, title: apps::window_title(hw), cell, close });
        }
        let mut p = Self { win, thumbs, windows: windows.to_vec(), item, mouse: None, tracking: false, dirty: true };
        p.place_thumbs();
        p.win.show(false);
        Ok(p)
    }

    pub fn hwnd(&self) -> HWND {
        self.win.hwnd
    }

    pub fn screen_rect(&self) -> RECT {
        self.win.rect
    }

    pub fn mark_bg_dirty(&mut self) {
        self.win.bg_dirty = true;
    }

    pub fn needs_bg(&self) -> bool {
        self.win.bg_dirty
    }

    pub fn last_bg(&self) -> Instant {
        self.win.last_bg
    }

    /// Coloca cada imagem dentro da sua célula, mantendo a proporção da janela.
    fn place_thumbs(&mut self) {
        let s = self.win.scale;
        for t in &self.thumbs {
            if t.thumb == 0 {
                continue;
            }
            let src = unsafe { DwmQueryThumbnailSourceSize(t.thumb).unwrap_or(SIZE { cx: 16, cy: 9 }) };
            let (sw, sh) = (src.cx.max(1) as f32, src.cy.max(1) as f32);
            let area = rect(t.cell.left + 4.0, t.cell.top + TITLE_H, t.cell.right - t.cell.left - 8.0, t.cell.bottom - t.cell.top - TITLE_H - 4.0);
            let (aw, ah) = (area.right - area.left, area.bottom - area.top);
            let f = (aw / sw).min(ah / sh);
            let (dw, dh) = (sw * f, sh * f);
            let dx = area.left + (aw - dw) * 0.5;
            let dy = area.top + (ah - dh) * 0.5;
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: (dx * s) as i32,
                    top: (dy * s) as i32,
                    right: ((dx + dw) * s) as i32,
                    bottom: ((dy + dh) * s) as i32,
                },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(t.thumb, &props);
            }
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<(usize, bool)> {
        let inside = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        self.thumbs.iter().enumerate().find(|(_, t)| inside(&t.cell)).map(|(i, t)| (i, inside(&t.close)))
    }

    pub fn draw(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let (w, h) = self.win.size_px();
        let s = self.win.scale;
        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        let hover = self.mouse.and_then(|(x, y)| self.hit(x, y));
        let cells: Vec<(D2D_RECT_F, D2D_RECT_F, String)> = self.thumbs.iter().map(|t| (t.cell, t.close, t.title.clone())).collect();
        self.win.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, cursor, |c| {
            let sr = |r: D2D_RECT_F| D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) };
            for (i, (cell, close, title)) in cells.iter().enumerate() {
                let hovered = hover.map(|h| h.0) == Some(i);
                if hovered {
                    c.white(0.13);
                    c.fill_round(sr(*cell), c.s(10.0));
                }
                c.white(0.92);
                let tr = rect(cell.left + 8.0, cell.top + 2.0, cell.right - cell.left - if hovered { 34.0 } else { 14.0 }, TITLE_H - 4.0);
                let t: Vec<u16> = title.encode_utf16().collect();
                unsafe {
                    c.d2d.DrawText(
                        &t,
                        &c.fonts.small,
                        &sr(tr),
                        c.brush,
                        windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if hovered {
                    let on_close = hover.is_some_and(|h| h.1);
                    c.color(1.0, 0.36, 0.32, if on_close { 0.95 } else { 0.55 });
                    c.fill_round(sr(*close), c.s(10.0));
                    c.white(1.0);
                    text::draw(c.d2d, &c.fonts.body_center, c.brush, "×", sr(rect(close.left, close.top - 1.0, 20.0, 20.0)));
                }
            }
        })?;
        self.dirty = false;
        Ok(())
    }

    pub fn handle(&mut self, msg: u32, _wp: WPARAM, lp: LPARAM) -> (Option<LRESULT>, Action) {
        let s = self.win.scale;
        let pt = ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_NOACTIVATE as isize)), Action::None),
            WM_MOUSEMOVE => {
                self.mouse = Some(pt);
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.win.hwnd, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut tme).is_ok() };
                }
                self.dirty = true;
                (Some(LRESULT(0)), Action::None)
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                self.tracking = false;
                self.mouse = None;
                self.dirty = true;
                (Some(LRESULT(0)), Action::None)
            }
            WM_LBUTTONUP => {
                let a = match self.hit(pt.0, pt.1) {
                    Some((i, true)) => Action::Close(self.thumbs[i].hwnd),
                    Some((i, false)) => Action::Activate(self.thumbs[i].hwnd),
                    None => Action::None,
                };
                (Some(LRESULT(0)), a)
            }
            WM_MBUTTONUP => {
                let a = match self.hit(pt.0, pt.1) {
                    Some((i, _)) => Action::Close(self.thumbs[i].hwnd),
                    None => Action::None,
                };
                (Some(LRESULT(0)), a)
            }
            _ => (None, Action::None),
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        for t in &self.thumbs {
            if t.thumb != 0 {
                unsafe {
                    let _ = DwmUnregisterThumbnail(t.thumb);
                }
            }
        }
    }
}
