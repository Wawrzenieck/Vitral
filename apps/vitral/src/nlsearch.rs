//! Busca que entende pedidos: "pdfs de ontem", "fotos de dezembro", "vídeos desta semana",
//! "arquivos grandes", "planilhas baixadas mês passado". Tudo local, sem internet e sem IA:
//! palavras conhecidas viram filtros (tipo, data, tamanho, pasta) e o resto continua sendo
//! busca pelo nome.

use vitral_productivity::search::normalize;

/// Uma data simples (ano, mês, dia).
pub type Day = (i32, u32, u32);

/// Pedido entendido.
#[derive(Debug, Default, PartialEq)]
pub struct Smart {
    /// Extensões aceitas (vazia = qualquer).
    pub exts: Vec<&'static str>,
    /// Modificados entre estes dias (inclusive).
    pub from: Option<Day>,
    pub to: Option<Day>,
    /// Tamanho mínimo em bytes.
    pub min_bytes: Option<u64>,
    /// Só dentro desta pasta do usuário (ex.: Downloads).
    pub folder: Option<&'static str>,
    /// Palavras que sobraram (buscadas no nome).
    pub words: Vec<String>,
}

const KINDS: &[(&[&str], &[&str])] = &[
    (&["pdf", "pdfs"], &["pdf"]),
    (&["foto", "fotos", "imagem", "imagens", "image", "images", "photo", "photos", "picture", "pictures", "imagenes", "imagen", "print", "prints", "screenshot", "screenshots"], &["jpg", "jpeg", "png", "heic", "webp", "gif", "bmp", "tif", "tiff"]),
    (&["video", "videos", "filme", "filmes", "movie", "movies", "gravacao", "gravacoes"], &["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v"]),
    (&["musica", "musicas", "audio", "audios", "song", "songs", "music", "cancion", "canciones", "mp3s"], &["mp3", "wav", "flac", "m4a", "ogg", "aac", "wma", "opus"]),
    (&["documento", "documentos", "docs", "document", "documents"], &["doc", "docx", "odt", "rtf", "pdf", "txt", "md"]),
    (&["planilha", "planilhas", "excel", "spreadsheet", "spreadsheets", "hoja", "hojas", "tabela", "tabelas"], &["xls", "xlsx", "xlsm", "csv", "ods"]),
    (&["apresentacao", "apresentacoes", "slide", "slides", "powerpoint", "presentation", "presentations", "presentacion", "presentaciones"], &["ppt", "pptx", "odp", "key"]),
    (&["zips", "compactado", "compactados", "archives"], &["zip", "rar", "7z", "tar", "gz"]),
    (&["instalador", "instaladores", "installer", "installers"], &["exe", "msi", "msix", "appx"]),
    (&["textos", "txt"], &["txt", "md"]),
    (&["codigos"], &["rs", "py", "js", "ts", "c", "cpp", "h", "cs", "java", "go", "html", "css", "json"]),
];

const MONTHS: &[(&[&str], u32)] = &[
    (&["janeiro", "january", "enero", "jan"], 1),
    (&["fevereiro", "february", "febrero", "fev", "feb"], 2),
    (&["marco", "march", "marzo", "mar"], 3),
    (&["abril", "april", "abr", "apr"], 4),
    (&["maio", "may", "mayo"], 5),
    (&["junho", "june", "junio", "jun"], 6),
    (&["julho", "july", "julio", "jul"], 7),
    (&["agosto", "august", "ago", "aug"], 8),
    (&["setembro", "september", "septiembre", "set", "sep"], 9),
    (&["outubro", "october", "octubre", "out", "oct"], 10),
    (&["novembro", "november", "noviembre", "nov"], 11),
    (&["dezembro", "december", "diciembre", "dez", "dec", "dic"], 12),
];

/// Palavras que não dizem nada sozinhas ("pdfs DE ontem", "MEUS arquivos").
const FILLER: &[&str] = &[
    "de", "do", "da", "dos", "das", "em", "no", "na", "nos", "nas", "meu", "meus", "minha", "minhas", "o", "a", "os", "as", "que", "eu", "um", "uma",
    "arquivo", "arquivos", "file", "files", "the", "from", "of", "in", "my", "on", "el", "la", "los", "las", "mis", "en", "del", "archivo", "archivos",
    "criado", "criados", "criada", "criadas", "modificado", "modificados", "editado", "editados", "salvo", "salvos", "feito", "feitos", "mostrar",
    "achar", "encontrar", "buscar", "procurar", "find", "show", "me", "todos", "todas", "all", "com", "with", "con",
];

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> Day {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = (yoe + era * 400 + i64::from(m <= 2)) as i32;
    (y, m, d)
}

fn month_end(y: i32, m: u32) -> Day {
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    civil_from_days(days_from_civil(ny, nm, 1) - 1)
}

/// Entende o pedido. `today` é a data de hoje. None = é uma busca comum por nome.
pub fn parse(query: &str, today: Day) -> Option<Smart> {
    let norm = normalize(query);
    let mut toks: Vec<&str> = norm.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).collect();
    if toks.len() < 2 && !toks.iter().any(|t| ["grandes", "enormes", "large", "big", "pesados"].contains(t)) {
        // Uma palavra só ("pdf", "maio") é busca por nome mesmo.
        return None;
    }
    let t0 = days_from_civil(today.0, today.1, today.2);
    let weekday = (t0 + 3).rem_euclid(7); // 0 = segunda
    let mut s = Smart::default();
    let mut used = vec![false; toks.len()];
    let mut found = false;
    let range = |s: &mut Smart, a: i64, b: i64| {
        s.from = Some(civil_from_days(a));
        s.to = Some(civil_from_days(b));
    };
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i];
        let next = toks.get(i + 1).copied().unwrap_or("");
        let mut take = 1;
        let mut hit = true;
        match t {
            "hoje" | "today" | "hoy" => range(&mut s, t0, t0),
            "ontem" | "yesterday" | "ayer" => range(&mut s, t0 - 1, t0 - 1),
            "anteontem" => range(&mut s, t0 - 2, t0 - 2),
            "semana" | "week" if matches!(next, "passada" | "anterior" | "pasada") => {
                take = 2;
                range(&mut s, t0 - weekday - 7, t0 - weekday - 1)
            }
            "esta" | "essa" | "desta" | "dessa" | "nesta" | "nessa" | "this" if matches!(next, "semana" | "week") => {
                take = 2;
                range(&mut s, t0 - weekday, t0)
            }
            "last" if matches!(next, "week") => {
                take = 2;
                range(&mut s, t0 - weekday - 7, t0 - weekday - 1)
            }
            "mes" | "month" if matches!(next, "passado" | "anterior" | "pasado") => {
                take = 2;
                let (y, m) = if today.1 == 1 { (today.0 - 1, 12) } else { (today.0, today.1 - 1) };
                range(&mut s, days_from_civil(y, m, 1), { let e = month_end(y, m); days_from_civil(e.0, e.1, e.2) })
            }
            "last" if matches!(next, "month") => {
                take = 2;
                let (y, m) = if today.1 == 1 { (today.0 - 1, 12) } else { (today.0, today.1 - 1) };
                range(&mut s, days_from_civil(y, m, 1), { let e = month_end(y, m); days_from_civil(e.0, e.1, e.2) })
            }
            "este" | "esse" | "deste" | "desse" | "neste" | "nesse" | "this" if matches!(next, "mes" | "month") => {
                take = 2;
                range(&mut s, days_from_civil(today.0, today.1, 1), t0)
            }
            "este" | "esse" | "deste" | "desse" | "neste" | "nesse" | "this" if matches!(next, "ano" | "year") => {
                take = 2;
                range(&mut s, days_from_civil(today.0, 1, 1), t0)
            }
            "ano" | "year" if matches!(next, "passado" | "anterior" | "pasado") => {
                take = 2;
                range(&mut s, days_from_civil(today.0 - 1, 1, 1), days_from_civil(today.0 - 1, 12, 31))
            }
            "ultimos" | "ultimas" | "last" | "past" if next.parse::<i64>().is_ok() && matches!(toks.get(i + 2).copied(), Some("dias" | "days" | "dia" | "day")) => {
                take = 3;
                let n: i64 = next.parse().unwrap_or(7).clamp(1, 3650);
                range(&mut s, t0 - n + 1, t0)
            }
            "grande" | "grandes" | "enorme" | "enormes" | "large" | "big" | "pesado" | "pesados" | "huge" => s.min_bytes = Some(100 * 1024 * 1024),
            "maior" | "maiores" | "acima" | "bigger" | "larger" | "over" | "mayores" if next.parse::<f64>().is_ok() || matches!(next, "que" | "de" | "than") => {
                // "maiores que 50 mb", "acima de 1 gb", "bigger than 200mb"
                let mut j = i + 1;
                if matches!(toks.get(j).copied(), Some("que" | "de" | "than")) {
                    j += 1;
                }
                let (num, unit) = match toks.get(j).copied() {
                    Some(n) if n.parse::<f64>().is_ok() => (n.parse::<f64>().unwrap_or(0.0), toks.get(j + 1).copied().unwrap_or("mb")),
                    Some(n) => {
                        let k = n.find(|c: char| c.is_alphabetic()).unwrap_or(n.len());
                        (n[..k].parse::<f64>().unwrap_or(-1.0), &n[k..])
                    }
                    None => (-1.0, ""),
                };
                let mul = match unit {
                    "kb" => 1024.0,
                    "gb" => 1024.0 * 1024.0 * 1024.0,
                    _ => 1024.0 * 1024.0,
                };
                if num > 0.0 {
                    s.min_bytes = Some((num * mul) as u64);
                    take = j + if toks.get(j).is_some_and(|n| n.parse::<f64>().is_ok()) && matches!(toks.get(j + 1).copied(), Some("kb" | "mb" | "gb")) { 2 } else { 1 } - i;
                } else {
                    hit = false;
                }
            }
            "baixado" | "baixados" | "baixada" | "baixadas" | "downloads" | "download" | "downloaded" | "descargados" | "descargas" => s.folder = Some("Downloads"),
            "desktop" => s.folder = Some("Desktop"),
            _ => {
                if let Some((_, ext)) = KINDS.iter().find(|(names, _)| names.contains(&t)) {
                    for e in ext.iter() {
                        if !s.exts.contains(e) {
                            s.exts.push(e);
                        }
                    }
                } else if let Some((_, m)) = MONTHS.iter().find(|(names, _)| names.contains(&t)) {
                    // "dezembro" = o último dezembro que já começou; "dezembro 2024" = aquele.
                    let (y, more) = match next.parse::<i32>() {
                        Ok(y) if (1990..=2100).contains(&y) => (y, 1),
                        _ => (if *m > today.1 { today.0 - 1 } else { today.0 }, 0),
                    };
                    // Abreviações de 3 letras só contam com "de"/"em" antes (para "set" e "mar" não virarem mês à toa).
                    let short = t.len() <= 3;
                    let prev = if i > 0 { toks[i - 1] } else { "" };
                    if short && !matches!(prev, "de" | "em" | "in" | "en") && more == 0 {
                        hit = false;
                    } else {
                        take = 1 + more;
                        let e = month_end(y, *m);
                        range(&mut s, days_from_civil(y, *m, 1), days_from_civil(e.0, e.1, e.2).min(t0));
                    }
                } else {
                    hit = false;
                }
            }
        }
        if hit {
            found = true;
            for u in used.iter_mut().skip(i).take(take) {
                *u = true;
            }
            i += take;
        } else {
            i += 1;
        }
    }
    if !found {
        return None;
    }
    for (t, u) in toks.drain(..).zip(used) {
        if !u && !FILLER.contains(&t) {
            s.words.push(t.to_string());
        }
    }
    Some(s)
}

impl Smart {
    /// O mesmo pedido na linguagem de busca do Everything.
    pub fn everything(&self) -> String {
        let mut q: Vec<String> = self.words.clone();
        if !self.exts.is_empty() {
            q.push(format!("ext:{}", self.exts.join(";")));
        }
        let iso = |d: Day| format!("{:04}-{:02}-{:02}", d.0, d.1, d.2);
        match (self.from, self.to) {
            (Some(a), Some(b)) if a == b => q.push(format!("dm:{}", iso(a))),
            (Some(a), Some(b)) => q.push(format!("dm:{}..{}", iso(a), iso(b))),
            _ => {}
        }
        if let Some(b) = self.min_bytes {
            q.push(format!("size:>{b}"));
        }
        if let Some(f) = self.folder {
            q.push(format!("\"\\{f}\\\""));
        }
        q.join(" ")
    }

    /// Confere um arquivo (para quando o Everything não está aberto).
    pub fn matches(&self, path: &std::path::Path) -> bool {
        let name = path.file_name().map(|n| normalize(&n.to_string_lossy())).unwrap_or_default();
        if !self.words.iter().all(|w| name.contains(w.as_str())) {
            return false;
        }
        if !self.exts.is_empty() {
            let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !self.exts.contains(&ext.as_str()) {
                return false;
            }
        }
        if let Some(f) = self.folder {
            let p = path.to_string_lossy().to_ascii_lowercase();
            if !p.contains(&format!("\\{}\\", f.to_ascii_lowercase())) {
                return false;
            }
        }
        if self.from.is_none() && self.min_bytes.is_none() {
            return true;
        }
        let Ok(meta) = std::fs::metadata(path) else { return false };
        if self.min_bytes.is_some_and(|b| meta.len() < b) {
            return false;
        }
        if let (Some(a), Some(b)) = (self.from, self.to) {
            let Some(day) = meta.modified().ok().and_then(local_day) else { return false };
            let d = days_from_civil(day.0, day.1, day.2);
            if d < days_from_civil(a.0, a.1, a.2) || d > days_from_civil(b.0, b.1, b.2) {
                return false;
            }
        }
        true
    }
}

/// Dia (hora local) de um horário do arquivo.
fn local_day(t: std::time::SystemTime) -> Option<Day> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let since = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    let ft = since.as_nanos() as u64 / 100 + 116_444_736_000_000_000;
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    unsafe {
        let mut utc = SYSTEMTIME::default();
        FileTimeToSystemTime(&f, &mut utc).ok()?;
        let mut loc = SYSTEMTIME::default();
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).ok()?;
        Some((loc.wYear as i32, loc.wMonth as u32, loc.wDay as u32))
    }
}

/// Hoje (hora local).
pub fn today() -> Day {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    // Terça, 15 de dezembro de 2026.
    const T: Day = (2026, 12, 15);

    #[test]
    fn pdfs_from_yesterday() {
        let s = parse("pdfs de ontem", T).unwrap();
        assert_eq!(s.exts, vec!["pdf"]);
        assert_eq!((s.from, s.to), (Some((2026, 12, 14)), Some((2026, 12, 14))));
        assert!(s.words.is_empty());
        assert_eq!(s.everything(), "ext:pdf dm:2026-12-14");
    }

    #[test]
    fn photos_of_a_month_use_the_last_one_that_started() {
        let s = parse("fotos de dezembro", T).unwrap();
        assert_eq!((s.from, s.to), (Some((2026, 12, 1)), Some((2026, 12, 15))));
        let s = parse("fotos de março", T).unwrap();
        assert_eq!((s.from, s.to), (Some((2026, 3, 1)), Some((2026, 3, 31))));
        let s = parse("fotos de dezembro 2024", T).unwrap();
        assert_eq!((s.from, s.to), (Some((2024, 12, 1)), Some((2024, 12, 31))));
    }

    #[test]
    fn this_week_and_last_month() {
        let s = parse("vídeos desta semana", T).unwrap();
        assert_eq!((s.from, s.to), (Some((2026, 12, 14)), Some((2026, 12, 15))));
        let s = parse("planilhas do mês passado", T).unwrap();
        assert_eq!((s.from, s.to), (Some((2026, 11, 1)), Some((2026, 11, 30))));
        assert!(s.exts.contains(&"xlsx"));
    }

    #[test]
    fn sizes_folders_and_leftover_words() {
        let s = parse("arquivos grandes", T).unwrap();
        assert_eq!(s.min_bytes, Some(100 * 1024 * 1024));
        let s = parse("pdf baixados hoje contrato", T).unwrap();
        assert_eq!(s.folder, Some("Downloads"));
        assert_eq!(s.words, vec!["contrato"]);
        assert_eq!(s.everything(), "contrato ext:pdf dm:2026-12-15 \"\\Downloads\\\"");
        let s = parse("videos maiores que 2 gb", T).unwrap();
        assert_eq!(s.min_bytes, Some(2 * 1024 * 1024 * 1024));
    }

    #[test]
    fn ordinary_names_stay_ordinary() {
        assert!(parse("relatorio", T).is_none());
        assert!(parse("pdf", T).is_none());
        assert!(parse("conta de luz", T).is_none());
        assert!(parse("nota fiscal", T).is_none());
        assert!(parse("set de fotos", T).is_some()); // "fotos" é tipo; "set" sozinho não é mês
        assert_eq!(parse("set de fotos", T).unwrap().from, None);
    }

    #[test]
    fn calendar_math() {
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        assert_eq!(month_end(2024, 2), (2024, 2, 29));
        assert_eq!(month_end(2026, 12), (2026, 12, 31));
    }
}
