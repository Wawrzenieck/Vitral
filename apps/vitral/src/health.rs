//! Central de saúde: histórico de consumo, tempos de abertura, erros do registro e cópias
//! diárias das configurações (para voltar às de antes).
//!
//! Tudo pequeno e local: o histórico fica só na memória (24 h, uma amostra a cada 5 min),
//! os tempos de abertura em `aberturas.txt` (os 20 últimos) e as cópias em `backup\config-AAAA-MM-DD.ini`
//! (as 7 últimas).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Uma amostra a cada 5 minutos, por 24 horas.
pub const SAMPLE_SECS: u32 = 300;
const SAMPLES: usize = 24 * 60 * 60 / SAMPLE_SECS as usize;
const KEEP_STARTS: usize = 20;
const KEEP_BACKUPS: usize = 7;

#[derive(Default)]
pub struct History {
    /// (RAM privada em MB, CPU %) da mais velha para a mais nova.
    samples: VecDeque<(f32, f32)>,
}

pub struct Summary {
    pub n: usize,
    pub ram_avg: f32,
    pub ram_max: f32,
    pub cpu_avg: f32,
    pub cpu_max: f32,
}

impl History {
    pub fn push(&mut self, ram_mb: f32, cpu: f32) {
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((ram_mb, cpu));
    }

    /// Resumo das últimas `n` amostras (ou menos, se ainda não há tantas).
    pub fn summary(&self, n: usize) -> Option<Summary> {
        let k = n.min(self.samples.len());
        if k == 0 {
            return None;
        }
        let it = self.samples.iter().skip(self.samples.len() - k);
        let (mut rs, mut rm, mut cs, mut cm) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for &(r, c) in it {
            rs += r;
            cs += c;
            rm = rm.max(r);
            cm = cm.max(c);
        }
        Some(Summary { n: k, ram_avg: rs / k as f32, ram_max: rm, cpu_avg: cs / k as f32, cpu_max: cm })
    }

    /// Subiu mais de 25% entre a primeira e a última hora com dados? (sinal de vazamento)
    pub fn growing(&self) -> Option<(f32, f32)> {
        let hour = 3600 / SAMPLE_SECS as usize;
        if self.samples.len() < hour * 3 {
            return None;
        }
        let first: f32 = self.samples.iter().take(hour).map(|s| s.0).sum::<f32>() / hour as f32;
        let last: f32 = self.samples.iter().rev().take(hour).map(|s| s.0).sum::<f32>() / hour as f32;
        (last > first * 1.25).then_some((first, last))
    }
}

/// Guarda o tempo até o primeiro quadro desta abertura. Devolve os últimos, do mais velho ao mais novo.
pub fn record_start(dir: &Path, ms: u128) -> Vec<u32> {
    let p = dir.join("aberturas.txt");
    let mut v: Vec<u32> = std::fs::read_to_string(&p).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect();
    v.push(ms.min(u32::MAX as u128) as u32);
    if v.len() > KEEP_STARTS {
        v.drain(..v.len() - KEEP_STARTS);
    }
    let body: String = v.iter().map(|n| format!("{n}\n")).collect();
    let _ = std::fs::write(&p, body);
    v
}

pub fn starts(dir: &Path) -> Vec<u32> {
    std::fs::read_to_string(dir.join("aberturas.txt")).unwrap_or_default().lines().filter_map(|l| l.trim().parse().ok()).collect()
}

/// Linhas de erro e falhas graves nos registros (do mais novo para o mais velho), no máximo `max`,
/// e quantas há no total.
pub fn errors(logs: &Path, max: usize) -> (usize, Vec<String>) {
    let mut found = Vec::new();
    for name in ["vitral.1.log", "vitral.log"] {
        let Ok(text) = std::fs::read(logs.join(name)) else { continue };
        let text = String::from_utf8_lossy(&text);
        for l in text.lines() {
            let low = l.to_ascii_lowercase();
            if low.contains("panic") || low.contains(" error ") || low.contains("[error]") || low.contains("falha grave") {
                found.push(l.trim().chars().take(160).collect::<String>());
            }
        }
    }
    let total = found.len();
    found.reverse();
    found.truncate(max);
    (total, found)
}

fn backups(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("backup"))
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("config-") && n.ends_with(".ini")))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Uma cópia por dia das configurações (`today` = "AAAA-MM-DD"), guardando as 7 últimas.
pub fn daily_backup(dir: &Path, today: &str) {
    let cfg = dir.join("config.ini");
    if !cfg.exists() {
        return;
    }
    let bdir = dir.join("backup");
    let _ = std::fs::create_dir_all(&bdir);
    let dest = bdir.join(format!("config-{today}.ini"));
    if !dest.exists() {
        let _ = std::fs::copy(&cfg, &dest);
    }
    let v = backups(dir);
    if v.len() > KEEP_BACKUPS {
        for old in &v[..v.len() - KEEP_BACKUPS] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Volta para a cópia mais nova que seja diferente das configurações de agora.
/// As atuais ficam em `config.antes-de-restaurar.ini`. Devolve a data da cópia usada.
pub fn restore_previous(dir: &Path) -> Option<String> {
    let cfg = dir.join("config.ini");
    let now = std::fs::read(&cfg).unwrap_or_default();
    let pick = backups(dir).into_iter().rev().find(|p| std::fs::read(p).is_ok_and(|b| b != now && !b.is_empty()))?;
    let _ = std::fs::write(dir.join("config.antes-de-restaurar.ini"), &now);
    std::fs::copy(&pick, &cfg).ok()?;
    pick.file_stem().and_then(|s| s.to_str()).map(|s| s.trim_start_matches("config-").to_string())
}

// ---------- Tempo de desenho por parte (para achar a parte lenta) ----------

#[derive(Clone, Copy, Default)]
struct Window {
    count: u32,
    total_ms: f64,
    max_ms: f64,
}

struct Part {
    name: &'static str,
    now: Window,
    prev: Window,
}

thread_local! {
    static PARTS: std::cell::RefCell<(std::time::Instant, Vec<Part>)> = std::cell::RefCell::new((std::time::Instant::now(), Vec::new()));
}

/// Anota quanto um quadro de uma parte levou (só a thread da interface chama).
pub fn note(name: &'static str, d: std::time::Duration) {
    let ms = d.as_secs_f64() * 1000.0;
    PARTS.with(|p| {
        let mut p = p.borrow_mut();
        // Janelas de 10 minutos: o relatório olha a atual e a anterior.
        if p.0.elapsed().as_secs() >= 600 {
            p.0 = std::time::Instant::now();
            for x in &mut p.1 {
                x.prev = std::mem::take(&mut x.now);
            }
        }
        let part = match p.1.iter().position(|x| x.name == name) {
            Some(i) => &mut p.1[i],
            None => {
                p.1.push(Part { name, now: Window::default(), prev: Window::default() });
                p.1.last_mut().unwrap()
            }
        };
        part.now.count += 1;
        part.now.total_ms += ms;
        part.now.max_ms = part.now.max_ms.max(ms);
    });
}

/// (parte, quadros, média em ms, pior em ms) dos últimos 10 a 20 minutos.
pub fn timings() -> Vec<(&'static str, u32, f64, f64)> {
    PARTS.with(|p| {
        p.borrow()
            .1
            .iter()
            .map(|x| {
                let n = x.now.count + x.prev.count;
                let avg = if n > 0 { (x.now.total_ms + x.prev.total_ms) / n as f64 } else { 0.0 };
                (x.name, n, avg, x.now.max_ms.max(x.prev.max_ms))
            })
            .filter(|x| x.1 > 0)
            .collect()
    })
}

/// Lenta: mais de 8 ms em média (metade de um quadro a 60 Hz) ou um quadro acima de 100 ms.
pub fn slow(avg_ms: f64, max_ms: f64) -> bool {
    avg_ms > 8.0 || max_ms > 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_summary_and_growth() {
        let mut h = History::default();
        assert!(h.summary(12).is_none());
        for i in 0..(SAMPLES + 10) {
            h.push(if i < SAMPLES / 2 { 25.0 } else { 40.0 }, 0.2);
        }
        let s = h.summary(12).unwrap();
        assert_eq!(s.n, 12);
        assert!((s.ram_avg - 40.0).abs() < 0.01);
        assert!(h.growing().is_some());
    }

    #[test]
    fn backups_and_restore() {
        let dir = std::env::temp_dir().join(format!("vitral-health-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.ini"), "tema=vidro\n").unwrap();
        for d in 1..=9 {
            daily_backup(&dir, &format!("2026-12-{d:02}"));
        }
        assert_eq!(backups(&dir).len(), KEEP_BACKUPS);
        // Igual às atuais: nada para restaurar.
        assert!(restore_previous(&dir).is_none());
        std::fs::write(dir.join("config.ini"), "tema=preto\n").unwrap();
        assert_eq!(restore_previous(&dir).as_deref(), Some("2026-12-09"));
        assert_eq!(std::fs::read_to_string(dir.join("config.ini")).unwrap(), "tema=vidro\n");
        assert_eq!(record_start(&dir, 900), vec![900]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
