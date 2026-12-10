//! Uso das IAs de programação: quanto da sessão (5 h) e da semana já foi gasto e quando renova.
//!
//! Fontes (só leitura, sem internet):
//! - **ChatGPT / Codex**: o Codex grava os limites do plano nos arquivos da sessão
//!   (`%USERPROFILE%\.codex\sessions\AAAA\MM\DD\rollout-*.jsonl`), no campo `rate_limits`.
//!   Os números são os da última vez que o Codex foi usado.
//! - **Claude**: só se o usuário ligar (usa a internet): pergunta ao servidor da Anthropic com o
//!   login que o Claude Code já guardou em `%USERPROFILE%\.claude\.credentials.json`. O login
//!   nunca é gravado em log nem sai do PC para outro lugar. No máximo uma consulta a cada 3 min.
//! - **Gemini / Antigravity**: ainda sem fonte; o painel diz o porquê.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::json::{self, Value};

/// Uma janela de limite (sessão de 5 h ou semana).
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// 0–100.
    pub used: f32,
    /// Quando renova (segundos desde 1970, UTC).
    pub resets_at: i64,
    /// Duração da janela em minutos (300 = 5 h, 10080 = semana).
    pub minutes: u32,
}

impl Window {
    /// Uso agora: se a janela já renovou desde a leitura, volta a zero.
    pub fn used_now(&self, now: i64) -> f32 {
        if now >= self.resets_at { 0.0 } else { self.used.clamp(0.0, 100.0) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Dados lidos.
    Ok,
    /// O programa não foi encontrado neste PC.
    NotInstalled,
    /// Instalado, mas ainda sem números (ex.: nunca usado).
    NoData,
    /// Precisa de uma autorização sua (ex.: consultar o servidor com o seu login).
    NeedsPermission,
    /// Ainda não há como ler (sem fonte de dados conhecida).
    Unsupported,
    /// O login guardado venceu (abrir o programa renova).
    Expired,
    /// Sem internet ou o servidor não respondeu (mostra os últimos números, se houver).
    Offline,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    pub provider: &'static str,
    pub plan: Option<String>,
    pub session: Option<Window>,
    pub week: Option<Window>,
    /// Quando os números foram gravados (segundos desde 1970).
    pub sampled_at: i64,
    pub status: Status,
}

impl Usage {
    fn empty(provider: &'static str, status: Status) -> Self {
        Self { provider, plan: None, session: None, week: None, sampled_at: 0, status }
    }
    /// O maior uso agora entre sessão e semana (para o indicador da barra).
    pub fn peak(&self, now: i64) -> Option<f32> {
        [&self.session, &self.week].into_iter().flatten().map(|w| w.used_now(now)).reduce(f32::max)
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// Lê tudo o que dá agora (chamar fora da interface: mexe em arquivos e, se ligado, na rede).
pub fn read_all(claude_online: bool) -> Vec<Usage> {
    let h = home();
    let mut v = Vec::new();
    v.push(h.as_deref().map(codex).unwrap_or_else(|| Usage::empty("ChatGPT / Codex", Status::NotInstalled)));
    v.push(match h.as_deref() {
        Some(h) if h.join(".claude").is_dir() => claude(h, claude_online),
        _ => Usage::empty("Claude", Status::NotInstalled),
    });
    let gemini = h.as_deref().is_some_and(|h| h.join(".gemini").is_dir());
    v.push(Usage::empty("Gemini / Antigravity", if gemini { Status::Unsupported } else { Status::NotInstalled }));
    v
}

// ---------- Codex ----------

fn codex(home: &Path) -> Usage {
    const NAME: &str = "ChatGPT / Codex";
    let dir = home.join(".codex").join("sessions");
    if !dir.is_dir() {
        return Usage::empty(NAME, Status::NotInstalled);
    }
    for f in newest_files(&dir, 8) {
        let Some(tail) = read_tail(&f, 512 * 1024) else { continue };
        let mtime = std::fs::metadata(&f)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        if let Some(mut u) = parse_codex_tail(&tail) {
            u.sampled_at = mtime;
            return u;
        }
    }
    Usage::empty(NAME, Status::NoData)
}

/// Acha o último `rate_limits` preenchido num pedaço do arquivo de sessão.
pub fn parse_codex_tail(tail: &str) -> Option<Usage> {
    for line in tail.lines().rev() {
        if !line.contains("\"rate_limits\":{") {
            continue;
        }
        let Some(v) = json::parse(line) else { continue };
        let Some(rl) = find_key(&v, "rate_limits") else { continue };
        let win = |k: &str| -> Option<Window> {
            let w = rl.get(k)?;
            Some(Window {
                used: w.get("used_percent")?.num()? as f32,
                resets_at: w.get("resets_at")?.num()? as i64,
                minutes: w.get("window_minutes").and_then(|m| m.num()).unwrap_or(0.0) as u32,
            })
        };
        let (a, b) = (win("primary"), win("secondary"));
        if a.is_none() && b.is_none() {
            continue;
        }
        // A janela mais curta é a sessão; a mais longa, a semana.
        let (session, week) = match (&a, &b) {
            (Some(x), Some(y)) if x.minutes > y.minutes => (b, a),
            _ => (a, b),
        };
        let plan = rl.get("plan_type").and_then(|p| p.str()).map(capitalize);
        return Some(Usage { provider: "ChatGPT / Codex", plan, session, week, sampled_at: 0, status: Status::Ok });
    }
    None
}

// ---------- Claude ----------

const CLAUDE_EVERY: i64 = 180;

fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn claude(home: &Path, online: bool) -> Usage {
    use std::sync::Mutex;
    static LAST: Mutex<Option<(i64, Usage)>> = Mutex::new(None);
    if !online {
        *LAST.lock().unwrap() = None;
        return Usage::empty("Claude", Status::NeedsPermission);
    }
    let now = now_unix();
    if let Some((t, u)) = LAST.lock().unwrap().as_ref() {
        if now - t < CLAUDE_EVERY {
            return u.clone();
        }
    }
    let Some(creds) = std::fs::read_to_string(home.join(".claude").join(".credentials.json")).ok().and_then(|t| json::parse(&t)) else {
        return Usage::empty("Claude", Status::NoData);
    };
    let Some(o) = creds.get("claudeAiOauth") else { return Usage::empty("Claude", Status::NoData) };
    let plan = o.get("subscriptionType").and_then(|p| p.str()).map(capitalize);
    let expires = o.get("expiresAt").and_then(|e| e.num()).map_or(0, |ms| (ms / 1000.0) as i64);
    let token = o.get("accessToken").and_then(|t| t.str()).unwrap_or_default();
    let previous = LAST.lock().unwrap().as_ref().map(|(_, u)| u.clone());
    let keep_old = |st: Status| -> Usage {
        match previous.clone() {
            Some(mut u) if u.session.is_some() || u.week.is_some() => {
                u.status = Status::Ok;
                u
            }
            _ => Usage { plan: plan.clone(), ..Usage::empty("Claude", st) },
        }
    };
    let u = if token.is_empty() {
        Usage::empty("Claude", Status::NoData)
    } else if expires > 0 && expires <= now {
        keep_old(Status::Expired)
    } else {
        let auth = format!("Bearer {token}");
        match vitral_core::http::get_with(
            "api.anthropic.com",
            "/api/oauth/usage",
            "Vitral",
            &[("Authorization", &auth), ("anthropic-beta", "oauth-2025-04-20"), ("Accept", "application/json")],
            256 * 1024,
        ) {
            Ok((200, body)) => match parse_claude(&String::from_utf8_lossy(&body)) {
                Some((session, week)) => Usage { provider: "Claude", plan: plan.clone(), session, week, sampled_at: now, status: Status::Ok },
                None => keep_old(Status::Offline),
            },
            Ok((401 | 403, _)) => keep_old(Status::Expired),
            Ok((st, _)) => {
                log::info!("uso do Claude: servidor respondeu {st}");
                keep_old(Status::Offline)
            }
            Err(_) => keep_old(Status::Offline),
        }
    };
    *LAST.lock().unwrap() = Some((now, u.clone()));
    u
}

fn capitalize(p: &str) -> String {
    let mut c = p.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Resposta do servidor: `five_hour` e `seven_day`, cada um com `utilization` (0–100) e `resets_at`.
pub fn parse_claude(body: &str) -> Option<(Option<Window>, Option<Window>)> {
    let v = json::parse(body)?;
    let win = |k: &str, minutes: u32| -> Option<Window> {
        let w = v.get(k)?;
        Some(Window { used: w.get("utilization")?.num()? as f32, resets_at: w.get("resets_at").and_then(|r| r.str()).and_then(parse_iso).unwrap_or(0), minutes })
    };
    let (a, b) = (win("five_hour", 300), win("seven_day", 10080));
    (a.is_some() || b.is_some()).then_some((a, b))
}

/// "2026-12-10T22:00:00.123+00:00" ou "...Z" → segundos desde 1970 (UTC).
pub fn parse_iso(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let num = |a: usize, n: usize| -> Option<i64> { s.get(a..a + n)?.parse().ok() };
    if b.len() < 19 {
        return None;
    }
    let days = crate::time::days_from_civil(num(0, 4)? as i32, num(5, 2)? as u32, num(8, 2)? as u32);
    let mut t = days * 86400 + num(11, 2)? * 3600 + num(14, 2)? * 60 + num(17, 2)?;
    // Fuso: depois dos segundos (pulando frações), "Z" ou "+hh:mm"/"-hh:mm".
    let mut i = 19;
    while i < b.len() && (b[i] == b'.' || b[i].is_ascii_digit()) {
        i += 1;
    }
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        let off = num(i + 1, 2)? * 3600 + num(i + 4, 2).unwrap_or(0) * 60;
        t -= if b[i] == b'+' { off } else { -off };
    }
    Some(t)
}

fn find_key<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    match v {
        Value::Obj(items) => {
            for (k, x) in items {
                if k == key && matches!(x, Value::Obj(_)) {
                    return Some(x);
                }
                if let Some(f) = find_key(x, key) {
                    return Some(f);
                }
            }
            None
        }
        Value::Arr(a) => a.iter().find_map(|x| find_key(x, key)),
        _ => None,
    }
}

/// Os `n` arquivos .jsonl mais novos, olhando as pastas de data da mais recente para trás.
pub fn newest_files(dir: &Path, n: usize) -> Vec<PathBuf> {
    fn subdirs(d: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        v.sort();
        v.reverse();
        v
    }
    let mut out = Vec::new();
    for y in subdirs(dir) {
        for m in subdirs(&y) {
            for d in subdirs(&m) {
                let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&d)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
                    .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
                    .collect();
                files.sort_by(|a, b| b.0.cmp(&a.0));
                out.extend(files.into_iter().map(|f| f.1));
                if out.len() >= n {
                    out.truncate(n);
                    return out;
                }
            }
        }
    }
    out
}

fn read_tail(p: &Path, max: u64) -> Option<String> {
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(max);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    f.read_to_end(&mut buf).ok()?;
    let s = String::from_utf8_lossy(&buf).into_owned();
    // Começou no meio de uma linha: descarta o pedaço.
    Some(if start > 0 { s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default() } else { s })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_rate_limits() {
        let tail = r#"{"timestamp":"x","type":"event_msg","payload":{"type":"token_count","rate_limits":null}}
{"timestamp":"x","type":"event_msg","payload":{"type":"token_count","info":{},"rate_limits":{"limit_id":"codex","primary":{"used_percent":37.0,"window_minutes":300,"resets_at":1796876064},"secondary":{"used_percent":10.0,"window_minutes":10080,"resets_at":1796935205},"plan_type":"plus"}}}
{"timestamp":"x","type":"event_msg","payload":{"type":"token_count","rate_limits":null}}"#;
        let u = parse_codex_tail(tail).unwrap();
        assert_eq!(u.plan.as_deref(), Some("Plus"));
        let s = u.session.unwrap();
        assert_eq!((s.used, s.minutes, s.resets_at), (37.0, 300, 1796876064));
        assert_eq!(u.week.unwrap().used, 10.0);
        assert_eq!(s.used_now(1796876064), 0.0);
    }

    #[test]
    fn claude_usage() {
        let b = r#"{"five_hour":{"utilization":18.0,"resets_at":"2026-12-11T01:00:00.123456+00:00"},"seven_day":{"utilization":94,"resets_at":"2026-12-14T22:00:00Z"},"seven_day_opus":null}"#;
        let (s, w) = parse_claude(b).unwrap();
        let s = s.unwrap();
        assert_eq!(s.used, 18.0);
        assert_eq!(s.resets_at, parse_iso("2026-12-11T01:00:00Z").unwrap());
        assert_eq!(w.unwrap().used, 94.0);
        assert_eq!(parse_iso("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(parse_iso("1970-01-01T00:00:00-03:00"), Some(3 * 3600));
    }

    #[test]
    fn no_limits() {
        assert!(parse_codex_tail(r#"{"rate_limits":null}"#).is_none());
    }
}
