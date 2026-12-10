//! Organizar janelas pelo teclado (Win+Alt + tecla), sem mexer no Explorer.
//!
//! - Win+Alt+← / →: metade da tela; repetindo, vira 1/3 e depois 2/3.
//! - Win+Alt+↑ / ↓: metade de cima / de baixo.
//! - Win+Alt+U / I / J / K: um quarto (U e I em cima, J e K embaixo).
//! - Win+Alt+Enter: ocupa a tela toda (com margem, sem maximizar).
//! - Win+Alt+C: no meio, num tamanho confortável.
//! - Win+Alt+O: organiza todas as janelas do monitor (a da frente grande à esquerda, as outras
//!   empilhadas à direita).
//! - Win+Alt+N: manda a janela para o próximo monitor, no mesmo lugar relativo.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{apps, sys};

/// Espaço entre as janelas e as bordas (DIP).
const GAP: f32 = 8.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    Left,
    Right,
    Top,
    Bottom,
    Quarter(u8),
    Fill,
    Center,
    TileAll,
    NextMonitor,
}

/// Atalhos: (tecla, comando). Todos com Win+Alt. (Win+Alt+números, T e M já são do Windows.)
pub const KEYS: [(u32, Cmd); 12] = [
    (0x25, Cmd::Left),
    (0x27, Cmd::Right),
    (0x26, Cmd::Top),
    (0x28, Cmd::Bottom),
    (0x55, Cmd::Quarter(0)), // U: em cima à esquerda
    (0x49, Cmd::Quarter(1)), // I: em cima à direita
    (0x4A, Cmd::Quarter(2)), // J: embaixo à esquerda
    (0x4B, Cmd::Quarter(3)), // K: embaixo à direita
    (0x0D, Cmd::Fill),
    (0x43, Cmd::Center),
    (0x4F, Cmd::TileAll),     // O: organizar todas
    (0x4E, Cmd::NextMonitor), // N: próximo monitor
];

/// Para repetir ←/→ e alternar 1/2 → 1/3 → 2/3.
#[derive(Default)]
pub struct Tiler {
    last: Option<(isize, Cmd, u8)>,
    /// Onde as janelas estavam antes do "organizar todas" (apertar de novo desfaz).
    undo: Option<Vec<(isize, RECT, bool)>>,
}

/// A janela da frente, se for uma janela de app comum.
fn target() -> Option<HWND> {
    let h = unsafe { GetForegroundWindow() };
    (!h.is_invalid() && apps::is_app_window(h, std::process::id())).then_some(h)
}

/// Área livre do monitor (pixels), já com a margem.
fn work(h: HWND) -> (RECT, f32) {
    let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let s = sys::monitor_scale(mon);
    let m = sys::monitor_info(mon).rcWork;
    let g = (GAP * s) as i32;
    (RECT { left: m.left + g, top: m.top + g, right: m.right - g, bottom: m.bottom - g }, s)
}

/// Coloca a janela no retângulo (pixels), descontando a borda invisível que o Windows 10/11
/// põe em volta das janelas (senão ficaria um vão de ~7 px).
pub fn place(h: HWND, r: RECT) {
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let mut outer = RECT::default();
        let mut vis = RECT::default();
        let _ = GetWindowRect(h, &mut outer);
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut vis as *mut _ as *mut _, size_of::<RECT>() as u32).is_ok();
        let (dl, dt, dr, db) = if ok { (vis.left - outer.left, vis.top - outer.top, outer.right - vis.right, outer.bottom - vis.bottom) } else { (0, 0, 0, 0) };
        let _ = SetWindowPos(
            h,
            None,
            r.left - dl,
            r.top - dt,
            (r.right - r.left) + dl + dr,
            (r.bottom - r.top) + dt + db,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

fn split(w: RECT, gap: i32) -> (i32, i32) {
    let mid = (w.left + w.right) / 2;
    (mid - gap / 2, mid + gap - gap / 2)
}

impl Tiler {
    pub fn run(&mut self, cmd: Cmd) {
        if cmd == Cmd::TileAll {
            self.last = None;
            match self.undo.take() {
                Some(saved) => restore(&saved),
                None => self.undo = tile_all(),
            }
            return;
        }
        let Some(h) = target() else { return };
        let (w, s) = work(h);
        let g = (GAP * s) as i32;
        // Repetir ←/→ na mesma janela: 1/2 → 1/3 → 2/3 → 1/2.
        let step = match self.last {
            Some((lh, lc, n)) if lh == h.0 as isize && lc == cmd && matches!(cmd, Cmd::Left | Cmd::Right) => (n + 1) % 3,
            _ => 0,
        };
        self.last = Some((h.0 as isize, cmd, step));
        let width = (w.right - w.left) as f32;
        let frac = [0.5, 1.0 / 3.0, 2.0 / 3.0][step as usize];
        let (ml, mr) = split(w, g);
        let (mt, mb) = {
            let mid = (w.top + w.bottom) / 2;
            (mid - g / 2, mid + g - g / 2)
        };
        let r = match cmd {
            Cmd::Left => RECT { right: w.left + (width * frac) as i32 - g / 2, ..w },
            Cmd::Right => RECT { left: w.right - (width * frac) as i32 + g / 2, ..w },
            Cmd::Top => RECT { bottom: mt, ..w },
            Cmd::Bottom => RECT { top: mb, ..w },
            Cmd::Quarter(q) => {
                let (l, r) = if q % 2 == 0 { (w.left, ml) } else { (mr, w.right) };
                let (t, b) = if q < 2 { (w.top, mt) } else { (mb, w.bottom) };
                RECT { left: l, top: t, right: r, bottom: b }
            }
            Cmd::Fill => w,
            Cmd::Center => {
                let (cw, ch) = (((w.right - w.left) as f32 * 0.62) as i32, ((w.bottom - w.top) as f32 * 0.72) as i32);
                let l = w.left + ((w.right - w.left) - cw) / 2;
                let t = w.top + ((w.bottom - w.top) - ch) / 2;
                RECT { left: l, top: t, right: l + cw, bottom: t + ch }
            }
            Cmd::NextMonitor => {
                next_monitor(h);
                return;
            }
            Cmd::TileAll => unreachable!(),
        };
        place(h, r);
    }
}

fn restore(saved: &[(isize, RECT, bool)]) {
    for &(h, r, zoomed) in saved {
        let h = HWND(h as *mut _);
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                continue;
            }
            let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            if zoomed {
                let _ = ShowWindow(h, SW_MAXIMIZE);
            }
        }
    }
    log::info!("janelas de volta para onde estavam ({})", saved.len());
}

/// A janela da frente ocupa a metade esquerda; as outras do mesmo monitor dividem a direita.
/// Devolve onde cada janela estava, para desfazer.
fn tile_all() -> Option<Vec<(isize, RECT, bool)>> {
    let front = target()?;
    let mon = unsafe { MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) };
    let mut list: Vec<HWND> = crate::switcher::windows_now()
        .into_iter()
        .filter(|&h| unsafe { !IsIconic(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == mon })
        .collect();
    list.retain(|&h| h != front);
    list.insert(0, front);
    // Mais de 7 janelas ficaria apertado demais: as demais ficam onde estão.
    list.truncate(7);
    let saved: Vec<(isize, RECT, bool)> = list
        .iter()
        .map(|&h| unsafe {
            let zoomed = IsZoomed(h).as_bool();
            let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let mut r = RECT::default();
            if zoomed && GetWindowPlacement(h, &mut wp).is_ok() {
                r = wp.rcNormalPosition;
            } else {
                let _ = GetWindowRect(h, &mut r);
            }
            (h.0 as isize, r, zoomed)
        })
        .collect();
    let (w, s) = work(front);
    let g = (GAP * s) as i32;
    if list.len() == 1 {
        place(front, w);
        return Some(saved);
    }
    let (ml, mr) = split(w, g);
    place(list[0], RECT { right: ml, ..w });
    let rest = &list[1..];
    let n = rest.len() as i32;
    let total = (w.bottom - w.top) - g * (n - 1);
    for (i, &h) in rest.iter().enumerate() {
        let i = i as i32;
        let top = w.top + i * (total / n + g);
        let bottom = if i == n - 1 { w.bottom } else { top + total / n };
        place(h, RECT { left: mr, top, right: w.right, bottom });
    }
    log::info!("janelas organizadas: {} no monitor (Win+Alt+O de novo desfaz)", list.len());
    Some(saved)
}

fn next_monitor(h: HWND) {
    let mons = sys::monitors();
    if mons.len() < 2 {
        return;
    }
    let cur = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let i = mons.iter().position(|m| *m == cur).unwrap_or(0);
    let next = mons[(i + 1) % mons.len()];
    let (a, b) = (sys::monitor_info(cur).rcWork, sys::monitor_info(next).rcWork);
    let mut r = RECT::default();
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32);
    }
    let zoomed = unsafe { IsZoomed(h).as_bool() };
    // Mesma posição e tamanho proporcionais no outro monitor.
    let fx = |x: i32| b.left + ((x - a.left) as f64 * (b.right - b.left) as f64 / (a.right - a.left).max(1) as f64) as i32;
    let fy = |y: i32| b.top + ((y - a.top) as f64 * (b.bottom - b.top) as f64 / (a.bottom - a.top).max(1) as f64) as i32;
    let nr = RECT { left: fx(r.left), top: fy(r.top), right: fx(r.right), bottom: fy(r.bottom) };
    place(h, nr);
    if zoomed {
        unsafe {
            let _ = ShowWindow(h, SW_MAXIMIZE);
        }
    }
}
