//! O trabalho do explorador fora da thread da tela: ler pastas, procurar, fazer miniaturas e
//! copiar/mover/apagar (pelo próprio Windows, com as janelas de progresso e de conflito dele).
//! As threads terminam sozinhas; com a janela fechada não fica nada rodando.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_core::{HSTRING, Interface, PCWSTR};

use super::model::{self, Entry, Place};

/// Há resultados em `take_*`.
pub const WM_APP_EXPLORER: u32 = WM_APP + 72;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn set_window(h: HWND) {
    WINDOW.store(h.0 as isize, Ordering::Release);
}

fn wake() {
    let h = WINDOW.load(Ordering::Acquire);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_EXPLORER, WPARAM(0), LPARAM(0));
        }
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).stack_size(512 * 1024).spawn(f) {
        log::warn!("explorador: sem thread para {name} ({e})");
    }
}

fn with_com<T>(f: impl FnOnce() -> T) -> T {
    unsafe {
        let ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let r = f();
        if ok {
            CoUninitialize();
        }
        r
    }
}

// ---------- ler pastas ----------

pub struct Listing {
    pub generation: u64,
    pub entries: Vec<Entry>,
    /// Código do Windows quando não deu para ler.
    pub error: Option<i32>,
    /// Achados da busca: juntam-se aos que já chegaram.
    pub append: bool,
    pub done: bool,
}

static LISTINGS: Mutex<Vec<Listing>> = Mutex::new(Vec::new());
static CURRENT: AtomicU64 = AtomicU64::new(0);

pub fn take_listings() -> Vec<Listing> {
    std::mem::take(&mut *LISTINGS.lock().unwrap())
}

/// Um número novo: o que ainda estiver sendo lido com o anterior é jogado fora.
pub fn next_generation() -> u64 {
    CURRENT.fetch_add(1, Ordering::AcqRel) + 1
}

fn deliver(l: Listing) -> bool {
    if CURRENT.load(Ordering::Acquire) != l.generation {
        return false;
    }
    LISTINGS.lock().unwrap().push(l);
    wake();
    true
}

pub fn list(place: Place, generation: u64) {
    spawn("pasta", move || {
        let (entries, error) = match &place {
            Place::Home => (with_com(home), None),
            Place::Dir(d) => match model::read(d) {
                Ok(v) => (v, None),
                Err(e) => (Vec::new(), Some(e.raw_os_error().unwrap_or(-1))),
            },
        };
        deliver(Listing { generation, entries, error, append: false, done: true });
    });
}

pub fn search(dir: PathBuf, text: String, hidden: bool, generation: u64) {
    const MAX: usize = 5000;
    spawn("busca", move || {
        let mut n = 0;
        model::search(&dir, &text, hidden, &mut |mut v| {
            v.truncate(MAX - n);
            n += v.len();
            deliver(Listing { generation, entries: v, error: None, append: true, done: false }) && n < MAX
        });
        deliver(Listing { generation, entries: Vec::new(), error: None, append: true, done: true });
    });
}

fn known(id: &windows_core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// As pastas principais: (nome, ícone, caminho).
pub fn main_folders() -> Vec<(&'static str, &'static str, PathBuf)> {
    [
        ("Área de trabalho", "\u{E8FC}", &FOLDERID_Desktop),
        ("Downloads", "\u{E896}", &FOLDERID_Downloads),
        ("Documentos", "\u{E8A5}", &FOLDERID_Documents),
        ("Imagens", "\u{E91B}", &FOLDERID_Pictures),
        ("Músicas", "\u{E8D6}", &FOLDERID_Music),
        ("Vídeos", "\u{E8B2}", &FOLDERID_Videos),
    ]
    .into_iter()
    .filter_map(|(n, g, id)| Some((n, g, known(id)?)))
    .collect()
}

fn home() -> Vec<Entry> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetLogicalDrives, GetVolumeInformationW};
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
    let mut v: Vec<Entry> = main_folders().into_iter().map(|(n, _, p)| Entry::at(vitral_core::i18n::tr(n).into_owned(), p)).collect();
    unsafe {
        // Leitor de cartão vazio não abre a janela "insira um disco".
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let mask = GetLogicalDrives();
        for i in (0..26u8).filter(|i| mask & (1 << i) != 0) {
            let root = format!("{}:\\", (b'A' + i) as char);
            let w = HSTRING::from(root.as_str());
            let (mut free, mut total) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(&w, Some(&mut free), Some(&mut total), None).is_err() || total == 0 {
                continue;
            }
            let mut buf = [0u16; 64];
            let _ = GetVolumeInformationW(&w, Some(&mut buf), None, None, None, None);
            let label = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
            let label = if label.is_empty() { vitral_core::i18n::tr("Disco local").into_owned() } else { label };
            let mut e = Entry::at(format!("{label} ({}:)", (b'A' + i) as char), PathBuf::from(root));
            e.size = total;
            e.free = Some(free);
            v.push(e);
        }
    }
    v
}

// ---------- ícones e miniaturas ----------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PicKey {
    Folder,
    /// Ícone comum a todos os arquivos deste tipo.
    Ext(String),
    /// Arquivo com imagem própria (e a data, para refazer se ele mudar).
    File(PathBuf, u64),
}

#[derive(Clone)]
pub struct PicJob {
    pub key: PicKey,
    pub path: PathBuf,
    pub px: u32,
    /// Miniatura do conteúdo (foto, vídeo, PDF); falso = só o ícone.
    pub thumb: bool,
}

pub struct Pic {
    pub key: PicKey,
    pub px: u32,
    pub image: Option<(u32, u32, Vec<u8>)>,
    /// (extensão, nome do tipo): "png" é "Imagem PNG".
    pub kind: Option<(String, String)>,
}

struct PicQueue {
    jobs: Vec<PicJob>,
    /// Em andamento (não pede de novo).
    doing: Vec<(PicKey, u32)>,
    workers: usize,
}

static QUEUE: Mutex<PicQueue> = Mutex::new(PicQueue { jobs: Vec::new(), doing: Vec::new(), workers: 0 });
static MORE: Condvar = Condvar::new();
static PICS: Mutex<Vec<Pic>> = Mutex::new(Vec::new());

/// O que falta para o que está na tela agora. Substitui o pedido anterior: o que já passou
/// rolando não é mais feito.
pub fn want(mut jobs: Vec<PicJob>) {
    const WORKERS: usize = 2;
    let mut q = QUEUE.lock().unwrap();
    jobs.retain(|j| !q.doing.iter().any(|(k, px)| *k == j.key && *px == j.px));
    // Faz primeiro o que está no alto da tela (tira do fim).
    jobs.reverse();
    q.jobs = jobs;
    let need = q.jobs.len().min(WORKERS);
    while q.workers < need {
        q.workers += 1;
        spawn("miniaturas", || with_com(pic_loop));
    }
    MORE.notify_all();
}

pub fn take_pics() -> Vec<Pic> {
    std::mem::take(&mut *PICS.lock().unwrap())
}

fn pic_loop() {
    let mut q = QUEUE.lock().unwrap();
    loop {
        let Some(j) = q.jobs.pop() else {
            let (g, t) = MORE.wait_timeout(q, Duration::from_secs(4)).unwrap();
            q = g;
            if t.timed_out() && q.jobs.is_empty() {
                q.workers -= 1;
                return;
            }
            continue;
        };
        q.doing.push((j.key.clone(), j.px));
        drop(q);
        let image = shell_image(&j.path, j.px, j.thumb);
        let ext = j.path.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|_| j.key != PicKey::Folder);
        let kind = ext.and_then(|e| Some((e, type_name(&j.path)?)));
        PICS.lock().unwrap().push(Pic { key: j.key.clone(), px: j.px, image, kind });
        wake();
        q = QUEUE.lock().unwrap();
        q.doing.retain(|(k, px)| !(*k == j.key && *px == j.px));
    }
}

fn shell_image(path: &Path, px: u32, thumb: bool) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let f: IShellItemImageFactory = item.cast().ok()?;
        let size = SIZE { cx: px as i32, cy: px as i32 };
        let bmp = thumb.then(|| f.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_RESIZETOFIT).ok()).flatten();
        let bmp = match bmp {
            Some(b) => b,
            // O Windows às vezes responde "ainda estou lendo": espera um pouco e pede de novo.
            None => {
                let mut tries = 0;
                loop {
                    match f.GetImage(size, SIIGBF_ICONONLY) {
                        Ok(b) => break b,
                        Err(e) if tries >= 4 => {
                            log::debug!("explorador: sem ícone de {} ({e})", path.display());
                            return None;
                        }
                        Err(_) => {
                            tries += 1;
                            std::thread::sleep(Duration::from_millis(40 * tries));
                        }
                    }
                }
            }
        };
        let r = crate::apps::hbitmap_pixels(bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        r
    }
}

fn type_name(path: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    let mut i = SHFILEINFOW::default();
    let r = unsafe {
        SHGetFileInfoW(&HSTRING::from(path.as_os_str()), FILE_ATTRIBUTE_NORMAL, Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES)
    };
    let n = i.szTypeName.iter().position(|c| *c == 0).unwrap_or(0);
    (r != 0 && n > 0).then(|| String::from_utf16_lossy(&i.szTypeName[..n]))
}

// ---------- copiar, mover, renomear, apagar ----------

#[derive(Clone, Debug)]
pub enum Op {
    Copy(Vec<PathBuf>, PathBuf),
    Move(Vec<PathBuf>, PathBuf),
    Rename(PathBuf, String),
    /// Para a lixeira.
    Recycle(Vec<PathBuf>),
    /// Apaga de vez: o próprio Windows pergunta antes.
    Delete(Vec<PathBuf>),
}

/// Como desfazer: (onde está agora, onde estava).
pub type Undo = Vec<(PathBuf, PathBuf)>;

pub struct OpDone {
    /// Vazio: não dá para desfazer (ou nada mudou).
    pub undo: Undo,
    /// Nomes para deixar selecionados.
    pub select: Vec<String>,
    pub failed: bool,
}

static DONE: Mutex<Vec<OpDone>> = Mutex::new(Vec::new());

pub fn take_done() -> Vec<OpDone> {
    std::mem::take(&mut *DONE.lock().unwrap())
}

fn item(p: &Path) -> windows_core::Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(p.as_os_str()), None) }
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Devolve `false` quando a pessoa cancelou alguma coisa.
fn perform(op: &Op) -> windows_core::Result<bool> {
    unsafe {
        let f: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        let mut flags = FOF_NOCONFIRMMKDIR;
        if !matches!(op, Op::Delete(_)) {
            flags |= FOF_ALLOWUNDO | FOF_WANTNUKEWARNING;
        }
        // Copiar para a mesma pasta vira "nome - Copia", sem perguntar.
        if let Op::Copy(files, to) = op {
            if files.iter().all(|p| p.parent() == Some(to)) {
                flags |= FOF_RENAMEONCOLLISION;
            }
        }
        f.SetOperationFlags(flags)?;
        match op {
            Op::Copy(files, to) => {
                let to = item(to)?;
                for p in files {
                    f.CopyItem(&item(p)?, &to, PCWSTR::null(), None)?;
                }
            }
            Op::Move(files, to) => {
                let to = item(to)?;
                for p in files {
                    f.MoveItem(&item(p)?, &to, PCWSTR::null(), None)?;
                }
            }
            Op::Rename(p, name) => f.RenameItem(&item(p)?, &HSTRING::from(name.as_str()), None)?,
            Op::Recycle(files) | Op::Delete(files) => {
                for p in files {
                    f.DeleteItem(&item(p)?, None)?;
                }
            }
        }
        f.PerformOperations()?;
        Ok(!f.GetAnyOperationsAborted()?.as_bool())
    }
}

fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// Faz e diz como desfazer. Só entra no "desfazer" o que com certeza foi parar onde se esperava.
fn run(op: &Op) -> OpDone {
    let plan: Undo = match op {
        Op::Move(files, to) => files.iter().map(|p| (to.join(name_of(p)), p.clone())).filter(|(new, _)| !exists(new)).collect(),
        Op::Rename(p, name) => vec![(p.with_file_name(name), p.clone())],
        _ => Vec::new(),
    };
    let r = perform(op);
    if let Err(e) = &r {
        log::warn!("explorador: a operação não terminou ({e})");
    }
    // Só mudou maiúscula/minúscula: o nome velho "ainda existe" para o Windows.
    let same = |a: &Path, b: &Path| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
    let undo: Undo = plan.into_iter().filter(|(new, old)| exists(new) && (same(new, old) || !exists(old))).collect();
    let select = match op {
        Op::Copy(files, _) | Op::Move(files, _) => files.iter().map(|p| name_of(p)).collect(),
        Op::Rename(_, n) if !undo.is_empty() => vec![n.clone()],
        _ => Vec::new(),
    };
    // Cancelar é escolha da pessoa, não falha.
    const CANCELLED: [i32; 2] = [0x8007_04C7u32 as i32, 0x8027_0000u32 as i32];
    OpDone { undo, select, failed: r.is_err_and(|e| !CANCELLED.contains(&e.code().0)) }
}

pub fn start(op: Op) {
    spawn("arquivos", move || {
        let d = with_com(|| run(&op));
        DONE.lock().unwrap().push(d);
        wake();
    });
}

/// Volta tudo para onde estava.
pub fn undo(list: Undo) {
    spawn("desfazer", move || {
        let mut out = OpDone { undo: Vec::new(), select: Vec::new(), failed: false };
        with_com(|| {
            for (now, before) in &list {
                // Alguém já pôs outra coisa no lugar antigo: não passa por cima.
                let case_only = now.to_string_lossy().to_lowercase() == before.to_string_lossy().to_lowercase();
                if exists(before) && !case_only {
                    out.failed = true;
                    continue;
                }
                let r = if now.parent() == before.parent() {
                    run(&Op::Rename(now.clone(), name_of(before)))
                } else {
                    run(&Op::Move(vec![now.clone()], before.parent().unwrap_or(Path::new("")).to_path_buf()))
                };
                out.failed |= r.failed;
                out.select.push(name_of(before));
            }
        });
        DONE.lock().unwrap().push(out);
        wake();
    });
}

/// Pasta nova com um nome livre; devolve o nome.
pub fn new_folder(dir: &Path) -> std::io::Result<String> {
    let base = vitral_core::i18n::tr("Nova pasta").into_owned();
    for i in 1..1000 {
        let name = if i == 1 { base.clone() } else { format!("{base} ({i})") };
        match std::fs::create_dir(dir.join(&name)) {
            Ok(()) => return Ok(name),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

// ---------- área de transferência ----------

const CF_HDROP: u32 = 15;

fn effect_format() -> u32 {
    unsafe { windows::Win32::System::DataExchange::RegisterClipboardFormatW(windows_core::w!("Preferred DropEffect")) }
}

/// Copia (ou recorta) os arquivos, do jeito que o Explorer e os outros programas entendem.
pub fn copy_files(hwnd: HWND, files: &[PathBuf], cut: bool) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    // DROPFILES: 20 bytes (onde começa a lista, ponto, área, "é Unicode") e os nomes.
    let mut body: Vec<u8> = Vec::new();
    for v in [20u32, 0, 0, 0, 1] {
        body.extend(v.to_le_bytes());
    }
    for f in files {
        body.extend(f.as_os_str().encode_wide().chain(Some(0)).flat_map(u16::to_le_bytes));
    }
    body.extend([0, 0]);
    let effect: u32 = if cut { 2 } else { 5 };
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let put = |format: u32, data: &[u8]| {
            let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(h);
            SetClipboardData(format, Some(HANDLE(h.0))).is_ok()
        };
        let ok = put(CF_HDROP, &body) && put(effect_format(), &effect.to_le_bytes());
        let _ = CloseClipboard();
        ok
    }
}

pub fn can_paste() -> bool {
    unsafe { windows::Win32::System::DataExchange::IsClipboardFormatAvailable(CF_HDROP).is_ok() }
}

/// (arquivos copiados, é para mover)
pub fn clipboard_files(hwnd: HWND) -> (Vec<PathBuf>, bool) {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    let mut out = Vec::new();
    let mut cut = false;
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return (out, cut);
        }
        if let Ok(h) = GetClipboardData(CF_HDROP) {
            let d = HDROP(h.0);
            for i in 0..DragQueryFileW(d, u32::MAX, None) {
                let n = DragQueryFileW(d, i, None) as usize;
                let mut b = vec![0u16; n + 1];
                DragQueryFileW(d, i, Some(&mut b));
                out.push(PathBuf::from(String::from_utf16_lossy(&b[..n])));
            }
        }
        if let Ok(h) = GetClipboardData(effect_format()) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u32;
            if !p.is_null() {
                cut = p.read_unaligned() & 2 != 0;
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
    }
    (out, cut)
}

// ---------- avisos de mudança na pasta ----------

pub const WM_APP_FOLDER: u32 = WM_APP + 73;

/// O Windows avisa quando algo mudar nesta pasta (só nela, sem as subpastas).
pub fn watch(hwnd: HWND, dir: &Path) -> Option<u32> {
    unsafe {
        let pidl = ILCreateFromPathW(&HSTRING::from(dir.as_os_str()));
        if pidl.is_null() {
            return None;
        }
        let entry = SHChangeNotifyEntry { pidl, fRecursive: false.into() };
        let id = SHChangeNotifyRegister(hwnd, SHCNRF_ShellLevel | SHCNRF_InterruptLevel, SHCNE_DISKEVENTS.0 as i32, WM_APP_FOLDER, 1, &entry);
        ILFree(Some(pidl));
        (id != 0).then_some(id)
    }
}

pub fn unwatch(id: u32) {
    unsafe {
        let _ = SHChangeNotifyDeregister(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vitral-explorador-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn move_rename_and_undo_plan() {
        let d = temp("mover");
        std::fs::create_dir(d.join("destino")).unwrap();
        std::fs::write(d.join("a.txt"), "a").unwrap();
        let r = with_com(|| run(&Op::Move(vec![d.join("a.txt")], d.join("destino"))));
        assert!(!r.failed && d.join("destino/a.txt").exists() && !d.join("a.txt").exists());
        assert_eq!(r.undo, vec![(d.join("destino").join("a.txt"), d.join("a.txt"))]);
        let r = with_com(|| run(&Op::Rename(d.join("destino").join("a.txt"), "b.txt".into())));
        assert!(!r.failed && d.join("destino/b.txt").exists());
        assert_eq!(r.select, ["b.txt"]);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn copy_in_place_makes_another() {
        let d = temp("copiar");
        std::fs::write(d.join("a.txt"), "a").unwrap();
        let r = with_com(|| run(&Op::Copy(vec![d.join("a.txt")], d.clone())));
        assert!(!r.failed && r.undo.is_empty());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn missing_file_reports_failure() {
        let d = temp("falta");
        assert!(with_com(|| run(&Op::Rename(d.join("nada.txt"), "x.txt".into()))).failed);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn new_folder_finds_a_free_name() {
        let d = temp("nova");
        let a = new_folder(&d).unwrap();
        let b = new_folder(&d).unwrap();
        assert_ne!(a, b);
        assert!(d.join(b).is_dir());
        let _ = std::fs::remove_dir_all(d);
    }
}
