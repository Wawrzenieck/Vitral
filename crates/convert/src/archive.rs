//! Compactar, listar e extrair: ZIP, 7Z e TAR (criar); também RAR, GZ, CAB e ISO (abrir).
//!
//! Quem faz é a biblioteca do próprio Windows (`packlib`), num `vitral.exe --arquivo` à parte: um
//! arquivo estragado ou feito para atacar nunca derruba o Vitral, e a memória volta inteira ao
//! terminar. Sem ela (Windows muito antigo ou reduzido), usa o `tar.exe` do sistema.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{Error, Pack, Result};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn tar() -> PathBuf {
    let mut buf = [0u16; 260];
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())])).join("tar.exe")
}

/// Roda o tar sem janela, com limite de tempo. Devolve a saída padrão.
pub(crate) fn run_tar(args: &[&std::ffi::OsStr]) -> Result<Vec<u8>> {
    let tar = tar();
    if !tar.exists() {
        return Err(Error::new("Este Windows não tem o compactador do sistema (tar.exe).", tar.display()));
    }
    let mut child = Command::new(&tar)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| Error::new("Não deu para compactar.", e))?;
    // A saída é lida em outra thread para o tar nunca travar com o cano cheio.
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let out = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(s) = so.as_mut() {
            let _ = std::io::Read::read_to_end(s, &mut v);
        }
        v
    });
    let err = std::thread::spawn(move || {
        let mut v = Vec::new();
        if let Some(s) = se.as_mut() {
            let _ = std::io::Read::read_to_end(s, &mut v);
        }
        v
    });
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().map_err(|e| Error::new("Não deu para compactar.", e))? {
            break st;
        }
        if t0.elapsed() > Duration::from_secs(30 * 60) {
            let _ = child.kill();
            return Err(Error::new("O Windows demorou demais para converter.", "tar: tempo esgotado"));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::new("Não deu para compactar ou extrair este arquivo.", String::from_utf8_lossy(&stderr).trim()));
    }
    Ok(stdout)
}

fn name_for(paths: &[PathBuf]) -> String {
    match paths {
        [one] => {
            if one.is_dir() {
                one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Arquivos".into())
            } else {
                crate::stem(one)
            }
        }
        _ => crate::parent(&paths[0]).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Arquivos".into()),
    }
}

/// Um item de dentro do compactado.
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveItem {
    /// Caminho de dentro, com "/" e sem barra no fim.
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Data de modificação (FILETIME, UTC); 0 = não diz.
    pub time: u64,
}

/// Mais itens que isto: a lista para aí (extrair traz tudo).
pub const MAX_ITEMS: usize = 100_000;

/// Por que não deu.
#[derive(Debug, PartialEq)]
pub enum Fail {
    NoLibrary,
    Password,
    /// Disco cheio.
    Full,
    Bad(String),
    Read(String),
    Write(String),
    Cancelled,
}

impl Fail {
    fn code(&self) -> i32 {
        match self {
            Fail::NoLibrary => 10,
            Fail::Password => 11,
            Fail::Full => 12,
            Fail::Bad(_) => 13,
            Fail::Read(_) => 14,
            Fail::Write(_) => 15,
            Fail::Cancelled => 16,
        }
    }

    fn detail(&self) -> &str {
        match self {
            Fail::Bad(d) | Fail::Read(d) | Fail::Write(d) => d,
            _ => "",
        }
    }

    fn from_code(c: i32, detail: String) -> Self {
        match c {
            10 => Fail::NoLibrary,
            11 => Fail::Password,
            12 => Fail::Full,
            14 => Fail::Read(detail),
            15 => Fail::Write(detail),
            16 => Fail::Cancelled,
            // 13 ou o processo caiu lendo um arquivo estragado.
            _ => Fail::Bad(if detail.is_empty() { format!("código {c}") } else { detail }),
        }
    }
}

impl From<Fail> for Error {
    fn from(f: Fail) -> Self {
        let m = match &f {
            Fail::NoLibrary => "Este Windows não tem o compactador do sistema (tar.exe).",
            Fail::Password => "Este arquivo tem senha: abra no programa que o criou.",
            Fail::Full => "Não há espaço livre no disco.",
            Fail::Bad(_) => "Não deu para compactar ou extrair este arquivo.",
            Fail::Read(_) => "Um dos arquivos está em uso ou não pode ser lido.",
            Fail::Write(_) => "Não deu para gravar o arquivo nesta pasta.",
            Fail::Cancelled => "Cancelado.",
        };
        Error::new(m, format!("{f:?}"))
    }
}

static HELPER: OnceLock<PathBuf> = OnceLock::new();

/// O programa que atende `--arquivo` (o próprio Vitral). Sem dizer, faz tudo neste processo.
pub fn set_helper(exe: PathBuf) {
    let _ = HELPER.set(exe);
}

type Progress<'a> = &'a mut dyn FnMut(f32);

/// O outro lado: `vitral --arquivo <o quê> <arquivo> <destino> <formato>`, com os itens na entrada
/// (um por registro, separados por NUL). Responde na saída: "%0.42" (andamento) e os itens da lista.
pub fn helper_main(args: &[std::ffi::OsString]) -> i32 {
    use std::io::{Read, Write};
    let [what, a, b, extra] = args else { return 2 };
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let mut lines: Vec<String> = text.split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect();
    let out = std::io::stdout();
    let mut out = std::io::BufWriter::new(out.lock());
    let mut last = Instant::now();
    let r = {
        let mut say = |k: f32| {
            if last.elapsed() > Duration::from_millis(120) {
                last = Instant::now();
                // Ninguém mais ouvindo (o Vitral fechou): para em vez de continuar sozinho.
                if write!(out, "%{k:.3}\0").and_then(|_| out.flush()).is_err() {
                    std::process::exit(16);
                }
            }
        };
        match what.to_str() {
            Some("extrair") => crate::packlib::extract(Path::new(a), Path::new(b), &lines, &extra.to_string_lossy(), &mut say).map(|_| ()),
            Some("compactar") => {
                let items: Vec<PathBuf> = lines.drain(..).map(PathBuf::from).collect();
                match Pack::from_ext(&extra.to_string_lossy()) {
                    Some(k) => crate::packlib::pack(Path::new(a), &items, k, &mut say),
                    None => return 2,
                }
            }
            Some("listar") => crate::packlib::list(Path::new(a), MAX_ITEMS, &mut |i| {
                let _ = write!(out, "{}{}/{}/{}\0", if i.dir { 'd' } else { 'f' }, i.size, i.time, i.name);
            }),
            _ => return 2,
        }
    };
    let _ = out.flush();
    match r {
        Ok(()) => 0,
        Err(f) => {
            let _ = write!(std::io::stderr(), "{}", f.detail());
            f.code()
        }
    }
}

fn parse_item(s: &str) -> Option<ArchiveItem> {
    let dir = match s.as_bytes().first()? {
        b'd' => true,
        b'f' => false,
        _ => return None,
    };
    let mut p = s[1..].splitn(3, '/');
    Some(ArchiveItem { dir, size: p.next()?.parse().ok()?, time: p.next()?.parse().ok()?, name: p.next()?.to_string() })
}

/// Pede ao processo à parte. `each` recebe cada registro da saída.
fn ask(exe: &Path, args: [&std::ffi::OsStr; 4], input: &[String], cancel: &AtomicBool, each: &mut dyn FnMut(&str)) -> std::result::Result<(), Fail> {
    use std::io::{BufRead, Read, Write};
    let mut child = Command::new(exe)
        .arg("--arquivo")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| Fail::Bad(e.to_string()))?;
    let (mut si, so, se) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let input = input.join("\0");
    // Entrada e erros em outras threads: nenhum cano cheio trava os dois lados.
    std::thread::scope(|s| {
        s.spawn(move || {
            if let Some(mut i) = si.take() {
                let _ = i.write_all(input.as_bytes());
            }
        });
        let err = s.spawn(move || {
            let mut v = Vec::new();
            if let Some(e) = se {
                let _ = e.take(4000).read_to_end(&mut v);
            }
            String::from_utf8_lossy(&v).trim().to_string()
        });
        if let Some(o) = so {
            let mut r = std::io::BufReader::new(o);
            let mut b = Vec::new();
            while r.read_until(0, &mut b).is_ok_and(|n| n > 0) {
                if b.last() == Some(&0) {
                    b.pop();
                }
                each(&String::from_utf8_lossy(&b));
                b.clear();
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(Fail::Cancelled);
                }
            }
        }
        let st = child.wait().map_err(|e| Fail::Bad(e.to_string()))?;
        let detail = err.join().unwrap_or_default();
        if st.success() { Ok(()) } else { Err(Fail::from_code(st.code().unwrap_or(-1), detail)) }
    })
}

fn percent(s: &str) -> Option<f32> {
    s.strip_prefix('%')?.parse().ok()
}

/// Tudo o que há dentro, sem extrair nada.
pub fn list(src: &Path) -> Result<Vec<ArchiveItem>> {
    let mut v = Vec::new();
    match HELPER.get() {
        Some(exe) => ask(exe, ["listar".as_ref(), src.as_os_str(), "-".as_ref(), "-".as_ref()], &[], &AtomicBool::new(false), &mut |s| v.extend(parse_item(s)))?,
        None => crate::packlib::list(src, MAX_ITEMS, &mut |i| v.push(i))?,
    }
    Ok(v)
}

fn raw_extract(src: &Path, dir: &Path, only: &[String], strip: &str, progress: Progress, cancel: &AtomicBool) -> std::result::Result<(), Fail> {
    let r = match HELPER.get() {
        Some(exe) => ask(exe, ["extrair".as_ref(), src.as_os_str(), dir.as_os_str(), strip.as_ref()], only, cancel, &mut |s| {
            if let Some(k) = percent(s) {
                progress(k);
            }
        }),
        None => crate::packlib::extract(src, dir, only, strip, progress).map(|_| ()),
    };
    // Sem a biblioteca, o `tar.exe` ainda extrai tudo (só não escolhe itens).
    if r == Err(Fail::NoLibrary) && only.is_empty() {
        return run_tar(&["-x".as_ref(), "-f".as_ref(), src.as_os_str(), "-C".as_ref(), dir.as_os_str()]).map(|_| ()).map_err(|e| Fail::Bad(e.detail));
    }
    r
}

fn pack_into(out: &Path, items: &[PathBuf], pack: Pack, progress: Progress) -> Result<()> {
    let r = match HELPER.get() {
        Some(exe) => {
            let names: Vec<String> = items.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            ask(exe, ["compactar".as_ref(), out.as_os_str(), "-".as_ref(), pack.ext().as_ref()], &names, &AtomicBool::new(false), &mut |s| {
                if let Some(k) = percent(s) {
                    progress(k);
                }
            })
        }
        None => crate::packlib::pack(out, items, pack, progress),
    };
    let r = if r == Err(Fail::NoLibrary) { tar_pack(out, items) } else { r.map_err(Error::from) };
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r
}

fn tar_pack(out: &Path, items: &[PathBuf]) -> Result<()> {
    // -a: o formato sai da extensão (.zip, .7z, .tar). Cada item entra pelo nome, a partir da pasta dele.
    let mut args: Vec<std::ffi::OsString> = vec!["-a".into(), "-c".into(), "-f".into(), out.as_os_str().into()];
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        // Sem isto o tar grava os nomes na página de código antiga e perde acentos ("ação" → "açao").
        args.extend(["--options".into(), "hdrcharset=UTF-8".into()]);
    }
    for p in items {
        args.push("-C".into());
        args.push(crate::parent(p).into_os_string());
        args.push(p.file_name().map(|n| n.to_os_string()).unwrap_or_default());
    }
    let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    run_tar(&refs).map(|_| ())
}

pub(crate) fn compress(paths: &[PathBuf], pack: Pack, progress: Progress) -> Result<PathBuf> {
    let out = crate::free_path(&crate::parent(&paths[0]), &name_for(paths), Some(pack.ext()));
    pack_into(&out, paths, pack, progress)?;
    Ok(out)
}

fn extract_to(src: &Path, dir: &Path, progress: Progress) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
    let r = raw_extract(src, dir, &[], "", progress, &AtomicBool::new(false));
    if r.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    Ok(r?)
}

/// Extrai para uma pasta com o nome do arquivo.
pub(crate) fn extract(src: &Path, progress: Progress) -> Result<PathBuf> {
    let dir = crate::free_path(&crate::parent(src), &crate::stem(src), None);
    extract_to(src, &dir, progress)?;
    Ok(dir)
}

/// Extrai para `to` sem espalhar arquivos nem passar por cima de nada: um item só fica com o nome
/// dele; vários ganham uma pasta com o nome do compactado. Só aparece quando está completo.
/// `only`: caminhos de dentro (vazio = tudo); `strip`: a pasta de dentro onde a pessoa está.
pub fn unpack(src: &Path, to: &Path, only: &[String], strip: &str, progress: &mut dyn FnMut(f32), cancel: &AtomicBool) -> Result<PathBuf> {
    let work = |e: std::io::Error| Error::new("Não deu para gravar o arquivo nesta pasta.", e);
    let tmp = crate::free_path(to, &format!(".vitral-extraindo-{}", std::process::id()), None);
    std::fs::create_dir(&tmp).map_err(work)?;
    hide(&tmp);
    let r = raw_extract(src, &tmp, only, strip, progress, cancel).map_err(Error::from).and_then(|_| {
        let top: Vec<PathBuf> = std::fs::read_dir(&tmp).map_err(work)?.flatten().map(|e| e.path()).collect();
        let (from, out) = match &top[..] {
            [] => return Err(Error::new("O arquivo compactado está vazio.", "vazio")),
            [one] => {
                let name = one.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let ext = one.extension().filter(|_| one.is_file()).map(|e| e.to_string_lossy().into_owned());
                let stem = ext.as_ref().map_or(name.as_str(), |e| &name[..name.len() - e.len() - 1]);
                (one.clone(), crate::free_path(to, stem, ext.as_deref()))
            }
            _ => (tmp.clone(), crate::free_path(to, &crate::stem(src), None)),
        };
        move_in(&from, &out).map_err(work)?;
        Ok(out)
    });
    if tmp.exists() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    if let Ok(p) = &r {
        show(p);
    }
    r
}

/// O antivírus às vezes segura por um instante o que acabou de ser gravado.
fn move_in(from: &Path, to: &Path) -> std::io::Result<()> {
    for _ in 0..20 {
        match std::fs::rename(from, to) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => std::thread::sleep(Duration::from_millis(100)),
            r => return r,
        }
    }
    std::fs::rename(from, to)
}

fn attributes(p: &Path, f: impl Fn(u32) -> u32) {
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, SetFileAttributesW};
    let w = windows_core::HSTRING::from(p.as_os_str());
    unsafe {
        let a = GetFileAttributesW(&w);
        if a != u32::MAX && f(a) != a {
            let _ = SetFileAttributesW(&w, FILE_FLAGS_AND_ATTRIBUTES(f(a)));
        }
    }
}

fn hide(p: &Path) {
    attributes(p, |a| a | 2);
}

fn show(p: &Path) {
    attributes(p, |a| a & !2);
}

/// Lê um arquivo de dentro do compactado (ex.: o texto de um DOCX).
pub(crate) fn read_entry(src: &Path, entry: &str) -> Result<Vec<u8>> {
    let tmp = temp_dir();
    std::fs::create_dir_all(&tmp).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
    let r = raw_extract(src, &tmp, &[entry.to_string()], "", &mut |_| {}, &AtomicBool::new(false));
    let out = match r {
        Err(Fail::NoLibrary) => run_tar(&["-x".as_ref(), "-O".as_ref(), "-f".as_ref(), src.as_os_str(), entry.as_ref()]),
        Err(e) => Err(e.into()),
        Ok(()) => std::fs::read(tmp.join(entry)).map_err(|e| Error::new("Não deu para compactar ou extrair este arquivo.", e)),
    };
    let _ = std::fs::remove_dir_all(&tmp);
    out
}

/// Pasta temporária só desta conversão.
fn temp_dir() -> PathBuf {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    std::env::temp_dir().join(format!("vitral-conversao-{}-{when}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

/// ZIP → 7Z (e outras trocas): extrai numa pasta temporária e compacta de novo.
pub(crate) fn repack(src: &Path, pack: Pack, progress: Progress) -> Result<PathBuf> {
    let tmp = temp_dir();
    extract_to(src, &tmp, &mut |k| progress(k * 0.5))?;
    let items: Vec<PathBuf> = std::fs::read_dir(&tmp).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(pack.ext()));
    let r = if items.is_empty() { Err(Error::new("O arquivo compactado está vazio.", "vazio")) } else { pack_into(&out, &items, pack, &mut |k| progress(0.5 + k * 0.5)) };
    let _ = std::fs::remove_dir_all(&tmp);
    r.map(|_| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vitral-tar-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn quiet() -> impl FnMut(f32) {
        |_| {}
    }

    #[test]
    fn zip_7z_round_trip() {
        let dir = temp("volta");
        std::fs::create_dir_all(dir.join("pasta").join("vazia")).unwrap();
        // O `tar.exe` do Windows cai ao gravar os dois últimos nomes.
        let names = ["ação.txt", "日本語.txt", "festa 🎉.txt"];
        for n in names {
            std::fs::write(dir.join("pasta").join(n), n).unwrap();
        }
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        for pack in [Pack::Zip, Pack::SevenZip, Pack::Tar] {
            let a = compress(&[dir.join("pasta"), dir.join("b.txt")], pack, &mut quiet()).unwrap();
            let l = list(&a).unwrap();
            assert!(l.iter().any(|i| i.name == "pasta/日本語.txt" && !i.dir && i.size == 13 && i.time > 0), "{l:?}");
            assert!(l.iter().any(|i| i.name == "pasta/vazia" && i.dir), "{l:?}");
            let back = extract(&a, &mut quiet()).unwrap();
            for n in names {
                assert_eq!(std::fs::read_to_string(back.join("pasta").join(n)).unwrap(), n);
            }
            assert!(back.join("pasta").join("vazia").is_dir());
            std::fs::remove_dir_all(back).unwrap();
        }
        let zip = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "zip")).unwrap();
        let seven = repack(&zip, Pack::SevenZip, &mut quiet()).unwrap();
        assert_eq!(seven.extension().unwrap(), "7z");
        assert_eq!(read_entry(&zip, "b.txt").unwrap(), b"b");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unpacks_tidy_and_covers_nothing() {
        let dir = temp("arrumado");
        let (src, to) = (dir.join("origem"), dir.join("destino"));
        std::fs::create_dir_all(src.join("fotos")).unwrap();
        std::fs::create_dir(&to).unwrap();
        std::fs::write(src.join("fotos").join("1.jpg"), "um").unwrap();
        std::fs::write(src.join("nota.txt"), "nota").unwrap();
        let no = AtomicBool::new(false);
        // Uma pasta só lá dentro: sem outra pasta em volta, e nunca por cima da que já existe.
        let one = compress(&[src.join("fotos")], Pack::Zip, &mut quiet()).unwrap();
        assert_eq!(unpack(&one, &to, &[], "", &mut quiet(), &no).unwrap(), to.join("fotos"));
        assert_eq!(unpack(&one, &to, &[], "", &mut quiet(), &no).unwrap(), to.join("fotos (2)"));
        // Vários: uma pasta com o nome do compactado.
        let two = src.join("varios.7z");
        pack_into(&two, &[src.join("fotos"), src.join("nota.txt")], Pack::SevenZip, &mut quiet()).unwrap();
        let out = unpack(&two, &to, &[], "", &mut quiet(), &no).unwrap();
        assert_eq!(out, to.join("varios"));
        assert!(out.join("fotos").join("1.jpg").exists() && out.join("nota.txt").exists());
        assert_eq!(std::os::windows::fs::MetadataExt::file_attributes(&std::fs::metadata(&out).unwrap()) & 2, 0, "não fica escondida");
        // Só um arquivo de dentro de uma pasta.
        let f = unpack(&two, &to, &["fotos/1.jpg".into()], "fotos", &mut quiet(), &no).unwrap();
        assert_eq!(f, to.join("1.jpg"));
        assert_eq!(std::fs::read_to_string(f).unwrap(), "um");
        // Nada de sobra na pasta.
        assert!(std::fs::read_dir(&to).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".vitral")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_internet_mark() {
        let dir = temp("marca");
        std::fs::write(dir.join("programa.txt"), "x").unwrap();
        let zip = compress(&[dir.join("programa.txt")], Pack::Zip, &mut quiet()).unwrap();
        let mark = "[ZoneTransfer]\r\nZoneId=3\r\n";
        std::fs::write(format!("{}:Zone.Identifier", zip.display()), mark).unwrap();
        let out = extract(&zip, &mut quiet()).unwrap().join("programa.txt");
        assert_eq!(std::fs::read_to_string(format!("{}:Zone.Identifier", out.display())).unwrap(), mark);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ZIP feito à mão: nome em CP850 sem dizer isso, e um caminho que tenta sair da pasta.
    #[test]
    fn old_names_and_escaping_paths() {
        let dir = temp("antigo");
        let zip = |names: &[&[u8]]| {
            let (mut out, mut index) = (Vec::new(), Vec::new());
            for n in names {
                let at = out.len() as u32;
                // CRC-32 de "a" e os tamanhos (sem compressão).
                let mut common = vec![20u8, 0, 0, 0, 0, 0, 0, 0, 0x21, 0x28];
                common.extend(0xE8B7_BE43u32.to_le_bytes());
                common.extend([1u32.to_le_bytes(), 1u32.to_le_bytes()].concat());
                common.extend((n.len() as u16).to_le_bytes());
                common.extend([0, 0]);
                out.extend(b"PK\x03\x04");
                out.extend(&common);
                out.extend(*n);
                out.push(b'a');
                index.extend(b"PK\x01\x02\x14\x00");
                index.extend(&common);
                index.extend([0u8; 10]);
                index.extend(at.to_le_bytes());
                index.extend(*n);
            }
            let at = out.len() as u32;
            out.extend(&index);
            out.extend(b"PK\x05\x06\0\0\0\0");
            out.extend([(names.len() as u16).to_le_bytes(), (names.len() as u16).to_le_bytes()].concat());
            out.extend((index.len() as u32).to_le_bytes());
            out.extend(at.to_le_bytes());
            out.extend([0, 0]);
            out
        };
        let f = dir.join("x.zip");
        std::fs::write(&f, zip(&[b"a\x87\xc6o.txt", b"../../fora.txt", b"C:/fora2.txt"])).unwrap();
        let names: Vec<String> = list(&f).unwrap().into_iter().map(|i| i.name).collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(names[1], "C_/fora2.txt");
        if unsafe { windows::Win32::Globalization::GetOEMCP() } == 850 {
            assert_eq!(names[0], "ação.txt");
        }
        let out = unpack(&f, &dir, &[], "", &mut quiet(), &AtomicBool::new(false)).unwrap();
        assert_eq!(out, dir.join("x"));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 2);
        assert!(!dir.join("fora.txt").exists() && !dir.parent().unwrap().join("fora.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn broken_file_is_an_error_and_leaves_nothing() {
        let dir = temp("estragado");
        let bad = dir.join("ruim.zip");
        std::fs::write(&bad, b"PK\x03\x04 isto nao e um zip de verdade").unwrap();
        assert!(list(&bad).map(|v| v.is_empty()).unwrap_or(true));
        assert!(unpack(&bad, &dir, &[], "", &mut quiet(), &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_and_codes_survive_the_trip() {
        assert_eq!(parse_item("f13/99/a/b c.txt"), Some(ArchiveItem { name: "a/b c.txt".into(), dir: false, size: 13, time: 99 }));
        assert_eq!(parse_item("%0.5"), None);
        assert_eq!(percent("%0.5"), Some(0.5));
        for f in [Fail::NoLibrary, Fail::Password, Fail::Full, Fail::Bad("x".into()), Fail::Read("x".into()), Fail::Write("x".into()), Fail::Cancelled] {
            assert_eq!(Fail::from_code(f.code(), f.detail().to_string()), f);
        }
    }
}
