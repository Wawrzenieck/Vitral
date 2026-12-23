//! Alvo de arrastar (OLE) do dock e das faixinhas da borda.
//!
//! Sem isto, um arquivo arrastado até a borda não mostra o dock escondido: durante o arrastar
//! o Windows não manda movimentos do mouse para as nossas janelas. Com o alvo registrado,
//! o Windows avisa quando o arrastar entra, passa, sai e solta, e o dock aparece na hora.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, POINTL, WPARAM};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_core::{Ref, implement};

/// wparam 0: o arrastar está sobre nós (lparam = ponto da tela); 1: saiu ou cancelou.
pub const WM_APP_DOCK_DRAG: u32 = WM_APP + 150;
/// wparam: Box<Dropped>.
pub const WM_APP_DOCK_DROP: u32 = WM_APP + 151;

pub struct Dropped {
    pub files: Vec<PathBuf>,
    pub x: i32,
    pub y: i32,
}

#[implement(IDropTarget)]
struct Target {
    owner: isize,
    files: AtomicBool,
}

fn format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn has_files(data: &IDataObject) -> bool {
    unsafe { data.QueryGetData(&format()).is_ok() }
}

pub(crate) fn files(data: &IDataObject) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mut med) = data.GetData(&format()) else { return out };
        let h = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(h, u32::MAX, None);
        for i in 0..n.min(500) {
            let len = DragQueryFileW(h, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(h, i, Some(&mut buf));
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
        }
        ReleaseStgMedium(&mut med);
    }
    out
}

fn pack(pt: &POINTL) -> LPARAM {
    LPARAM(((pt.x as u32 & 0xffff) | ((pt.y as u32 & 0xffff) << 16)) as isize)
}

impl Target_Impl {
    fn over(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
        let ok = self.files.load(Ordering::Relaxed);
        if let Some(e) = unsafe { effect.as_mut() } {
            *e = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
        if ok {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.owner as *mut _)), WM_APP_DOCK_DRAG, WPARAM(0), pack(pt));
            }
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        self.files.store(data.as_ref().is_some_and(has_files), Ordering::Relaxed);
        self.over(pt, effect);
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        self.over(pt, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows_core::Result<()> {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.owner as *mut _)), WM_APP_DOCK_DRAG, WPARAM(1), LPARAM(0));
        }
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        let list = data.as_ref().map(files).unwrap_or_default();
        if let Some(e) = unsafe { effect.as_mut() } {
            *e = if list.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
        }
        if !list.is_empty() {
            let ptr = Box::into_raw(Box::new(Dropped { files: list, x: pt.x, y: pt.y }));
            unsafe {
                if PostMessageW(Some(HWND(self.owner as *mut _)), WM_APP_DOCK_DROP, WPARAM(ptr as usize), LPARAM(0)).is_err() {
                    drop(Box::from_raw(ptr));
                }
            }
        }
        Ok(())
    }
}

/// Registra `hwnd` como alvo; os avisos vão para `owner` (a janela do dock).
pub fn register(hwnd: HWND, owner: HWND) {
    let t: IDropTarget = Target { owner: owner.0 as isize, files: AtomicBool::new(false) }.into();
    if let Err(e) = unsafe { RegisterDragDrop(hwnd, &t) } {
        log::warn!("dock: arrastar e soltar sem alvo OLE ({e})");
    }
}

/// Tira o registro (antes de destruir a janela).
pub fn revoke(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
