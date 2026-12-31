//! O que o instalador faz de verdade: tudo só para o usuário atual, sem administrador.
//!
//! - Programas em `%LOCALAPPDATA%\Programs\Vitral`, ou na pasta escolhida em "Configuração avançada".
//! - Atalho no menu Iniciar (e, se pedido, na área de trabalho).
//! - "Abrir com o Windows" em `HKCU\...\Run` (o mesmo valor que o Vitral usa).
//! - Entrada em "Aplicativos instalados" (`HKCU\...\Uninstall\Vitral`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, FindWindowW, GetClassNameW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
use windows_core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w};

pub const VITRAL: &[u8] = include_bytes!(concat!(env!("VITRAL_PAYLOAD_DIR"), "/vitral.exe"));
pub const GUARD: &[u8] = include_bytes!(concat!(env!("VITRAL_PAYLOAD_DIR"), "/vitral-guard.exe"));
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const UNINSTALL: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Vitral");
/// Nome do instalador dentro da pasta do Vitral (serve para desinstalar).
pub const SETUP_NAME: &str = "vitral-setup.exe";

/// Pasta padrão: `%LOCALAPPDATA%\Programs\Vitral`.
pub fn default_dir() -> PathBuf {
    // Nos testes, nunca a pasta de verdade: ali está o Vitral que a pessoa usa.
    #[cfg(test)]
    return tests::sandbox().join("padrao").join("Vitral");
    #[cfg(not(test))]
    real_default_dir()
}

#[cfg_attr(test, allow(dead_code))]
fn real_default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join("Vitral")
}

/// Onde o Vitral está instalado hoje: a pasta anotada em "Aplicativos instalados" ou a padrão.
pub fn installed_dir() -> Option<PathBuf> {
    let noted = read_string(UNINSTALL, w!("InstallLocation")).map(PathBuf::from).filter(|d| d.is_absolute());
    noted.into_iter().chain(Some(default_dir())).find(|d| installed(d))
}

/// A pasta do próprio programa, quando ele é o `vitral-setup.exe` guardado junto do Vitral
/// (é assim que "Aplicativos instalados" chama a desinstalação).
pub fn own_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf).filter(|d| installed(d))
}

/// Escolheram "D:\Programas": o Vitral vai para "D:\Programas\Vitral", nunca solto no meio
/// de outros arquivos.
pub fn own_folder(picked: &Path) -> PathBuf {
    let named = picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Vitral"));
    if named || installed(picked) { picked.to_path_buf() } else { picked.join("Vitral") }
}

/// Por que uma pasta não serve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Não dá para gravar ali sem administrador.
    Denied,
    /// Rede, pen drive ou CD: some do computador, e o Vitral abre com o Windows.
    Drive,
    Space,
    /// A pasta das configurações (`%APPDATA%\Vitral`).
    Settings,
}

impl Problem {
    pub const ALL: [Problem; 4] = [Problem::Denied, Problem::Drive, Problem::Space, Problem::Settings];
    pub fn label(self) -> &'static str {
        match self {
            Problem::Denied => "Essa pasta pede administrador. Escolha outra.",
            Problem::Drive => "Escolha uma pasta em um disco deste computador.",
            Problem::Space => "Falta espaço nesse disco. Escolha outro.",
            Problem::Settings => "Essa pasta guarda as configurações do Vitral. Escolha outra.",
        }
    }
}

/// Espaço que a instalação ocupa (os dois programas e o próprio instalador).
pub fn needed() -> u64 {
    let me = std::env::current_exe().ok().and_then(|p| p.metadata().ok()).map_or(0, |m| m.len());
    (VITRAL.len() + GUARD.len()) as u64 + me
}

/// A pasta serve? Devolve o espaço livre no disco dela. Não deixa nada gravado.
pub fn check_dir(dir: &Path) -> Result<u64, Problem> {
    use std::path::{Component, Prefix};
    let root = match dir.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::Disk(l) => format!("{}:\\", l as char),
            _ => return Err(Problem::Drive),
        },
        _ => return Err(Problem::Drive),
    };
    // 3 = disco fixo (interno, ou externo que o Windows trata como um).
    if unsafe { GetDriveTypeW(&HSTRING::from(&root)) } != 3 {
        return Err(Problem::Drive);
    }
    // Na raiz do disco, ou tão fundo que o Windows não abre o programa.
    if dir.parent().is_none() || dir.as_os_str().len() > 200 {
        return Err(Problem::Denied);
    }
    if let Some(cfg) = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("Vitral")) {
        if dir.ancestors().any(|a| same_dir(a, &cfg)) {
            return Err(Problem::Settings);
        }
    }
    if !writable(dir) {
        return Err(Problem::Denied);
    }
    let mut free = 0u64;
    if unsafe { GetDiskFreeSpaceExW(&HSTRING::from(&root), Some(&mut free), None, None) }.is_err() {
        return Err(Problem::Drive);
    }
    // Folga para os arquivos temporários da troca.
    if free < needed() * 2 { Err(Problem::Space) } else { Ok(free) }
}

/// Dá para gravar? Testa de verdade: as permissões do Windows têm exceções demais para adivinhar.
fn writable(dir: &Path) -> bool {
    let name = format!("vitral-teste-{}.tmp", std::process::id());
    if dir.is_dir() {
        let probe = dir.join(name);
        let ok = std::fs::OpenOptions::new().write(true).create_new(true).open(&probe).is_ok();
        return ok && std::fs::remove_file(&probe).is_ok();
    }
    // Ainda não existe: tenta criar uma pasta no lugar mais fundo que já existe.
    let Some(base) = dir.ancestors().find(|a| a.exists()) else { return false };
    if !base.is_dir() {
        return false;
    }
    let probe = base.join(name);
    std::fs::create_dir(&probe).is_ok() && std::fs::remove_dir(&probe).is_ok()
}

/// Já existe um Vitral nessa pasta?
pub fn installed(dir: &Path) -> bool {
    dir.join("vitral.exe").exists()
}

/// Opções escolhidas na tela.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub autostart: bool,
    pub desktop: bool,
    /// Ao desinstalar: apagar também `%APPDATA%\Vitral`.
    pub wipe_settings: bool,
}

/// Etapas, para a tela mostrar o progresso (0..=1) e o texto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Closing,
    Copying,
    Shortcuts,
    Registering,
    Removing,
    Done,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Closing => "Fechando o Vitral aberto…",
            Step::Copying => "Copiando arquivos…",
            Step::Shortcuts => "Criando atalhos…",
            Step::Registering => "Quase lá…",
            Step::Removing => "Removendo…",
            Step::Done => "Tudo pronto!",
        }
    }
    pub fn progress(self) -> f32 {
        match self {
            Step::Closing => 0.12,
            Step::Copying => 0.55,
            Step::Shortcuts => 0.8,
            Step::Registering => 0.93,
            Step::Removing => 0.6,
            Step::Done => 1.0,
        }
    }
}

/// Erros mostrados ao usuário (texto em português; a tela traduz).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    StillRunning,
    Write,
    Folder(Problem),
}

impl Failure {
    pub fn label(self) -> &'static str {
        match self {
            Failure::StillRunning => "Não deu para fechar o Vitral aberto. Feche-o e tente de novo.",
            Failure::Write => "Não deu para gravar os arquivos. Feche o Vitral e tente de novo.",
            Failure::Folder(p) => p.label(),
        }
    }
}

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

// ---------- processos ----------

fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// Processos com esse nome de arquivo (ex.: "vitral.exe").
fn pids_named(name: &str) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..end]).eq_ignore_ascii_case(name) {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn wait_exit(pid: u32, timeout: Duration) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let r = WaitForSingleObject(h, timeout.as_millis() as u32);
        let _ = CloseHandle(h);
        r == WAIT_OBJECT_0
    }
}

unsafe extern "system" fn collect_island(hwnd: HWND, lp: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    // A janela principal e a do visualizador de fotos (outro processo).
    if matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "VitralIsland" | "VitralFoto") {
        let list = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        list.push(hwnd);
    }
    true.into()
}

/// Fecha o Vitral que estiver aberto (de qualquer pasta), do jeito normal: a janela principal
/// recebe WM_CLOSE, o Vitral sai e o vigia devolve a barra do Windows.
/// Só força o fechamento de programas dentro de `dir` (os que vamos trocar).
pub fn close_running(dir: &Path) -> bool {
    // Um teste não fecha programa nenhum.
    if cfg!(test) {
        return true;
    }
    let mut windows: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect_island), LPARAM(&mut windows as *mut _ as isize));
    }
    let mut pids = Vec::new();
    for h in &windows {
        let mut pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(*h, Some(&mut pid));
            let _ = PostMessageW(Some(*h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if pid != 0 {
            pids.push(pid);
        }
    }
    // Copiando arquivos pelo explorador do Vitral: forçar agora deixaria arquivos pela metade.
    let copying = Instant::now();
    while copying_files() && copying.elapsed() < Duration::from_secs(30 * 60) {
        std::thread::sleep(Duration::from_millis(500));
    }
    // Uma foto com mudanças não salvas: o visualizador pergunta, e a resposta é da pessoa.
    let asking = Instant::now();
    while unsafe { FindWindowW(w!("VitralFoto"), None) }.is_ok() {
        if asking.elapsed() > Duration::from_secs(5 * 60) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    for pid in pids {
        let left = deadline.saturating_duration_since(Instant::now());
        wait_exit(pid, left);
    }
    // O vigia sai sozinho logo depois do Vitral; espera um pouco e só então força os da nossa pasta.
    let inside = |pid: u32| process_path(pid).is_some_and(|p| p.parent().is_some_and(|d| same_dir(d, dir)));
    for name in ["vitral.exe", "vitral-guard.exe"] {
        for pid in pids_named(name).into_iter().filter(|p| inside(*p)) {
            if !wait_exit(pid, Duration::from_secs(4)) {
                unsafe {
                    if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                        let _ = TerminateProcess(h, 0);
                        let _ = CloseHandle(h);
                    }
                }
                wait_exit(pid, Duration::from_secs(3));
            }
        }
    }
    !pids_named("vitral.exe").into_iter().any(inside)
}

/// O Vitral mantém este nome enquanto copia, move ou apaga arquivos.
fn copying_files() -> bool {
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, windows_core::w!("Local\\VitralArquivos")) {
            Ok(h) => {
                let _ = CloseHandle(h);
                true
            }
            Err(_) => false,
        }
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

// ---------- arquivos ----------

/// Grava com nome temporário e troca no fim (nunca deixa um exe pela metade).
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("novo");
    std::fs::write(&tmp, bytes)?;
    let mut tries = 0;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if tries < 20 => {
                tries += 1;
                log::warn!("trocando {}: {e}; tentando de novo", path.display());
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
    }
}

fn known_folder(id: &windows_core::GUID) -> Option<PathBuf> {
    #[cfg(test)]
    return Some(tests::sandbox().join(if *id == FOLDERID_Desktop { "mesa" } else { "iniciar" }));
    #[cfg(not(test))]
    unsafe {
        use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

fn start_menu_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Programs).map(|d| d.join("Vitral.lnk"))
}

fn desktop_link() -> Option<PathBuf> {
    known_folder(&FOLDERID_Desktop).map(|d| d.join("Vitral.lnk"))
}

fn make_link(lnk: &Path, target: &Path, workdir: &Path) -> bool {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return false };
        if link.SetPath(&HSTRING::from(target.as_os_str())).is_err() {
            return false;
        }
        let _ = link.SetWorkingDirectory(&HSTRING::from(workdir.as_os_str()));
        let _ = link.SetDescription(&HSTRING::from("Vitral"));
        let _ = link.SetIconLocation(&HSTRING::from(target.as_os_str()), 0);
        let Ok(file) = link.cast::<IPersistFile>() else { return false };
        file.Save(&HSTRING::from(lnk.as_os_str()), true).is_ok()
    }
}

// ---------- registro ----------

fn set_string(key: HKEY, name: &str, value: &str) {
    let v = wide_z(value);
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes));
    }
}

fn set_dword(key: HKEY, name: &str, value: u32) {
    unsafe {
        let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_DWORD, Some(&value.to_le_bytes()));
    }
}

fn open_key(path: PCWSTR) -> Option<HKEY> {
    let mut key = HKEY::default();
    let r = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, path, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None) };
    r.is_ok().then_some(key)
}

fn read_run() -> Option<String> {
    read_string(RUN, w!("Vitral"))
}

fn read_string(key: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    if r.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// "Abrir com o Windows" já está ligado (por qualquer cópia do Vitral)?
pub fn autostart_on() -> bool {
    read_run().is_some()
}

/// Já existe o atalho da área de trabalho para o Vitral desta pasta?
pub fn desktop_on(dir: &Path) -> bool {
    desktop_link().is_some_and(|l| l.exists() && link_points_into(&l, dir))
}

fn set_autostart(exe: &Path, on: bool) {
    if on {
        if let Some(k) = open_key(RUN) {
            set_string(k, "Vitral", &format!("\"{}\" --inicio", exe.display()));
            unsafe {
                let _ = RegCloseKey(k);
            }
        }
    } else {
        unsafe {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Vitral"));
        }
    }
}

fn dir_size_kb(dir: &Path) -> u32 {
    std::fs::read_dir(dir)
        .map(|it| it.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>())
        .unwrap_or(0)
        .div_ceil(1024) as u32
}

fn register_uninstall(dir: &Path) {
    let Some(k) = open_key(UNINSTALL) else { return };
    let exe = dir.join("vitral.exe");
    let setup = dir.join(SETUP_NAME);
    set_string(k, "DisplayName", "Vitral");
    set_string(k, "DisplayVersion", VERSION);
    set_string(k, "Publisher", "Thiago Oliveira");
    set_string(k, "DisplayIcon", &exe.display().to_string());
    set_string(k, "InstallLocation", &dir.display().to_string());
    set_string(k, "UninstallString", &format!("\"{}\" --desinstalar", setup.display()));
    set_string(k, "QuietUninstallString", &format!("\"{}\" --desinstalar --silencioso", setup.display()));
    set_dword(k, "NoModify", 1);
    set_dword(k, "NoRepair", 1);
    set_dword(k, "EstimatedSize", dir_size_kb(dir));
    unsafe {
        let _ = RegCloseKey(k);
    }
}

// ---------- instalar e desinstalar ----------

/// Instala, atualiza ou muda de pasta. `step` é chamado a cada etapa.
pub fn install(dir: &Path, opts: Options, step: &mut dyn FnMut(Step)) -> Result<(), Failure> {
    check_dir(dir).map_err(|p| {
        log::error!("a pasta {} não serve: {p:?}", dir.display());
        Failure::Folder(p)
    })?;
    // Mudou de pasta: o Vitral antigo só sai depois que o novo estiver inteiro.
    let old = installed_dir().filter(|o| !same_dir(o, dir));
    let fresh = !installed(dir);
    step(Step::Closing);
    if !close_running(dir) || old.as_ref().is_some_and(|o| !close_running(o)) {
        return Err(Failure::StillRunning);
    }
    step(Step::Copying);
    if let Err(f) = copy_programs(dir) {
        if fresh {
            remove_programs(dir);
        }
        return Err(f);
    }
    step(Step::Shortcuts);
    let exe = dir.join("vitral.exe");
    if let Some(l) = start_menu_link() {
        make_link(&l, &exe, dir);
    }
    if let Some(l) = desktop_link() {
        let ours = |d: &Path| l.exists() && link_points_into(&l, d);
        if opts.desktop {
            make_link(&l, &exe, dir);
        } else if ours(dir) || old.as_deref().is_some_and(ours) {
            let _ = std::fs::remove_file(&l);
        }
    }
    step(Step::Registering);
    set_autostart(&exe, opts.autostart);
    register_uninstall(dir);
    if let Some(o) = old {
        log::info!("saindo da pasta antiga: {}", o.display());
        remove_programs(&o);
    }
    log::info!("instalado em {} (versão {VERSION})", dir.display());
    step(Step::Done);
    Ok(())
}

fn copy_programs(dir: &Path) -> Result<(), Failure> {
    std::fs::create_dir_all(dir).map_err(|e| {
        log::error!("criando {}: {e}", dir.display());
        Failure::Write
    })?;
    let me = std::env::current_exe().ok();
    let setup_target = dir.join(SETUP_NAME);
    let copy_setup = me.as_ref().is_some_and(|m| !same_file(m, &setup_target));
    let setup_bytes = if copy_setup { me.as_ref().and_then(|m| std::fs::read(m).ok()) } else { None };
    for (name, bytes) in [("vitral.exe", Some(VITRAL)), ("vitral-guard.exe", Some(GUARD)), (SETUP_NAME, setup_bytes.as_deref())] {
        let Some(bytes) = bytes else { continue };
        write_file(&dir.join(name), bytes).map_err(|e| {
            log::error!("gravando {name}: {e}");
            Failure::Write
        })?;
    }
    Ok(())
}

/// Apaga só os nossos três arquivos, e a pasta se ela ficou vazia (nunca o que não é nosso).
fn remove_programs(dir: &Path) {
    #[cfg(test)]
    assert!(dir.starts_with(tests::sandbox()), "um teste ia apagar {}", dir.display());
    let me = std::env::current_exe().unwrap_or_default();
    for name in ["vitral.exe", "vitral-guard.exe", SETUP_NAME] {
        let p = dir.join(name);
        // Um programa aberto não se apaga; insistir só faria esperar.
        if same_file(&p, &me) {
            continue;
        }
        let mut tries = 0;
        while p.exists() && std::fs::remove_file(&p).is_err() && tries < 20 {
            tries += 1;
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    let _ = std::fs::remove_dir(dir);
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// O atalho aponta para um programa dentro de `dir`?
fn link_points_into(lnk: &Path, dir: &Path) -> bool {
    unsafe {
        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return false };
        let Ok(file) = link.cast::<IPersistFile>() else { return false };
        if file.Load(&HSTRING::from(lnk.as_os_str()), windows::Win32::System::Com::STGM_READ).is_err() {
            return false;
        }
        let mut buf = [0u16; 1024];
        if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_err() {
            return false;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let target = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
        target.parent().is_some_and(|p| same_dir(p, dir))
    }
}

/// Tira o Vitral do "Abrir com" de cada tipo de imagem.
fn forget_open_with() {
    unsafe {
        let mut classes = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Classes"), None, KEY_READ, &mut classes).is_err() {
            return;
        }
        let mut kinds = Vec::new();
        let mut name = [0u16; 256];
        loop {
            let mut n = name.len() as u32;
            if RegEnumKeyExW(classes, kinds.len() as u32, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            kinds.push(String::from_utf16_lossy(&name[..n as usize]));
        }
        for k in kinds.iter().filter(|k| k.starts_with('.')) {
            let _ = RegDeleteKeyValueW(classes, &HSTRING::from(format!("{k}\\OpenWithProgids")), w!("Vitral.Imagem"));
        }
        let _ = RegCloseKey(classes);
    }
}

/// Remove o Vitral da pasta `dir`.
pub fn uninstall(dir: &Path, opts: Options, step: &mut dyn FnMut(Step)) -> Result<(), Failure> {
    step(Step::Closing);
    if !close_running(dir) {
        return Err(Failure::StillRunning);
    }
    step(Step::Removing);
    if read_run().is_some_and(|cmd| cmd.to_lowercase().contains(&dir.display().to_string().to_lowercase())) {
        set_autostart(Path::new(""), false);
    }
    for l in [start_menu_link(), desktop_link()].into_iter().flatten() {
        if l.exists() && link_points_into(&l, dir) {
            let _ = std::fs::remove_file(&l);
        }
    }
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL);
        // Itens do botão direito do Explorer que o Vitral criou (conversor e "Vitral" dos programas).
        for key in [
            w!("Software\\Classes\\*\\shell\\VitralConverter"),
            w!("Software\\Classes\\Directory\\shell\\VitralConverter"),
            w!("Software\\Classes\\exefile\\shell\\VitralApps"),
            w!("Software\\Classes\\lnkfile\\shell\\VitralApps"),
            // O visualizador de fotos na lista de programas do Windows.
            w!("Software\\Classes\\Vitral.Imagem"),
            w!("Software\\Classes\\Applications\\vitral.exe"),
            w!("Software\\Vitral\\Capabilities"),
        ] {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, key);
        }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Software\\RegisteredApplications"), w!("Vitral"));
        forget_open_with();
    }
    remove_programs(dir);
    if opts.wipe_settings {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let cfg = PathBuf::from(appdata).join("Vitral");
            log::info!("apagando as configurações em {}", cfg.display());
            let _ = std::fs::remove_dir_all(cfg);
        }
    }
    log::info!("desinstalado de {}", dir.display());
    step(Step::Done);
    Ok(())
}

/// Abre o Vitral instalado.
pub fn launch(dir: &Path) {
    let exe = dir.join("vitral.exe");
    let _ = std::process::Command::new(&exe).current_dir(dir).spawn();
}

/// O desinstalador não consegue apagar a si mesmo enquanto roda: se este exe estiver dentro da
/// pasta do Vitral, ele se copia para a pasta temporária e continua de lá.
pub fn relaunch_from_temp(dir: &Path, args: &[String]) -> bool {
    let Ok(me) = std::env::current_exe() else { return false };
    if !me.parent().is_some_and(|p| same_dir(p, dir)) {
        return false;
    }
    let tmp = std::env::temp_dir().join("vitral-desinstalar.exe");
    if std::fs::copy(&me, &tmp).is_err() {
        return false;
    }
    let mut cmd = std::process::Command::new(&tmp);
    cmd.args(args.iter().skip(1)).arg("--destino").arg(dir).arg("--apagar-se");
    cmd.spawn().is_ok()
}

/// A cópia temporária do desinstalador se apaga logo depois de fechar.
pub fn delete_self_later() {
    use std::os::windows::process::CommandExt;
    let Ok(me) = std::env::current_exe() else { return };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let _ = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/c ping -n 3 127.0.0.1 >nul & del /f /q \"{}\"", me.display()))
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;
    use windows::Win32::System::Registry::RegOverridePredefKey;

    /// Tudo o que os testes gravam ou apagam fica aqui dentro.
    pub fn sandbox() -> &'static Path {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| std::env::temp_dir().join(format!("vitral setup ção {}", std::process::id())))
    }

    #[test]
    fn picked_folder_gets_its_own_vitral_folder() {
        assert_eq!(own_folder(Path::new("D:\\Programas")), Path::new("D:\\Programas\\Vitral"));
        assert_eq!(own_folder(Path::new("D:\\")), Path::new("D:\\Vitral"));
        assert_eq!(own_folder(Path::new("D:\\vitral")), Path::new("D:\\vitral"));
    }

    #[test]
    fn refuses_folders_that_would_break_later() {
        assert_eq!(check_dir(Path::new("\\\\servidor\\pasta\\Vitral")), Err(Problem::Drive));
        assert_eq!(check_dir(Path::new("Vitral")), Err(Problem::Drive));
        assert_eq!(check_dir(Path::new("C:\\")), Err(Problem::Denied));
        let cfg = PathBuf::from(std::env::var_os("APPDATA").unwrap()).join("Vitral");
        assert_eq!(check_dir(&cfg), Err(Problem::Settings));
        assert_eq!(check_dir(&cfg.join("Vitral")), Err(Problem::Settings));
        let ok = std::env::temp_dir().join(format!("vitral-check-{}", std::process::id())).join("a").join("Vitral");
        assert!(check_dir(&ok).is_ok());
        assert!(!ok.exists() && !ok.parent().unwrap().exists(), "a conferência não deixa nada gravado");
    }

    /// Instala numa pasta escolhida, muda para outra e desinstala. Registro, atalhos e pastas são
    /// de teste: nada do usuário é tocado.
    #[test]
    fn installs_moves_and_uninstalls_from_a_chosen_folder() {
        let base = sandbox().to_path_buf();
        let _ = std::fs::remove_dir_all(&base);
        for d in ["mesa", "iniciar"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let spot = format!("Software\\VitralTesteSetup-{}", std::process::id());
        let mut k = HKEY::default();
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(&spot), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE | KEY_READ, None, &mut k, None).ok().unwrap();
            RegOverridePredefKey(HKEY_CURRENT_USER, Some(k)).ok().unwrap();
        }
        let r = std::panic::catch_unwind(|| {
            let (a, b) = (base.join("um").join("Vitral"), base.join("dois").join("Vitral"));
            let link = |n: &str, d: &Path| link_points_into(&base.join(n).join("Vitral.lnk"), d);
            let opts = Options { autostart: true, desktop: true, wipe_settings: false };
            let noted = || read_string(UNINSTALL, w!("InstallLocation")).map(PathBuf::from);
            let mut none = |_: Step| {};

            install(&a, opts, &mut none).unwrap();
            assert!(installed(&a) && a.join("vitral-guard.exe").exists() && a.join(SETUP_NAME).exists());
            assert_eq!(noted(), Some(a.clone()));
            assert_eq!(installed_dir(), Some(a.clone()));
            assert!(read_run().unwrap().contains(&a.display().to_string()));
            assert!(link("iniciar", &a) && link("mesa", &a) && desktop_on(&a));

            // Um arquivo da pessoa na pasta antiga: a mudança não pode levar embora.
            std::fs::write(a.join("minhas notas.txt"), "oi").unwrap();
            install(&b, opts, &mut none).unwrap();
            assert!(installed(&b) && !installed(&a) && !a.join(SETUP_NAME).exists());
            assert!(a.join("minhas notas.txt").exists());
            assert_eq!(installed_dir(), Some(b.clone()));
            assert!(read_run().unwrap().contains(&b.display().to_string()));
            assert!(link("iniciar", &b) && link("mesa", &b));

            // Uma pasta que não serve não mexe no que já estava instalado.
            assert_eq!(install(Path::new("C:\\"), opts, &mut none), Err(Failure::Folder(Problem::Denied)));
            assert!(installed(&b));

            uninstall(&b, opts, &mut none).unwrap();
            assert!(!b.exists() && noted().is_none() && read_run().is_none());
            assert!(!base.join("iniciar").join("Vitral.lnk").exists() && !base.join("mesa").join("Vitral.lnk").exists());
        });
        unsafe {
            RegOverridePredefKey(HKEY_CURRENT_USER, None).ok().unwrap();
            let _ = RegCloseKey(k);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&spot));
        }
        let _ = std::fs::remove_dir_all(&base);
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    }
}
