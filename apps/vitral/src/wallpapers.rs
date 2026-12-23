//! Papel de parede por monitor ou panorâmico, pela interface pública do Windows
//! (`IDesktopWallpaper`). Quem guarda e desenha é o próprio Windows: o Vitral não gasta memória
//! com isso e a escolha continua valendo mesmo com o Vitral fechado.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::{DWPOS_FILL, DWPOS_SPAN, DesktopWallpaper, IDesktopWallpaper};
use windows::core::{HSTRING, PCWSTR};

fn api() -> Option<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok() }
}

/// O identificador que o Windows usa para o monitor cujo retângulo é `rect`.
fn monitor_id(w: &IDesktopWallpaper, rect: RECT) -> Option<HSTRING> {
    unsafe {
        let n = w.GetMonitorDevicePathCount().ok()?;
        for i in 0..n {
            let Ok(id) = w.GetMonitorDevicePathAt(i) else { continue };
            let s = HSTRING::from_wide(id.as_wide());
            CoTaskMemFree(Some(id.0 as *const _));
            if w.GetMonitorRECT(&s).is_ok_and(|r| r == rect) {
                return Some(s);
            }
        }
        None
    }
}

/// Janela "Abrir" para escolher uma imagem.
pub fn choose_image(owner: HWND, title: &str) -> Option<String> {
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows::core::w;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Imagens"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.webp;*.heic;*.tif;*.tiff") }];
        d.SetFileTypes(&filters).ok()?;
        let _ = d.SetTitle(&crate::text::tw(title));
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_FILEMUSTEXIST);
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Uma imagem só no monitor `n` (1, 2, …). Os outros ficam como estão.
pub fn set_on_monitor(n: usize, path: &str) -> Result<(), &'static str> {
    let w = api().ok_or("O Windows não deixou trocar o papel de parede.")?;
    let h = *crate::sys::monitors().get(n.wrapping_sub(1)).ok_or("Esse monitor não existe.")?;
    let rect = crate::sys::monitor_info(h).rcMonitor;
    let id = monitor_id(&w, rect).ok_or("O Windows não reconheceu esse monitor.")?;
    unsafe {
        // Panorâmico usa uma imagem para todos: volta para "preencher" para cada um ter a sua.
        if w.GetPosition().is_ok_and(|p| p == DWPOS_SPAN) {
            let _ = w.SetPosition(DWPOS_FILL);
        }
        w.SetWallpaper(&id, &HSTRING::from(path)).map_err(|_| "O Windows não aceitou essa imagem.")
    }
}

/// A mesma imagem em todos os monitores.
pub fn set_all(path: &str) -> Result<(), &'static str> {
    let w = api().ok_or("O Windows não deixou trocar o papel de parede.")?;
    unsafe {
        if w.GetPosition().is_ok_and(|p| p == DWPOS_SPAN) {
            let _ = w.SetPosition(DWPOS_FILL);
        }
        w.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)).map_err(|_| "O Windows não aceitou essa imagem.")
    }
}

/// Uma imagem atravessando todos os monitores (panorâmica).
pub fn set_span(path: &str) -> Result<(), &'static str> {
    let w = api().ok_or("O Windows não deixou trocar o papel de parede.")?;
    unsafe {
        w.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)).map_err(|_| "O Windows não aceitou essa imagem.")?;
        w.SetPosition(DWPOS_SPAN).map_err(|_| "O Windows não aceitou o modo panorâmico.")
    }
}
