//! Liga os avisos do Claude Code na ilha com um clique: junta "hooks" no
//! `%USERPROFILE%\.claude\settings.json`, sem apagar o que já existe lá. São dois grupos, ligados
//! separados: os avisos (trabalhando, aguardando, pronto) e o "Permitir / Negar" pela ilha.
//! Antes de mudar, guarda uma cópia em `settings.json.antes-do-vitral`.

use std::path::PathBuf;

use crate::json::{self, Value};

/// Marca que identifica os nossos comandos (para não duplicar e para poder tirar).
const MARK: &str = "--agente \"Claude Code\"";

/// O momento em que o Claude Code vai pedir permissão.
const ASK_EVENT: &str = "PermissionRequest";
/// Um pouco mais que a espera da ilha (`ask::WAIT`, 120 s), em segundos.
const ASK_TIMEOUT: f64 = 130.0;

fn settings_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude").join("settings.json"))
}

/// O Claude Code está instalado (existe a pasta `.claude`)?
pub fn claude_present() -> bool {
    settings_path().and_then(|p| p.parent().map(|d| d.is_dir())).unwrap_or(false)
}

/// O que está ligado no Claude Code: (avisos, permitir ou negar pela ilha).
pub fn claude_installed() -> (bool, bool) {
    settings_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| json::parse(t.trim_start_matches('\u{feff}')))
        .map_or((false, false), |v| installed(&v))
}

fn installed(root: &Value) -> (bool, bool) {
    let Some(Value::Obj(hooks)) = root.get("hooks") else { return (false, false) };
    let has = |ask: bool| hooks.iter().any(|(event, list)| (event == ASK_EVENT) == ask && list.arr().iter().any(ours));
    (has(false), has(true))
}

/// Este grupo de comandos é nosso?
fn ours(v: &Value) -> bool {
    v.get("hooks").map(Value::arr).unwrap_or(&[]).iter().any(|c| {
        let cmd = c.get("command").and_then(Value::str).unwrap_or("");
        let args: Vec<&str> = c.get("args").map(Value::arr).unwrap_or(&[]).iter().filter_map(Value::str).collect();
        cmd.contains(MARK) || args.starts_with(&["--agente", "Claude Code"])
    })
}

fn hook_cmd(exe: &str, rest: &str) -> String {
    format!("\"{}\" {MARK} {rest}", exe.replace('\\', "/"))
}

/// Liga ou desliga os avisos e o "Permitir / Negar". `exe` = caminho do vitral.exe.
pub fn set_claude(exe: &str, notices: bool, ask: bool) -> Result<(), String> {
    let p = settings_path().ok_or("pasta do usuário não encontrada")?;
    let text = std::fs::read_to_string(&p).unwrap_or_default();
    let mut root = if text.trim().is_empty() {
        Value::Obj(Vec::new())
    } else {
        json::parse(text.trim_start_matches('\u{feff}')).ok_or("o settings.json do Claude Code não é um JSON válido; não mexi nele")?
    };
    let updated = apply(&mut root, exe, notices, ask)?;
    if !updated {
        return Ok(());
    }
    if !text.is_empty() {
        let bak = p.with_file_name("settings.json.antes-do-vitral");
        if !bak.exists() {
            std::fs::write(&bak, &text).map_err(|e| format!("não deu para guardar a cópia: {e}"))?;
        }
    }
    let tmp = p.with_file_name("settings.json.vitral-tmp");
    std::fs::write(&tmp, json::to_pretty(&root)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Muda a árvore. Devolve se algo mudou.
pub fn apply(root: &mut Value, exe: &str, notices: bool, ask: bool) -> Result<bool, String> {
    let Value::Obj(top) = root else { return Err("formato inesperado no settings.json".into()) };
    if !top.iter().any(|(k, _)| k == "hooks") {
        if !notices && !ask {
            return Ok(false);
        }
        top.push(("hooks".into(), Value::Obj(Vec::new())));
    }
    let Some((_, Value::Obj(hooks))) = top.iter_mut().find(|(k, _)| k == "hooks") else {
        return Err("\"hooks\" com formato inesperado".into());
    };
    let mut changed = false;
    // Tira os nossos (também serve para atualizar o caminho do exe).
    for (_, list) in hooks.iter_mut() {
        if let Value::Arr(a) = list {
            let n = a.len();
            a.retain(|x| !ours(x));
            changed |= a.len() != n;
        }
    }
    hooks.retain(|(_, v)| !matches!(v, Value::Arr(a) if a.is_empty()));
    let mut add = |event: &str, fields: Vec<(String, Value)>| -> Result<(), String> {
        let entry = Value::Obj(vec![("hooks".into(), Value::Arr(vec![Value::Obj(fields)]))]);
        match hooks.iter_mut().find(|(k, _)| k == event) {
            Some((_, Value::Arr(a))) => a.push(entry),
            Some(_) => return Err(format!("\"{event}\" com formato inesperado")),
            None => hooks.push((event.into(), Value::Arr(vec![entry]))),
        }
        changed = true;
        Ok(())
    };
    let text = |s: &str| Value::Str(s.into());
    if notices {
        for (event, rest) in [
            ("UserPromptSubmit", "trabalhando"),
            ("Notification", "aguardando \"precisa de você\""),
            ("Stop", "pronto \"terminou\""),
        ] {
            add(event, vec![("type".into(), text("command")), ("command".into(), text(&hook_cmd(exe, rest)))])?;
        }
    }
    if ask {
        // Direto, sem passar por um terminal: a saída do vitral.exe é a resposta.
        let args = ["--agente", "Claude Code", "perguntar"].map(|a| text(a)).to_vec();
        add(ASK_EVENT, vec![("type".into(), text("command")), ("command".into(), text(&exe.replace('\\', "/"))), ("args".into(), Value::Arr(args)), ("timeout".into(), Value::Num(ASK_TIMEOUT))])?;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_existing_and_toggles() {
        let mut v = json::parse(r#"{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"beep"}]}]}}"#).unwrap();
        assert!(apply(&mut v, "C:\\v\\vitral.exe", true, false).unwrap());
        let s = json::to_pretty(&v);
        assert!(s.contains("beep") && s.contains("\\\"C:/v/vitral.exe\\\" --agente"));
        assert_eq!(v.get("hooks").unwrap().get("Stop").unwrap().arr().len(), 2);
        // Ligar de novo não duplica.
        apply(&mut v, "C:\\v\\vitral.exe", true, false).unwrap();
        assert_eq!(v.get("hooks").unwrap().get("Stop").unwrap().arr().len(), 2);
        // O arquivo escrito é lido de volta como ligado (antes, as aspas escapadas escondiam a marca).
        assert_eq!(installed(&json::parse(&json::to_pretty(&v)).unwrap()), (true, false));
        // As duas coisas ligam e desligam separadas.
        apply(&mut v, "C:\\v\\vitral.exe", true, true).unwrap();
        assert_eq!(installed(&v), (true, true));
        apply(&mut v, "C:\\v\\vitral.exe", false, true).unwrap();
        assert_eq!(installed(&v), (false, true));
        assert!(json::to_pretty(&v).contains("\"perguntar\""));
        // Desligar tira só os nossos.
        apply(&mut v, "C:\\v\\vitral.exe", false, false).unwrap();
        let s = json::to_pretty(&v);
        assert!(s.contains("beep") && !s.contains("--agente") && !s.contains("UserPromptSubmit") && !s.contains("PermissionRequest"));
        assert_eq!(v.get("model").unwrap().str(), Some("x"));
    }
}
