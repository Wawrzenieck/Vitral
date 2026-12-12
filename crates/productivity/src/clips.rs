//! Histórico do que foi copiado (só na memória; os fixados vão para o disco) e prompts prontos.
//!
//! Arquivos em `%APPDATA%\Vitral`: `copias_fixadas.txt` e `prompts.txt`, um texto por linha
//! (quebras de linha guardadas como `\n`).

use std::path::PathBuf;

/// Tamanho máximo de um texto guardado.
pub const MAX_TEXT: usize = 64 * 1024;
/// Quantas cópias não fixadas ficam na memória.
pub const MAX_RECENT: usize = 40;

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub text: String,
    pub pinned: bool,
    /// Parece código ou mensagem de erro.
    pub kind: Kind,
    /// Coleção dos fixados ("" = sem coleção).
    pub collection: String,
    /// Programa que copiou (nome do .exe em minúsculas, "" se não deu para saber).
    pub app: String,
    /// Quando foi copiado (segundos desde 1970; 0 = fixado vindo do disco).
    pub at: u64,
}

/// Separador entre a coleção e o texto na linha do arquivo dos fixados.
const COLL_SEP: char = '\u{1}';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Code,
    Error,
    Link,
}

pub fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\r', "").replace('\n', "\\n").replace('\t', "\\t")
}

pub fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Reconhece erro, link e código pelo jeito do texto.
pub fn classify(t: &str) -> Kind {
    let s = t.trim();
    if !s.contains(char::is_whitespace) && (s.starts_with("http://") || s.starts_with("https://")) {
        return Kind::Link;
    }
    let lower = s.to_lowercase();
    let err = ["traceback (most recent call last)", "error:", "error[", "exception", "panicked at", "uncaught", "failed to compile", "errno", "fatal:", "npm err!"];
    if err.iter().any(|e| lower.contains(e)) {
        return Kind::Error;
    }
    let lines: Vec<&str> = s.lines().collect();
    let signs = [";", "{", "}", "=>", "->", "()", "</", "def ", "fn ", "const ", "let ", "import ", "function ", "return ", "class ", "#include", "SELECT ", "$ "];
    let hits = signs.iter().filter(|x| s.contains(**x)).count();
    let indented = lines.iter().filter(|l| l.starts_with("    ") || l.starts_with('\t')).count();
    if hits >= 2 || (lines.len() >= 3 && indented * 3 >= lines.len()) {
        return Kind::Code;
    }
    Kind::Text
}

fn read_lines(p: &PathBuf) -> Vec<String> {
    std::fs::read_to_string(p).map(|t| t.lines().filter(|l| !l.is_empty()).map(unesc).collect()).unwrap_or_default()
}

fn write_lines(p: &PathBuf, items: impl Iterator<Item = String>) {
    let body: String = items.map(|t| esc(&t) + "\n").collect();
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, body).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

pub struct History {
    /// Mais nova primeiro.
    pub items: Vec<Clip>,
    path: Option<PathBuf>,
}

impl History {
    pub fn load(path: Option<PathBuf>) -> Self {
        let items = path
            .as_ref()
            .map(read_lines)
            .unwrap_or_default()
            .into_iter()
            .map(|line| {
                let (collection, text) = match line.split_once(COLL_SEP) {
                    Some((c, t)) => (c.to_string(), t.to_string()),
                    None => (String::new(), line),
                };
                Clip { kind: classify(&text), text, pinned: true, collection, app: String::new(), at: 0 }
            })
            .collect();
        Self { items, path }
    }

    /// Algo novo foi copiado. Devolve se mudou.
    pub fn push(&mut self, text: &str) -> bool {
        self.push_from(text, "", 0)
    }

    /// Algo novo foi copiado por `app` no instante `at`.
    pub fn push_from(&mut self, text: &str, app: &str, at: u64) -> bool {
        if text.trim().is_empty() || text.len() > MAX_TEXT {
            return false;
        }
        if self.items.first().is_some_and(|c| c.text == text) {
            return false;
        }
        let (pinned, collection) = match self.items.iter().position(|c| c.text == text) {
            Some(i) => {
                let c = self.items.remove(i);
                (c.pinned, c.collection)
            }
            None => (false, String::new()),
        };
        self.items.insert(0, Clip { text: text.to_string(), pinned, kind: classify(text), collection, app: app.to_string(), at });
        let mut n = 0;
        self.items.retain(|c| {
            if c.pinned {
                return true;
            }
            n += 1;
            n <= MAX_RECENT
        });
        true
    }

    pub fn toggle_pin(&mut self, i: usize) {
        if let Some(c) = self.items.get_mut(i) {
            c.pinned = !c.pinned;
            if !c.pinned {
                c.collection.clear();
            }
            self.save();
        }
    }

    /// Fixa na coleção `name` (ou tira dela, se já estava).
    pub fn pin_in(&mut self, i: usize, name: &str) {
        if let Some(c) = self.items.get_mut(i) {
            if c.pinned && c.collection == name {
                c.collection.clear();
            } else {
                c.pinned = true;
                c.collection = name.to_string();
            }
            self.save();
        }
    }

    /// Nomes das coleções em uso, em ordem alfabética.
    pub fn collections(&self) -> Vec<String> {
        let mut v: Vec<String> = self.items.iter().filter(|c| !c.collection.is_empty()).map(|c| c.collection.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// Apaga as cópias não fixadas mais velhas que `max_age` segundos. Devolve quantas saíram.
    pub fn prune(&mut self, max_age: u64, now: u64) -> usize {
        let before = self.items.len();
        self.items.retain(|c| c.pinned || c.at == 0 || now.saturating_sub(c.at) <= max_age);
        before - self.items.len()
    }

    /// Esquece o que veio deste programa (menos os fixados).
    pub fn forget_app(&mut self, app: &str) {
        self.items.retain(|c| c.pinned || c.app != app);
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.items.len() {
            let was = self.items.remove(i).pinned;
            if was {
                self.save();
            }
        }
    }

    fn save(&self) {
        if let Some(p) = &self.path {
            write_lines(
                p,
                self.items.iter().filter(|c| c.pinned).map(|c| if c.collection.is_empty() { c.text.clone() } else { format!("{}{COLL_SEP}{}", c.collection, c.text) }),
            );
        }
    }
}

/// Prompts prontos que já vêm no Vitral (textos nossos).
const DEFAULT_PROMPTS: &[&str] = &[
    "Explique este código em português simples, parte por parte, como se eu não soubesse programar:",
    "Encontre e corrija o erro abaixo. Diga em uma frase o que estava errado e mostre só o trecho corrigido:",
    "Revise este código procurando bugs, falhas de segurança e partes difíceis de manter. Liste do mais grave ao menos grave:",
    "Escreva testes automáticos para esta função, cobrindo os casos normais e os casos estranhos:",
    "Melhore a aparência desta tela: espaçamentos, cores, tipografia e alinhamento, sem mudar o que ela faz.",
    "Antes de mexer em qualquer coisa, me mostre um plano curto em passos e espere a minha confirmação.",
    "Faça a menor mudança possível para resolver isto, sem reescrever o que já funciona.",
];

pub struct Prompts {
    pub items: Vec<String>,
    path: Option<PathBuf>,
}

impl Prompts {
    pub fn load(path: Option<PathBuf>) -> Self {
        let items = match &path {
            Some(p) if p.exists() => read_lines(p),
            _ => DEFAULT_PROMPTS.iter().map(|s| s.to_string()).collect(),
        };
        Self { items, path }
    }

    pub fn add(&mut self, text: &str) {
        let t = text.trim();
        if t.is_empty() || self.items.iter().any(|x| x == t) {
            return;
        }
        self.items.insert(0, t.to_string());
        self.save();
    }

    pub fn remove(&mut self, i: usize) {
        if i < self.items.len() {
            self.items.remove(i);
            self.save();
        }
    }

    fn save(&self) {
        if let Some(p) = &self.path {
            write_lines(p, self.items.iter().cloned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history() {
        let mut h = History::load(None);
        assert!(h.push("a"));
        assert!(!h.push("a"));
        h.push("b");
        h.push("a");
        assert_eq!(h.items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["a", "b"]);
        for i in 0..60 {
            h.push(&format!("x{i}"));
        }
        assert_eq!(h.items.len(), MAX_RECENT);
    }

    #[test]
    fn collections_age_and_apps() {
        let dir = std::env::temp_dir().join(format!("vitral-clips-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("fixados.txt");
        let mut h = History::load(Some(f.clone()));
        h.push_from("senha", "keepass.exe", 100);
        h.push_from("velho", "notepad.exe", 100);
        h.push_from("novo", "notepad.exe", 5000);
        assert_eq!(h.prune(3600, 5000), 2);
        h.push_from("guardar", "code.exe", 5000);
        h.pin_in(0, "trabalho");
        h.push_from("x", "keepass.exe", 5001);
        h.forget_app("keepass.exe");
        assert_eq!(h.items.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["guardar", "novo"]);
        let again = History::load(Some(f));
        assert_eq!(again.items[0].collection, "trabalho");
        assert_eq!(again.collections(), ["trabalho"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn kinds() {
        assert_eq!(classify("https://example.com/x"), Kind::Link);
        assert_eq!(classify("thread 'main' panicked at src/main.rs:3"), Kind::Error);
        assert_eq!(classify("fn main() {\n    let x = 1;\n}"), Kind::Code);
        assert_eq!(classify("comprar pão amanhã"), Kind::Text);
        assert_eq!(unesc(&esc("a\\b\nc\td")), "a\\b\nc\td");
    }
}
