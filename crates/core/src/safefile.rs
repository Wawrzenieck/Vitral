//! Gravação que aguenta queda de energia: escreve num arquivo ao lado, manda o disco guardar de
//! verdade e só então troca os nomes. Quem lê encontra a versão velha inteira ou a nova inteira.

use std::io::Write;
use std::path::{Path, PathBuf};

fn beside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Troca o conteúdo de `path` de uma vez só.
pub fn write(path: &Path, body: impl AsRef<[u8]>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = beside(path);
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(body.as_ref())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Conteúdo estragado: vazio, com bytes zerados (o que sobra de uma queda de energia) ou que não é texto.
pub fn damaged(body: &[u8]) -> bool {
    body.iter().all(|b| b.is_ascii_whitespace()) || body.contains(&0) || std::str::from_utf8(body).is_err()
}

/// Lê um texto inteiro; `None` se não existe ou está estragado.
pub fn read_text(path: &Path) -> Option<String> {
    let body = std::fs::read(path).ok()?;
    if damaged(&body) { None } else { String::from_utf8(body).ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_whole_and_spots_damage() {
        let dir = std::env::temp_dir().join(format!("vitral-safe-{}", std::process::id()));
        let p = dir.join("sub").join("a.txt");
        write(&p, "um").unwrap();
        write(&p, "dois").unwrap();
        assert_eq!(read_text(&p).as_deref(), Some("dois"));
        assert!(!beside(&p).exists());
        for bad in [&b""[..], b"  \r\n", b"a = b\0\0\0", b"\xff\xfe\x01"] {
            std::fs::write(&p, bad).unwrap();
            assert!(read_text(&p).is_none());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
