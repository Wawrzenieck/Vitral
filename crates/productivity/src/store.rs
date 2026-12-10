//! Tarefas, notas e lembretes, guardados em %APPDATA%\Vitral\produtividade.txt (com cópia .bak).

use std::path::PathBuf;

use crate::time::*;

/// Colunas do quadro de tarefas.
pub const COLUNAS: [&str; 3] = ["A fazer", "Fazendo", "Feito"];

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: u64,
    pub text: String,
    pub col: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: u64,
    pub text: String,
    /// Minutos locais desde 1970.
    pub at: i64,
    pub done: bool,
}

#[derive(Default)]
pub struct Store {
    pub tasks: Vec<Task>,
    pub notes: Vec<Note>,
    pub reminders: Vec<Reminder>,
    next_id: u64,
    path: Option<PathBuf>,
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "").replace('\n', "\\n")
}

fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

impl Store {
    pub fn load(path: PathBuf) -> Self {
        let text = std::fs::read_to_string(&path)
            .or_else(|_| std::fs::read_to_string(path.with_extension("bak")))
            .unwrap_or_default();
        let mut s = Self::parse(&text);
        s.path = Some(path);
        s
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let id = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0);
            match f.first().copied() {
                Some("T") if f.len() >= 4 => s.tasks.push(Task { id, col: f[2].parse().unwrap_or(0).min(2), text: unesc(f[3]) }),
                Some("N") if f.len() >= 3 => s.notes.push(Note { id, text: unesc(f[2]) }),
                Some("R") if f.len() >= 5 => {
                    if let Ok(at) = f[2].parse() {
                        s.reminders.push(Reminder { id, at, done: f[3] == "1", text: unesc(f[4]) });
                    }
                }
                _ => {}
            }
            s.next_id = s.next_id.max(id + 1);
        }
        s.next_id = s.next_id.max(1);
        s
    }

    pub fn serialize(&self) -> String {
        let mut out = String::from("# Vitral: tarefas (T), notas (N) e lembretes (R)\n");
        for t in &self.tasks {
            out.push_str(&format!("T\t{}\t{}\t{}\n", t.id, t.col, esc(&t.text)));
        }
        for n in &self.notes {
            out.push_str(&format!("N\t{}\t{}\n", n.id, esc(&n.text)));
        }
        for r in &self.reminders {
            out.push_str(&format!("R\t{}\t{}\t{}\t{}\n", r.id, r.at, r.done as u8, esc(&r.text)));
        }
        out
    }

    /// Grava (o arquivo anterior vira .bak).
    pub fn save(&self) {
        let Some(p) = &self.path else { return };
        if p.exists() {
            let _ = std::fs::copy(p, p.with_extension("bak"));
        }
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, self.serialize()).is_ok() {
            let _ = std::fs::rename(&tmp, p);
        } else {
            log::warn!("produtividade: não consegui gravar {}", p.display());
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id - 1
    }

    pub fn add_task(&mut self, text: &str) {
        let id = self.id();
        self.tasks.push(Task { id, text: text.trim().to_string(), col: 0 });
    }

    pub fn add_note(&mut self, text: &str) -> u64 {
        let id = self.id();
        self.notes.insert(0, Note { id, text: text.to_string() });
        id
    }

    pub fn add_reminder(&mut self, text: &str, at: i64) {
        let id = self.id();
        self.reminders.push(Reminder { id, text: text.trim().to_string(), at, done: false });
        self.reminders.sort_by_key(|r| (r.done, r.at));
    }

    /// Lembretes vencidos ainda não avisados (marca como avisados).
    pub fn due(&mut self, now: i64) -> Vec<Reminder> {
        let mut out = Vec::new();
        for r in &mut self.reminders {
            if !r.done && r.at <= now {
                r.done = true;
                out.push(r.clone());
            }
        }
        out
    }

    /// Próximo lembrete pendente (minutos locais).
    pub fn next_due(&self) -> Option<i64> {
        self.reminders.iter().filter(|r| !r.done).map(|r| r.at).min()
    }
}

/// Lê quando avisar no fim do texto: "Ligar pro João 15:30", "Pagar conta amanhã 9h",
/// "Tirar a pizza em 20 min", "Dentista 12/01 14:00". Devolve (texto sem o horário, quando).
pub fn parse_when(input: &str, now: i64) -> Option<(String, i64)> {
    let words: Vec<&str> = input.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let n = low.len();
    let text = |k: usize| {
        let mut t = words[..k].join(" ");
        for tail in [" às", " as", " em", " hoje", " amanhã", " amanha", " dia"] {
            while t.to_lowercase().ends_with(tail) {
                t.truncate(t.len() - tail.len());
            }
        }
        t.trim_end_matches([',', ' ', '-']).to_string()
    };
    // "em 20 min", "20min", "em 2 h", "em 1 hora".
    for k in (0..n).rev().take(3) {
        let joined = low[k..].join("");
        let em = joined.starts_with("em") || (k > 0 && low[k - 1] == "em");
        let joined = joined.strip_prefix("em").unwrap_or(&joined);
        let digits: String = joined.chars().take_while(|c| c.is_ascii_digit()).collect();
        let unit = &joined[digits.len()..];
        if let Ok(v) = digits.parse::<i64>() {
            let mins = match unit {
                "m" | "min" | "mins" | "minuto" | "minutos" => Some(v),
                "hora" | "horas" => Some(v * 60),
                // "9h" sozinho é horário; "em 2h" é daqui a duas horas.
                "h" if em => Some(v * 60),
                _ => None,
            };
            if let Some(m) = mins {
                let k0 = if k > 0 && low[k - 1] == "em" { k - 1 } else { k };
                let start = if low[k] == "em" || k0 < k { k0 } else { k };
                return Some((text(start), now + m));
            }
        }
    }
    // Hora no fim: "15:30", "15h", "15h30", "9h".
    let hm = |w: &str| -> Option<(u32, u32)> {
        let (h, m) = if let Some((h, m)) = w.split_once(':') {
            (h, m)
        } else if let Some((h, m)) = w.split_once('h') {
            (h, if m.is_empty() { "0" } else { m })
        } else {
            return None;
        };
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some((h, m))
    };
    let last = n.checked_sub(1)?;
    let (h, m) = hm(&low[last])?;
    let today = now.div_euclid(1440);
    let mut k = last;
    // Antes da hora: "amanhã", "hoje" ou "12/01".
    let mut day = None;
    let mut j = last;
    while j > 0 && matches!(low[j - 1].as_str(), "às" | "as" | "a's") {
        j -= 1;
    }
    if j > 0 {
        let w = low[j - 1].as_str();
        if w == "amanhã" || w == "amanha" {
            day = Some(today + 1);
            k = j - 1;
        } else if w == "hoje" {
            day = Some(today);
            k = j - 1;
        } else if let Some((d, mo)) = w.split_once('/') {
            if let (Ok(d), Ok(mo)) = (d.parse::<u32>(), mo.parse::<u32>()) {
                if (1..=12).contains(&mo) && d >= 1 && d <= 31 {
                    let (y, cm, cd) = civil_from_days(today);
                    let mut y2 = y;
                    if (mo, d) < (cm, cd) {
                        y2 += 1;
                    }
                    day = Some(days_from_civil(y2, mo, d));
                    k = j - 1;
                }
            }
        }
    }
    if day.is_none() {
        k = j;
    }
    let mut at = day.unwrap_or(today) * 1440 + h as i64 * 60 + m as i64;
    if day.is_none() && at <= now {
        at += 1440; // já passou hoje: amanhã
    }
    Some((text(k), at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut s = Store::default();
        s.add_task("Comprar\tpão\nleite");
        s.add_note("linha 1\nlinha 2 \\ fim");
        s.add_reminder("Ligar", 100);
        let t = Store::parse(&s.serialize());
        assert_eq!(t.tasks, s.tasks);
        assert_eq!(t.notes, s.notes);
        assert_eq!(t.reminders, s.reminders);
        assert!(t.next_id >= 3);
    }

    #[test]
    fn when() {
        let now = to_min(2026, 12, 10, 13, 45);
        assert_eq!(parse_when("Ligar pro João 15:30", now), Some(("Ligar pro João".into(), to_min(2026, 12, 10, 15, 30))));
        assert_eq!(parse_when("Reunião às 9h", now), Some(("Reunião".into(), to_min(2026, 12, 11, 9, 0))));
        assert_eq!(parse_when("Pagar conta amanhã 9h30", now), Some(("Pagar conta".into(), to_min(2026, 12, 11, 9, 30))));
        assert_eq!(parse_when("Tirar a pizza em 20 min", now), Some(("Tirar a pizza".into(), now + 20)));
        assert_eq!(parse_when("Alongar 2h", now), Some(("Alongar".into(), to_min(2026, 12, 11, 2, 0))));
        assert_eq!(parse_when("Remédio em 2 horas", now), Some(("Remédio".into(), now + 120)));
        assert_eq!(parse_when("Dentista 12/01 14:00", now), Some(("Dentista".into(), to_min(2027, 1, 12, 14, 0))));
        assert_eq!(parse_when("Sem horário", now), None);
        let mut s = Store::default();
        s.add_reminder("a", now - 1);
        s.add_reminder("b", now + 10);
        assert_eq!(s.due(now).len(), 1);
        assert_eq!(s.next_due(), Some(now + 10));
    }
}
