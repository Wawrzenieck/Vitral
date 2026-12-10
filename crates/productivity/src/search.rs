//! Busca por texto aproximado (sem acentos, sem maiúsculas) para a busca rápida.

/// Minúsculas e sem acentos (á→a, ç→c…).
pub fn normalize(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Nota de 0 (não combina) a 100. `q` e `text` já normalizados.
pub fn score(q: &str, text: &str) -> u32 {
    if q.is_empty() {
        return 1;
    }
    if text == q {
        return 100;
    }
    if text.starts_with(q) {
        return 90;
    }
    // Começo de palavra ("code" em "visual studio code").
    let mut word = true;
    for (i, c) in text.char_indices() {
        if word && text[i..].starts_with(q) {
            return 80;
        }
        word = !c.is_alphanumeric();
    }
    if text.contains(q) {
        return 60;
    }
    // Iniciais ("vsc" em "visual studio code").
    let initials: String = text.split(|c: char| !c.is_alphanumeric()).filter_map(|w| w.chars().next()).collect();
    if initials.starts_with(q) {
        return 70;
    }
    // Letras na ordem, com buracos ("chrm" em "chrome").
    let mut it = text.chars();
    if q.chars().all(|qc| it.any(|tc| tc == qc)) && q.chars().count() >= 3 {
        return 30;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scores() {
        assert_eq!(normalize("Configurações"), "configuracoes");
        assert!(score("code", "visual studio code") >= 80);
        assert_eq!(score("vsc", "visual studio code"), 70);
        assert_eq!(score("chrm", "google chrome"), 30);
        assert_eq!(score("xyz", "chrome"), 0);
        assert!(score("not", "notepad") > score("not", "bloco de notas"));
    }
}
