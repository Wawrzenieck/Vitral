//! Receber arquivos arrastados (do próprio explorador, do Explorer ou de outro programa).

use std::sync::Mutex;

use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows_core::{Ref, implement};

#[implement(IDropTarget)]
struct Target {
    data: Mutex<Vec<std::path::PathBuf>>,
}

impl Target_Impl {
    fn over(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) {
        let files = std::mem::take(&mut *self.data.lock().unwrap());
        if let Some(e) = unsafe { effect.as_mut() } {
            *e = super::drag_over(&files, keys.0, pt.x, pt.y, *e);
        }
        *self.data.lock().unwrap() = files;
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        *self.data.lock().unwrap() = data.as_ref().map(crate::droptarget::files).unwrap_or_default();
        self.over(keys, pt, effect);
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        self.over(keys, pt, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows_core::Result<()> {
        self.data.lock().unwrap().clear();
        super::drag_leave();
        Ok(())
    }

    fn Drop(&self, _data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows_core::Result<()> {
        let files = std::mem::take(&mut *self.data.lock().unwrap());
        if let Some(e) = unsafe { effect.as_mut() } {
            let done = super::drag_over(&files, keys.0, pt.x, pt.y, *e);
            super::dropped(files, done);
            // Quem move somos nós: dizer "movido" faria a origem apagar os arquivos por conta própria.
            *e = if done == DROPEFFECT_NONE { done } else { DROPEFFECT_COPY };
        }
        Ok(())
    }
}

pub fn register(hwnd: HWND) {
    let t: IDropTarget = Target { data: Mutex::default() }.into();
    if let Err(e) = unsafe { RegisterDragDrop(hwnd, &t) } {
        log::warn!("explorador: sem arrastar e soltar ({e})");
    }
}

pub fn revoke(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}
