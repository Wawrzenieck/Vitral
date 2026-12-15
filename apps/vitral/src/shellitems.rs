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
    (n, b)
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

pub fn open_control_panel() {
    open("control.exe", "");
}

fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else {
        format!("{} MB", mb.ceil() as u64)
    }
}

/// Menu do botão direito na lixeira.
pub fn trash_menu(owner: HWND, x: i32, y: i32) {
    const C_OPEN: usize = 1;
    const C_EMPTY: usize = 2;
    const C_INFO: usize = 3;
    const C_BIN_SETTINGS: usize = 4;
    // Os números da última consulta (uma consulta nova sairia na hora errada: o menu já está aberto).
    let _ = trash_full(owner);
    let (n, bytes) = (TRASH_ITEMS.load(Ordering::Relaxed), TRASH_BYTES.load(Ordering::Relaxed));
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let info = if n == 0 {
            vitral_core::i18n::tr("A lixeira está vazia").into_owned()
        } else if n == 1 {
            format!("{} · {}", vitral_core::i18n::tr("1 item na lixeira"), size_text(bytes))
        } else {
            format!("{} · {}", vitral_core::i18n::tr(&format!("{n} itens na lixeira")), size_text(bytes))
        };
        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, C_INFO, &HSTRING::from(info));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, C_OPEN, &crate::text::tw("Abrir a lixeira"));
        crate::menu::set_icon(menu, C_OPEN, '\u{E838}');
        let _ = AppendMenuW(menu, if n == 0 { MF_STRING | MF_GRAYED } else { MF_STRING }, C_EMPTY, &crate::text::tw("Esvaziar a lixeira…"));
        crate::menu::set_icon(menu, C_EMPTY, '\u{E74D}');
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, C_BIN_SETTINGS, &crate::text::tw("Espaço em disco e limpeza"));
        crate::menu::set_icon(menu, C_BIN_SETTINGS, '\u{EDA2}');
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
        _ => {}
    }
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
pub fn control_menu(owner: HWND, x: i32, y: i32) {
    let cmd = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (i, (label, _, _, icon)) in PANEL.iter().enumerate() {
            if label.is_empty() {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            } else {
                let _ = AppendMenuW(menu, MF_STRING, i + 1, &crate::text::tw(label));
                crate::menu::set_icon(menu, i + 1, *icon);
            }
        }
        let _ = SetForegroundWindow(owner);
        let c = crate::menu::track(menu, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RIGHTBUTTON, x, y, owner);
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        let _ = DestroyMenu(menu);
        c
    };
    if let Some((_, file, args, _)) = cmd.checked_sub(1).and_then(|i| PANEL.get(i)) {
        open(file, args);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn panel_items_have_targets() {
        for (label, file, _, _) in super::PANEL {
            assert_eq!(label.is_empty(), file.is_empty());
        }
    }
}
