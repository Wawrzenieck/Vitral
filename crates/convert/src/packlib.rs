//! A biblioteca de compactados que já vem no Windows (`archiveint.dll`, a libarchive que o próprio
//! `tar.exe` usa). Chamada direto porque o `tar.exe` trava ao gravar, e pula ao extrair, nomes fora
//! da página de código do Windows (japonês, emoji…). Aqui os nomes vão e voltam em Unicode.
//!
//! Lê arquivos que podem vir de qualquer lugar: por isso roda num processo à parte (ver `archive`),
//! nunca escreve fora da pasta de destino e repassa a marca "veio da internet".

use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Globalization::{GetOEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

use crate::archive::{ArchiveItem, Fail};
use crate::Pack;

const OK: c_int = 0;
const EOF: c_int = 1;
const WARN: c_int = -20;
const IFMT: u16 = 0o170000;
const IFREG: u16 = 0o100000;
const IFDIR: u16 = 0o040000;
const REPARSE: u32 = 0x400;
/// Segundos entre 1601 (Windows) e 1970 (libarchive).
const EPOCH: i64 = 11_644_473_600;

type P = *mut c_void;

macro_rules! library {
    ($($field:ident = $name:literal: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        struct Lib { $($field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }

        impl Lib {
            fn load() -> Option<Lib> {
                unsafe {
                    let h = LoadLibraryExW(windows_core::w!("archiveint.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
                    Some(Lib { $($field: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn($($arg),*) $(-> $ret)?>(GetProcAddress(h, windows_core::s!($name))?),)* })
                }
            }
        }
    };
}

library! {
    read_new = "archive_read_new": fn() -> P;
    read_filters = "archive_read_support_filter_all": fn(P) -> c_int;
    read_formats = "archive_read_support_format_all": fn(P) -> c_int;
    read_options = "archive_read_set_options": fn(P, *const c_char) -> c_int;
    read_open = "archive_read_open_filename_w": fn(P, *const u16, usize) -> c_int;
    read_header = "archive_read_next_header": fn(P, *mut P) -> c_int;
    read_block = "archive_read_data_block": fn(P, *mut *const u8, *mut usize, *mut i64) -> c_int;
    read_free = "archive_read_free": fn(P) -> c_int;
    locked = "archive_read_has_encrypted_entries": fn(P) -> c_int;
    consumed = "archive_filter_bytes": fn(P, c_int) -> i64;
    error = "archive_error_string": fn(P) -> *const c_char;
    write_new = "archive_write_new": fn() -> P;
    write_zip = "archive_write_set_format_zip": fn(P) -> c_int;
    write_7z = "archive_write_set_format_7zip": fn(P) -> c_int;
    write_tar = "archive_write_set_format_pax_restricted": fn(P) -> c_int;
    write_options = "archive_write_set_options": fn(P, *const c_char) -> c_int;
    write_open = "archive_write_open_filename_w": fn(P, *const u16) -> c_int;
    write_header = "archive_write_header": fn(P, P) -> c_int;
    write_data = "archive_write_data": fn(P, *const u8, usize) -> isize;
    write_close = "archive_write_close": fn(P) -> c_int;
    write_free = "archive_write_free": fn(P) -> c_int;
    entry_new = "archive_entry_new": fn() -> P;
    entry_free = "archive_entry_free": fn(P);
    entry_name = "archive_entry_pathname_w": fn(P) -> *const u16;
    entry_raw = "archive_entry_pathname": fn(P) -> *const c_char;
    entry_size = "archive_entry_size": fn(P) -> i64;
    entry_time = "archive_entry_mtime": fn(P) -> i64;
    entry_kind = "archive_entry_filetype": fn(P) -> u16;
    entry_link = "archive_entry_hardlink_w": fn(P) -> *const u16;
    entry_locked = "archive_entry_is_data_encrypted": fn(P) -> c_int;
    set_name = "archive_entry_copy_pathname_w": fn(P, *const u16);
    set_size = "archive_entry_set_size": fn(P, i64);
    set_time = "archive_entry_set_mtime": fn(P, i64, i32);
    set_kind = "archive_entry_set_filetype": fn(P, u32);
    set_perm = "archive_entry_set_perm": fn(P, u16);
}

fn lib() -> Result<&'static Lib, Fail> {
    static LIB: OnceLock<Option<Lib>> = OnceLock::new();
    LIB.get_or_init(Lib::load).as_ref().ok_or(Fail::NoLibrary)
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn from_wide(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let n = (0..).take_while(|i| unsafe { *p.add(*i) } != 0).count();
    Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) }))
}

/// Nome que a biblioteca não soube converter: lê os bytes com as letras do DOS.
fn from_dos(p: *const c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let raw = unsafe { CStr::from_ptr(p) }.to_bytes();
    let mut w = vec![0u16; raw.len() + 1];
    let n = unsafe { MultiByteToWideChar(GetOEMCP(), MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), raw, Some(&mut w)) };
    Some(String::from_utf16_lossy(&w[..n.max(0) as usize]))
}

fn detail(l: &Lib, a: P) -> String {
    let p = unsafe { (l.error)(a) };
    if p.is_null() { "erro sem descrição".into() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

struct Reader {
    l: &'static Lib,
    a: P,
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            (self.l.read_free)(self.a);
        }
    }
}

struct Head {
    name: String,
    kind: u16,
    size: i64,
    time: i64,
    locked: bool,
    link: bool,
}

impl Reader {
    fn open(src: &Path) -> Result<Self, Fail> {
        let l = lib()?;
        let r = unsafe { Reader { l, a: (l.read_new)() } };
        if r.a.is_null() {
            return Err(Fail::Bad("sem memória".into()));
        }
        unsafe {
            (l.read_filters)(r.a);
            (l.read_formats)(r.a);
            // ZIP antigo não diz em que letras gravou os nomes: são as do DOS deste país.
            let old = std::ffi::CString::new(format!("zip:hdrcharset=CP{}", GetOEMCP())).unwrap_or_default();
            (l.read_options)(r.a, old.as_ptr());
            if (l.read_open)(r.a, wide(src).as_ptr(), 64 * 1024) != OK {
                return Err(r.fail());
            }
        }
        Ok(r)
    }

    fn fail(&self) -> Fail {
        // 1 = há itens com senha; 0, -1 e -2 = não há, não sabe, o formato não tem.
        if unsafe { (self.l.locked)(self.a) } > 0 { Fail::Password } else { Fail::Bad(detail(self.l, self.a)) }
    }

    fn next(&mut self) -> Result<Option<Head>, Fail> {
        let mut e: P = std::ptr::null_mut();
        let l = self.l;
        match unsafe { (l.read_header)(self.a, &mut e) } {
            EOF => Ok(None),
            r if r >= WARN => unsafe {
                Ok(Some(Head {
                    name: from_wide((l.entry_name)(e)).filter(|n| !n.is_empty()).or_else(|| from_dos((l.entry_raw)(e))).unwrap_or_default(),
                    kind: (l.entry_kind)(e) & IFMT,
                    size: (l.entry_size)(e).max(0),
                    time: (l.entry_time)(e),
                    locked: (l.entry_locked)(e) > 0,
                    link: !(l.entry_link)(e).is_null(),
                }))
            },
            _ => Err(self.fail()),
        }
    }
}

/// O que há dentro, sem extrair nada. Para em `max` itens.
pub fn list(src: &Path, max: usize, found: &mut dyn FnMut(ArchiveItem)) -> Result<(), Fail> {
    let mut r = Reader::open(src)?;
    let mut n = 0;
    while let Some(h) = r.next()? {
        let Some(p) = safe_path(&h.name) else { continue };
        let name = p.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/");
        let time = if h.time > 0 { (h.time + EPOCH) as u64 * 10_000_000 } else { 0 };
        found(ArchiveItem { name, dir: h.kind == IFDIR || h.name.ends_with('/'), size: h.size as u64, time });
        n += 1;
        if n >= max {
            break;
        }
    }
    Ok(())
}

/// O caminho de dentro do compactado, preso à pasta de destino: sem "..", sem disco, sem nomes que o
/// Windows não aceita. `None`: não dá para gravar com segurança.
pub(crate) fn safe_path(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return None;
        }
        let mut s: String = part.chars().map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
        // O Windows corta ponto e espaço do fim: "a." e "a" virariam o mesmo arquivo.
        while s.ends_with(['.', ' ']) {
            s.pop();
        }
        if s.is_empty() {
            s.push('_');
        }
        let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4 && stem.ends_with(|c: char| c.is_ascii_digit() || "¹²³".contains(c)));
        out.push(if device { format!("_{s}") } else { s });
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Com `only`, só estes itens (e o que há dentro deles). `strip`: a pasta de dentro onde a pessoa
/// está, que não se repete no destino.
fn wanted(name: &str, only: &[String], strip: &str) -> Option<PathBuf> {
    let inside = |dir: &str| name == dir || name.strip_prefix(dir).is_some_and(|r| r.starts_with('/'));
    if !only.is_empty() && !only.iter().any(|o| inside(o)) {
        return None;
    }
    let rest = if strip.is_empty() { name } else { name.strip_prefix(strip)?.strip_prefix('/')? };
    (!rest.is_empty()).then(|| rest.split('/').collect())
}

fn write_fail(e: std::io::Error) -> Fail {
    // 39 e 112: disco cheio.
    if matches!(e.raw_os_error(), Some(39 | 112)) { Fail::Full } else { Fail::Write(e.to_string()) }
}

/// Extrai para `dir` (que já existe e é só nossa). Devolve quantos itens ficaram de fora por não
/// serem arquivo nem pasta (atalhos do Linux) ou por apontarem para fora do destino.
pub fn extract(src: &Path, dir: &Path, only: &[String], strip: &str, progress: &mut dyn FnMut(f32)) -> Result<usize, Fail> {
    let total = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0).max(1);
    // "Veio da internet": quem extrai herda a marca, e o Windows continua avisando ao abrir.
    let zone = std::fs::read(stream(src)).ok();
    let mut r = Reader::open(src)?;
    let (mut skipped, mut done) = (0, 0usize);
    while let Some(h) = r.next()? {
        let Some(clean) = safe_path(&h.name) else {
            skipped += 1;
            continue;
        };
        let name = clean.iter().map(|c| c.to_string_lossy()).collect::<Vec<_>>().join("/");
        let Some(rel) = wanted(&name, only, strip) else { continue };
        let to = dir.join(rel);
        if h.kind == IFDIR || h.name.ends_with('/') {
            std::fs::create_dir_all(&to).map_err(write_fail)?;
            continue;
        }
        if h.kind != IFREG || h.link {
            skipped += 1;
            continue;
        }
        if h.locked {
            return Err(Fail::Password);
        }
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p).map_err(write_fail)?;
        }
        let mut f = std::fs::File::create(&to).map_err(write_fail)?;
        let mut end = 0u64;
        loop {
            let (mut buf, mut n, mut at) = (std::ptr::null(), 0usize, 0i64);
            match unsafe { (r.l.read_block)(r.a, &mut buf, &mut n, &mut at) } {
                EOF => break,
                x if x >= WARN => {}
                _ => return Err(r.fail()),
            }
            if n == 0 || buf.is_null() {
                continue;
            }
            if at as u64 != end {
                f.seek(SeekFrom::Start(at as u64)).map_err(write_fail)?;
            }
            f.write_all(unsafe { std::slice::from_raw_parts(buf, n) }).map_err(write_fail)?;
            end = at as u64 + n as u64;
            progress(unsafe { (r.l.consumed)(r.a, -1) } as f32 / total as f32);
        }
        // Buraco no fim (arquivo "esparso"): completa com zeros.
        if h.size as u64 > end {
            f.set_len(h.size as u64).map_err(write_fail)?;
        }
        if h.time > 0 {
            let _ = f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(h.time as u64));
        }
        drop(f);
        if let Some(z) = &zone {
            let _ = std::fs::write(stream(&to), z);
        }
        done += 1;
    }
    if done == 0 && skipped > 0 {
        return Err(Fail::Bad("nada que possa ser extraído".into()));
    }
    Ok(skipped)
}

fn stream(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    s.into()
}

struct Writer {
    l: &'static Lib,
    a: P,
    e: P,
}

impl Drop for Writer {
    fn drop(&mut self) {
        unsafe {
            (self.l.entry_free)(self.e);
            (self.l.write_free)(self.a);
        }
    }
}

/// Compacta. Cada item entra pelo nome dele (com tudo o que há dentro, se for pasta).
pub fn pack(out: &Path, items: &[PathBuf], kind: Pack, progress: &mut dyn FnMut(f32)) -> Result<(), Fail> {
    let l = lib()?;
    let mut list = Vec::new();
    for p in items {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        collect(p, name, &mut list)?;
    }
    let total = list.iter().map(|x| x.2.len()).sum::<u64>().max(1);
    let w = unsafe { Writer { l, a: (l.write_new)(), e: (l.entry_new)() } };
    if w.a.is_null() || w.e.is_null() {
        return Err(Fail::Bad("sem memória".into()));
    }
    unsafe {
        let r = match kind {
            Pack::Zip => (l.write_zip)(w.a),
            Pack::SevenZip => (l.write_7z)(w.a),
            Pack::Tar => (l.write_tar)(w.a),
        };
        if r != OK {
            return Err(Fail::Bad(detail(l, w.a)));
        }
        if kind == Pack::Zip {
            (l.write_options)(w.a, c"hdrcharset=UTF-8".as_ptr());
        }
        if (l.write_open)(w.a, wide(out).as_ptr()) != OK {
            return Err(Fail::Write(detail(l, w.a)));
        }
    }
    let mut buf = vec![0u8; 256 * 1024];
    let mut done = 0u64;
    for (path, name, meta) in list {
        let dir = meta.is_dir();
        let mut f = if dir { None } else { Some(std::fs::File::open(&path).map_err(|e| Fail::Read(format!("{}: {e}", path.display())))?) };
        let e = unsafe { (l.entry_new)() };
        let time = (meta.last_write_time() / 10_000_000) as i64 - EPOCH;
        let ok = unsafe {
            (l.set_name)(e, wide(Path::new(&name)).as_ptr());
            (l.set_kind)(e, if dir { IFDIR } else { IFREG } as u32);
            (l.set_perm)(e, if dir { 0o755 } else { 0o644 });
            (l.set_size)(e, if dir { 0 } else { meta.len() as i64 });
            (l.set_time)(e, time.max(0), 0);
            let r = (l.write_header)(w.a, e);
            (l.entry_free)(e);
            r
        };
        if ok < WARN {
            return Err(Fail::Write(detail(l, w.a)));
        }
        while let Some(f) = f.as_mut() {
            let n = f.read(&mut buf).map_err(|e| Fail::Read(format!("{}: {e}", path.display())))?;
            if n == 0 {
                break;
            }
            if unsafe { (l.write_data)(w.a, buf.as_ptr(), n) } < 0 {
                return Err(Fail::Write(detail(l, w.a)));
            }
            done += n as u64;
            progress(done as f32 / total as f32);
        }
    }
    // Aqui o ZIP e o 7Z gravam o índice: sem isto o arquivo não abre.
    if unsafe { (l.write_close)(w.a) } != OK {
        return Err(Fail::Write(detail(l, w.a)));
    }
    Ok(())
}

fn collect(p: &Path, name: String, out: &mut Vec<(PathBuf, String, std::fs::Metadata)>) -> Result<(), Fail> {
    let read = |e: std::io::Error| Fail::Read(format!("{}: {e}", p.display()));
    let m = std::fs::metadata(p).map_err(read)?;
    let dir = m.is_dir();
    out.push((p.to_path_buf(), if dir { format!("{name}/") } else { name.clone() }, m));
    if dir {
        let mut v: Vec<_> = std::fs::read_dir(p).map_err(read)?.flatten().collect();
        v.sort_by_key(|e| e.file_name());
        for e in v {
            // Atalho de pasta (junção) dentro da pasta: não entra, para não dar voltas.
            if e.metadata().is_ok_and(|m| m.is_dir() && m.file_attributes() & REPARSE != 0) {
                continue;
            }
            collect(&e.path(), format!("{name}/{}", e.file_name().to_string_lossy()), out)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_leaves_the_folder() {
        let p = |s: &str| safe_path(s).map(|p| p.to_string_lossy().replace('\\', "/"));
        assert_eq!(p("a/b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(p("./a//b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(p("/etc/passwd").as_deref(), Some("etc/passwd"));
        assert_eq!(p(r"C:\Windows\x.dll").as_deref(), Some("C_/Windows/x.dll"));
        assert_eq!(p("a.txt:oculto").as_deref(), Some("a.txt_oculto"));
        assert_eq!(p("NUL.txt").as_deref(), Some("_NUL.txt"));
        assert_eq!(p("com1").as_deref(), Some("_com1"));
        assert_eq!(p("comum").as_deref(), Some("comum"));
        assert_eq!(p("fim. .").as_deref(), Some("fim"));
        assert_eq!(p("../fora.txt"), None);
        assert_eq!(p(r"a\..\..\fora.txt"), None);
        assert_eq!(p(""), None);
    }

    #[test]
    fn picks_only_what_was_asked() {
        let only = vec!["a/b".to_string(), "a/c.txt".to_string()];
        let w = |n: &str| wanted(n, &only, "a").map(|p| p.to_string_lossy().replace('\\', "/"));
        assert_eq!(w("a/b/x.txt").as_deref(), Some("b/x.txt"));
        assert_eq!(w("a/c.txt").as_deref(), Some("c.txt"));
        assert_eq!(w("a/bola.txt"), None);
        assert_eq!(w("a"), None);
        assert_eq!(wanted("a/b.txt", &[], ""), Some(PathBuf::from(r"a\b.txt")));
    }
}
