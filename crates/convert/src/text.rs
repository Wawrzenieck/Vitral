//! Texto sem Office: TXT → RTF e RTF/DOCX/ODT → TXT.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Storage::FileSystem::MoveFileW;
use windows_core::HSTRING;

use crate::{Error, Result};

pub(crate) fn write_utf8(out: &Path, text: &str) -> Result<()> {
    // Com a marca de UTF-8: o Bloco de Notas antigo abre os acentos certos.
    let mut b = vec![0xEF, 0xBB, 0xBF];
    b.extend_from_slice(text.as_bytes());
    std::fs::write(out, b).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))
}

/// Lê um texto em UTF-8, UTF-16 ou na página de código do Windows.
fn read_text(p: &Path) -> Result<String> {
    let b = std::fs::read(p).map_err(|e| Error::new("Não deu para abrir este arquivo.", e))?;
    Ok(decode(&b))
}

fn decode(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into_owned();
    }
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        let w: Vec<u16> = r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        return String::from_utf16_lossy(&w);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| cp1252(c)).collect(),
    }
}

/// Windows-1252 (o padrão dos textos antigos em português, espanhol, francês…).
fn cp1252(c: u8) -> char {
    const HIGH: [u16; 32] = [
        0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039, 0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
        0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
    ];
    match c {
        0x80..=0x9F => char::from_u32(HIGH[(c - 0x80) as usize] as u32).unwrap_or('?'),
        _ => c as char,
    }
}

fn rtf_from(text: &str) -> String {
    let mut out = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0 Calibri;}}\\f0\\fs22\n");
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\r' => {}
            '\n' => out.push_str("\\par\n"),
            '\t' => out.push_str("\\tab "),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                // \uN usa número com sinal de 16 bits; letras fora disso vão em dois pedaços.
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{}?", *u as i16));
                }
            }
        }
    }
    out.push('}');
    out
}

/// Texto de um RTF: ignora fontes, cores, imagens e campos escondidos.
fn rtf_to_string(rtf: &str) -> String {
    let b: Vec<char> = rtf.chars().collect();
    let mut out = String::new();
    // Pilha de grupos: (ignorar, quantos caracteres pular depois de \uN).
    let mut stack: Vec<(bool, usize)> = vec![(false, 1)];
    let mut skip_next = 0usize;
    // Metade de cima de uma letra fora do plano básico (emoji), esperando a outra metade.
    let mut high: Option<u32> = None;
    let mut i = 0;
    let skip_words = ["fonttbl", "colortbl", "stylesheet", "info", "pict", "object", "header", "footer", "headerl", "headerr", "footerl", "footerr", "listtable", "listoverridetable", "rsidtbl", "generator", "themedata", "colorschememapping", "latentstyles", "datastore", "xmlnstbl"];
    while i < b.len() {
        let c = b[i];
        let ignore = stack.last().map(|s| s.0).unwrap_or(false);
        match c {
            '{' => {
                stack.push((ignore, stack.last().map(|s| s.1).unwrap_or(1)));
                i += 1;
            }
            '}' => {
                if stack.len() > 1 {
                    stack.pop();
                }
                i += 1;
            }
            '\\' => {
                i += 1;
                let Some(&n) = b.get(i) else { break };
                if n == '\\' || n == '{' || n == '}' {
                    if !ignore && !consume(&mut skip_next) {
                        out.push(n);
                    }
                    i += 1;
                } else if n == '*' {
                    if let Some(s) = stack.last_mut() {
                        s.0 = true;
                    }
                    i += 1;
                } else if n == '\'' {
                    let hex: String = b.get(i + 1..i + 3).map(|s| s.iter().collect()).unwrap_or_default();
                    if let Ok(v) = u8::from_str_radix(&hex, 16) {
                        if !ignore && !consume(&mut skip_next) {
                            out.push(cp1252(v));
                        }
                    }
                    i += 3;
                } else if n.is_ascii_alphabetic() {
                    let start = i;
                    while i < b.len() && b[i].is_ascii_alphabetic() {
                        i += 1;
                    }
                    let word: String = b[start..i].iter().collect();
                    let nstart = i;
                    if i < b.len() && (b[i] == '-' || b[i].is_ascii_digit()) {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                    let num: Option<i32> = b[nstart..i].iter().collect::<String>().parse().ok();
                    if i < b.len() && b[i] == ' ' {
                        i += 1;
                    }
                    if skip_words.contains(&word.as_str()) {
                        if let Some(s) = stack.last_mut() {
                            s.0 = true;
                        }
                        continue;
                    }
                    if ignore {
                        continue;
                    }
                    match word.as_str() {
                        "par" | "line" | "row" | "sect" | "page" => out.push('\n'),
                        "tab" | "cell" => out.push('\t'),
                        "uc" => {
                            if let (Some(s), Some(n)) = (stack.last_mut(), num) {
                                s.1 = n.max(0) as usize;
                            }
                        }
                        "u" => {
                            if let Some(n) = num {
                                let v = if n < 0 { (n + 65536) as u32 } else { n as u32 };
                                match (high.take(), v) {
                                    (None, 0xD800..=0xDBFF) => high = Some(v),
                                    (Some(h), 0xDC00..=0xDFFF) => out.push(char::from_u32(0x10000 + ((h - 0xD800) << 10) + (v - 0xDC00)).unwrap_or('?')),
                                    (_, v) => out.push(char::from_u32(v).unwrap_or('?')),
                                }
                                skip_next = stack.last().map(|s| s.1).unwrap_or(1);
                            }
                        }
                        "emdash" => out.push('—'),
                        "endash" => out.push('–'),
                        "bullet" => out.push('•'),
                        "lquote" => out.push('‘'),
                        "rquote" => out.push('’'),
                        "ldblquote" => out.push('“'),
                        "rdblquote" => out.push('”'),
                        _ => {}
                    }
                } else {
                    // Símbolo de controle (\~ espaço fixo, \- hífen opcional…).
                    if n == '~' && !ignore {
                        out.push('\u{a0}');
                    }
                    i += 1;
                }
            }
            '\r' | '\n' => i += 1,
            c => {
                if !ignore && !consume(&mut skip_next) {
                    out.push(c);
                }
                i += 1;
            }
        }
    }
    out.trim_end().to_string() + "\n"
}

fn consume(n: &mut usize) -> bool {
    if *n > 0 {
        *n -= 1;
        true
    } else {
        false
    }
}

/// Texto do XML de um DOCX (word/document.xml) ou ODT (content.xml).
fn xml_to_string(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        out.push_str(&unescape(&rest[..lt]));
        let Some(gt) = rest[lt..].find('>') else { break };
        let tag = &rest[lt + 1..lt + gt];
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        match (tag.starts_with('/'), name) {
            (true, "w:p" | "text:p" | "text:h") => out.push('\n'),
            (false, "w:br" | "w:cr" | "text:line-break") => out.push('\n'),
            (false, "w:tab" | "text:tab") => out.push('\t'),
            (false, "text:s") => out.push(' '),
            _ => {}
        }
        rest = &rest[lt + gt + 1..];
    }
    out.trim_end().to_string() + "\n"
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('&') {
        out.push_str(&rest[..a]);
        let Some(sc) = rest[a..].find(';') else {
            out.push_str(&rest[a..]);
            return out;
        };
        let ent = &rest[a + 1..a + sc];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&rest[a..a + sc + 1]),
        }
        rest = &rest[a + sc + 1..];
    }
    out.push_str(rest);
    out
}

fn extract_text(src: &Path) -> Result<String> {
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let text = match ext.as_str() {
        "rtf" => rtf_to_string(&read_text(src)?),
        "docx" => xml_to_string(&String::from_utf8_lossy(&crate::archive::read_entry(src, "word/document.xml")?)),
        "odt" => xml_to_string(&String::from_utf8_lossy(&crate::archive::read_entry(src, "content.xml")?)),
        _ => return Err(Error::new("Este formato precisa do Word ou do LibreOffice.", ext)),
    };
    Ok(text)
}

pub struct TextBatch {
    pub files: Vec<PathBuf>,
    pub cancelled: bool,
}

/// Cancela entre arquivos ou antes de publicar o arquivo em gravação.
/// Saídas já publicadas permanecem disponíveis.
pub fn run_text_batch(
    action: crate::Action,
    paths: &[PathBuf],
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Result<TextBatch> {
    use crate::Action::{TextToRtf, ToText};
    if !matches!(action, TextToRtf | ToText) {
        return Err(Error::new("Este formato não oferece cancelamento.", format!("{action:?}")));
    }
    let mut files = Vec::new();
    for (i, src) in paths.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Ok(TextBatch { files, cancelled: true });
        }
        let (ext, bytes) = if action == TextToRtf {
            ("rtf", rtf_from(&read_text(src)?).into_bytes())
        } else {
            let mut bytes = vec![0xEF, 0xBB, 0xBF];
            bytes.extend_from_slice(extract_text(src)?.replace('\n', "\r\n").as_bytes());
            ("txt", bytes)
        };
        let Some(out) = publish_text(src, ext, &bytes, cancel)? else {
            return Ok(TextBatch { files, cancelled: true });
        };
        files.push(out);
        progress((i + 1) as f32 / paths.len() as f32);
    }
    Ok(TextBatch { files, cancelled: false })
}

/// Desfaz apenas o temporário que esta conversão reservou com criação exclusiva.
struct PendingFile(Option<PathBuf>);

impl Drop for PendingFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn publish_text(src: &Path, ext: &str, bytes: &[u8], cancel: &AtomicBool) -> Result<Option<PathBuf>> {
    const WRITE_ERROR: &str = "Não deu para gravar o arquivo nesta pasta.";
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let parent = crate::parent(src);
    let output_dir = if parent.as_os_str().is_empty() { Path::new(".") } else { &parent };
    let dir = fs::canonicalize(output_dir).map_err(|e| Error::new(WRITE_ERROR, e))?;
    let (mut temp, mut file) = loop {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".vitral-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => break (PendingFile(Some(path)), file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Error::new(WRITE_ERROR, e)),
        }
    };
    // Fecha o descritor antes de tentar remover ou mover o temporário no Windows.
    let written = file.write_all(bytes);
    drop(file);
    written.map_err(|e| Error::new(WRITE_ERROR, e))?;
    let stem = crate::stem(src);
    for _ in 0..32 {
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let out = crate::free_path(&dir, &stem, Some(ext));
        let from = HSTRING::from(temp.0.as_ref().expect("temporário reservado").as_os_str());
        let to = HSTRING::from(out.as_os_str());
        match unsafe { MoveFileW(&from, &to) } {
            Ok(()) => {
                temp.0 = None;
                return Ok(Some(parent.join(out.file_name().unwrap_or_default())));
            }
            Err(e) if out.exists() => {
                // Outro conversor ou aplicativo ocupou o nome; procura outro.
                if e.code() != windows::Win32::Foundation::ERROR_FILE_EXISTS.to_hresult() && e.code() != windows::Win32::Foundation::ERROR_ALREADY_EXISTS.to_hresult() {
                    return Err(Error::new(WRITE_ERROR, e));
                }
            }
            Err(e) => return Err(Error::new(WRITE_ERROR, e)),
        }
    }
    Err(Error::new(WRITE_ERROR, "não foi encontrado um nome livre"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_between_files_preserves_published_outputs_and_originals() {
        let dir = std::env::temp_dir().join(format!("vitral-text-cancel-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let first = dir.join("a.txt");
        let second = dir.join("b.txt");
        let reserved = dir.join("a.rtf");
        fs::write(&first, b"first").unwrap();
        fs::write(&second, b"second").unwrap();
        fs::write(&reserved, b"existing").unwrap();

        let cancel = AtomicBool::new(false);
        let batch = run_text_batch(crate::Action::TextToRtf, &[first.clone(), second.clone()], &|_| {
            cancel.store(true, Ordering::Release);
        }, &cancel).unwrap();
        assert!(batch.cancelled);
        assert_eq!(batch.files, [dir.join("a (2).rtf")]);
        assert_eq!(fs::read(&first).unwrap(), b"first");
        assert_eq!(fs::read(&second).unwrap(), b"second");
        assert_eq!(fs::read(&reserved).unwrap(), b"existing");
        assert!(!dir.join("b.rtf").exists());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);

        for file in [first, second, reserved, batch.files[0].clone()] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn pre_cancelled_batch_leaves_both_paths_untouched() {
        let input = PathBuf::from("vitral-cancelled-nonexistent.txt");
        let cancel = AtomicBool::new(true);
        let batch = run_text_batch(crate::Action::TextToRtf, &[input], &|_| panic!("cancelled job reported progress"), &cancel).unwrap();
        assert!(batch.cancelled && batch.files.is_empty());
    }

    #[test]
    fn rtf_round_trip_keeps_accents_and_symbols() {
        let t = "Olá, ação {chaves} \\barra\nSegunda linha\tcom tab — 日本語 😀";
        let rtf = rtf_from(t);
        assert!(rtf.is_ascii());
        assert_eq!(rtf_to_string(&rtf), format!("{t}\n"));
    }

    #[test]
    fn rtf_from_word_style() {
        let rtf = r"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Arial;}}{\colortbl;\red0\green0\blue0;}{\*\generator Riched20}\f0 Ol\'e1 mundo\par S\u227?o Paulo\par}";
        assert_eq!(rtf_to_string(rtf), "Olá mundo\nSão Paulo\n");
    }

    #[test]
    fn docx_and_odt_xml() {
        let x = r#"<w:document><w:body><w:p><w:r><w:t>Olá &amp; até</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve">mais</w:t></w:r></w:p><w:p><w:r><w:t>2ª</w:t></w:r></w:p></w:body></w:document>"#;
        assert_eq!(xml_to_string(x), "Olá & até\tmais\n2ª\n");
        let o = r#"<office:text><text:h>Título</text:h><text:p>a<text:s/>b<text:line-break/>c</text:p></office:text>"#;
        assert_eq!(xml_to_string(o), "Título\na b\nc\n");
    }

    #[test]
    fn decodes_old_windows_text() {
        assert_eq!(decode(&[0x61, 0xE7, 0xE3, 0x6F, 0x80]), "ação€");
        assert_eq!(decode(&[0xFF, 0xFE, 0x61, 0x00, 0xE9, 0x00]), "aé");
    }
}
