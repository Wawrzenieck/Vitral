//! Configurações do usuário em `%APPDATA%\Vitral\config.ini` (linhas `chave = valor`).
//!
//! Cada gravação guarda a versão anterior em `config.ini.bak` e escreve por arquivo
//! temporário + troca de nome, para nunca deixar o arquivo pela metade.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct Settings {
    path: PathBuf,
    map: BTreeMap<String, String>,
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(crate::paths::data_dir().join("config.ini"))
    }

    pub fn load_from(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path)
            .or_else(|_| std::fs::read_to_string(path.with_extension("ini.bak")))
            .unwrap_or_default();
        Self { path, map: parse(&text) }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|s| s.as_str())
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key).map(|v| v.to_ascii_lowercase()) {
            Some(v) if matches!(v.as_str(), "sim" | "true" | "1" | "ligado") => true,
            Some(v) if matches!(v.as_str(), "não" | "nao" | "false" | "0" | "desligado") => false,
            _ => default,
        }
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.map.insert(key.to_string(), value.to_string());
    }

    pub fn set_bool(&mut self, key: &str, v: bool) {
        self.set(key, if v { "sim" } else { "não" });
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut text = String::from("# Configurações do Vitral. Pode editar com o Bloco de Notas.\n");
        for (k, v) in &self.map {
            text.push_str(&format!("{k} = {v}\n"));
        }
        let tmp = self.path.with_extension("ini.tmp");
        std::fs::write(&tmp, text)?;
        if self.path.exists() {
            let _ = std::fs::copy(&self.path, self.path.with_extension("ini.bak"));
        }
        std::fs::rename(&tmp, &self.path)
    }
}

fn parse(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with(';'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_backup() {
        let dir = std::env::temp_dir().join(format!("vitral-cfg-{}", std::process::id()));
        let p = dir.join("config.ini");
        let mut s = Settings::load_from(p.clone());
        assert!(s.get_bool("letras", true));
        s.set_bool("letras", false);
        s.set("qualidade", "Alto");
        s.save().unwrap();
        s.set("qualidade", "Baixo");
        s.save().unwrap();
        let r = Settings::load_from(p.clone());
        assert!(!r.get_bool("letras", true));
        assert_eq!(r.get("qualidade"), Some("Baixo"));
        let bak = Settings::load_from(p.with_extension("ini.bak"));
        assert_eq!(bak.get("qualidade"), Some("Alto"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
