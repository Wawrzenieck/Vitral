//! Organização das janelas por jeito de ligar os monitores (para o Vitral Flow).
//!
//! Guarda onde cada janela estava para cada conjunto de monitores (só na memória, só
//! enquanto alguma regra usa "Restaurar a organização das janelas"). Quando aquele mesmo
//! conjunto volta (monitor reconectado), devolve as janelas que ainda existem ao lugar.

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowPlacement, IsWindow, SetWindowPlacement, WINDOWPLACEMENT,
};

/// No máximo tantos conjuntos de monitores lembrados (o mais antigo sai).
const MAX_SETUPS: usize = 4;

#[derive(Default)]
pub struct Layouts {
    setups: Vec<(String, Vec<(isize, WINDOWPLACEMENT)>)>,
}

/// Identifica o conjunto de monitores (posição e tamanho de cada um).
pub fn signature() -> String {
    let mut rects: Vec<RECT> = crate::sys::monitors().into_iter().map(|h| crate::sys::monitor_info(h).rcMonitor).collect();
    rects.sort_by_key(|r| (r.left, r.top));
    rects.iter().map(|r| format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)).collect::<Vec<_>>().join(";")
}

fn windows() -> Vec<(isize, WINDOWPLACEMENT)> {
    unsafe extern "system" fn cb(h: HWND, data: LPARAM) -> windows_core::BOOL {
        let v = unsafe { &mut *(data.0 as *mut Vec<HWND>) };
        v.push(h);
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut all as *mut _ as isize));
    }
    let me = std::process::id();
    all.into_iter()
        .filter(|h| crate::apps::is_app_window(*h, me))
        .filter_map(|h| {
            let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            unsafe { GetWindowPlacement(h, &mut wp).ok().map(|_| (h.0 as isize, wp)) }
        })
        .take(200)
        .collect()
}

impl Layouts {
    /// Guarda onde as janelas estão agora, para o conjunto de monitores de agora.
    pub fn remember(&mut self) {
        let sig = signature();
        let list = windows();
        self.setups.retain(|(s, _)| *s != sig);
        self.setups.push((sig, list));
        if self.setups.len() > MAX_SETUPS {
            self.setups.remove(0);
        }
    }

    pub fn knows_current(&self) -> bool {
        let sig = signature();
        self.setups.iter().any(|(s, _)| *s == sig)
    }

    /// Devolve as janelas ao lugar lembrado para os monitores de agora. Devolve quantas voltaram.
    pub fn restore(&self) -> usize {
        let sig = signature();
        let Some((_, list)) = self.setups.iter().find(|(s, _)| *s == sig) else { return 0 };
        let mut n = 0;
        for (h, wp) in list {
            let h = HWND(*h as *mut _);
            unsafe {
                if IsWindow(Some(h)).as_bool() && SetWindowPlacement(h, wp).is_ok() {
                    n += 1;
                }
            }
        }
        n
    }

    pub fn clear(&mut self) {
        self.setups.clear();
    }
}
