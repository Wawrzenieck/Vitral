//! Lê um campo de texto de um JSON simples (só o que o LRCLIB devolve), sem bibliotecas.

/// Primeiro valor de texto não vazio do campo `key`; `None` se faltar ou for sempre `null`.
pub fn string_field(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let mut from = 0;
    while let Some(i) = json[from..].find(&pat) {
        let after = from + i + pat.len();
        let rest = json[after..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            // Numa lista de resultados, fica com o primeiro que não for `null`.
            if let Some(v) = rest.trim_start().strip_prefix('"').and_then(unescape) {
                if !v.trim().is_empty() {
                    return Some(v);
                }
            }
        }
        from = after;
    }
    None
}

/// Lê até a aspa que fecha, desfazendo os escapes. Recebe o texto logo após a aspa de abertura.
fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' | 'f' => {}
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let mut code = u32::from_str_radix(&hex, 16).ok()?;
                    if (0xD800..0xDC00).contains(&code) {
                        // par substituto
                        let rest: String = chars.by_ref().take(6).collect();
                        let low = u32::from_str_radix(rest.strip_prefix("\\u")?, 16).ok()?;
                        code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fields() {
        let j = r#"{"id":1,"trackName":"Canção \"X\"","plainLyrics":null,"syncedLyrics":"[00:01.00] Olá\n[00:02.00] Mundo é 😀"}"#;
        assert_eq!(string_field(j, "trackName").as_deref(), Some("Canção \"X\""));
        assert_eq!(string_field(j, "plainLyrics"), None);
        assert_eq!(string_field(j, "syncedLyrics").as_deref(), Some("[00:01.00] Olá\n[00:02.00] Mundo é 😀"));
        assert_eq!(string_field(j, "nada"), None);
        let list = r#"[{"syncedLyrics":null},{"syncedLyrics":""},{"syncedLyrics":"[00:01.00] b"}]"#;
        assert_eq!(string_field(list, "syncedLyrics").as_deref(), Some("[00:01.00] b"));
    }
}
