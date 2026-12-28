//! Lixeira e Painel de Controle na barra superior (clique abre, botão direito mostra opções).
//!
//! Tudo que fala com o Windows roda numa thread à parte: abrir pastas do sistema e consultar a
//! lixeira podem demorar (disco dormindo, rede), e a barra não pode congelar por isso.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR};

/// A lixeira tem alguma coisa (para o pontinho no ícone).
static TRASH_FULL: AtomicBool = AtomicBool::new(false);
/// Quantos itens e bytes a lixeira tinha na última consulta.
static TRASH_ITEMS: AtomicU64 = AtomicU64::new(0);
static TRASH_BYTES: AtomicU64 = AtomicU64::new(0);
/// Última consulta (para não perguntar ao Windows a cada quadro).
static LAST_QUERY: Mutex<Option<Instant>> = Mutex::new(None);
static QUERYING: AtomicBool = AtomicBool::new(false);
/// Janela que recebe "a lixeira mudou" (a principal do Vitral).
static NOTIFY: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Mensagem: wParam 0 = o Windows avisou que a lixeira mudou; 1 = a contagem nova chegou.
pub const WM_APP_TRASH: u32 = WM_APP + 66;

fn notify_done() {
    let h = NOTIFY.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_TRASH, windows::Win32::Foundation::WPARAM(1), Default::default());
        }
    }
}

/// Pede ao Windows para avisar quando a lixeira mudar (apagar um arquivo, esvaziar, restaurar):
/// assim o ícone anima na hora, sem ficar perguntando.
pub fn watch(main: HWND) -> Option<u32> {
    use windows::Win32::UI::Shell::{
        CSIDL_BITBUCKET, SHCNE_ALLEVENTS, SHCNRF_InterruptLevel, SHCNRF_NewDelivery, SHCNRF_ShellLevel, SHChangeNotifyEntry, SHChangeNotifyRegister,
        SHGetSpecialFolderLocation,
    };
    NOTIFY.store(main.0 as isize, Ordering::Relaxed);
    unsafe {
        let pidl = SHGetSpecialFolderLocation(None, CSIDL_BITBUCKET as i32).ok()?;
        let entry = SHChangeNotifyEntry { pidl, fRecursive: true.into() };
        let id = SHChangeNotifyRegister(main, SHCNRF_ShellLevel | SHCNRF_InterruptLevel | SHCNRF_NewDelivery, SHCNE_ALLEVENTS.0 as i32, WM_APP_TRASH, 1, &entry);
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
        (id != 0).then_some(id)
    }
}

/// O Windows avisou que a lixeira mudou: consulta de novo em segundo plano (avisos em rajada
/// viram uma consulta só).
pub fn changed() {
    invalidate();
    if QUERYING.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Ok(mut g) = LAST_QUERY.lock() {
        *g = Some(Instant::now());
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(250));
        query_now();
        QUERYING.store(false, Ordering::Release);
        notify_done();
    });
}

/// Consulta a lixeira agora (bloqueia: use fora da thread da interface).
fn query_now() -> (u64, u64) {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    let ok = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok();
    let (n, b) = if ok { (info.i64NumItems.max(0) as u64, info.i64Size.max(0) as u64) } else { (0, 0) };
    TRASH_ITEMS.store(n, Ordering::Relaxed);
    TRASH_BYTES.store(b, Ordering::Relaxed);
    TRASH_FULL.store(n > 0, Ordering::Relaxed);
    // A lista dos últimos apagados só é lida de novo quando a lixeira mudou.
    if RECENT_KEY.swap(n ^ b.rotate_left(17), Ordering::AcqRel) != n ^ b.rotate_left(17) {
        let list = if n == 0 { Vec::new() } else { bin::recent(5) };
        if let Ok(mut g) = RECENT.lock() {
            *g = list;
        }
    }
    (n, b)
}

/// Um arquivo na lixeira: nome, pasta de onde saiu, quando foi apagado (FILETIME) e o caminho
/// interno (identifica o item para restaurar).
#[derive(Clone, Debug)]
pub struct Deleted {
    pub name: String,
    pub from: String,
    pub when: i64,
    key: String,
}

static RECENT: Mutex<Vec<Deleted>> = Mutex::new(Vec::new());
static RECENT_KEY: AtomicU64 = AtomicU64::new(u64::MAX);

/// Os últimos arquivos apagados (da última consulta).
pub fn recent_deleted() -> Vec<Deleted> {
    RECENT.lock().map(|g| g.clone()).unwrap_or_default()
}

/// "há 5 min", "há 3 h", "ontem", "há 4 dias".
pub fn ago(filetime: i64) -> String {
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    let now = unsafe {
        let f = GetSystemTimeAsFileTime();
        ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as i64
    };
    let min = ((now - filetime).max(0) / 600_000_000) as u64;
    let tr = |t: &str| vitral_core::i18n::tr(t).into_owned();
    match min {
        0 => tr("agora mesmo"),
        1..=59 => tr(&format!("há {min} min")),
        60..=1439 => tr(&format!("há {} h", min / 60)),
        1440..=2879 => tr("ontem"),
        _ => tr(&format!("há {} dias", min / 1440)),
    }
}

/// Texto do balão da lixeira: quantos itens e os últimos apagados.
pub fn trash_tip() -> String {
    let n = TRASH_ITEMS.load(Ordering::Relaxed);
    let tr = |t: &str| vitral_core::i18n::tr(t).into_owned();
    if n == 0 {
        return format!("{}\n{}", tr("A lixeira está vazia"), tr("Botão direito: opções"));
    }
    let head = if n == 1 { tr("1 item na lixeira") } else { tr(&format!("{n} itens na lixeira")) };
    let mut t = format!("{head} · {}", size_text(TRASH_BYTES.load(Ordering::Relaxed)));
    let list = recent_deleted();
    if !list.is_empty() {
        t.push_str(&format!("\n{}", tr("Apagados por último:")));
        for d in list.iter().take(4) {
            let name: String = if d.name.chars().count() > 34 { d.name.chars().take(33).chain(['…']).collect() } else { d.name.clone() };
            t.push_str(&format!("\n{name} · {}", ago(d.when)));
        }
    }
    t.push_str(&format!("\n{}", tr("Botão direito: restaurar ou esvaziar")));
    t
}

/// Devolve um arquivo da lixeira para onde ele estava (o mesmo "Restaurar" do Explorer).
pub fn restore(d: &Deleted) {
    let (key, name) = (d.key.clone(), d.name.clone());
    std::thread::spawn(move || {
        let ok = bin::restore(&key);
        if ok {
            log::info!("lixeira: restaurado \"{name}\"");
        } else {
            log::warn!("lixeira: não deu para restaurar \"{name}\"");
        }
        RECENT_KEY.store(u64::MAX, Ordering::Relaxed);
        invalidate();
        query_now();
        notify_done();
    });
}

/// Conversa com a pasta Lixeira do Windows (sempre numa thread à parte, com COM próprio).
mod bin {
    use super::Deleted;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
    use windows::Win32::UI::Shell::{
        CMINVOKECOMMANDINFO, CSIDL_BITBUCKET, IContextMenu, IEnumIDList, IShellFolder, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHGDN_FORPARSING,
        SHGDN_NORMAL, SHGetDesktopFolder, SHGetSpecialFolderLocation, StrRetToStrW,
    };
    use windows_core::PCSTR;

    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    fn folder() -> Option<(Com, IShellFolder)> {
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
                return None;
            }
            let com = Com;
            let desk = SHGetDesktopFolder().ok()?;
            let pidl = SHGetSpecialFolderLocation(None, CSIDL_BITBUCKET as i32).ok()?;
            let f: windows_core::Result<IShellFolder> = desk.BindToObject(pidl, None);
            CoTaskMemFree(Some(pidl as *const _));
            Some((com, f.ok()?))
        }
    }

    fn name_of(f: &IShellFolder, pidl: *const ITEMIDLIST, flags: windows::Win32::UI::Shell::SHGDNF) -> Option<String> {
        unsafe {
            let mut sr = STRRET::default();
            f.GetDisplayNameOf(pidl, flags, &mut sr).ok()?;
            let mut p = windows_core::PWSTR::null();
            StrRetToStrW(&mut sr, Some(pidl), &mut p).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    }

    /// Cada item da lixeira: (pidl, caminho interno). Quem chama libera os pidls.
    fn each(f: &IShellFolder, mut visit: impl FnMut(*mut ITEMIDLIST, &str) -> bool) {
        unsafe {
            let mut list: Option<IEnumIDList> = None;
            if f.EnumObjects(windows::Win32::Foundation::HWND::default(), (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32, &mut list).is_err() {
                return;
            }
            let Some(list) = list else { return };
            loop {
                let mut one = [std::ptr::null_mut::<ITEMIDLIST>(); 1];
                let mut got = 0u32;
                if list.Next(&mut one, Some(&mut got)).is_err() || got == 0 {
                    break;
                }
                let pidl = one[0];
                let stop = match name_of(f, pidl, SHGDN_FORPARSING) {
                    Some(key) => visit(pidl, &key),
                    None => false,
                };
                CoTaskMemFree(Some(pidl as *const _));
                if stop {
                    break;
                }
            }
        }
    }

    /// Lê o arquivo "$I…" que o Windows guarda ao lado de cada item apagado: data e caminho original.
    fn info_file(key: &str) -> Option<(i64, String)> {
        let path = std::path::Path::new(key);
        let file = path.file_name()?.to_str()?;
        let rest = file.strip_prefix("$R")?;
        let bytes = std::fs::read(path.with_file_name(format!("$I{rest}"))).ok()?;
        if bytes.len() < 24 {
            return None;
        }
        let when = i64::from_le_bytes(bytes[16..24].try_into().ok()?);
        let version = i64::from_le_bytes(bytes[0..8].try_into().ok()?);
        let text = if version >= 2 && bytes.len() >= 28 { &bytes[28..] } else { &bytes[24..] };
        let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
        Some((when, String::from_utf16_lossy(&units)))
    }

    /// Os `max` itens apagados mais recentemente.
    pub fn recent(max: usize) -> Vec<Deleted> {
        let Some((_com, f)) = folder() else { return Vec::new() };
        let mut all: Vec<Deleted> = Vec::new();
        each(&f, |pidl, key| {
            // Na lixeira o nome vem com o caminho inteiro: fica só o do arquivo.
            let full = name_of(&f, pidl, SHGDN_NORMAL).unwrap_or_default();
            let name = std::path::Path::new(&full).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(full);
            let (when, original) = info_file(key).unwrap_or((0, String::new()));
            let from = std::path::Path::new(&original).parent().map(|p| p.display().to_string()).unwrap_or_default();
            all.push(Deleted { name, from, when, key: key.to_string() });
            all.len() >= 5000
        });
        all.sort_by(|a, b| b.when.cmp(&a.when));
        all.truncate(max);
        all
    }

    /// Restaura o item com esse caminho interno pelo menu do próprio Windows ("undelete").
    pub fn restore(key: &str) -> bool {
        let Some((_com, f)) = folder() else { return false };
        let mut ok = false;
        each(&f, |pidl, k| {
            if !k.eq_ignore_ascii_case(key) {
                return false;
            }
            unsafe {
                let items = [pidl as *const ITEMIDLIST];
                if let Ok(m) = f.GetUIObjectOf::<IContextMenu>(windows::Win32::Foundation::HWND::default(), &items, None) {
                    let info = CMINVOKECOMMANDINFO {
                        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                        lpVerb: PCSTR(b"undelete\0".as_ptr()),
                        nShow: 1,
                        ..Default::default()
                    };
                    ok = m.InvokeCommand(&info).is_ok();
                }
            }
            true
        });
        ok
    }
}

/// A lixeira tem itens? Pede uma consulta nova em segundo plano se a última tiver mais de 20 s.
/// `bar` recebe um aviso (redesenhar) quando a resposta mudar.
pub fn trash_full(bar: HWND) -> bool {
    let stale = LAST_QUERY.lock().ok().is_none_or(|g| g.is_none_or(|t| t.elapsed() > Duration::from_secs(20)));
    if stale && !QUERYING.swap(true, Ordering::AcqRel) {
        if let Ok(mut g) = LAST_QUERY.lock() {
            *g = Some(Instant::now());
        }
        let _ = bar;
        let before = TRASH_ITEMS.load(Ordering::Relaxed);
        std::thread::spawn(move || {
            let (n, _) = query_now();
            QUERYING.store(false, Ordering::Release);
            if n != before {
                notify_done();
            }
        });
    }
    TRASH_FULL.load(Ordering::Relaxed)
}

/// Quantos itens a lixeira tinha na última consulta.
pub fn trash_count() -> u64 {
    TRASH_ITEMS.load(Ordering::Relaxed)
}

/// Força a próxima consulta (depois de esvaziar, por exemplo).
fn invalidate() {
    if let Ok(mut g) = LAST_QUERY.lock() {
        *g = None;
    }
}

fn open(file: &str, args: &str) {
    log::info!("barra: abrindo {file} {args}");
    crate::apps::shell_async("open", file.to_string(), args.to_string(), |_| {});
}

pub fn open_trash() {
    open("shell:RecycleBinFolder", "");
}

/// Nomes internos do Windows: a Lixeira e as duas vistas do Painel de Controle.
const TRASH_ID: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const PANEL_IDS: [&str; 2] = ["::{26EE0668-A00A-44D7-9371-BEB064C98683}", "::{21EC2020-3AEA-1069-A2DD-08002B30309D}"];

fn is_trash(id: &str) -> bool {
    id.eq_ignore_ascii_case(TRASH_ID)
}

fn is_panel(id: &str) -> bool {
    PANEL_IDS.iter().any(|p| id.get(..p.len()).is_some_and(|i| i.eq_ignore_ascii_case(p)))
}

/// Clique no ícone da Lixeira: abre; se já está aberta, traz para a frente; se já está na
/// frente, minimiza (como um app no dock).
pub fn toggle_trash() {
    toggle_folder(is_trash, "shell:RecycleBinFolder");
}

/// O mesmo para o Painel de Controle.
pub fn toggle_control_panel() {
    toggle_folder(is_panel, "control.exe");
}

fn toggle_folder(is: fn(&str) -> bool, target: &'static str) {
    /// Última vez que mandamos abrir: o Explorer demora um pouco para mostrar a janela.
    static OPENING: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    // Quem estava na frente na hora do clique (a barra não toma o foco).
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
        match crate::selection::window_showing(is) {
            Some(h) if h.0 as isize == front && !unsafe { IsIconic(h) }.as_bool() => crate::apps::minimize(h),
            Some(h) => crate::apps::activate(h),
            None => {
                let mut last = OPENING.lock().unwrap_or_else(|e| e.into_inner());
                if !last.is_some_and(|(t, at)| t == target && at.elapsed() < Duration::from_secs(2)) {
                    *last = Some((target, Instant::now()));
                    open(target, "");
                }
            }
        }
        if com {
            unsafe { CoUninitialize() };
        }
        BUSY.store(false, Ordering::Release);
    });
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{} MB", mb.ceil() as u64)
    }
}

/// O que a pessoa escolheu das opções da barra, no fim dos menus que são de cada ícone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarPick {
    None,
    /// Esconder este ícone.
    Hide,
    /// Abrir o menu geral da barra.
    Menu,
}

const C_BAR_HIDE: usize = 9001;
const C_BAR_MENU: usize = 9002;

/// "Esconder: X" e "Opções da barra…" no fim do menu próprio de um ícone.
pub fn bar_entries(menu: HMENU, label: &str) {
    unsafe {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, C_BAR_HIDE, &HSTRING::from(crate::text::trf("Esconder: {}", &vitral_core::i18n::tr(label))));
        crate::menu::set_icon(menu, C_BAR_HIDE, '\u{ED1A}');
        let _ = AppendMenuW(menu, MF_STRING, C_BAR_MENU, &crate::text::tw("Opções da barra…"));
        crate::menu::set_icon(menu, C_BAR_MENU, '\u{E713}');
    }
}

pub fn bar_pick(cmd: usize) -> BarPick {
    match cmd {
        C_BAR_HIDE => BarPick::Hide,
        C_BAR_MENU => BarPick::Menu,
        _ => BarPick::None,
    }
}

/// Menu do botão direito na lixeira.
pub fn trash_menu(owner: HWND, x: i32, y: i32) -> BarPick {
    const C_OPEN: usize = 1;
    const C_EMPTY: usize = 2;
    const C_INFO: usize = 3;
    const C_BIN_SETTINGS: usize = 4;
    const C_RESTORE: usize = 100;
    let recent = recent_deleted();
    // Os números da última consulta (uma consulta nova sairia na hora errada: o menu já está aberto).
    let _ = trash_full(owner);
    let (n, bytes) = (TRASH_ITEMS.load(Ordering::Relaxed), TRASH_BYTES.load(Ordering::Relaxed));
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return BarPick::None };
        let info = if n == 0 {
            vitral_core::i18n::tr("A lixeira está vazia").into_owned()
        } else if n == 1 {
            format!("{} · {}", vitral_core::i18n::tr("1 item na lixeira"), size_text(bytes))
        } else {
            format!("{} · {}", vitral_core::i18n::tr(&format!("{n} itens na lixeira")), size_text(bytes))
        };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, C_INFO, &HSTRING::from(info));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        // Últimos apagados: clicar restaura para a pasta de origem.
        if n > 0 && !recent.is_empty() {
            let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, C_INFO, &crate::text::tw("Restaurar (clique no arquivo):"));
            for (i, d) in recent.iter().enumerate() {
                let name: String = if d.name.chars().count() > 40 { d.name.chars().take(39).chain(['…']).collect() } else { d.name.clone() };
                // Pasta de onde saiu (só o nome), para saber para onde ele volta.
                let folder = std::path::Path::new(&d.from).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| d.from.clone());
                let label = if folder.is_empty() { format!("{name}\t{}", ago(d.when)) } else { format!("{name}  ({folder})\t{}", ago(d.when)) };
                let _ = AppendMenuW(menu, MF_STRING, C_RESTORE + i, &HSTRING::from(label));
                crate::menu::set_icon(menu, C_RESTORE + i, '\u{E7A7}');
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        let _ = AppendMenuW(menu, MF_STRING, C_OPEN, &crate::text::tw("Abrir a lixeira"));
        crate::menu::set_icon(menu, C_OPEN, '\u{E838}');
        let _ = AppendMenuW(menu, if n == 0 { MF_STRING | MF_GRAYED } else { MF_STRING }, C_EMPTY, &crate::text::tw("Esvaziar a lixeira…"));
        crate::menu::set_icon(menu, C_EMPTY, '\u{E74D}');
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, C_BIN_SETTINGS, &crate::text::tw("Espaço em disco e limpeza"));
        crate::menu::set_icon(menu, C_BIN_SETTINGS, '\u{EDA2}');
        bar_entries(menu, "Lixeira");
        let _ = SetForegroundWindow(owner);
        let c = crate::menu::track(menu, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON, x, y, owner);
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        c
    };
    match cmd {
        C_OPEN => open_trash(),
        C_EMPTY => {
            log::info!("barra: esvaziar a lixeira (o Windows pede confirmação)");
            std::thread::spawn(move || {
                // Sem dono: a confirmação do Windows não pode prender a thread da interface.
                let _ = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), 0) };
                invalidate();
                query_now();
                notify_done();
            });
        }
        C_BIN_SETTINGS => open("ms-settings:storagesense", ""),
        c if c >= C_RESTORE && c < C_RESTORE + recent.len() => restore(&recent[c - C_RESTORE]),
        _ => {}
    }
    bar_pick(cmd)
}

/// Atalhos do Painel de Controle: (texto, o que abrir, argumentos, ícone).
const PANEL: &[(&str, &str, &str, char)] = &[
    ("Painel de Controle", "control.exe", "", '\u{E9E9}'),
    ("", "", "", ' '),
    ("Programas e Recursos", "control.exe", "appwiz.cpl", '\u{E71D}'),
    ("Dispositivos e Impressoras", "control.exe", "printers", '\u{E749}'),
    ("Gerenciador de Dispositivos", "devmgmt.msc", "", '\u{E772}'),
    ("Som", "control.exe", "mmsys.cpl", '\u{E767}'),
    ("Opções de Energia", "control.exe", "powercfg.cpl", '\u{E83F}'),
    ("Conexões de Rede", "control.exe", "ncpa.cpl", '\u{E839}'),
    ("Mouse", "control.exe", "main.cpl", '\u{E962}'),
    ("Data e Hora", "control.exe", "timedate.cpl", '\u{E787}'),
    ("Contas de Usuário", "control.exe", "/name Microsoft.UserAccounts", '\u{E77B}'),
    ("Fontes", "control.exe", "fonts", '\u{E8D2}'),
    ("", "", "", ' '),
    ("Propriedades do Sistema", "control.exe", "sysdm.cpl", '\u{E7F4}'),
    ("Firewall do Windows", "control.exe", "firewall.cpl", '\u{E83D}'),
    ("Ferramentas do Windows", "control.exe", "admintools", '\u{E90F}'),
    ("Todas as opções do Painel", "explorer.exe", "shell:::{ED7BA470-8E54-465E-825C-99712043E01C}", '\u{E8FD}'),
];

/// Menu do botão direito no Painel de Controle.
pub fn control_menu(owner: HWND, x: i32, y: i32) -> BarPick {
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return BarPick::None };
        for (i, (label, _, _, icon)) in PANEL.iter().enumerate() {
            if label.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let _ = AppendMenuW(menu, MF_STRING, i + 1, &crate::text::tw(label));
                crate::menu::set_icon(menu, i + 1, *icon);
            }
        }
        bar_entries(menu, "Painel de Controle do Windows");
        let _ = SetForegroundWindow(owner);
        let c = crate::menu::track(menu, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON, x, y, owner);
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        c
    };
    if let Some((_, file, args, _)) = cmd.checked_sub(1).and_then(|i| PANEL.get(i)) {
        open(file, args);
    }
    bar_pick(cmd)
}

#[cfg(test)]
mod tests {
    #[test]
    fn folder_ids() {
        assert!(super::is_trash("::{645ff040-5081-101b-9f08-00aa002f954e}"));
        assert!(super::is_panel("::{26EE0668-A00A-44D7-9371-BEB064C98683}\\0"));
        assert!(!super::is_panel("C:\\Windows"));
        assert!(!super::is_trash("::{26EE0668-A00A-44D7-9371-BEB064C98683}"));
    }

    #[test]
    fn panel_items_have_targets() {
        for (label, file, _, _) in super::PANEL {
            assert_eq!(label.is_empty(), file.is_empty());
        }
    }
}

#[cfg(test)]
mod bin_live {
    /// Teste manual (só lê): lista os últimos apagados da lixeira deste PC.
    #[test]
    #[ignore]
    fn list_recent() {
        for d in super::bin::recent(5) {
            println!("{} | {} | {}", d.name, d.from, super::ago(d.when));
        }
    }
}

#[cfg(test)]
mod restore_live {
    /// Teste manual: restaura da lixeira o item cujo nome está em VITRAL_TESTE_RESTAURAR.
    #[test]
    #[ignore]
    fn restore_named() {
        let want = std::env::var("VITRAL_TESTE_RESTAURAR").unwrap();
        let d = super::bin::recent(50).into_iter().find(|d| d.name == want).expect("não achei na lixeira");
        assert!(super::bin::restore(&d.key));
    }
}
