//! Compactar e extrair com o `tar.exe` que vem no Windows 10 (1803+) e 11 (libarchive):
//! cria ZIP, 7Z e TAR; abre ZIP, 7Z, RAR, TAR, GZ, CAB e ISO.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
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

fn pack_into(out: &Path, items: &[PathBuf]) -> Result<()> {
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
    let r = run_tar(&refs);
    if r.is_err() {
        let _ = std::fs::remove_file(out);
    }
    r.map(|_| ())
}

pub(crate) fn compress(paths: &[PathBuf], pack: Pack) -> Result<PathBuf> {
    let out = crate::free_path(&crate::parent(&paths[0]), &name_for(paths), Some(pack.ext()));
    pack_into(&out, paths)?;
    Ok(out)
}

fn extract_to(src: &Path, dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
    let r = run_tar(&["-x".as_ref(), "-f".as_ref(), src.as_os_str(), "-C".as_ref(), dir.as_os_str()]);
    if r.is_err() {
        let _ = std::fs::remove_dir_all(dir);
    }
    r.map(|_| ())
}

/// Extrai para uma pasta com o nome do arquivo.
pub(crate) fn extract(src: &Path) -> Result<PathBuf> {
    let dir = crate::free_path(&crate::parent(src), &crate::stem(src), None);
    extract_to(src, &dir)?;
    Ok(dir)
}

/// Lê um arquivo de dentro do compactado (ex.: o texto de um DOCX).
pub(crate) fn read_entry(src: &Path, entry: &str) -> Result<Vec<u8>> {
    run_tar(&["-x".as_ref(), "-O".as_ref(), "-f".as_ref(), src.as_os_str(), entry.as_ref()])
}

/// ZIP → 7Z (e outras trocas): extrai numa pasta temporária e compacta de novo.
pub(crate) fn repack(src: &Path, pack: Pack) -> Result<PathBuf> {
    let tmp = std::env::temp_dir().join(format!("vitral-conversao-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)));
    let _ = std::fs::remove_dir_all(&tmp);
    extract_to(src, &tmp)?;
    let items: Vec<PathBuf> = std::fs::read_dir(&tmp).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(pack.ext()));
    let r = if items.is_empty() { Err(Error::new("O arquivo compactado está vazio.", "vazio")) } else { pack_into(&out, &items) };
    let _ = std::fs::remove_dir_all(&tmp);
    r.map(|_| out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zip_7z_round_trip() {
        let dir = std::env::temp_dir().join(format!("vitral-tar-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("pasta")).unwrap();
        std::fs::write(dir.join("pasta").join("ação.txt"), "olá").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        let zip = compress(&[dir.join("pasta"), dir.join("b.txt")], Pack::Zip).unwrap();
        assert!(zip.exists());
        let seven = repack(&zip, Pack::SevenZip).unwrap();
        assert_eq!(seven.extension().unwrap(), "7z");
        let back = extract(&seven).unwrap();
        assert_eq!(std::fs::read_to_string(back.join("pasta").join("ação.txt")).unwrap(), "olá");
        assert_eq!(read_entry(&zip, "b.txt").unwrap(), b"b");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
