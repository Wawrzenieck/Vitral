//! Notificações do Windows na ilha.
//!
//! Sem identidade de pacote o Windows não deixa um app ler a central de notificações
//! (UserNotificationListener). Então: um gancho de eventos de acessibilidade (fora do
//! processo, sem injetar DLL) avisa quando a janela do balão aparece no ShellExperienceHost,
//! e uma thread curta lê os textos dela pela Automação da Interface do Usuário.
//! Nada sai do PC; o texto só vai para a ilha.
//!
//! "Só na ilha": o balão do Windows é tirado da tela assim que aparece (continua indo para a
//! central de notificações). A posição dele é guardada e devolvida ao desligar ou ao sair.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_TOAST: u32 = WM_APP + 49;

static OWNER: AtomicIsize = AtomicIsize::new(0);
static HOST_PID: AtomicU32 = AtomicU32::new(0);
static HIDE_BANNERS: AtomicBool = AtomicBool::new(false);
/// Balão tirado da tela e onde ele estava (para devolver).
static MOVED: Mutex<Option<(isize, i32, i32)>> = Mutex::new(None);

/// Liga ou desliga "só na ilha" (tirar o balão do Windows da tela).
pub fn set_hide_banners(on: bool) {
    HIDE_BANNERS.store(on, Ordering::Relaxed);
    if !on {
        put_back();
    }
}

/// Devolve o balão para onde o Windows o tinha posto.
pub fn put_back() {
    let moved = MOVED.lock().ok().and_then(|mut m| m.take());
    if let Some((h, x, y)) = moved {
        let hwnd = HWND(h as *mut _);
        unsafe {
            if IsWindow(Some(hwnd)).as_bool() {
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}

/// Janela de balão (pequena, num canto), e não a central de notificações (alta).
fn is_banner(hwnd: HWND) -> Option<windows::Win32::Foundation::RECT> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    unsafe {
        let mut r = windows::Win32::Foundation::RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let (mw, mh) = (mi.rcMonitor.right - mi.rcMonitor.left, mi.rcMonitor.bottom - mi.rcMonitor.top);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        (w > 0 && h > 0 && w < mw / 2 && h < mh / 2).then_some(r)
    }
}

fn hide_banner(hwnd: HWND) {
    let Some(r) = is_banner(hwnd) else { return };
    unsafe {
        let right = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
        if r.left >= right {
            return;
        }
        if let Ok(mut m) = MOVED.lock() {
            *m = Some((hwnd.0 as isize, r.left, r.top));
        }
        let _ = SetWindowPos(hwnd, None, right + 200, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

pub struct Notification {
    pub app: String,
    pub title: String,
    pub body: String,
}

pub struct Watcher {
    hooks: [HWINEVENTHOOK; 2],
    pub pid: u32,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            for h in self.hooks {
                let _ = UnhookWinEvent(h);
            }
        }
        OWNER.store(0, Ordering::Relaxed);
        put_back();
    }
}

fn host_pid() -> Option<u32> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        if Process32FirstW(snap, &mut e).is_ok() {
            loop {
                let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..end]).eq_ignore_ascii_case("ShellExperienceHost.exe") {
                    found = Some(e.th32ProcessID);
                    break;
                }
                if Process32NextW(snap, &mut e).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

unsafe extern "system" fn on_show(_: HWINEVENTHOOK, _event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || hwnd.is_invalid() {
        return;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if String::from_utf16_lossy(&buf[..n]) != "Windows.UI.Core.CoreWindow" {
        return;
    }
    let owner = OWNER.load(Ordering::Relaxed);
    if owner != 0 && HIDE_BANNERS.load(Ordering::Relaxed) {
        hide_banner(hwnd);
    }
    if owner != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(owner as *mut _)), WM_APP_TOAST, WPARAM(hwnd.0 as usize), LPARAM(0));
        }
    }
}

/// Começa a observar (só as janelas do ShellExperienceHost). `None` se ele não estiver rodando.
pub fn watch(owner: HWND) -> Option<Watcher> {
    let pid = host_pid()?;
    HOST_PID.store(pid, Ordering::Relaxed);
    OWNER.store(owner.0 as isize, Ordering::Relaxed);
    // O Windows reaproveita a janela do balão: às vezes mostra, às vezes só "descobre" (uncloak).
    const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
    let hooks = unsafe {
        [
            SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(on_show), pid, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_OBJECT_UNCLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(on_show), pid, 0, WINEVENT_OUTOFCONTEXT),
        ]
    };
    if hooks.iter().all(|h| h.is_invalid()) {
        return None;
    }
    log::info!("notificações: observando o Windows (processo {pid})");
    Some(Watcher { hooks, pid })
}

/// O processo que mostra os balões ainda é o mesmo?
pub fn host_alive(pid: u32) -> bool {
    host_pid() == Some(pid)
}

/// Lê o balão numa thread curta (a leitura conversa com outro processo e pode demorar)
/// e devolve o resultado ao dono como `WM_APP_TOAST` com lparam = Box<Notification>.
pub fn read_async(owner: HWND, toast: HWND) {
    let (owner, toast) = (owner.0 as isize, toast.0 as isize);
    let _ = std::thread::Builder::new().name("notificação".into()).stack_size(256 * 1024).spawn(move || {
        // O conteúdo do balão chega um instante depois da janela.
        std::thread::sleep(std::time::Duration::from_millis(250));
        let read = read(HWND(toast as *mut _));
        if let Some(n) = read {
            let ptr = Box::into_raw(Box::new(n));
            unsafe {
                if PostMessageW(Some(HWND(owner as *mut _)), WM_APP_TOAST, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                    drop(Box::from_raw(ptr));
                }
            }
        }
    });
}

fn read(toast: HWND) -> Option<Notification> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = uia.ElementFromHandle(toast).ok()?;
            let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_TextControlTypeId.0)).ok()?;
            let all = root.FindAll(TreeScope_Descendants, &cond).ok()?;
            let mut texts: Vec<(String, String)> = Vec::new();
            for i in 0..all.Length().unwrap_or(0).min(16) {
                let Ok(el) = all.GetElement(i) else { continue };
                let Ok(name) = el.CurrentName() else { continue };
                let id = el.CurrentAutomationId().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default();
                let t = String::from_utf16_lossy(&name).trim().to_string();
                if !t.is_empty() && !texts.iter().any(|(_, x)| *x == t) {
                    texts.push((id, t));
                }
            }
            parse(texts)
        })();
        CoUninitialize();
        result
    }
}

/// Textos do balão com o nome de cada campo (SenderName, TitleText, MessageText no Windows 10
/// e 11). Sem esses nomes, vale a ordem: app, título, corpo. A central de notificações e
/// outros painéis do mesmo processo não têm título: ficam de fora.
fn parse(texts: Vec<(String, String)>) -> Option<Notification> {
    let field = |id: &str| texts.iter().filter(|(i, _)| i == id).map(|(_, t)| t.clone()).collect::<Vec<_>>();
    let (app, title, body) = (field("SenderName"), field("TitleText"), field("MessageText"));
    if !title.is_empty() || !body.is_empty() {
        let mut title = title.join(" · ");
        let mut body = body.join(" · ");
        if title.is_empty() {
            std::mem::swap(&mut title, &mut body);
        }
        return Some(Notification { app: app.join(" "), title, body });
    }
    if texts.iter().any(|(i, _)| !i.is_empty()) {
        return None;
    }
    let mut it = texts.into_iter().map(|(_, t)| t).filter(|t| t.chars().count() > 1);
    let first = it.next()?;
    let second = it.next();
    let rest: Vec<String> = it.collect();
    Some(match second {
        Some(s) if !rest.is_empty() => Notification { app: first, title: s, body: rest.join(" · ") },
        Some(s) => Notification { app: String::new(), title: first, body: s },
        None => Notification { app: String::new(), title: first, body: String::new() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: &[&str]) -> Option<Notification> {
        parse(v.iter().map(|s| (String::new(), s.to_string())).collect())
    }

    #[test]
    fn toast_fields_by_name() {
        let f = |v: &[(&str, &str)]| parse(v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect());
        let a = f(&[("SenderName", "Windows PowerShell"), ("TitleText", "Teste 7"), ("MessageText", "Corpo")]).unwrap();
        assert_eq!((a.app.as_str(), a.title.as_str(), a.body.as_str()), ("Windows PowerShell", "Teste 7", "Corpo"));
        let b = f(&[("SenderName", "App"), ("MessageText", "Só o texto")]).unwrap();
        assert_eq!((b.title.as_str(), b.body.as_str()), ("Só o texto", ""));
        // Painel sem campos de balão (central de notificações): ignora.
        assert!(f(&[("HeaderText", "Central de ações"), ("Clear", "Limpar tudo")]).is_none());
    }

    #[test]
    fn toast_texts() {
        let a = n(&["Telegram Desktop", "Ana", "Chego em 10 min"]).unwrap();
        assert_eq!((a.app.as_str(), a.title.as_str(), a.body.as_str()), ("Telegram Desktop", "Ana", "Chego em 10 min"));
        let b = n(&["Backup concluído", "Seus arquivos estão salvos"]).unwrap();
        assert_eq!((b.app.as_str(), b.title.as_str()), ("", "Backup concluído"));
        assert!(n(&[]).is_none());
        assert!(n(&["x"]).is_none());
    }
}
