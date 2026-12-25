//! Visão das janelas: todas as janelas abertas de uma vez, em cada monitor, com as áreas de
//! trabalho no alto. Clique (ou setas e Enter) traz a janela; Esc volta como estava.
//!
//! As miniaturas são desenhadas ao vivo pelo próprio Windows (DWM), sem copiar imagem para a
//! nossa memória, e saem voando de onde cada janela está. Fechada, não existe nada.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, ID2D1Bitmap1};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::{ease_out, hit, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::{apps, sys, text};

/// Ida e volta das miniaturas.
const FLY_IN: f32 = 0.26;
const FLY_OUT: f32 = 0.18;
const TITLE_H: f32 = 30.0;
const GAP: f32 = 28.0;
const DESK_W: f32 = 132.0;
const DESK_H: f32 = 34.0;

struct Cell {
    hwnd: HWND,
    thumb: isize,
    title: String,
    /// Onde a janela está (pixels, dentro da nossa janela) e para onde vai.
    from: D2D_RECT_F,
    to: D2D_RECT_F,
}

struct Pane {
    win: GlassWin,
    hmon: HMONITOR,
    cells: Vec<Cell>,
    desks: Vec<(String, D2D_RECT_F)>,
    mouse: Option<(f32, f32)>,
    dirty: bool,
}

struct Leaving {
    at: Instant,
    /// Quanto da ida já tinha acontecido (fechar no meio não dá salto).
    from: f32,
    pick: Option<HWND>,
}

struct View {
    panes: Vec<Pane>,
    opened: Instant,
    leaving: Option<Leaving>,
    /// Escolhida pelo teclado: (monitor, janela).
    sel: Option<(usize, usize)>,
    desk_now: usize,
    icons: HashMap<isize, Option<ID2D1Bitmap1>>,
    /// Janela que estava na frente (Esc volta para ela).
    before: HWND,
    placed: bool,
}

thread_local! {
    static V: RefCell<Option<View>> = const { RefCell::new(None) };
}

/// Arruma retângulos de tamanhos diferentes numa área, todos na mesma escala (a maior que
/// couber, no máximo 1), em linhas centralizadas e na ordem recebida.
fn arrange(sizes: &[(f32, f32)], area: D2D_RECT_F, gap: f32, title: f32) -> Vec<D2D_RECT_F> {
    let n = sizes.len();
    if n == 0 {
        return Vec::new();
    }
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    let row_of = |rows: usize, i: usize| i * rows / n;
    let mut best = (0.0f32, 1usize);
    for rows in 1..=n {
        let mut k = 1.0f32;
        let mut tall = 0.0;
        for r in 0..rows {
            let line: Vec<_> = (0..n).filter(|i| row_of(rows, *i) == r).map(|i| sizes[i]).collect();
            let w: f32 = line.iter().map(|s| s.0).sum();
            k = k.min((aw - gap * (line.len().saturating_sub(1)) as f32).max(1.0) / w.max(1.0));
            tall += line.iter().map(|s| s.1).fold(0.0, f32::max);
        }
        k = k.min((ah - (gap + title) * rows as f32 + gap).max(1.0) / f32::max(tall, 1.0));
        if k > best.0 + 1e-4 {
            best = (k, rows);
        }
    }
    let (k, rows) = best;
    let mut out = vec![rect(0.0, 0.0, 0.0, 0.0); n];
    let heights: Vec<f32> = (0..rows).map(|r| (0..n).filter(|i| row_of(rows, *i) == r).map(|i| sizes[i].1 * k).fold(0.0, f32::max)).collect();
    let used: f32 = heights.iter().sum::<f32>() + title * rows as f32 + gap * (rows - 1) as f32;
    let mut y = area.top + (ah - used) * 0.5;
    for (r, h) in heights.iter().enumerate() {
        let line: Vec<usize> = (0..n).filter(|i| row_of(rows, *i) == r).collect();
        let w: f32 = line.iter().map(|i| sizes[*i].0 * k).sum::<f32>() + gap * (line.len() - 1) as f32;
        let mut x = area.left + (aw - w) * 0.5;
        for i in line {
            let (iw, ih) = (sizes[i].0 * k, sizes[i].1 * k);
            out[i] = rect(x, y + (h - ih) * 0.5, iw, ih);
            x += iw + gap;
        }
        y += h + title + gap;
    }
    out
}

fn mix(a: &D2D_RECT_F, b: &D2D_RECT_F, t: f32) -> D2D_RECT_F {
    let m = |x: f32, y: f32| x + (y - x) * t;
    D2D_RECT_F { left: m(a.left, b.left), top: m(a.top, b.top), right: m(a.right, b.right), bottom: m(a.bottom, b.bottom) }
}

pub fn is_open() -> bool {
    V.with_borrow(|v| v.is_some())
}

pub fn owns(h: HWND) -> bool {
    V.try_with(|v| v.try_borrow().is_ok_and(|v| v.as_ref().is_some_and(|v| v.panes.iter().any(|p| p.win.hwnd == h)))).unwrap_or(false)
}

pub fn dirty() -> bool {
    V.with_borrow(|v| v.as_ref().is_some_and(|v| v.moving() || v.panes.iter().any(|p| p.dirty)))
}

/// Abre em todos os monitores. Aberta, fecha.
pub fn toggle(gpu: &Gpu, prints: bool) -> windows_core::Result<()> {
    if is_open() {
        leave(None);
        return Ok(());
    }
    let before = unsafe { GetForegroundWindow() };
    let wins: Vec<HWND> = crate::switcher::windows_now().into_iter().filter(|h| unsafe { !IsIconic(*h).as_bool() }).collect();
    let desks = vitral_shell::vdesk::names();
    let desk_now = vitral_shell::vdesk::state().map_or(0, |s| s.1);
    let mut panes = Vec::new();
    for hmon in sys::monitors() {
        let info = sys::monitor_info(hmon);
        let m = info.rcMonitor;
        let s = sys::monitor_scale(hmon);
        let mut params = panel_params(0.0);
        // Só escurece o fundo: sem captura nem desfoque numa janela do tamanho da tela.
        params.static_tint = [0.02, 0.025, 0.04];
        params.body_alpha = 0.66;
        params.rim_intensity = 0.0;
        params.light1.intensity = 0.0;
        params.light2.intensity = 0.0;
        params.cursor_intensity = 0.0;
        params.grain = 0.0;
        let mut win = GlassWin::new(gpu, m, s, true, prints, params)?;
        win.plain = true;
        let w = (m.right - m.left) as f32;
        // Áreas de trabalho: uma fileira no alto e o "+" no fim.
        let count = desks.len().max(1) + 1;
        let row = count as f32 * DESK_W + (count - 1) as f32 * 10.0;
        let x0 = (w / s - row).max(0.0) * 0.5;
        // Abaixo da ilha, mesmo com a barra superior desligada.
        let top = ((info.rcWork.top - m.top) as f32 / s + 16.0).max(46.0);
        let chips = (0..count)
            .map(|i| {
                let name = if i + 1 == count {
                    "+".to_string()
                } else {
                    desks.get(i).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| vitral_core::i18n::tr(&format!("Área {}", i + 1)).into_owned())
                };
                let r = rect(x0 + i as f32 * (DESK_W + 10.0), top, DESK_W, DESK_H);
                (name, rect(r.left * s, r.top * s, DESK_W * s, DESK_H * s))
            })
            .collect();
        let mine: Vec<HWND> = wins.iter().copied().filter(|h| unsafe { MonitorFromWindow(*h, MONITOR_DEFAULTTONEAREST) } == hmon).collect();
        let rects: Vec<RECT> = mine.iter().map(|h| visible_rect(*h)).collect();
        let area = rect(w * 0.05, (top + DESK_H + 26.0) * s, w * 0.90, (info.rcWork.bottom - m.top) as f32 - (top + DESK_H + 26.0 + 34.0) * s);
        let sizes: Vec<(f32, f32)> = rects.iter().map(|r| ((r.right - r.left).max(1) as f32, (r.bottom - r.top).max(1) as f32)).collect();
        let to = arrange(&sizes, area, GAP * s, TITLE_H * s);
        let cells = mine
            .into_iter()
            .zip(rects)
            .zip(to)
            .map(|((hwnd, r), to)| Cell {
                hwnd,
                // Registradas na ordem de trás para a frente (abaixo), para a da frente ficar por cima no voo.
                thumb: 0,
                title: apps::window_title(hwnd),
                from: rect((r.left - m.left) as f32, (r.top - m.top) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32),
                to,
            })
            .collect();
        let mut pane = Pane { win, hmon, cells, desks: chips, mouse: None, dirty: true };
        for c in pane.cells.iter_mut().rev() {
            c.thumb = unsafe { DwmRegisterThumbnail(pane.win.hwnd, c.hwnd).unwrap_or(0) };
        }
        panes.push(pane);
    }
    log::info!("visão das janelas: {} janela(s) em {} monitor(es)", panes.iter().map(|p| p.cells.len()).sum::<usize>(), panes.len());
    V.set(Some(View { panes, opened: Instant::now(), leaving: None, sel: None, desk_now, icons: HashMap::new(), before, placed: false }));
    Ok(())
}

/// Janela sem as bordas invisíveis de redimensionar.
fn visible_rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32).is_err() {
            let _ = GetWindowRect(h, &mut r);
        }
    }
    r
}

/// Começa a fechar: as miniaturas voltam para o lugar e só então a escolhida vem para a frente.
pub fn leave(pick: Option<HWND>) {
    V.with_borrow_mut(|v| {
        if let Some(v) = v {
            if v.leaving.is_none() {
                v.leaving = Some(Leaving { at: Instant::now(), from: v.progress(), pick });
            }
        }
    });
}

/// Fecha na hora (placa de vídeo trocada, saindo do Vitral).
pub fn close() {
    V.take();
}

impl View {
    fn progress(&self) -> f32 {
        if crate::appearance::reduced_motion() {
            return if self.leaving.is_some() { 0.0 } else { 1.0 };
        }
        match &self.leaving {
            Some(l) => l.from * (1.0 - ease_out((l.at.elapsed().as_secs_f32() * vitral_ui::spring::speed() / FLY_OUT).min(1.0))),
            None => ease_out((self.opened.elapsed().as_secs_f32() * vitral_ui::spring::speed() / FLY_IN).min(1.0)),
        }
    }

    fn moving(&self) -> bool {
        self.leaving.is_some() || !self.placed
    }

    /// Todas as janelas em ordem, para as setas.
    fn step(&mut self, dx: i32, dy: i32) {
        let all: Vec<(usize, usize)> = self.panes.iter().enumerate().flat_map(|(p, x)| (0..x.cells.len()).map(move |c| (p, c))).collect();
        if all.is_empty() {
            return;
        }
        let Some((p, c)) = self.sel else {
            self.sel = all.first().copied();
            self.refresh();
            return;
        };
        if dy == 0 {
            let i = all.iter().position(|x| *x == (p, c)).unwrap_or(0) as i32;
            self.sel = Some(all[(i + dx).rem_euclid(all.len() as i32) as usize]);
        } else {
            // A mais perto na direção da seta, no mesmo monitor.
            let mid = |r: &D2D_RECT_F| ((r.left + r.right) * 0.5, (r.top + r.bottom) * 0.5);
            let (x0, y0) = mid(&self.panes[p].cells[c].to);
            let near = self.panes[p]
                .cells
                .iter()
                .enumerate()
                .filter_map(|(i, k)| {
                    let (x, y) = mid(&k.to);
                    let d = (y - y0) * dy as f32;
                    (d > 8.0).then(|| (i, d + (x - x0).abs() * 0.5))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = near {
                self.sel = Some((p, i));
            }
        }
        self.refresh();
    }

    fn refresh(&mut self) {
        for p in &mut self.panes {
            p.dirty = true;
        }
    }
}

/// Desenha. Devolve a janela a trazer para a frente quando a saída termina.
pub fn frame(gpu: &Gpu) -> windows_core::Result<()> {
    let mut end: Option<(Option<HWND>, HWND)> = None;
    let r = V.with_borrow_mut(|slot| {
        let Some(v) = slot.as_mut() else { return Ok(()) };
        let first = !v.placed && v.leaving.is_none() && v.panes.iter().all(|p| p.dirty);
        let t = v.progress();
        let sel = v.sel;
        let leaving = v.leaving.is_some();
        for (pi, p) in v.panes.iter_mut().enumerate() {
            for c in &p.cells {
                place_thumb(c, &mix(&c.from, &c.to, t));
            }
            if std::mem::take(&mut p.dirty) {
                draw_pane(gpu, p, &mut v.icons, sel.filter(|s| s.0 == pi).map(|s| s.1), v.desk_now)?;
            }
        }
        if first {
            // O fundo escurece aos poucos; as miniaturas já estão exatamente em cima das janelas.
            for (i, p) in v.panes.iter().enumerate() {
                p.win.fade_in(FLY_IN * 0.8);
                p.win.show(i == 0);
            }
        } else {
            // Acompanha o ritmo do monitor (as miniaturas não passam pelo nosso swapchain).
            unsafe {
                let _ = DwmFlush();
            }
        }
        if !leaving && t >= 1.0 {
            v.placed = true;
        }
        if leaving && t <= 0.001 {
            end = Some((v.leaving.as_ref().and_then(|l| l.pick), v.before));
        }
        Ok(())
    });
    if r.is_err() {
        close();
        return r;
    }
    if let Some((pick, before)) = end {
        close();
        apps::activate(pick.unwrap_or(before));
    }
    Ok(())
}

fn place_thumb(c: &Cell, r: &D2D_RECT_F) {
    if c.thumb == 0 {
        return;
    }
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT { left: r.left.round() as i32, top: r.top.round() as i32, right: r.right.round() as i32, bottom: r.bottom.round() as i32 },
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
        ..Default::default()
    };
    unsafe {
        let _ = DwmUpdateThumbnailProperties(c.thumb, &props);
    }
}

fn close_button(r: &D2D_RECT_F, s: f32) -> D2D_RECT_F {
    rect(r.right - 24.0 * s, r.bottom + 5.0 * s, 24.0 * s, 24.0 * s)
}

fn draw_pane(gpu: &Gpu, p: &mut Pane, icons: &mut HashMap<isize, Option<ID2D1Bitmap1>>, sel: Option<usize>, desk_now: usize) -> windows_core::Result<()> {
    let s = p.win.scale;
    let px = (20.0 * s) as u32;
    for c in &p.cells {
        icons.entry(c.hwnd.0 as isize).or_insert_with(|| crate::switcher::window_icon(gpu, c.hwnd, px));
    }
    let (w, h) = p.win.size_px();
    let mouse = p.mouse;
    let (cells, desks) = (&p.cells, &p.desks);
    p.win.draw(gpu, None, Quality::Economia, ShapeRect { x: 0.0, y: 0.0, w, h }, None, |c| {
        let over = |r: &D2D_RECT_F| mouse.is_some_and(|(x, y)| hit(r, x, y));
        for (i, (name, r)) in desks.iter().enumerate() {
            let now = i == desk_now && i + 1 < desks.len();
            c.color(1.0, 1.0, 1.0, if now { 0.26 } else if over(r) { 0.18 } else { 0.09 });
            c.fill_round(*r, 11.0 * s);
            c.color(1.0, 1.0, 1.0, if now { 1.0 } else { 0.82 });
            text::draw(c.d2d, &c.fonts.button, c.brush, name, *r);
        }
        if cells.is_empty() {
            c.color(1.0, 1.0, 1.0, 0.7);
            text::draw(c.d2d, &c.fonts.button, c.brush, "Nenhuma janela aberta neste monitor", rect(0.0, h * 0.5 - 16.0 * s, w, 32.0 * s));
        }
        for (i, cell) in cells.iter().enumerate() {
            let r = cell.to;
            let zone = D2D_RECT_F { left: r.left, top: r.top, right: r.right, bottom: r.bottom + TITLE_H * s };
            let hot = over(&zone);
            if hot || sel == Some(i) {
                // A miniatura cobre o meio: o contorno fica do lado de fora dela.
                let o = 4.0 * s;
                let ring = D2D_RECT_F { left: r.left - o, top: r.top - o, right: r.right + o, bottom: r.bottom + o };
                c.accent(if sel == Some(i) { 1.0 } else { 0.8 });
                unsafe {
                    c.d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ring, radiusX: 10.0 * s, radiusY: 10.0 * s }, c.brush, 3.0 * s, None);
                }
            }
            let mut left = r.left;
            if let Some(Some(b)) = icons.get(&(cell.hwnd.0 as isize)) {
                let ir = rect(left, r.bottom + 7.0 * s, 20.0 * s, 20.0 * s);
                unsafe {
                    c.d2d.DrawBitmap(b, Some(&ir), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                }
                left += 28.0 * s;
            }
            c.color(1.0, 1.0, 1.0, 0.94);
            let t: Vec<u16> = cell.title.encode_utf16().collect();
            unsafe {
                c.d2d.DrawText(
                    &t,
                    &c.fonts.small,
                    &D2D_RECT_F { left, top: r.bottom + 6.0 * s, right: (r.right - if hot { 28.0 * s } else { 0.0 }).max(left), bottom: r.bottom + 28.0 * s },
                    c.brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            if hot {
                let b = close_button(&r, s);
                c.color(1.0, 1.0, 1.0, if over(&b) { 0.28 } else { 0.12 });
                c.fill_round(b, 12.0 * s);
                c.color(1.0, 1.0, 1.0, 0.95);
                text::draw(c.d2d, &c.fonts.small_icon, c.brush, text::glyph::CLOSE, b);
            }
        }
    })
}

/// Mensagens das nossas janelas.
pub fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    enum Do {
        Nothing,
        Leave(Option<HWND>),
        Desk(usize),
        NewDesk,
    }
    let act = V.with(|v| {
        let Ok(mut v) = v.try_borrow_mut() else { return None };
        let v = v.as_mut()?;
        let pi = v.panes.iter().position(|p| p.win.hwnd == hwnd)?;
        let pt = ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
        let p = &mut v.panes[pi];
        let s = p.win.scale;
        let at = |p: &Pane| p.cells.iter().position(|c| hit(&D2D_RECT_F { bottom: c.to.bottom + TITLE_H * s, ..c.to }, pt.0, pt.1));
        Some(match msg {
            WM_MOUSEMOVE => {
                p.mouse = Some(pt);
                p.dirty = true;
                Do::Nothing
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                if let Some(i) = p.desks.iter().position(|(_, r)| hit(r, pt.0, pt.1)) {
                    if i + 1 == p.desks.len() { Do::NewDesk } else { Do::Desk(i) }
                } else if let Some(i) = at(p) {
                    let c = &p.cells[i];
                    if msg == WM_MBUTTONUP || hit(&close_button(&c.to, s), pt.0, pt.1) {
                        apps::close(c.hwnd);
                        let gone = p.cells.remove(i);
                        unregister(&gone);
                        p.dirty = true;
                        v.sel = None;
                        Do::Nothing
                    } else {
                        Do::Leave(Some(c.hwnd))
                    }
                } else {
                    Do::Leave(None)
                }
            }
            WM_KEYDOWN => match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => Do::Leave(None),
                VK_RETURN | VK_SPACE => Do::Leave(v.sel.and_then(|(p, c)| v.panes.get(p)?.cells.get(c).map(|c| c.hwnd))),
                VK_RIGHT | VK_TAB => {
                    v.step(1, 0);
                    Do::Nothing
                }
                VK_LEFT => {
                    v.step(-1, 0);
                    Do::Nothing
                }
                VK_DOWN => {
                    v.step(0, 1);
                    Do::Nothing
                }
                VK_UP => {
                    v.step(0, -1);
                    Do::Nothing
                }
                _ => return None,
            },
            // Outro programa veio para a frente: sai de cima.
            WM_ACTIVATE if (wp.0 & 0xffff) as u32 == WA_INACTIVE => {
                let to = HWND(lp.0 as *mut _);
                if v.opened.elapsed() > Duration::from_millis(300) && !v.panes.iter().any(|p| p.win.hwnd == to) { Do::Leave(None) } else { return None }
            }
            WM_ERASEBKGND => Do::Nothing,
            _ => return None,
        })
    })?;
    match act {
        Do::Nothing => {}
        Do::Leave(pick) => leave(pick),
        Do::Desk(i) => {
            close();
            vitral_shell::vdesk::go_to(i);
        }
        Do::NewDesk => {
            close();
            vitral_shell::vdesk::create();
        }
    }
    Some(LRESULT(0))
}

pub fn invalidate() {
    V.with(|v| {
        if let Ok(mut v) = v.try_borrow_mut() {
            if let Some(v) = v.as_mut() {
                v.refresh();
            }
        }
    });
}

fn unregister(c: &Cell) {
    if c.thumb != 0 {
        unsafe {
            let _ = DwmUnregisterThumbnail(c.thumb);
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.hmon;
        for c in &self.cells {
            unregister(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arruma_sem_sobrepor_e_dentro_da_area() {
        let area = rect(100.0, 80.0, 1700.0, 900.0);
        for n in 1..=24usize {
            let sizes: Vec<(f32, f32)> = (0..n).map(|i| (500.0 + (i * 137 % 1400) as f32, 300.0 + (i * 211 % 760) as f32)).collect();
            let out = arrange(&sizes, area, 28.0, 30.0);
            assert_eq!(out.len(), n);
            for (i, r) in out.iter().enumerate() {
                assert!(r.left >= area.left - 0.5 && r.right <= area.right + 0.5, "{n}: {i} sai pelos lados");
                assert!(r.top >= area.top - 0.5 && r.bottom + 30.0 <= area.bottom + 30.5, "{n}: {i} sai por cima ou por baixo");
                // Proporção mantida.
                let k = (r.right - r.left) / (r.bottom - r.top);
                assert!((k - sizes[i].0 / sizes[i].1).abs() < 0.01);
                for q in &out[i + 1..] {
                    assert!(r.right <= q.left + 0.5 || q.right <= r.left + 0.5 || r.bottom <= q.top + 0.5 || q.bottom <= r.top + 0.5, "{n}: sobrepôs");
                }
            }
        }
    }

    #[test]
    fn janela_pequena_nunca_cresce() {
        let out = arrange(&[(300.0, 200.0)], rect(0.0, 0.0, 1900.0, 1000.0), 28.0, 30.0);
        assert!((out[0].right - out[0].left - 300.0).abs() < 0.01);
        assert!(arrange(&[], rect(0.0, 0.0, 10.0, 10.0), 1.0, 1.0).is_empty());
    }
}
