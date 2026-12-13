//! Atividades em segundo plano para a ilha: cópias do Explorer, instaladores, downloads dos
//! navegadores e bateria dos periféricos.
//!
//! Tudo roda num thread próprio e pequeno, que só olha (nada é injetado em outros programas):
//! - cópias e movimentações: a janela de progresso do Explorer traz a porcentagem no título;
//! - instaladores (MSI, Inno Setup, NSIS…): a barra de progresso padrão do Windows informa a posição;
//! - downloads: arquivos parciais na pasta Downloads (.crdownload, .part…). Os navegadores não
//!   informam o tamanho final, então mostramos quanto já baixou e a velocidade;
//! - bateria: aparelhos Bluetooth que informam a bateria ao Windows (a cada 5 min).
//!
//! Parado (sem nada acontecendo), o thread acorda a cada 2 s só para listar as janelas.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject};
use windows::Win32::UI::Controls::{PBM_GETPOS, PBM_GETRANGE};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, HSTRING, PWSTR};

use vitral_core::i18n::tr;

/// Recado para a janela principal: wParam = `TASKS` (lParam = `Box<Vec<Task>>`) ou
/// `BATTERIES` (lParam = `Box<Vec<(String, u8)>>`).
pub const WM_APP_TASKS: u32 = WM_APP + 54;
pub const TASKS: usize = 0;
pub const BATTERIES: usize = 1;
/// Uma imagem terminou de baixar (`Box<PathBuf>`), para o Vitral Flow.
pub const IMAGE: usize = 2;

/// Extensões de imagem que contam como "baixar uma imagem".
const IMAGES: [&str; 11] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "heic", "heif", "avif", "tif", "tiff"];

/// O que vigiar: janelas e baterias (atividades da ilha) e imagens novas (Flow).
static WATCH_TASKS: AtomicBool = AtomicBool::new(true);
static WATCH_IMAGES: AtomicBool = AtomicBool::new(false);

/// Liga, desliga ou ajusta o vigia. Nada pedido: o thread para e libera tudo.
pub fn configure(owner: HWND, tasks: bool, images: bool) {
    WATCH_TASKS.store(tasks, Ordering::Release);
    WATCH_IMAGES.store(images, Ordering::Release);
    if tasks || images {
        start(owner);
    } else {
        stop();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TaskKind {
    Copy,
    Install,
    Download,
    /// Arquivo chegando do celular.
    Phone,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub kind: TaskKind,
    pub id: u64,
    pub label: String,
    /// Texto curto à direita ("34 MB · 5 MB/s"); vazio quando a porcentagem basta.
    pub detail: String,
    /// 0 = sem porcentagem; 1..=1000 = fração conhecida.
    pub permille: u16,
}

static STOP: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn start(owner: HWND) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        // Ainda rodando (talvez saindo): fica.
        STOP.store(false, Ordering::Release);
        return;
    }
    STOP.store(false, Ordering::Release);
    let owner = owner.0 as isize;
    let spawned = std::thread::Builder::new().name("vitral-atividades".into()).stack_size(128 * 1024).spawn(move || {
        run(HWND(owner as *mut _));
        RUNNING.store(false, Ordering::Release);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::Release);
    }
}

/// Para o thread (ele sai em até 2 s e libera tudo).
pub fn stop() {
    STOP.store(true, Ordering::Release);
}

fn post<T>(owner: HWND, kind: usize, value: T) {
    let b = Box::into_raw(Box::new(value));
    unsafe {
        if PostMessageW(Some(owner), WM_APP_TASKS, WPARAM(kind), LPARAM(b as isize)).is_err() {
            drop(Box::from_raw(b));
        }
    }
}

fn run(owner: HWND) {
    let dl = downloads_dir();
    let notify = dl.as_ref().and_then(|d| unsafe { FindFirstChangeNotificationW(&HSTRING::from(d.as_os_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME).ok() });
    let mut last: Vec<Task> = Vec::new();
    let mut downloads: HashMap<PathBuf, Seen> = HashMap::new();
    let mut check_downloads = true;
    let mut procs: HashMap<u32, bool> = HashMap::new();
    let mut batteries_at: Option<Instant> = None;
    let mut last_batteries: Vec<(String, u8)> = Vec::new();
    // Imagens que já estavam lá não contam como "baixadas agora".
    let mut known: std::collections::HashSet<PathBuf> = dl.as_deref().map(image_files).unwrap_or_default().into_iter().collect();
    log::info!("atividades da ilha: vigiando cópias, instaladores e downloads");
    while !STOP.load(Ordering::Acquire) {
        let watch_tasks = WATCH_TASKS.load(Ordering::Acquire);
        let mut tasks = if watch_tasks { scan_windows(&mut procs) } else { Vec::new() };
        if check_downloads {
            if let Some(d) = &dl {
                if WATCH_IMAGES.load(Ordering::Acquire) {
                    for p in new_images(d, &mut known, SystemTime::now()) {
                        log::info!("flow: imagem baixada");
                        post(owner, IMAGE, p);
                    }
                }
                if watch_tasks {
                    let found = scan_downloads(d, &mut downloads, Instant::now(), SystemTime::now());
                    check_downloads = !found.is_empty();
                    tasks.extend(found);
                } else {
                    check_downloads = false;
                }
            }
        }
        if tasks != last {
            post(owner, TASKS, tasks.clone());
            last = tasks;
        }
        if watch_tasks && batteries_at.is_none_or(|t| t.elapsed() >= Duration::from_secs(300)) {
            batteries_at = Some(Instant::now());
            let b = vitral_system::device::batteries();
            if b != last_batteries {
                post(owner, BATTERIES, b.clone());
                last_batteries = b;
            }
        }
        if procs.len() > 512 {
            procs.clear();
        }
        let wait = if last.is_empty() { 2000 } else { 1000 };
        match notify {
            Some(h) => unsafe {
                if WaitForSingleObject(h, wait) == WAIT_OBJECT_0 {
                    check_downloads = true;
                    let _ = FindNextChangeNotification(h);
                }
            },
            None => std::thread::sleep(Duration::from_millis(wait as u64)),
        }
    }
    if let Some(h) = notify {
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    }
    log::info!("atividades da ilha: desligadas");
}

fn downloads_dir() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

// ---------- Janelas: cópias e instaladores ----------

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn title_of(h: HWND) -> String {
    let mut buf = [0u16; 160];
    let n = unsafe { GetWindowTextW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Primeira porcentagem do texto ("45% concluído", "Copiando… 7 %") em milésimos.
pub fn percent_in(text: &str) -> Option<u16> {
    let b = text.as_bytes();
    let pct = text.find('%')?;
    let mut end = pct;
    while end > 0 && b[end - 1] == b' ' {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && b[start - 1].is_ascii_digit() {
        start -= 1;
    }
    let n: u32 = text.get(start..end)?.parse().ok()?;
    (n <= 100).then(|| (n * 10).max(1) as u16)
}

const INSTALL_WORDS: [&str; 10] = ["setup", "install", "instal", "unins", "desinstal", "msiexec", "установ", "インストール", "安装", "安裝"];

fn looks_like_installer(text: &str) -> bool {
    let t = text.to_lowercase();
    INSTALL_WORDS.iter().any(|w| t.contains(w))
}

fn process_is_installer(pid: u32, cache: &mut HashMap<u32, bool>) -> bool {
    *cache.entry(pid).or_insert_with(|| unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok && {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let name = path.rsplit('\\').next().unwrap_or("");
            looks_like_installer(name)
        }
    })
}

/// Barra de progresso padrão visível dentro da janela: (posição, mínimo, máximo).
fn progress_of(h: HWND) -> Option<u16> {
    struct Found(Option<HWND>);
    unsafe extern "system" fn each(child: HWND, lp: LPARAM) -> BOOL {
        let f = unsafe { &mut *(lp.0 as *mut Found) };
        if unsafe { IsWindowVisible(child) }.as_bool() && class_of(child).eq_ignore_ascii_case("msctls_progress32") {
            f.0 = Some(child);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut found = Found(None);
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    let bar = found.0?;
    let ask = |msg: u32, wp: usize| -> Option<isize> {
        let mut r = 0usize;
        let ok = unsafe { SendMessageTimeoutW(bar, msg, WPARAM(wp), LPARAM(0), SMTO_ABORTIFHUNG, 200, Some(&mut r)) }.0 != 0;
        ok.then_some(r as isize)
    };
    let lo = ask(PBM_GETRANGE, 1)? as i32;
    let hi = ask(PBM_GETRANGE, 0)? as i32;
    let pos = ask(PBM_GETPOS, 0)? as i32;
    if hi <= lo {
        return None;
    }
    let f = ((pos - lo).clamp(0, hi - lo) as i64 * 1000 / (hi - lo) as i64) as u16;
    Some(f)
}

fn short(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}

fn scan_windows(procs: &mut HashMap<u32, bool>) -> Vec<Task> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let v = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        if unsafe { IsWindowVisible(h) }.as_bool() {
            v.push(h);
        }
        BOOL(1)
    }
    let mut wins: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut wins as *mut _ as isize));
    }
    let me = std::process::id();
    let mut out = Vec::new();
    for h in wins {
        let class = class_of(h);
        if class == "OperationStatusWindow" {
            let title = title_of(h);
            out.push(Task { kind: TaskKind::Copy, id: h.0 as u64, label: tr("Copiando arquivos").into_owned(), detail: String::new(), permille: percent_in(&title).unwrap_or(0) });
            continue;
        }
        let installer_class = matches!(class.as_str(), "TWizardForm" | "MsiDialogCloseClass" | "MsiDialogNoCloseClass");
        if !installer_class && class != "#32770" {
            continue;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == me {
            continue;
        }
        let title = title_of(h);
        if !installer_class && !looks_like_installer(&title) && !process_is_installer(pid, procs) {
            continue;
        }
        if let Some(permille) = progress_of(h) {
            let label = if title.trim().is_empty() { tr("Instalando").into_owned() } else { short(&title, 32) };
            out.push(Task { kind: TaskKind::Install, id: h.0 as u64, label, detail: String::new(), permille });
        }
    }
    out
}

// ---------- Downloads ----------

struct Seen {
    size: u64,
    at: Instant,
    speed: f64,
    /// Última vez que o arquivo cresceu (None = nunca visto crescendo).
    grew: Option<Instant>,
}

const PARTIAL: [&str; 4] = ["crdownload", "part", "partial", "download"];

/// Nome mostrado para um arquivo parcial ("relatorio.pdf.crdownload" → "relatorio.pdf").
pub fn download_name(file: &str) -> String {
    let base = match file.rsplit_once('.') {
        Some((b, ext)) if PARTIAL.contains(&ext.to_ascii_lowercase().as_str()) => b,
        _ => file,
    };
    if base.starts_with("Unconfirmed ") || base.starts_with(".com.google") || base.is_empty() {
        tr("Download").into_owned()
    } else {
        short(base, 32)
    }
}

fn is_image(p: &Path) -> bool {
    p.extension().is_some_and(|e| IMAGES.contains(&e.to_string_lossy().to_ascii_lowercase().as_str()))
}

fn image_files(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| is_image(p)).collect()).unwrap_or_default()
}

/// Imagens novas na pasta (criadas há menos de 2 min), cada uma uma vez só.
fn new_images(dir: &Path, known: &mut std::collections::HashSet<PathBuf>, wall: SystemTime) -> Vec<PathBuf> {
    let now: Vec<PathBuf> = image_files(dir);
    let mut out = Vec::new();
    let mut pending: Vec<PathBuf> = Vec::new();
    for p in &now {
        if known.contains(p) {
            continue;
        }
        let Ok(meta) = std::fs::metadata(p) else { continue };
        // O Firefox cria o arquivo vazio e baixa num ".part" ao lado: espera terminar.
        let busy = meta.len() == 0 || PARTIAL.iter().any(|x| p.with_file_name(format!("{}.{x}", p.file_name().unwrap_or_default().to_string_lossy())).exists());
        if busy {
            pending.push(p.clone());
            continue;
        }
        let recent = meta.created().or_else(|_| meta.modified()).ok().and_then(|t| wall.duration_since(t).ok()).is_none_or(|d| d < Duration::from_secs(120));
        if recent {
            out.push(p.clone());
        }
    }
    *known = now.into_iter().filter(|p| !pending.contains(p)).collect();
    out
}

fn mb(bytes: u64) -> String {
    let m = bytes as f64 / 1_048_576.0;
    if m >= 1024.0 { format!("{:.1} GB", m / 1024.0) } else if m >= 10.0 { format!("{m:.0} MB") } else { format!("{m:.1} MB") }
}

fn scan_downloads(dir: &Path, seen: &mut HashMap<PathBuf, Seen>, now: Instant, wall: SystemTime) -> Vec<Task> {
    let mut out = Vec::new();
    let mut alive: Vec<PathBuf> = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let Some(ext) = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()) else { continue };
        if !PARTIAL.contains(&ext.as_str()) {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        // Download interrompido há tempo (o arquivo parcial ficou para trás): não mostra.
        let fresh = meta.modified().ok().and_then(|m| wall.duration_since(m).ok()).is_none_or(|d| d < Duration::from_secs(90));
        let size = meta.len();
        let entry = seen.entry(p.clone()).or_insert(Seen { size, at: now, speed: 0.0, grew: fresh.then_some(now) });
        let dt = now.duration_since(entry.at).as_secs_f64();
        if dt >= 0.5 {
            let inst = size.saturating_sub(entry.size) as f64 / dt;
            entry.speed = if inst == 0.0 || entry.speed == 0.0 { inst } else { entry.speed * 0.6 + inst * 0.4 };
            if size > entry.size {
                entry.grew = Some(now);
            }
            entry.size = size;
            entry.at = now;
        }
        alive.push(p.clone());
        if !fresh && entry.grew.is_none_or(|g| now.duration_since(g) >= Duration::from_secs(90)) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let detail = if entry.speed >= 1024.0 { format!("{} · {}/s", mb(size), mb(entry.speed as u64)) } else { mb(size) };
        let id = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            p.hash(&mut h);
            h.finish()
        };
        out.push(Task { kind: TaskKind::Download, id, label: download_name(&name), detail, permille: 0 });
    }
    seen.retain(|p, _| alive.contains(p));
    out.sort_by_key(|t| t.id);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_percent_from_titles() {
        assert_eq!(percent_in("45% concluído"), Some(450));
        assert_eq!(percent_in("Copiando 7 % concluído"), Some(70));
        assert_eq!(percent_in("100% complete"), Some(1000));
        assert_eq!(percent_in("0% concluído"), Some(1));
        assert_eq!(percent_in("Copiando arquivos"), None);
        assert_eq!(percent_in("250%"), None);
    }

    #[test]
    fn names_partial_downloads() {
        assert_eq!(download_name("relatorio.pdf.crdownload"), "relatorio.pdf");
        assert_eq!(download_name("video.mp4.part"), "video.mp4");
        assert_eq!(download_name("Unconfirmed 123456.crdownload"), tr("Download"));
    }

    #[test]
    fn recognizes_installers() {
        assert!(looks_like_installer("ZoomInstallerFull.exe"));
        assert!(looks_like_installer("Instalação do 7-Zip"));
        assert!(looks_like_installer("msiexec.exe"));
        assert!(!looks_like_installer("Bloco de Notas"));
    }

    #[test]
    fn new_images_fire_once_and_wait_for_partial_downloads() {
        let dir = std::env::temp_dir().join(format!("vitral-flow-img-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("velha.png"), b"x").unwrap();
        let mut known: std::collections::HashSet<PathBuf> = image_files(&dir).into_iter().collect();
        let now = SystemTime::now();
        assert!(new_images(&dir, &mut known, now).is_empty());
        // Firefox: arquivo vazio + ".part" ao lado → ainda não.
        std::fs::write(dir.join("foto.jpg"), b"").unwrap();
        std::fs::write(dir.join("foto.jpg.part"), b"abc").unwrap();
        std::fs::write(dir.join("nota.txt"), b"abc").unwrap();
        assert!(new_images(&dir, &mut known, now).is_empty());
        std::fs::remove_file(dir.join("foto.jpg.part")).unwrap();
        std::fs::write(dir.join("foto.jpg"), b"abc").unwrap();
        assert_eq!(new_images(&dir, &mut known, now), vec![dir.join("foto.jpg")]);
        assert!(new_images(&dir, &mut known, now).is_empty(), "a mesma imagem não dispara de novo");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn downloads_show_size_and_speed_and_skip_stale() {
        let dir = std::env::temp_dir().join(format!("vitral-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.zip.crdownload"), vec![0u8; 2 * 1_048_576]).unwrap();
        std::fs::write(dir.join("pronto.zip"), b"x").unwrap();
        let mut seen = HashMap::new();
        let t0 = Instant::now();
        let first = scan_downloads(&dir, &mut seen, t0, SystemTime::now());
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].label, "a.zip");
        assert_eq!(first[0].detail, "2.0 MB");
        std::fs::write(dir.join("a.zip.crdownload"), vec![0u8; 4 * 1_048_576]).unwrap();
        let second = scan_downloads(&dir, &mut seen, t0 + Duration::from_secs(1), SystemTime::now());
        assert_eq!(second[0].detail, "4.0 MB · 2.0 MB/s");
        // Parado há mais de 90 s: some.
        let later = SystemTime::now() + Duration::from_secs(200);
        assert!(scan_downloads(&dir, &mut seen, t0 + Duration::from_secs(200), later).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
