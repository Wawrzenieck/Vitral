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
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::apps::AppRef;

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
    /// Não é um balão: o app começou a usar o microfone.
    pub mic: bool,
    /// O app, para o ícone.
    pub from: Option<AppRef>,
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
    let toast = toast.0 as isize;
    in_background(owner, move || {
        // O conteúdo do balão chega um instante depois da janela, e às vezes em partes (o texto
        // antes do nome de quem mandou): sem título, espera mais um pouco e lê de novo.
        let mut last: Option<Notification> = None;
        let mut fields = String::new();
        for wait in [250, 200, 350] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            let (texts, spoken) = read(HWND(toast as *mut _));
            let whole = texts.iter().any(|(i, _)| i == "TitleText");
            // Só o nome e o tamanho de cada campo: o texto do aviso nunca vai para o registro.
            fields = texts.iter().map(|(i, t)| format!("{}:{}", if i.is_empty() { "?" } else { i }, t.chars().count())).collect::<Vec<_>>().join(" ");
            if let Some(n) = parse(texts, &spoken) {
                last = Some(n);
            }
            if whole && last.as_ref().is_some_and(|n| !n.body.is_empty()) {
                break;
            }
        }
        let mut n = last?;
        if n.body.is_empty() {
            log::info!("notificação: veio uma linha só (campos: {fields})");
        }
        n.from = find_app(&n.app);
        Some(n)
    });
}

/// Um app abriu o microfone: acha o ícone dele e avisa o dono pelo mesmo caminho.
/// `id`: caminho do programa ou nome do pacote (apps da loja).
pub fn mic_async(owner: HWND, app: String, id: Option<String>) {
    in_background(owner, move || {
        let from = match &id {
            Some(p) if p.contains('\\') => Some(AppRef::from_launch(p)),
            Some(family) => crate::apps::all_apps().into_iter().find(|(_, i)| i.split_once('!').is_some_and(|(f, _)| f.eq_ignore_ascii_case(family))).map(|(_, i)| AppRef::from_launch(&crate::apps::app_launch(&i))),
            None => find_app(&app),
        };
        // Apps da loja: o nome bonito é o da lista de apps.
        let app = from.as_ref().filter(|a| a.aumid.is_some()).map_or(app, |a| a.name.clone());
        Some(Notification { app, title: String::new(), body: String::new(), mic: true, from })
    });
}

fn in_background(owner: HWND, f: impl FnOnce() -> Option<Notification> + Send + 'static) {
    let owner = owner.0 as isize;
    let _ = std::thread::Builder::new().name("notificação".into()).stack_size(512 * 1024).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        if let Some(n) = f() {
            let ptr = Box::into_raw(Box::new(n));
            unsafe {
                if PostMessageW(Some(HWND(owner as *mut _)), WM_APP_TOAST, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                    drop(Box::from_raw(ptr));
                }
            }
        }
        unsafe {
            CoUninitialize();
        }
    });
}

/// O app instalado com este nome (o balão só diz o nome). Guarda os últimos achados.
fn find_app(name: &str) -> Option<AppRef> {
    static SEEN: Mutex<Vec<(String, Option<AppRef>)>> = Mutex::new(Vec::new());
    if name.is_empty() {
        return None;
    }
    if let Some((_, a)) = SEEN.lock().ok()?.iter().find(|(n, _)| n == name) {
        return a.clone();
    }
    let all = crate::apps::all_apps();
    let found = best_match(name, &all).map(|id| AppRef::from_launch(&crate::apps::app_launch(id)));
    let mut seen = SEEN.lock().ok()?;
    if seen.len() >= 24 {
        seen.remove(0);
    }
    seen.push((name.to_string(), found.clone()));
    found
}

/// Nome igual; senão, um que comece igual ("Telegram" e "Telegram Desktop").
fn best_match<'a>(name: &str, all: &'a [(String, String)]) -> Option<&'a str> {
    let want = name.trim().to_lowercase();
    let starts = |a: &str, b: &str| b.chars().count() >= 4 && a.strip_prefix(b).is_some_and(|r| r.starts_with(' '));
    all.iter()
        .find(|(n, _)| n.to_lowercase() == want)
        .or_else(|| {
            all.iter().find(|(n, _)| {
                let n = n.to_lowercase();
                starts(&n, &want) || starts(&want, &n)
            })
        })
        .map(|(_, id)| id.as_str())
}

/// O que o balão mostra: os textos (nome do campo, texto) e as frases que o Windows prepara
/// para o leitor de telas ("Nova notificação de WhatsApp, Ana, Chego já").
fn read(toast: HWND) -> (Vec<(String, String)>, Vec<String>) {
    unsafe {
        (|| {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = uia.ElementFromHandle(toast).ok()?;
            let all = root.FindAll(TreeScope_Subtree, &uia.CreateTrueCondition().ok()?).ok()?;
            let mut texts: Vec<(String, String)> = Vec::new();
            let mut spoken: Vec<String> = Vec::new();
            for i in 0..all.Length().unwrap_or(0).min(48) {
                let Ok(el) = all.GetElement(i) else { continue };
                let Ok(name) = el.CurrentName() else { continue };
                let t = String::from_utf16_lossy(&name).trim().to_string();
                if t.is_empty() {
                    continue;
                }
                if el.CurrentControlType().is_ok_and(|c| c == UIA_TextControlTypeId) {
                    let id = el.CurrentAutomationId().map(|b| String::from_utf16_lossy(&b)).unwrap_or_default();
                    if texts.len() < 16 && !texts.iter().any(|(_, x)| *x == t) {
                        texts.push((id, t));
                    }
                } else if !spoken.contains(&t) {
                    spoken.push(t);
                }
            }
            Some((texts, spoken))
        })()
        .unwrap_or_default()
    }
}

/// Quem mandou, quando o balão só tem uma linha nos campos conhecidos (`line`): alguns apps, no
/// Windows 11, põem o nome da pessoa num campo sem nome, ou ele só aparece na frase do leitor.
fn sender(texts: &[(String, String)], spoken: &[String], app: &str, line: &str) -> Option<String> {
    let ok = |t: &str| {
        let n = t.chars().count();
        (1..=80).contains(&n) && t.chars().any(char::is_alphanumeric) && !t.eq_ignore_ascii_case(app) && t != line
    };
    // Um texto antes da mensagem que não é o nome do app nem a hora.
    let at = texts.iter().position(|(_, t)| t == line).unwrap_or(0);
    let known = |id: &str| ["SenderName", "Time", "App", "Attribution"].iter().any(|k| id.contains(k));
    if let Some((_, t)) = texts[..at].iter().find(|(i, t)| !known(i) && ok(t)) {
        return Some(t.clone());
    }
    // Na frase: o que está entre o nome do app e a mensagem.
    if app.is_empty() {
        return None;
    }
    spoken.iter().find_map(|s| {
        let from = s.find(app)? + app.len();
        let to = from + s[from..].find(line)?;
        let who = s[from..to].trim_matches(|c: char| c.is_whitespace() || ",.:;·|-–—、。，：".contains(c));
        ok(who).then(|| who.to_string())
    })
}

fn plain(app: String, title: String, body: String) -> Notification {
    Notification { app, title, body, mic: false, from: None }
}

/// Textos do balão com o nome de cada campo (SenderName, TitleText, MessageText no Windows 10
/// e 11). Sem esses nomes, vale a ordem: app, título, corpo. A central de notificações e
/// outros painéis do mesmo processo não têm título: ficam de fora.
fn parse(texts: Vec<(String, String)>, spoken: &[String]) -> Option<Notification> {
    let field = |id: &str| texts.iter().filter(|(i, _)| i == id).map(|(_, t)| t.clone()).collect::<Vec<_>>();
    let (app, title, body) = (field("SenderName"), field("TitleText"), field("MessageText"));
    if !title.is_empty() || !body.is_empty() {
        let (mut title, mut body) = (title, body);
        let app_name = app.join(" ");
        if title.len() + body.len() == 1 {
            let line = title.first().or(body.first()).cloned().unwrap_or_default();
            if let Some(who) = sender(&texts, spoken, &app_name, &line) {
                return Some(plain(app_name, who, line));
            }
        }
        if title.is_empty() {
            // Sem o campo do título: o cabeçalho da conversa, ou a primeira linha do texto.
            let other = texts.iter().find(|(i, t)| i.contains("Header") && !app.contains(t));
            title.push(match other {
                Some((_, t)) => t.clone(),
                None => body.remove(0),
            });
        }
        return Some(plain(app_name, title.join(" · "), body.join(" · ")));
    }
    if texts.iter().any(|(i, _)| !i.is_empty()) {
        return None;
    }
    let mut it = texts.into_iter().map(|(_, t)| t).filter(|t| t.chars().count() > 1);
    let first = it.next()?;
    let second = it.next();
    let rest: Vec<String> = it.collect();
    Some(match second {
        Some(s) if !rest.is_empty() => plain(first, s, rest.join(" · ")),
        Some(s) => plain(String::new(), first, s),
        None => plain(String::new(), first, String::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(v: &[&str]) -> Option<Notification> {
        parse(v.iter().map(|s| (String::new(), s.to_string())).collect(), &[])
    }

    #[test]
    fn toast_fields_by_name() {
        let f = |v: &[(&str, &str)]| parse(v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), &[]);
        let a = f(&[("SenderName", "Windows PowerShell"), ("TitleText", "Teste 7"), ("MessageText", "Corpo")]).unwrap();
        assert_eq!((a.app.as_str(), a.title.as_str(), a.body.as_str()), ("Windows PowerShell", "Teste 7", "Corpo"));
        let b = f(&[("SenderName", "App"), ("MessageText", "Só o texto")]).unwrap();
        assert_eq!((b.title.as_str(), b.body.as_str()), ("Só o texto", ""));
        // Sem título: a primeira linha é quem mandou.
        let c = f(&[("SenderName", "WhatsApp"), ("MessageText", "Ana"), ("MessageText", "Chego já")]).unwrap();
        assert_eq!((c.title.as_str(), c.body.as_str()), ("Ana", "Chego já"));
        let d = f(&[("SenderName", "WhatsApp"), ("HeaderText", "Família"), ("MessageText", "Oi")]).unwrap();
        assert_eq!((d.title.as_str(), d.body.as_str()), ("Família", "Oi"));
        // Painel sem campos de balão (central de notificações): ignora.
        assert!(f(&[("HeaderText", "Central de ações"), ("Clear", "Limpar tudo")]).is_none());
    }

    #[test]
    fn sender_outside_the_known_fields() {
        let f = |v: &[(&str, &str)], spoken: &[&str]| {
            let n = parse(v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), &spoken.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
            (n.app, n.title, n.body)
        };
        let want = ("WhatsApp".to_string(), "Ana".to_string(), "Check again".to_string());
        // Num campo sem nome, antes da mensagem.
        assert_eq!(f(&[("SenderName", "WhatsApp"), ("", "Ana"), ("MessageText", "Check again"), ("", "Reply")], &[]), want);
        // Só na frase do leitor de telas, em qualquer idioma.
        let only = [("SenderName", "WhatsApp"), ("MessageText", "Check again")];
        assert_eq!(f(&only, &["Dismiss", "New notification from WhatsApp, Ana, Check again."]), want);
        assert_eq!(f(&only, &["Nova notificação de WhatsApp. Ana. Check again"]), want);
        assert_eq!(f(&[("SenderName", "WhatsApp"), ("TitleText", "Check again")], &["WhatsApp: Ana: Check again"]), want);
        // Sem ninguém no meio (ou só a hora e os botões): fica como veio.
        let alone = ("WhatsApp".to_string(), "Check again".to_string(), String::new());
        assert_eq!(f(&only, &["New notification from WhatsApp, Check again"]), alone);
        assert_eq!(f(&[("SenderName", "WhatsApp"), ("TimeText", "10:20"), ("MessageText", "Check again"), ("", "Reply")], &[]), alone);
    }

    #[test]
    fn finds_the_app_by_name() {
        let all: Vec<(String, String)> = [("WhatsApp", "w!App"), ("Telegram Desktop", "t"), ("Paint", "p")].map(|(a, b)| (a.to_string(), b.to_string())).to_vec();
        assert_eq!(best_match("whatsapp", &all), Some("w!App"));
        assert_eq!(best_match("Telegram", &all), Some("t"));
        assert_eq!(best_match("Paint 3D", &all), Some("p"));
        assert_eq!(best_match("Tel", &all), None);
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
