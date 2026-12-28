//! Arquivos selecionados no Explorer (janela de pasta da frente ou área de trabalho), pela
//! automação pública do próprio Explorer (ShellWindows). Nada é injetado no Explorer.

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IFolderView2, IShellBrowser, IShellWindows, IWebBrowserApp, SID_STopLevelBrowser, SIGDN_FILESYSPATH, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect};
use windows_core::Interface;

/// O que está selecionado e onde mostrar a roda (ponto da tela).
pub struct Picked {
    pub files: Vec<PathBuf>,
    pub at: POINT,
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

fn browser_of(disp: &IDispatch) -> Option<IShellBrowser> {
    let sp: IServiceProvider = disp.cast().ok()?;
    unsafe { sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser).ok() }
}

fn view_of(b: &IShellBrowser) -> Option<(IFolderView2, HWND)> {
    unsafe {
        let v = b.QueryActiveShellView().ok()?;
        let h = v.GetWindow().ok()?;
        Some((v.cast().ok()?, h))
    }
}

fn selected(fv: &IFolderView2) -> Vec<PathBuf> {
    let mut out = Vec::new();
    unsafe {
        let Ok(arr) = fv.GetSelection(false) else { return out };
        let n = arr.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(item) = arr.GetItemAt(i) else { continue };
            if let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                if let Ok(s) = p.to_string() {
                    out.push(PathBuf::from(s));
                }
                CoTaskMemFree(Some(p.0 as *const _));
            }
        }
    }
    out
}

/// Centro do ícone em foco na área de trabalho (para a roda abrir em volta dele).
fn desktop_icon_point(fv: &IFolderView2, view: HWND) -> Option<POINT> {
    unsafe {
        // O ícone em foco, se estiver selecionado; senão o primeiro selecionado.
        let item = |i: i32| fv.Item(i).ok().filter(|p| !p.is_null());
        let mut pidl = fv.GetFocusedItem().ok().filter(|i| *i >= 0).and_then(item);
        if let Some(p) = pidl {
            if fv.GetSelectionState(p).map(|s| s & 1 == 0).unwrap_or(true) {
                CoTaskMemFree(Some(p as *const _));
                pidl = None;
            }
        }
        let pidl = match pidl {
            Some(p) => p,
            None => item(fv.GetSelectedItem(-1).ok().filter(|i| *i >= 0)?)?,
        };
        let pos = fv.GetItemPosition(pidl);
        CoTaskMemFree(Some(pidl as *const _));
        let mut p = pos.ok()?;
        let mut sp = POINT::default();
        let _ = fv.GetSpacing(&mut sp);
        p.x += sp.x / 2;
        p.y += sp.y / 3;
        let _ = ClientToScreen(view, &mut p);
        Some(p)
    }
}

fn cursor_or_center(h: HWND) -> POINT {
    let mut c = POINT::default();
    let mut r = RECT::default();
    unsafe {
        let _ = GetCursorPos(&mut c);
        let _ = GetWindowRect(h, &mut r);
    }
    if c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom {
        c
    } else {
        POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 }
    }
}

/// Seleção da janela da frente, se for o Explorer. `None`: não é o Explorer ou nada selecionado.
pub fn foreground() -> Option<Picked> {
    of_window(unsafe { GetForegroundWindow() })
}

/// Seleção do Explorer nesta janela (ou da área de trabalho).
pub fn of_window(fg: HWND) -> Option<Picked> {
    if fg.0.is_null() {
        return None;
    }
    if crate::explorer::hwnd() == Some(fg) {
        let files = crate::explorer::selection();
        return (!files.is_empty()).then(|| Picked { files, at: cursor_or_center(fg) });
    }
    let class = class_of(fg);
    let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()? };
    if class == "Progman" || class == "WorkerW" {
        let empty = VARIANT::default();
        let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
        let mut hwnd = 0i32;
        let disp = unsafe { windows.FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()? };
        let (fv, view) = view_of(&browser_of(&disp)?)?;
        let files = selected(&fv);
        if files.is_empty() {
            return None;
        }
        let at = desktop_icon_point(&fv, view).unwrap_or_else(|| cursor_or_center(fg));
        return Some(Picked { files, at });
    }
    if class != "CabinetWClass" && class != "ExploreWClass" {
        return None;
    }
    // Várias abas (Windows 11) dividem a mesma janela: vale a que está visível.
    let n = unsafe { windows.Count().ok()? };
    for i in 0..n {
        let Ok(disp) = (unsafe { windows.Item(&VARIANT::from(i)) }) else { continue };
        let Ok(app) = disp.cast::<IWebBrowserApp>() else { continue };
        if unsafe { app.HWND() }.ok().map(|h| h.0 as isize) != Some(fg.0 as isize) {
            continue;
        }
        let Some((fv, view)) = browser_of(&disp).and_then(|b| view_of(&b)) else { continue };
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(view) }.as_bool() {
            continue;
        }
        let files = selected(&fv);
        if files.is_empty() {
            return None;
        }
        return Some(Picked { files, at: cursor_or_center(fg) });
    }
    None
}

/// Janela do Explorer que está mostrando uma pasta especial (`is` recebe o nome interno dela,
/// como "::{645FF040-…}"). Conversa com o Explorer: chamar fora da thread da interface.
pub fn window_showing(is: impl Fn(&str) -> bool) -> Option<HWND> {
    use windows::Win32::UI::Shell::{IShellItem, SIGDN_DESKTOPABSOLUTEPARSING};
    let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()? };
    let n = unsafe { windows.Count().ok()? };
    for i in 0..n {
        let Ok(disp) = (unsafe { windows.Item(&VARIANT::from(i)) }) else { continue };
        let Ok(app) = disp.cast::<IWebBrowserApp>() else { continue };
        let Ok(h) = (unsafe { app.HWND() }) else { continue };
        let Some((fv, view)) = browser_of(&disp).and_then(|b| view_of(&b)) else { continue };
        // Abas do Windows 11: só vale a que está à mostra.
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(view) }.as_bool() {
            continue;
        }
        let name = unsafe {
            let Ok(item) = fv.GetFolder::<IShellItem>() else { continue };
            let Ok(p) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
            let name = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            name
        };
        if is(&name) {
            return Some(HWND(h.0 as *mut _));
        }
    }
    None
}

/// Pasta aberta no Explorer desta janela (a aba visível). `None` se não for o Explorer.
pub fn folder_of(fg: HWND) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::IShellItem;
    if !fg.0.is_null() && crate::explorer::hwnd() == Some(fg) {
        return crate::explorer::folder();
    }
    if fg.0.is_null() || !matches!(class_of(fg).as_str(), "CabinetWClass" | "ExploreWClass") {
        return None;
    }
    let windows: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).ok()? };
    let n = unsafe { windows.Count().ok()? };
    for i in 0..n {
        let Ok(disp) = (unsafe { windows.Item(&VARIANT::from(i)) }) else { continue };
        let Ok(app) = disp.cast::<IWebBrowserApp>() else { continue };
        if unsafe { app.HWND() }.ok().map(|h| h.0 as isize) != Some(fg.0 as isize) {
            continue;
        }
        let Some((fv, view)) = browser_of(&disp).and_then(|b| view_of(&b)) else { continue };
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(view) }.as_bool() {
            continue;
        }
        unsafe {
            let item: IShellItem = fv.GetFolder().ok()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            return path;
        }
    }
    None
}
