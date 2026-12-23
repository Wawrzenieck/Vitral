//! Mini player flutuante: uma janelinha de vidro com a capa, o nome da música, os botões e o
//! progresso. Abre arrastando a capa para fora da ilha (ou pelo botão do player) e fica por cima
//! de tudo, onde a pessoa deixar. Arrasta pelo vidro; o "×" fecha. Fechado, não gasta nada.

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::{Ctx, hit, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::text::{self, glyph};

/// Tamanho (pixels lógicos).
const W: f32 = 330.0;
const H: f32 = 92.0;
const TIMER: usize = 1;

/// O que mostrar (vem da música atual da ilha).
pub struct View {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    /// Progresso (0..1); None = duração desconhecida.
    pub frac: Option<f32>,
    /// Duração (zero = desconhecida).
    pub total: std::time::Duration,
    pub accent: [f32; 3],
    pub art: Option<ID2D1Bitmap1>,
}

/// O que a pessoa fez no mini player.
pub enum Out {
    PlayPause,
    Next,
    Prev,
    /// Pular para este ponto (0..1).
    Seek(f32),
    /// Trazer o player (Spotify, navegador...) para a frente.
    Focus,
    /// Mudou de lugar (canto de cima à esquerda, pixels de tela): guardar.
    Moved(i32, i32),
    Closed,
}

struct Mini {
    win: GlassWin,
    owner: HWND,
    dirty: bool,
    opened: Instant,
    cursor: Option<(f32, f32)>,
    tracking: bool,
    /// Arrastando: onde o mouse pegou a janela (pixels da janela) e se já mexeu.
    drag: Option<(i32, i32, bool)>,
    /// Arrastando a barrinha do progresso: o ponto escolhido (0..1).
    seek: Option<f32>,
    /// A barrinha pode ser usada (a duração é conhecida).
    can_seek: bool,
    playing: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Mini>> = const { RefCell::new(None) };
}

struct Layout {
    art: D2D_RECT_F,
    title: D2D_RECT_F,
    artist: D2D_RECT_F,
    prev: D2D_RECT_F,
    play: D2D_RECT_F,
    next: D2D_RECT_F,
    close: D2D_RECT_F,
    bar: D2D_RECT_F,
    bar_hit: D2D_RECT_F,
}

fn layout(s: f32, w: f32, h: f32) -> Layout {
    let pad = 12.0 * s;
    let a = h - 2.0 * pad - 6.0 * s;
    let art = rect(pad, pad, a, a);
    let b = 30.0 * s;
    let cy = pad + a * 0.5;
    let next = rect(w - pad - b, cy - b * 0.5, b, b);
    let play = rect(next.left - 2.0 * s - b * 1.1, cy - b * 0.55, b * 1.1, b * 1.1);
    let prev = rect(play.left - 2.0 * s - b, cy - b * 0.5, b, b);
    let tx = art.right + 12.0 * s;
    let tw = (prev.left - 8.0 * s - tx).max(20.0 * s);
    let by = h - pad + 1.0 * s;
    Layout {
        art,
        title: rect(tx, cy - 19.0 * s, tw, 20.0 * s),
        artist: rect(tx, cy + 1.0 * s, tw, 18.0 * s),
        prev,
        play,
        next,
        close: rect(w - 20.0 * s, 3.0 * s, 17.0 * s, 17.0 * s),
        bar: rect(pad, by, w - 2.0 * pad, 3.0 * s),
        bar_hit: rect(pad, by - 6.0 * s, w - 2.0 * pad, 14.0 * s),
    }
}

/// Abre o mini player com o centro em `at` (ou no lugar guardado, `saved`).
pub fn open(gpu: &Gpu, owner: HWND, prints: bool, at: POINT, saved: Option<(i32, i32)>) -> windows_core::Result<()> {
    if is_open() {
        return Ok(());
    }
    let hmon = unsafe { MonitorFromPoint(saved.map_or(at, |(x, y)| POINT { x, y }), MONITOR_DEFAULTTONEAREST) };
    let s = crate::sys::monitor_scale(hmon);
    let (w, h) = ((W * s) as i32, (H * s) as i32);
    let work = crate::sys::monitor_info(hmon).rcWork;
    let (mut x, mut y) = saved.unwrap_or((at.x - w / 2, at.y - h / 2));
    x = x.clamp(work.left, work.right - w);
    y = y.clamp(work.top, work.bottom - h);
    let mut params = panel_params(20.0);
    params.tint = [0.03, 0.035, 0.05, 0.55];
    let win = GlassWin::new(gpu, RECT { left: x, top: y, right: x + w, bottom: y + h }, s, false, prints, params)?;
    win.show(false);
    unsafe {
        SetTimer(Some(win.hwnd), TIMER, 1000, None);
    }
    log::info!("mini player: aberto");
    OPEN.with(|o| *o.borrow_mut() = Some(Mini { win, owner, dirty: true, opened: Instant::now(), cursor: None, tracking: false, drag: None, seek: None, can_seek: false, playing: false }));
    Ok(())
}

pub fn close() {
    let m = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(m) = &m {
        unsafe {
            let _ = KillTimer(Some(m.win.hwnd), TIMER);
        }
        log::info!("mini player: fechado");
    }
    if let Some(m) = m {
        crate::fadeout::push(m.win, 0.5, 0.5);
    }
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn hwnd() -> Option<HWND> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|m| m.win.hwnd)))
}

pub fn screen_rect() -> Option<RECT> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|m| m.win.rect)))
}

pub fn dirty() -> bool {
    OPEN.with(|o| o.try_borrow().ok().is_some_and(|g| g.as_ref().is_some_and(|m| m.dirty)))
}

fn with<R>(f: impl FnOnce(&mut Mini) -> R) -> Option<R> {
    OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Demonstração: como se a pessoa estivesse arrastando a barrinha.
pub fn demo_drag(f: f32) {
    with(|m| {
        let (w, h) = m.win.size_px();
        let l = layout(m.win.scale, w, h);
        m.seek = Some(f);
        m.cursor = Some((l.bar.left + (l.bar.right - l.bar.left) * f, l.bar.top));
        m.dirty = true;
    });
}

/// Ponto da barrinha (0..1) embaixo do mouse; fora das pontas vale a ponta.
fn bar_frac(bar: &D2D_RECT_F, x: f32) -> f32 {
    ((x - bar.left) / (bar.right - bar.left).max(1.0)).clamp(0.0, 1.0)
}

pub fn invalidate() {
    with(|m| m.dirty = true);
}

pub fn mark_bg_dirty() {
    with(|m| {
        m.win.bg_dirty = true;
        m.dirty = true;
    });
}

/// Desenha (só se algo mudou). `view`: None = nada tocando.
pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality, view: Option<&View>) {
    let failed = with(|m| {
        if !m.dirty {
            return false;
        }
        m.dirty = false;
        m.playing = view.is_some_and(|v| v.playing);
        m.can_seek = view.is_some_and(|v| v.frac.is_some());
        // A música trocou ou parou no meio do arrasto: solta.
        if !m.can_seek {
            m.seek = None;
        }
        let seek = m.seek;
        let s = m.win.scale;
        let (wp, hp) = m.win.size_px();
        let shape = ShapeRect { x: 0.0, y: 0.0, w: wp, h: hp };
        let l = layout(s, wp, hp);
        let cursor = m.cursor;
        // Aparece subindo de leve e clareando.
        let t = (m.opened.elapsed().as_secs_f32() / 0.22).min(1.0);
        let k = if crate::appearance::reduced_motion() { 1.0 } else { crate::draw::ease_out(t) };
        if k < 1.0 {
            m.dirty = true;
        }
        let r = m.win.draw(gpu, capture, quality, shape, cursor, |c0: &Ctx| {
            let c = &Ctx { d2d: c0.d2d, brush: c0.brush, fonts: c0.fonts, scale: c0.scale, alpha: k };
            let hover = |r: &D2D_RECT_F| cursor.is_some_and(|(x, y)| hit(r, x, y));
            let Some(v) = view else {
                c.white(0.55 * k);
                text::draw(c.d2d, &c.fonts.body_center, c.brush, "Nada tocando agora", rect(0.0, 0.0, wp, hp));
                return;
            };
            let acc = v.accent;
            // Capa (ou a nota musical na cor da música).
            let rad = 10.0 * s;
            match &v.art {
                Some(b) => unsafe {
                    if let Ok(brush) = c.d2d.CreateBitmapBrush(b, None, None) {
                        let px = b.GetPixelSize().width.max(1) as f32;
                        let kk = (l.art.right - l.art.left) / px;
                        brush.SetTransform(&Matrix3x2 { m11: kk, m12: 0.0, m21: 0.0, m22: kk, m31: l.art.left, m32: l.art.top });
                        brush.SetOpacity(k);
                        c.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: l.art, radiusX: rad, radiusY: rad }, &brush);
                    }
                },
                None => {
                    c.color(acc[0] * 0.35, acc[1] * 0.35, acc[2] * 0.4, 0.9 * k);
                    c.fill_round(l.art, rad);
                    c.white(0.7 * k);
                    text::draw(c.d2d, &c.fonts.icon_big, c.brush, glyph::MUSIC, l.art);
                }
            }
            c.white(0.97 * k);
            let title = if v.title.is_empty() { "Sem título" } else { &v.title };
            text::draw(c.d2d, &c.fonts.title, c.brush, title, l.title);
            // Com o mouse na barrinha, o tempo entra no lugar do artista.
            let on_bar = seek.is_some() || (v.frac.is_some() && hover(&l.bar_hit));
            c.white(if on_bar { 0.92 } else { 0.65 } * k);
            if let (true, Some(f)) = (on_bar, seek.or_else(|| cursor.map(|(x, _)| bar_frac(&l.bar, x)))) {
                let t = format!("{} / {}", crate::draw::fmt_time(v.total.mul_f32(f)), crate::draw::fmt_time(v.total));
                text::draw(c.d2d, &c.fonts.body, c.brush, &t, l.artist);
            } else {
                text::draw(c.d2d, &c.fonts.body, c.brush, &v.artist, l.artist);
            }
            let btn = |r: D2D_RECT_F, g: &str, on: bool| {
                if on && hover(&r) {
                    c.white(0.12 * k);
                    c.fill_round(r, (r.right - r.left) * 0.5);
                }
                c.white(if on { 0.92 * k } else { 0.28 * k });
                text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, r);
            };
            btn(l.prev, glyph::PREV, v.can_prev);
            btn(l.next, glyph::NEXT, v.can_next);
            let d = l.play.right - l.play.left;
            c.white(if hover(&l.play) { 1.0 } else { 0.94 } * k);
            c.fill_round(l.play, d * 0.5);
            if crate::appearance::light() { c.color(1.0, 1.0, 1.0, 0.97 * k) } else { c.color(0.05, 0.05, 0.07, 0.95 * k) }
            text::draw(c.d2d, &c.fonts.icon_big, c.brush, if v.playing { glyph::PAUSE } else { glyph::PLAY }, l.play);
            // Progresso fino embaixo, na cor da capa.
            if let Some(f) = seek.or(v.frac) {
                // Engrossa para cima e para baixo quando dá para pegar.
                let grow = if on_bar { 1.0 * s } else { 0.0 };
                let bar = D2D_RECT_F { top: l.bar.top - grow, bottom: l.bar.bottom + grow, ..l.bar };
                let h = bar.bottom - bar.top;
                c.white(if on_bar { 0.22 } else { 0.14 } * k);
                c.fill_round(bar, h * 0.5);
                c.color(acc[0], acc[1], acc[2], 0.95 * k);
                let w = (bar.right - bar.left) * f.clamp(0.0, 1.0);
                c.fill_round(D2D_RECT_F { right: bar.left + w.max(h), ..bar }, h * 0.5);
                if on_bar {
                    let r = if seek.is_some() { 6.0 } else { 5.0 } * s;
                    let (cx, cy) = ((bar.left + w).clamp(bar.left + r, bar.right - r), (bar.top + bar.bottom) * 0.5);
                    c.white(0.98 * k);
                    c.fill_round(rect(cx - r, cy - r, r * 2.0, r * 2.0), r);
                }
            }
            // Fechar: só aparece com o mouse em cima.
            if cursor.is_some() {
                c.white(if hover(&l.close) { 0.95 } else { 0.5 } * k);
                text::draw(c.d2d, &c.fonts.small_icon, c.brush, glyph::CLOSE, l.close);
            }
        });
        r.is_err()
    })
    .unwrap_or(false);
    if failed {
        log::warn!("mini player: erro ao desenhar; fechando");
        close();
    }
}

/// Mensagens da janela: (resposta, ações). `gpu` serve para mover a janela ao arrastar.
pub fn handle(msg: u32, wp: WPARAM, lp: LPARAM, gpu: Option<&Gpu>) -> (Option<LRESULT>, Vec<Out>) {
    let mut out = Vec::new();
    let mut release = false;
    let r = with(|m| {
        let pt = || ((lp.0 & 0xffff) as i16 as i32, ((lp.0 >> 16) & 0xffff) as i16 as i32);
        match msg {
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_TIMER if wp.0 == TIMER => {
                // Tocando: o progresso anda; parado, não redesenha.
                if m.playing {
                    m.dirty = true;
                    unsafe {
                        let _ = PostMessageW(Some(m.owner), WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                let (x, y) = pt();
                if !m.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: m.win.hwnd, dwHoverTime: 0 };
                    m.tracking = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
                }
                if m.seek.is_some() {
                    let (wp_, hp_) = m.win.size_px();
                    m.seek = Some(bar_frac(&layout(m.win.scale, wp_, hp_).bar, x as f32));
                }
                if let Some((ox, oy, moved)) = m.drag {
                    let mut c = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut c);
                    }
                    let (nx, ny) = (c.x - ox, c.y - oy);
                    let r = m.win.rect;
                    if moved || (nx - r.left).abs() + (ny - r.top).abs() > 3 {
                        m.drag = Some((ox, oy, true));
                        if let Some(g) = gpu {
                            let (w, h) = (r.right - r.left, r.bottom - r.top);
                            let _ = m.win.move_to(g, RECT { left: nx, top: ny, right: nx + w, bottom: ny + h });
                        }
                    }
                }
                m.cursor = Some((x as f32, y as f32));
                m.dirty = true;
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                m.tracking = false;
                m.cursor = None;
                m.dirty = true;
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pt();
                let (wp_, hp_) = m.win.size_px();
                let l = layout(m.win.scale, wp_, hp_);
                let (fx, fy) = (x as f32, y as f32);
                if m.can_seek && hit(&l.bar_hit, fx, fy) && !hit(&l.art, fx, fy) {
                    m.seek = Some(bar_frac(&l.bar, fx));
                    m.dirty = true;
                    unsafe {
                        SetCapture(m.win.hwnd);
                    }
                    return Some(LRESULT(0));
                }
                let on_button = [l.prev, l.play, l.next, l.close, l.bar_hit, l.art].iter().any(|r| hit(r, fx, fy));
                if !on_button {
                    m.drag = Some((x, y, false));
                    unsafe {
                        SetCapture(m.win.hwnd);
                    }
                }
                Some(LRESULT(0))
            }
            // Outra janela tomou o mouse no meio do arrasto: desiste, sem pular a música.
            WM_CAPTURECHANGED => {
                if m.seek.take().is_some() {
                    m.dirty = true;
                }
                m.drag = None;
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if let Some(f) = m.seek.take() {
                    out.push(Out::Seek(f));
                    m.dirty = true;
                    release = true;
                    return Some(LRESULT(0));
                }
                if let Some((_, _, moved)) = m.drag.take() {
                    release = true;
                    if moved {
                        out.push(Out::Moved(m.win.rect.left, m.win.rect.top));
                    }
                    return Some(LRESULT(0));
                }
                let (x, y) = pt();
                let (fx, fy) = (x as f32, y as f32);
                let (wp_, hp_) = m.win.size_px();
                let l = layout(m.win.scale, wp_, hp_);
                if hit(&l.close, fx, fy) {
                    out.push(Out::Closed);
                } else if hit(&l.play, fx, fy) {
                    out.push(Out::PlayPause);
                } else if hit(&l.next, fx, fy) {
                    out.push(Out::Next);
                } else if hit(&l.prev, fx, fy) {
                    out.push(Out::Prev);
                } else if hit(&l.art, fx, fy) || hit(&l.title, fx, fy) {
                    out.push(Out::Focus);
                }
                m.dirty = true;
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                out.push(Out::Closed);
                Some(LRESULT(0))
            }
            _ => None,
        }
    })
    .flatten();
    // Fora do empréstimo: soltar o mouse manda WM_CAPTURECHANGED de volta na hora.
    if release {
        unsafe {
            let _ = ReleaseCapture();
        }
    }
    if out.iter().any(|o| matches!(o, Out::Closed)) {
        close();
    }
    (r, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_position_stays_inside() {
        let l = layout(1.5, W * 1.5, H * 1.5);
        assert_eq!(bar_frac(&l.bar, l.bar.left - 50.0), 0.0);
        assert_eq!(bar_frac(&l.bar, l.bar.right + 50.0), 1.0);
        assert!((bar_frac(&l.bar, (l.bar.left + l.bar.right) * 0.5) - 0.5).abs() < 0.001);
        // A área de pegar a barrinha não cobre os botões.
        for b in [l.prev, l.play, l.next, l.close] {
            assert!(b.bottom <= l.bar_hit.top || b.right <= l.bar_hit.left, "botão por cima da barrinha");
        }
    }
}
