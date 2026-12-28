//! Miniaturas das janelas de um app (passar o mouse no ícone do dock).
//!
//! A imagem de cada janela é desenhada pelo próprio Windows (DWM), ao vivo e sem copiar
//! nada para a nossa memória. Nós só desenhamos o vidro, os títulos e o botão de fechar.

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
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
use vitral_media::Command;
use vitral_render::Gpu;

use crate::draw::rect;
use crate::glasswin::{GlassWin, panel_params};
use crate::{apps, sys, text};

const PAD: f32 = 10.0;
const GAP: f32 = 10.0;
const TITLE_H: f32 = 24.0;
const CELL_W: f32 = 220.0;
const CELL_H: f32 = 140.0;
/// Faixa da música embaixo das miniaturas (quando o app é o player).
const MEDIA_H: f32 = 46.0;
const MEDIA_BTN: f32 = 30.0;

/// Um player aberto, para os botões da prévia.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
}

thread_local! {
    static PLAYERS: RefCell<Vec<Playing>> = const { RefCell::new(Vec::new()) };
}

/// Os players abertos agora (o que a ilha mostra vem primeiro). `true` se mudou alguma coisa.
pub fn set_players(v: Vec<Playing>) -> bool {
    PLAYERS.with_borrow_mut(|p| {
        let changed = *p != v;
        *p = v;
        changed
    })
}

/// O player que é deste app do dock, se ele estiver com música aberta.
pub fn player_of(app: &apps::AppRef) -> Option<String> {
    PLAYERS.with_borrow(|p| p.iter().find(|p| crate::dock::plays_from(app, &p.app_id)).map(|p| p.app_id.clone()))
}

/// Voltar, tocar/pausar e avançar, à direita da faixa que termina em (`w`, `h`).
fn media_buttons(w: f32, h: f32) -> [D2D_RECT_F; 3] {
    let y = h - PAD * 0.5 - (MEDIA_H + MEDIA_BTN) * 0.5;
    std::array::from_fn(|i| rect(w - PAD - (3 - i) as f32 * (MEDIA_BTN + 2.0) + 2.0, y, MEDIA_BTN, MEDIA_BTN))
}

fn grid(n: usize, width: f32, height: f32) -> (usize, f32) {
    let n = n.max(1);
    (1..=n.min(8))
        .map(|columns| {
            let rows = n.div_ceil(columns);
            let w = 2.0 * PAD + (CELL_W + GAP) * columns as f32 - GAP;
            let h = 2.0 * PAD + (CELL_H + TITLE_H + GAP) * rows as f32 - GAP;
            (columns, (width / w).min(height / h).min(1.0))
        })
        .reduce(|best, next| if next.1 >= best.1 { next } else { best })
        .unwrap()
}

#[cfg(test)]
#[test]
fn media_buttons_stay_inside_and_apart() {
    let (w, h) = (2.0 * PAD + CELL_W, 230.0);
    let b = media_buttons(w, h);
    assert!(b[0].left > w * 0.4 && b[2].right <= w - PAD + 0.01);
    assert!(b[0].right <= b[1].left && b[1].right <= b[2].left);
    assert!(b[0].top >= h - PAD * 0.5 - MEDIA_H && b[0].bottom <= h);
}

#[cfg(test)]
#[test]
fn preview_grid_fits_a_narrow_monitor() {
    let n = 12usize;
    let (cols, scale) = grid(n, 720.0, 530.0);
    assert!(cols > 1 && cols < n);
    assert!((2.0 * PAD + cols as f32 * (CELL_W + GAP) - GAP) * scale <= 720.01);
    assert!((2.0 * PAD + n.div_ceil(cols) as f32 * (CELL_H + TITLE_H + GAP) - GAP) * scale <= 530.01);
}

struct Thumb {
    hwnd: HWND,
    thumb: isize,
    title: String,
    /// Célula inteira (título + imagem), em DIP da janela.
    cell: D2D_RECT_F,
    close: D2D_RECT_F,
    title_h: f32,
    /// Janela minimizada (a imagem é a última que o Windows guardou: aparece mais apagada).
    minimized: bool,
}

pub enum Action {
    None,
    Activate(HWND),
    Close(HWND),
    /// Botão direito numa miniatura: menu com minimizar, maximizar e fechar.
    Menu(HWND),
    /// Botão de música: em qual player e o que fazer.
    Media(String, Command),
}

/// Tempo para as miniaturas aparecerem.
const FADE: f32 = 0.16;

pub struct Preview {
    win: GlassWin,
    thumbs: Vec<Thumb>,
    /// As janelas mostradas (para saber quando refazer).
    pub windows: Vec<HWND>,
    pub item: usize,
    /// O app está com música aberta: mostra os botões dele embaixo.
    pub player: Option<String>,
    pub mouse: Option<(f32, f32)>,
    tracking: bool,
    pub dirty: bool,
    /// Quando abriu (as miniaturas aparecem suaves) e a janela que estava em foco (ganha contorno).
    born: Instant,
    active: HWND,
}

/// De que lado do ícone as miniaturas aparecem (depende da borda do dock).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
    Right,
    Left,
}

impl Preview {
    /// `anchor`: ponto (tela, px) do lado de dentro do ícone onde as miniaturas encostam.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gpu: &Gpu, item: usize, windows: &[HWND], player: Option<String>, anchor: POINT, side: Side, hmon: HMONITOR, scale: f32, prints: bool) -> windows_core::Result<Self> {
        let m = sys::monitor_info(hmon).rcWork;
        let n = windows.len().max(1);
        let (room_w, room_h) = match side {
            Side::Above => (m.right - m.left - 16, anchor.y - m.top - 8),
            Side::Below => (m.right - m.left - 16, m.bottom - anchor.y - 8),
            Side::Right => (m.right - anchor.x - 8, m.bottom - m.top - 16),
            Side::Left => (anchor.x - m.left - 8, m.bottom - m.top - 16),
        };
        let max_w = (room_w as f32 / scale).max(1.0);
        let strip = if player.is_some() { MEDIA_H } else { 0.0 };
        let max_h = (room_h as f32 / scale - strip).max(1.0);
        let (columns, k) = grid(n, max_w, max_h);
        let (cw, tile_h, pad, gap) = (CELL_W * k, (CELL_H + TITLE_H) * k, PAD * k, GAP * k);
        let w = 2.0 * pad + columns as f32 * (cw + gap) - gap;
        let h = 2.0 * pad + n.div_ceil(columns) as f32 * (tile_h + gap) - gap + strip;
        let (wp, hp) = ((w * scale) as i32, (h * scale) as i32);
        let (left, top) = match side {
            Side::Above => (anchor.x - wp / 2, anchor.y - hp),
            Side::Below => (anchor.x - wp / 2, anchor.y),
            Side::Right => (anchor.x, anchor.y - hp / 2),
            Side::Left => (anchor.x - wp, anchor.y - hp / 2),
        };
        let left = left.clamp(m.left + 8, (m.right - wp - 8).max(m.left + 8));
        let top = top.clamp(m.top, (m.bottom - hp).max(m.top));
        let rc = RECT { left, top, right: left + wp, bottom: top + hp };
        let win = GlassWin::new(gpu, rc, scale, false, prints, panel_params(14.0))?;
        let mut thumbs = Vec::new();
        for (i, &hw) in windows.iter().enumerate() {
            let x = pad + (i % columns) as f32 * (cw + gap);
            let y = pad + (i / columns) as f32 * (tile_h + gap);
            let title_h = TITLE_H * k;
            let cell = rect(x, y, cw, tile_h);
            let close = rect(x + cw - 22.0 * k, y + 2.0 * k, 20.0 * k, 20.0 * k);
            let thumb = unsafe { DwmRegisterThumbnail(win.hwnd, hw).unwrap_or(0) };
            let minimized = unsafe { IsIconic(hw).as_bool() };
            thumbs.push(Thumb { hwnd: hw, thumb, title: apps::window_title(hw), cell, close, title_h, minimized });
        }
        let active = unsafe { GetForegroundWindow() };
        let born = if crate::appearance::reduced_motion() { Instant::now() - std::time::Duration::from_secs(1) } else { Instant::now() };
        let mut p = Self { win, thumbs, windows: windows.to_vec(), item, player, mouse: None, tracking: false, dirty: true, born, active };
        p.place_thumbs(p.fade());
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

    /// Quanto já apareceu (0 a 1, com freada no fim).
    fn fade(&self) -> f32 {
        let t = (self.born.elapsed().as_secs_f32() / FADE).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Coloca cada imagem dentro da sua célula, mantendo a proporção da janela.
    fn place_thumbs(&mut self, fade: f32) {
        let s = self.win.scale;
        for t in &self.thumbs {
            if t.thumb == 0 {
                continue;
            }
            let src = unsafe { DwmQueryThumbnailSourceSize(t.thumb).unwrap_or(SIZE { cx: 16, cy: 9 }) };
            let (sw, sh) = (src.cx.max(1) as f32, src.cy.max(1) as f32);
            let pad = 4.0 * t.title_h / TITLE_H;
            let area = rect(t.cell.left + pad, t.cell.top + t.title_h, t.cell.right - t.cell.left - 2.0 * pad, t.cell.bottom - t.cell.top - t.title_h - pad);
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
                opacity: (fade * if t.minimized { 150.0 } else { 255.0 }) as u8,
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

    fn media_hit(&self, x: f32, y: f32) -> Option<usize> {
        self.player.as_ref()?;
        let (w, h) = self.win.size_px();
        media_buttons(w / self.win.scale, h / self.win.scale).iter().position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
    }

    pub fn draw(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let (w, h) = self.win.size_px();
        let s = self.win.scale;
        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        let hover = self.mouse.and_then(|(x, y)| self.hit(x, y));
        let fade = self.fade();
        if fade < 1.0 {
            self.place_thumbs(fade);
        }
        let song = self.player.as_ref().and_then(|id| PLAYERS.with_borrow(|p| p.iter().find(|p| p.app_id == *id).cloned()));
        let on_btn = self.mouse.and_then(|(x, y)| self.media_hit(x, y));
        let active = self.active;
        let thumbs = &self.thumbs;
        self.win.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, cursor, |c| {
            let c = &crate::draw::Ctx { d2d: c.d2d, brush: c.brush, fonts: c.fonts, scale: c.scale, alpha: c.alpha * fade };
            let sr = |r: D2D_RECT_F| D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) };
            for (i, t) in thumbs.iter().enumerate() {
                let (cell, close) = (t.cell, t.close);
                let hovered = hover.map(|h| h.0) == Some(i);
                if hovered {
                    c.white(0.13);
                    c.fill_round(sr(cell), c.s(10.0));
                }
                // A janela que estava em foco ganha um contorno fino na cor de destaque.
                if t.hwnd == active && thumbs.len() > 1 {
                    c.accent(0.75);
                    let r = sr(cell);
                    unsafe {
                        c.d2d.DrawRoundedRectangle(
                            &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: r, radiusX: c.s(10.0), radiusY: c.s(10.0) },
                            c.brush,
                            c.s(1.5),
                            None,
                        );
                    }
                }
                c.white(if t.minimized { 0.6 } else { 0.92 });
                let tr = rect(cell.left + 8.0, cell.top + 2.0, (cell.right - cell.left - if hovered { 34.0 } else { 14.0 }).max(0.0), (t.title_h - 4.0).max(0.0));
                let title = if t.minimized { format!("{} · {}", vitral_core::i18n::tr("Minimizada"), t.title) } else { t.title.clone() };
                text::draw(c.d2d, &c.fonts.small, c.brush, &title, sr(tr));
                if hovered {
                    let on_close = hover.is_some_and(|h| h.1);
                    c.color(1.0, 0.36, 0.32, if on_close { 0.95 } else { 0.55 });
                    c.fill_round(sr(close), c.s((close.right - close.left) * 0.5));
                    c.white(1.0);
                    text::draw(c.d2d, &c.fonts.body_center, c.brush, "×", sr(close));
                }
            }
            // A música deste app: nome à esquerda, botões à direita.
            if let Some(m) = &song {
                let (w, h) = (w / c.scale, h / c.scale);
                let btns = media_buttons(w, h);
                let top = h - PAD * 0.5 - MEDIA_H;
                c.white(0.10);
                c.fill_round(sr(rect(PAD + 2.0, top, w - 2.0 * PAD - 4.0, 1.0)), 0.0);
                let tw = (btns[0].left - 8.0 - PAD - 6.0).max(0.0);
                let line = |t: &str, y: f32, a: f32, f| {
                    c.white(a);
                    let u: Vec<u16> = t.encode_utf16().collect();
                    unsafe {
                        c.d2d.DrawText(&u, f, &sr(rect(PAD + 6.0, y, tw, 18.0)), c.brush, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                    }
                };
                let one = m.artist.is_empty();
                line(if m.title.is_empty() { "♪" } else { &m.title }, top + if one { 14.0 } else { 6.0 }, 0.95, &c.fonts.body);
                if !one {
                    line(&m.artist, top + 23.0, 0.62, &c.fonts.small);
                }
                use crate::text::glyph;
                let icons = [(glyph::PREV, m.can_prev), (if m.playing { glyph::PAUSE } else { glyph::PLAY }, true), (glyph::NEXT, m.can_next)];
                for (i, (r, (g, can))) in btns.iter().zip(icons).enumerate() {
                    let hv = crate::hoverfx::level(&sr(*r), on_btn == Some(i) && can);
                    let base = if i == 1 { 0.12 } else { 0.0 };
                    c.white(base + 0.16 * hv);
                    c.fill_round(sr(*r), c.s(MEDIA_BTN * 0.5));
                    c.white(if can { 0.95 } else { 0.28 });
                    text::draw(c.d2d, &c.fonts.icon, c.brush, g, sr(*r));
                }
            }
        })?;
        // Continua redesenhando até terminar de aparecer.
        self.dirty = fade < 1.0;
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
            WM_LBUTTONUP if self.media_hit(pt.0, pt.1).is_some() => {
                let c = [Command::Prev, Command::PlayPause, Command::Next][self.media_hit(pt.0, pt.1).unwrap_or(1)];
                let id = self.player.clone().unwrap_or_default();
                self.dirty = true;
                (Some(LRESULT(0)), Action::Media(id, c))
            }
            WM_LBUTTONUP => {
                let a = match self.hit(pt.0, pt.1) {
                    Some((i, true)) => Action::Close(self.thumbs[i].hwnd),
                    Some((i, false)) => Action::Activate(self.thumbs[i].hwnd),
                    None => Action::None,
                };
                (Some(LRESULT(0)), a)
            }
            WM_RBUTTONUP => {
                let a = match self.hit(pt.0, pt.1) {
                    Some((i, _)) => Action::Menu(self.thumbs[i].hwnd),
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
