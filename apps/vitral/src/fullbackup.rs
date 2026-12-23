//! Cópia de tudo num arquivo só (`.vitral`): configurações, dock, temas, ícones, regras, notas e
//! tarefas, para trocar de PC ou formatar.
//!
//! Por dentro é um ZIP sem compressão (dá para abrir em qualquer programa de ZIP). Ficam de fora a
//! chave do celular, os dados do navegador, os registros e os arquivos temporários.
//!
//! A importação só separa os arquivos em `importar`; quem troca é a abertura seguinte do Vitral,
//! antes de ler qualquer coisa. Assim o Vitral aberto não grava por cima do que acabou de chegar.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const FILES: [&str; 14] = [
    "config.ini",
    "flow.txt",
    "expansoes.txt",
    "regras_janelas.txt",
    "links.txt",
    "pastas_favoritas.txt",
    "audio_perfis.txt",
    "produtividade.txt",
    "apps_fixados.txt",
    "busca_uso.txt",
    "copias_fixadas.txt",
    "prompts.txt",
    "area_de_trabalho/grupos.txt",
    "area_de_trabalho/grupos_virtuais.txt",
];
const DIRS: [&str; 4] = ["temas", "pacotes-de-icones", "grupos", "notas_flutuantes"];
const MANIFEST: &str = "vitral.txt";
const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_TOTAL: u64 = 300 * 1024 * 1024;
const MAX_FILES: usize = 8000;

const INCOMING: &str = "importar";
const APPLYING: &str = "importando";
/// O que havia antes da última importação.
pub const BEFORE: &str = "antes-de-importar";

/// CRC-32 do ZIP, sem tabela (os arquivos são pequenos).
fn crc32(body: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in body {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (0u32.wrapping_sub(c & 1)));
        }
    }
    !c
}

/// Só entram (e só saem) os caminhos conhecidos: um arquivo mexido não escreve fora da pasta.
fn allowed(name: &str) -> bool {
    if FILES.contains(&name) {
        return true;
    }
    let mut parts = name.split('/');
    let first = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    let reserved = |p: &str| {
        let stem = p.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")))
    };
    DIRS.contains(&first)
        && !rest.is_empty()
        && rest.len() <= 6
        && rest.iter().all(|p| {
            !p.is_empty() && !p.ends_with(['.', ' ']) && !reserved(p) && !p.contains(|c: char| c.is_control() || r#"\:*?"<>|"#.contains(c))
        })
}

fn collect(base: &Path) -> Vec<(String, PathBuf)> {
    fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let Ok(t) = e.file_type() else { continue };
            let Ok(name) = e.file_name().into_string() else { continue };
            let rel = format!("{prefix}/{name}");
            if t.is_dir() && depth < 6 {
                walk(&e.path(), &rel, depth + 1, out);
            } else if t.is_file() {
                out.push((rel, e.path()));
            }
        }
    }
    let mut v: Vec<(String, PathBuf)> = FILES.iter().map(|f| (f.to_string(), base.join(f))).filter(|f| f.1.is_file()).collect();
    for d in DIRS {
        walk(&base.join(d), d, 1, &mut v);
    }
    v.retain(|f| allowed(&f.0));
    v
}

/// Grava a cópia em `dest`. Devolve (arquivos guardados, arquivos grandes demais que ficaram de fora).
pub fn export(base: &Path, dest: &Path) -> std::io::Result<(usize, usize)> {
    let tmp = dest.with_extension("vitral.tmp");
    let r = export_to(base, &tmp).and_then(|n| std::fs::rename(&tmp, dest).map(|_| n));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

fn export_to(base: &Path, tmp: &Path) -> std::io::Result<(usize, usize)> {
    let mut out = BufWriter::new(File::create(tmp)?);
    let mut central: Vec<u8> = Vec::new();
    let (mut at, mut n, mut skipped) = (0u32, 0u16, 0usize);
    let mut add = |name: &str, body: &[u8], out: &mut BufWriter<File>| -> std::io::Result<()> {
        // Depois da assinatura, os dois cabeçalhos têm este pedaço igual.
        let mut h: Vec<u8> = Vec::with_capacity(26);
        for v in [20u16, 0x0800, 0, 0, 0x21] {
            h.extend(v.to_le_bytes());
        }
        for v in [crc32(body), body.len() as u32, body.len() as u32] {
            h.extend(v.to_le_bytes());
        }
        h.extend((name.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        out.write_all(&0x0403_4b50u32.to_le_bytes())?;
        out.write_all(&h)?;
        out.write_all(name.as_bytes())?;
        out.write_all(body)?;
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(&h);
        central.extend([0u8; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
        at += 30 + name.len() as u32 + body.len() as u32;
        n += 1;
        Ok(())
    };
    add(MANIFEST, format!("vitral-copia 1\nversao = {}\n", env!("CARGO_PKG_VERSION")).as_bytes(), &mut out)?;
    let mut total = 0u64;
    let mut count = 0usize;
    for (name, path) in collect(base) {
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        if size > MAX_FILE || total + size > MAX_TOTAL || count >= MAX_FILES {
            skipped += 1;
            continue;
        }
        let body = std::fs::read(&path)?;
        total += body.len() as u64;
        add(&name, &body, &mut out)?;
        count += 1;
    }
    out.write_all(&central)?;
    out.write_all(&0x0605_4b50u32.to_le_bytes())?;
    out.write_all(&[0u8; 4])?;
    out.write_all(&n.to_le_bytes())?;
    out.write_all(&n.to_le_bytes())?;
    out.write_all(&(central.len() as u32).to_le_bytes())?;
    out.write_all(&at.to_le_bytes())?;
    out.write_all(&[0u8; 2])?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    Ok((count, skipped))
}

fn u16_at(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], i: usize) -> Option<u64> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as u64)
}

/// Confere o arquivo inteiro e separa o conteúdo para a próxima abertura. Devolve quantos arquivos.
/// `None`: não é uma cópia do Vitral, ou está estragada (nada muda).
pub fn stage(base: &Path, src: &Path) -> Option<usize> {
    let tmp = base.join("importar.tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    let n = unpack(src, &tmp).filter(|n| *n > 0);
    let done = n.filter(|_| {
        let to = base.join(INCOMING);
        let _ = std::fs::remove_dir_all(&to);
        std::fs::rename(&tmp, &to).is_ok()
    });
    let _ = std::fs::remove_dir_all(&tmp);
    done
}

fn unpack(src: &Path, to: &Path) -> Option<usize> {
    let mut f = BufReader::new(File::open(src).ok()?);
    let len = f.seek(SeekFrom::End(0)).ok()?;
    if !(22..=MAX_TOTAL * 2).contains(&len) {
        return None;
    }
    let mut end = [0u8; 22];
    f.seek(SeekFrom::Start(len - 22)).ok()?;
    f.read_exact(&mut end).ok()?;
    if u32_at(&end, 0)? != 0x0605_4b50 {
        return None;
    }
    let (count, size, start) = (u16_at(&end, 10)?, u32_at(&end, 12)?, u32_at(&end, 16)?);
    if start + size > len || count > MAX_FILES + 1 {
        return None;
    }
    let mut central = vec![0u8; size as usize];
    f.seek(SeekFrom::Start(start)).ok()?;
    f.read_exact(&mut central).ok()?;
    let (mut i, mut n, mut total, mut ours) = (0usize, 0usize, 0u64, false);
    for _ in 0..count {
        if u32_at(&central, i)? != 0x0201_4b50 || u16_at(&central, i + 10)? != 0 {
            return None;
        }
        let (crc, size, nlen) = (u32_at(&central, i + 16)?, u32_at(&central, i + 24)?, u16_at(&central, i + 28)?);
        let skip = u16_at(&central, i + 30)? + u16_at(&central, i + 32)?;
        let at = u32_at(&central, i + 42)?;
        let name = std::str::from_utf8(central.get(i + 46..i + 46 + nlen)?).ok()?.to_string();
        i += 46 + nlen + skip;
        total += size;
        if size > MAX_FILE || total > MAX_TOTAL {
            return None;
        }
        let mut local = [0u8; 30];
        f.seek(SeekFrom::Start(at)).ok()?;
        f.read_exact(&mut local).ok()?;
        f.seek_relative((u16_at(&local, 26)? + u16_at(&local, 28)?) as i64).ok()?;
        let mut body = vec![0u8; size as usize];
        f.read_exact(&mut body).ok()?;
        if crc32(&body) as u64 != crc {
            return None;
        }
        if name == MANIFEST {
            ours = body.starts_with(b"vitral-copia ");
            continue;
        }
        // Versões futuras podem trazer coisas que esta não conhece: ficam de fora.
        if !allowed(&name) {
            continue;
        }
        let p = to.join(&name);
        std::fs::create_dir_all(p.parent()?).ok()?;
        std::fs::write(&p, &body).ok()?;
        n += 1;
    }
    ours.then_some(n)
}

/// Na abertura, antes de ler as configurações: põe no lugar o que foi importado. O que havia antes
/// fica em `antes-de-importar`. Se a luz cair no meio, a abertura seguinte termina.
pub fn apply_pending(base: &Path) -> Option<usize> {
    let (incoming, applying, before) = (base.join(INCOMING), base.join(APPLYING), base.join(BEFORE));
    if !applying.is_dir() {
        if !incoming.is_dir() {
            return None;
        }
        let _ = std::fs::remove_dir_all(&before);
        std::fs::rename(&incoming, &applying).ok()?;
    }
    let mut n = 0;
    let mut failed = 0;
    for (name, from) in collect(&applying) {
        let to = base.join(&name);
        let old = before.join(&name);
        if to.is_file() && !old.exists() {
            let _ = old.parent().map(std::fs::create_dir_all);
            let _ = std::fs::copy(&to, &old);
        }
        let _ = to.parent().map(std::fs::create_dir_all);
        if std::fs::rename(&from, &to).is_ok() { n += 1 } else { failed += 1 }
    }
    if failed > 0 {
        log::warn!("importação: {failed} arquivo(s) não puderam ser trocados");
    }
    let _ = std::fs::remove_dir_all(&applying);
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vitral-copia-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(base: &Path, name: &str, body: &str) {
        let p = base.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    #[test]
    fn crc_matches_the_standard() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn full_trip_to_another_pc() {
        let (a, b) = (temp("a"), temp("b"));
        put(&a, "config.ini", "tema = vidro\n");
        put(&a, "temas/Pôr do sol.ini", "cor = laranja\n");
        put(&a, "grupos/Jogos/x.lnk", "atalho");
        put(&a, "celular.chave", "segredo");
        put(&a, "logs/vitral.log", "nada");
        let file = a.join("tudo.vitral");
        assert_eq!(export(&a, &file).unwrap(), (3, 0));
        let raw = std::fs::read(&file).unwrap();
        assert!(!raw.windows(7).any(|w| w == b"segredo"));

        put(&b, "config.ini", "tema = preto\n");
        put(&b, "temas/Meu.ini", "cor = azul\n");
        assert_eq!(stage(&b, &file), Some(3));
        // Só troca na abertura seguinte.
        assert_eq!(std::fs::read_to_string(b.join("config.ini")).unwrap(), "tema = preto\n");
        assert_eq!(apply_pending(&b), Some(3));
        assert_eq!(std::fs::read_to_string(b.join("config.ini")).unwrap(), "tema = vidro\n");
        assert_eq!(std::fs::read_to_string(b.join(BEFORE).join("config.ini")).unwrap(), "tema = preto\n");
        assert!(b.join("temas/Meu.ini").exists() && b.join("temas/Pôr do sol.ini").exists());
        assert!(!b.join(INCOMING).exists() && !b.join(APPLYING).exists());
        assert_eq!(apply_pending(&b), None);
        let _ = (std::fs::remove_dir_all(a), std::fs::remove_dir_all(b));
    }

    #[test]
    fn refuses_damaged_or_foreign_files() {
        let d = temp("ruim");
        put(&d, "config.ini", "tema = vidro\n");
        let file = d.join("x.vitral");
        export(&d, &file).unwrap();
        let good = std::fs::read(&file).unwrap();
        // Qualquer byte trocado no conteúdo, arquivo cortado ou outro arquivo: nada muda.
        let mut bad = good.clone();
        let k = bad.windows(5).position(|w| w == b"vidro").unwrap();
        bad[k] = b'V';
        for body in [bad, good[..good.len() / 2].to_vec(), b"tema = preto".to_vec(), Vec::new()] {
            std::fs::write(&file, body).unwrap();
            assert_eq!(stage(&d, &file), None);
        }
        assert!(!d.join(INCOMING).exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn only_known_paths() {
        for ok in ["config.ini", "temas/a.ini", "pacotes-de-icones/Meu pacote/chrome.png"] {
            assert!(allowed(ok), "{ok}");
        }
        for no in ["../x", "temas/../../x", "temas/", "C:/x", "temas/a:b", "logs/x", "celular.chave", "temas\\x", "temas/nul.ini", "temas/x."] {
            assert!(!allowed(no), "{no}");
        }
    }
}
