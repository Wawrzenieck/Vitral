//! Janelas no lugar ao reconectar monitores: a cada 5 min guarda onde cada janela aberta está
//! (por combinação de monitores, só na memória). Quando um monitor sai e volta, o Windows joga as
//! janelas para o que sobrou; ao voltar aquela combinação, cada janela volta para onde estava.
//! Janelas fechadas e minimizadas são ignoradas.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::BOOL;

thread_local! {
    static SNAP: RefCell<HashMap<String, Vec<(isize, WINDOWPLACEMENT)>>> = RefCell::new(HashMap::new());
}

fn eligible(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return false;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 || GetWindowTextLengthW(h) == 0 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        if cloaked != 0 {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        pid != std::process::id()
    }
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        let v = &mut *(lp.0 as *mut Vec<(isize, WINDOWPLACEMENT)>);
        if v.len() < 300 && eligible(h) {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(h, &mut wp).is_ok() && on_screen(&wp.rcNormalPosition) {
                v.push((h.0 as isize, wp));
            }
        }
        BOOL(1)
    }
}

/// Guarda onde as janelas estão nesta combinação de monitores.
pub fn snapshot(key: &str) {
    let mut v: Vec<(isize, WINDOWPLACEMENT)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize));
    }
    SNAP.with(|s| {
        let mut s = s.borrow_mut();
        s.insert(key.to_string(), v);
        // Poucas combinações bastam (casa, trabalho, notebook sozinho...).
        if s.len() > 8 {
            if let Some(k) = s.keys().find(|k| *k != key).cloned() {
                s.remove(&k);
            }
        }
    });
}

/// A posição cai em algum monitor? (as minimizadas ficam em -32000; guardar isso as prenderia lá)
fn on_screen(r: &RECT) -> bool {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    unsafe { !MonitorFromRect(r, MONITOR_DEFAULTTONULL).is_invalid() }
}

fn same(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

/// Devolve cada janela para onde estava nesta combinação. Devolve quantas mexeu.
pub fn restore(key: &str) -> usize {
    let list = SNAP.with(|s| s.borrow().get(key).cloned()).unwrap_or_default();
    let mut moved = 0;
    for (raw, wp) in list {
        let h = HWND(raw as *mut _);
        unsafe {
            if !IsWindow(Some(h)).as_bool() || IsIconic(h).as_bool() || !on_screen(&wp.rcNormalPosition) {
                continue;
            }
            let mut now = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(h, &mut now).is_ok() && now.showCmd == wp.showCmd && same(&now.rcNormalPosition, &wp.rcNormalPosition) {
                continue;
            }
            // Maximizada: primeiro volta ao lugar normal (no monitor certo), depois maximiza lá.
            let mut normal = wp;
            normal.showCmd = SW_SHOWNOACTIVATE.0 as u32;
            if SetWindowPlacement(h, &normal).is_ok() {
                if wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
                    let _ = ShowWindow(h, SW_SHOWMAXIMIZED);
                }
                moved += 1;
            }
        }
    }
    moved
}
