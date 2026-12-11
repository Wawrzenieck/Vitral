//! Monitores e detecção de tela cheia.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
    MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::Shell::{QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn cb(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> windows_core::BOOL {
        let v = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        v.push(h);
        TRUE
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

pub fn primary_monitor() -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
}

/// Escala do monitor (1.0 = 100%, 1.5 = 150%).
pub fn monitor_scale(h: HMONITOR) -> f32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut x, mut y) = (96u32, 96u32);
    unsafe {
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    x.max(48) as f32 / 96.0
}

pub fn monitor_info(h: HMONITOR) -> MONITORINFO {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(h, &mut mi);
    }
    mi
}

/// Um jogo em tela cheia exclusiva (Direct3D) está rodando?
pub fn is_game_fullscreen() -> bool {
    notification_state() == QUNS_RUNNING_D3D_FULL_SCREEN.0
}

/// Último estado de "não perturbe" do Windows (jogo/apresentação), lido numa thread à parte.
///
/// `SHQueryUserNotificationState` conversa com o Explorer e pode ficar presa por vários
/// segundos (principalmente com a barra do Windows escondida e a nossa bandeja no lugar),
/// então a interface nunca chama ela direto: pede uma leitura nova e usa a última que chegou.
fn notification_state() -> i32 {
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{Mutex, OnceLock};
    static STATE: AtomicI32 = AtomicI32::new(0);
    static ASK: OnceLock<Mutex<Sender<()>>> = OnceLock::new();
    let tx = ASK.get_or_init(|| {
        let (tx, rx) = channel::<()>();
        let _ = std::thread::Builder::new().name("estado-tela-cheia".into()).stack_size(64 * 1024).spawn(move || {
            while rx.recv().is_ok() {
                // Junta pedidos acumulados numa leitura só.
                while rx.try_recv().is_ok() {}
                let v = unsafe { SHQueryUserNotificationState() }.map(|s| s.0).unwrap_or(0);
                STATE.store(v, Ordering::Relaxed);
            }
        });
        Mutex::new(tx)
    });
    if let Ok(t) = tx.lock() {
        let _ = t.send(());
    }
    STATE.load(Ordering::Relaxed)
}

/// Há um jogo, vídeo ou apresentação em tela cheia no monitor `hmon`?
/// Janelas apenas maximizadas (com barra de título) não contam.
pub fn is_fullscreen_on(hmon: HMONITOR, ours: HWND) -> bool {
    let state = notification_state();
    state == QUNS_RUNNING_D3D_FULL_SCREEN.0
        || state == QUNS_PRESENTATION_MODE.0
        || foreground_fullscreen_on(hmon, ours).is_some()
}

/// Uma janela que cobre o monitor (inclusive em tela cheia sem bordas).
pub fn foreground_fullscreen_on(hmon: HMONITOR, ours: HWND) -> Option<HWND> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == ours {
            return None;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(fg, &mut cls) as usize;
        let cls = String::from_utf16_lossy(&cls[..n]);
        if matches!(cls.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        if MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != hmon {
            return None;
        }
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 {
            return None;
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return None;
        }
        let m = monitor_info(hmon).rcMonitor;
        (r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom).then_some(fg)
    }
}

/// Data e hora locais.
pub fn local_time() -> windows::Win32::Foundation::SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

/// Janela "Abrir" do Windows para escolher um vídeo. `None` se a pessoa cancelar.
/// Escolhe onde salvar (ou qual abrir) a cópia das configurações.
pub fn choose_settings_file(owner: HWND, save: bool) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, SIGDN_FILESYSPATH};
    use windows_core::{Interface, w};
    unsafe {
        let d: IFileDialog = if save {
            CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?.cast().ok()?
        } else {
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?.cast().ok()?
        };
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Vitral (*.ini)"), pszSpec: w!("*.ini") }];
        d.SetFileTypes(&filters).ok()?;
        let _ = d.SetDefaultExtension(w!("ini"));
        if save {
            let _ = d.SetFileName(w!("vitral-configuracoes.ini"));
        }
        let _ = d.SetTitle(&crate::text::tw(if save { "Exportar configurações" } else { "Importar configurações" }));
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | if save { FOS_OVERWRITEPROMPT } else { FOS_FILEMUSTEXIST });
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Janela "Abrir" para escolher a imagem do ícone de um app.
pub fn choose_icon(owner: HWND) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows_core::w;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Ícones e imagens"), pszSpec: w!("*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.gif;*.webp;*.exe;*.dll;*.lnk") }];
        d.SetFileTypes(&filters).ok()?;
        let _ = d.SetTitle(&crate::text::tw("Escolha o novo ícone"));
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_FILEMUSTEXIST);
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Janela do Windows para escolher uma pasta.
pub fn choose_folder(owner: HWND, title: &str) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::{FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = d.SetTitle(&crate::text::tw(title));
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_PICKFOLDERS);
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

pub fn choose_video(owner: HWND) -> Option<String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    use windows_core::w;
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let filters = [COMDLG_FILTERSPEC { pszName: w!("Vídeos"), pszSpec: w!("*.mp4;*.m4v;*.mov;*.wmv;*.mkv;*.webm;*.avi") }];
        d.SetFileTypes(&filters).ok()?;
        let _ = d.SetTitle(&crate::text::tw("Escolha o vídeo do papel de parede"));
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_FILEMUSTEXIST);
        d.Show(Some(owner)).ok()?;
        let name = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}
