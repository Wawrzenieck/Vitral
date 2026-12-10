//! Formato LRC: linhas `[mm:ss.xx] texto`.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub at: Duration,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<Line>,
}

impl Lyrics {
    pub fn parse(text: &str) -> Self {
        let mut lines = Vec::new();
        for raw in text.lines() {
            let mut rest = raw.trim();
            let mut stamps = Vec::new();
            while let Some(r) = rest.strip_prefix('[') {
                let Some(end) = r.find(']') else { break };
                match parse_stamp(&r[..end]) {
                    Some(t) => stamps.push(t),
                    None => break, // [ar:...] e outras etiquetas
                }
                rest = &r[end + 1..];
            }
            let text = rest.trim().to_string();
            for at in stamps {
                lines.push(Line { at, text: text.clone() });
            }
        }
        lines.sort_by_key(|l| l.at);
        Self { lines }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Índice da linha que está sendo cantada em `pos`.
    pub fn index_at(&self, pos: Duration) -> Option<usize> {
        let i = self.lines.partition_point(|l| l.at <= pos);
        i.checked_sub(1)
    }

    /// Quando começa a próxima linha depois de `pos` (para acordar só nessa hora).
    pub fn next_change(&self, pos: Duration) -> Option<Duration> {
        let i = self.lines.partition_point(|l| l.at <= pos);
        self.lines.get(i).map(|l| l.at - pos)
    }
}

fn parse_stamp(s: &str) -> Option<Duration> {
    let (m, rest) = s.split_once(':')?;
    let m: u64 = m.trim().parse().ok()?;
    let secs: f64 = rest.trim().replace(',', ".").parse().ok()?;
    if !(0.0..60.0).contains(&secs) {
        return None;
    }
    Some(Duration::from_secs(m * 60) + Duration::from_secs_f64(secs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_finds_lines() {
        let l = Lyrics::parse("[ar:Alguém]\n[00:01.50] Primeira\n[00:04.00][01:00.00] Repete\n[00:07.25]\n");
        assert_eq!(l.lines.len(), 4);
        assert_eq!(l.index_at(Duration::from_millis(500)), None);
        assert_eq!(l.lines[l.index_at(Duration::from_secs(2)).unwrap()].text, "Primeira");
        assert_eq!(l.lines[l.index_at(Duration::from_secs(5)).unwrap()].text, "Repete");
        assert_eq!(l.lines[l.index_at(Duration::from_secs(8)).unwrap()].text, "");
        assert_eq!(l.lines[l.index_at(Duration::from_secs(70)).unwrap()].text, "Repete");
        assert_eq!(l.next_change(Duration::from_secs(2)), Some(Duration::from_secs(2)));
    }
}
