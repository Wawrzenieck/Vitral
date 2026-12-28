//! Agenda por link ICS (Google Agenda, Outlook, iCloud): leitura e repetições.
//!
//! Cobre o que essas agendas exportam no dia a dia: eventos de dia inteiro e com hora,
//! repetições diárias/semanais/mensais/anuais (INTERVAL, COUNT, UNTIL, BYDAY, BYMONTHDAY,
//! BYMONTH), exceções (EXDATE) e ocorrências alteradas (RECURRENCE-ID).
//! Horários com fuso nomeado (TZID) são tratados como hora local deste PC.

use crate::time::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stamp {
    /// Dia inteiro (dias desde 1970).
    Date(i64),
    /// Hora local (minutos desde 1970).
    Local(i64),
    /// Hora UTC (minutos desde 1970).
    Utc(i64),
}

impl Stamp {
    fn local(self, to_local: &dyn Fn(i64) -> i64) -> i64 {
        match self {
            Stamp::Date(d) => d * 1440,
            Stamp::Local(m) => m,
            Stamp::Utc(m) => to_local(m),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, PartialEq)]
struct Rule {
    freq: Freq,
    interval: i64,
    count: Option<u32>,
    until: Option<Stamp>,
    /// (ordem no mês, ex. 2 = segunda; 0 = todas; dia da semana 0 = domingo)
    byday: Vec<(i32, u32)>,
    bymonthday: Vec<i32>,
    bymonth: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
struct Item {
    uid: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    duration: Option<i64>,
    title: String,
    location: String,
    /// Endereço da chamada de vídeo, se houver.
    link: Option<String>,
    rule: Option<Rule>,
    exdates: Vec<Stamp>,
    recurrence_id: Option<Stamp>,
    cancelled: bool,
}

/// Uma ocorrência na hora local.
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: String,
    pub location: String,
    /// Endereço da chamada de vídeo, se houver.
    pub link: Option<String>,
}

#[derive(Default, Clone)]
pub struct Calendar {
    items: Vec<Item>,
}

impl Calendar {
    pub fn parse(text: &str) -> Self {
        // Linhas dobradas: continuação começa com espaço ou tab.
        let mut lines: Vec<String> = Vec::new();
        for raw in text.split('\n') {
            let l = raw.strip_suffix('\r').unwrap_or(raw);
            if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
                lines.last_mut().unwrap().push_str(&l[1..]);
            } else {
                lines.push(l.to_string());
            }
        }
        let mut items = Vec::new();
        let mut cur: Option<Item> = None;
        let mut depth = 0; // dentro de VALARM etc.
        for l in &lines {
            let Some((head, value)) = split_line(l) else { continue };
            let mut parts = head.split(';');
            let name = parts.next().unwrap_or("").to_ascii_uppercase();
            let params: Vec<&str> = parts.collect();
            let is_date = params.iter().any(|p| p.eq_ignore_ascii_case("VALUE=DATE"));
            match name.as_str() {
                "BEGIN" if value.eq_ignore_ascii_case("VEVENT") => {
                    cur = Some(Item::default());
                    depth = 0;
                }
                "BEGIN" if cur.is_some() => depth += 1,
                "END" if cur.is_some() && depth > 0 => depth -= 1,
                "END" if value.eq_ignore_ascii_case("VEVENT") => {
                    if let Some(it) = cur.take() {
                        if it.start.is_some() {
                            items.push(it);
                        }
                    }
                }
                _ => {
                    let Some(it) = cur.as_mut() else { continue };
                    if depth > 0 {
                        continue;
                    }
                    match name.as_str() {
                        "UID" => it.uid = value.to_string(),
                        "SUMMARY" => it.title = unescape(value),
                        "LOCATION" => {
                            it.location = unescape(value);
                            it.link = crate::meet::find(&it.location).or(it.link.take());
                        }
                        // A descrição não fica guardada (pode ser enorme): só o endereço.
                        "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" | "CONFERENCE" | "URL" | "DESCRIPTION" | "X-ALT-DESC" if it.link.is_none() => {
                            it.link = crate::meet::find(&unescape(value));
                        }
                        "DTSTART" => it.start = parse_stamp(value, is_date),
                        "DTEND" => it.end = parse_stamp(value, is_date),
                        "DURATION" => it.duration = parse_duration(value),
                        "RRULE" => it.rule = parse_rule(value),
                        "EXDATE" => it.exdates.extend(value.split(',').filter_map(|v| parse_stamp(v, is_date))),
                        "RECURRENCE-ID" => it.recurrence_id = parse_stamp(value, is_date),
                        "STATUS" => it.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
                        _ => {}
                    }
                }
            }
        }
        Self { items }
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Esquece eventos que já passaram e não se repetem (menos memória). `before` em minutos locais.
    pub fn prune(&mut self, before: i64) {
        self.items.retain(|it| {
            let start = match it.start {
                Some(Stamp::Date(d)) => d * 1440,
                Some(Stamp::Local(m)) | Some(Stamp::Utc(m)) => m,
                None => return false,
            };
            match &it.rule {
                None => start >= before - 2 * 1440,
                Some(r) => !matches!(r.until, Some(Stamp::Date(d)) if d * 1440 < before - 1440)
                    && !matches!(r.until, Some(Stamp::Local(m) | Stamp::Utc(m)) if m < before - 1440),
            }
        });
        self.items.shrink_to_fit();
    }

    pub fn merge(&mut self, other: Calendar) {
        self.items.extend(other.items);
    }

    /// Ocorrências que cruzam [from, to) (minutos locais), em ordem de início.
    pub fn between(&self, from: i64, to: i64, to_local: &dyn Fn(i64) -> i64) -> Vec<Occurrence> {
        // Ocorrências alteradas substituem a original (mesmo UID, mesmo horário).
        let mut moved: Vec<(&str, i64)> = Vec::new();
        for it in &self.items {
            if let Some(r) = it.recurrence_id {
                moved.push((&it.uid, r.local(to_local)));
            }
        }
        let mut out = Vec::new();
        for it in &self.items {
            if it.cancelled && it.recurrence_id.is_none() {
                continue;
            }
            let Some(st) = it.start else { continue };
            let all_day = matches!(st, Stamp::Date(_));
            let start = st.local(to_local);
            let dur = match (it.end, it.duration) {
                (Some(e), _) => (e.local(to_local) - start).max(0),
                (None, Some(d)) => d.max(0),
                (None, None) => if all_day { 1440 } else { 0 },
            };
            let mut push = |s: i64| {
                let e = s + dur;
                let hits = if dur == 0 { s >= from && s < to } else { s < to && e > from };
                if hits {
                    out.push(Occurrence { start: s, end: e, all_day, title: it.title.clone(), location: it.location.clone(), link: it.link.clone() });
                }
            };
            if it.cancelled {
                continue; // ocorrência cancelada: só serve para tirar a original
            }
            let Some(rule) = &it.rule else {
                push(start);
                continue;
            };
            let ex: Vec<i64> = it.exdates.iter().map(|e| e.local(to_local)).collect();
            let until = rule.until.map(|u| match u {
                Stamp::Date(d) => d * 1440 + 1439,
                other => other.local(to_local),
            });
            let tod = start.rem_euclid(1440);
            let mut n = 0u32;
            for day in occurrence_days(rule, start.div_euclid(1440)) {
                let s = day * 1440 + tod;
                if s > to || until.is_some_and(|u| s > u) {
                    break;
                }
                n += 1;
                if rule.count.is_some_and(|c| n > c) {
                    break;
                }
                if ex.contains(&s) || moved.iter().any(|(u, m)| *u == it.uid && *m == s) {
                    continue;
                }
                push(s);
            }
        }
        out.sort_by_key(|o| (o.start, !o.all_day));
        out
    }
}

/// Dias candidatos (em ordem) a partir do primeiro dia do evento.
fn occurrence_days(rule: &Rule, start: i64) -> impl Iterator<Item = i64> + '_ {
    let (sy, sm, sd) = civil_from_days(start);
    let mut k: i64 = 0;
    let mut buf: Vec<i64> = Vec::new();
    let mut pos = 0usize;
    let mut steps = 0u32;
    std::iter::from_fn(move || loop {
        if pos < buf.len() {
            pos += 1;
            return Some(buf[pos - 1]);
        }
        steps += 1;
        if steps > 20_000 {
            return None;
        }
        buf.clear();
        pos = 0;
        let step = k * rule.interval;
        k += 1;
        match rule.freq {
            Freq::Daily => {
                let d = start + step;
                if rule.byday.is_empty() || rule.byday.iter().any(|(_, w)| *w == weekday(d)) {
                    buf.push(d);
                }
            }
            Freq::Weekly => {
                let week0 = start - ((weekday(start) + 6) % 7) as i64; // segunda-feira
                let wk = week0 + step * 7;
                let mut wds: Vec<u32> = if rule.byday.is_empty() { vec![weekday(start)] } else { rule.byday.iter().map(|(_, w)| *w).collect() };
                wds.sort_by_key(|w| (w + 6) % 7);
                wds.dedup();
                for w in wds {
                    buf.push(wk + ((w + 6) % 7) as i64);
                }
            }
            Freq::Monthly => {
                let t = sy as i64 * 12 + (sm as i64 - 1) + step;
                let (y, m) = (t.div_euclid(12) as i32, (t.rem_euclid(12) + 1) as u32);
                month_days(rule, y, m, sd, &mut buf);
            }
            Freq::Yearly => {
                let y = sy + step as i32;
                let months = if rule.bymonth.is_empty() { vec![sm] } else { rule.bymonth.clone() };
                for m in months {
                    month_days(rule, y, m, sd, &mut buf);
                }
            }
        }
        buf.retain(|d| *d >= start);
        buf.sort();
        buf.dedup();
    })
}

fn month_days(rule: &Rule, y: i32, m: u32, default_day: u32, out: &mut Vec<i64>) {
    let n = days_in_month(y, m) as i32;
    let first = days_from_civil(y, m, 1);
    if !rule.bymonthday.is_empty() {
        for &md in &rule.bymonthday {
            let d = if md < 0 { n + md + 1 } else { md };
            if (1..=n).contains(&d) {
                out.push(first + d as i64 - 1);
            }
        }
    } else if !rule.byday.is_empty() && rule.freq != Freq::Daily {
        for &(ord, wd) in &rule.byday {
            let all: Vec<i64> = (0..n as i64).map(|i| first + i).filter(|d| weekday(*d) == wd).collect();
            match ord {
                0 => out.extend(all),
                o if o > 0 => out.extend(all.get(o as usize - 1)),
                o => out.extend(all.len().checked_sub((-o) as usize).and_then(|i| all.get(i))),
            }
        }
    } else if default_day as i32 <= n {
        out.push(first + default_day as i64 - 1);
    }
}

fn split_line(l: &str) -> Option<(&str, &str)> {
    // O ':' que separa o nome do valor fica fora de aspas.
    let mut quoted = false;
    for (i, c) in l.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return Some((&l[..i], &l[i + 1..])),
            _ => {}
        }
    }
    None
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_stamp(v: &str, is_date: bool) -> Option<Stamp> {
    let v = v.trim();
    let num = |a: usize, b: usize| v.get(a..b)?.parse::<u32>().ok();
    let (y, m, d) = (num(0, 4)? as i32, num(4, 6)?, num(6, 8)?);
    if !(1..=12).contains(&m) || d == 0 || d > 31 {
        return None;
    }
    if is_date || v.len() == 8 {
        return Some(Stamp::Date(days_from_civil(y, m, d)));
    }
    if v.as_bytes().get(8) != Some(&b'T') {
        return None;
    }
    let (hh, mi) = (num(9, 11)?, num(11, 13)?);
    let t = to_min(y, m, d, hh, mi);
    Some(if v.ends_with('Z') { Stamp::Utc(t) } else { Stamp::Local(t) })
}

/// Duração em minutos (P1D, PT1H30M, P2W…).
fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim();
    let (neg, v) = match v.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let mut total = 0i64;
    let mut num = String::new();
    let mut time = false;
    for c in v.chars() {
        match c {
            'T' => time = true,
            '0'..='9' => num.push(c),
            u => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match (u, time) {
                    ('W', _) => n * 7 * 1440,
                    ('D', _) => n * 1440,
                    ('H', true) => n * 60,
                    ('M', true) => n,
                    ('S', true) => n / 60,
                    _ => return None,
                };
            }
        }
    }
    Some(if neg { -total } else { total })
}

fn parse_rule(v: &str) -> Option<Rule> {
    let mut r = Rule { freq: Freq::Daily, interval: 1, count: None, until: None, byday: Vec::new(), bymonthday: Vec::new(), bymonth: Vec::new() };
    let mut freq = None;
    for part in v.split(';') {
        let Some((k, val)) = part.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => {
                freq = match val.to_ascii_uppercase().as_str() {
                    "DAILY" => Some(Freq::Daily),
                    "WEEKLY" => Some(Freq::Weekly),
                    "MONTHLY" => Some(Freq::Monthly),
                    "YEARLY" => Some(Freq::Yearly),
                    _ => None, // HOURLY etc.: não suportado, mostra só a primeira
                }
            }
            "INTERVAL" => r.interval = val.parse::<i64>().ok()?.max(1),
            "COUNT" => r.count = val.parse().ok(),
            "UNTIL" => r.until = parse_stamp(val, false),
            "BYDAY" => {
                for d in val.split(',') {
                    let d = d.trim();
                    if d.len() < 2 {
                        continue;
                    }
                    let (ord, name) = d.split_at(d.len() - 2);
                    let wd = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|n| n.eq_ignore_ascii_case(name));
                    if let Some(wd) = wd {
                        r.byday.push((ord.parse().unwrap_or(0), wd as u32));
                    }
                }
            }
            "BYMONTHDAY" => r.bymonthday = val.split(',').filter_map(|x| x.trim().parse().ok()).collect(),
            "BYMONTH" => r.bymonth = val.split(',').filter_map(|x| x.trim().parse().ok()).filter(|m| (1..=12).contains(m)).collect(),
            _ => {}
        }
    }
    r.freq = freq?;
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meeting_link_survives_folded_lines() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Time\r\nDTSTART:20261228T150000\r\nDTEND:20261228T160000\r\nDESCRIPTION:Pauta\\nEntrar: https://meet.goo\r\n gle.com/abc-defg-hij\\nAté\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let day = to_min(2026, 12, 28, 0, 0);
        let v = Calendar::parse(ics).between(day, day + 1440, &|m| m);
        assert_eq!(v[0].link.as_deref(), Some("https://meet.google.com/abc-defg-hij"));
    }

    const OFF: i64 = -180; // São Paulo (UTC-3)

    fn cal(body: &str) -> Calendar {
        Calendar::parse(&format!("BEGIN:VCALENDAR\r\n{body}\r\nEND:VCALENDAR\r\n"))
    }

    fn day(y: i32, m: u32, d: u32) -> i64 {
        days_from_civil(y, m, d) * 1440
    }

    #[test]
    fn single_and_utc() {
        let c = cal("BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261210T150000Z\r\nDTEND:20261210T160000Z\r\nSUMMARY:Reuni\r\n ão\\, sala 2\r\nEND:VEVENT");
        let o = c.between(day(2026, 12, 10), day(2026, 12, 11), &|m| m + OFF);
        assert_eq!(o.len(), 1);
        assert_eq!(o[0].title, "Reunião, sala 2");
        assert_eq!(from_min(o[0].start), (2026, 12, 10, 12, 0));
        assert_eq!(o[0].end - o[0].start, 60);
    }

    #[test]
    fn all_day_and_alarm_ignored() {
        let c = cal("BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261225\r\nDTEND;VALUE=DATE:20261226\r\nSUMMARY:Natal\r\nBEGIN:VALARM\r\nSUMMARY:alarme\r\nEND:VALARM\r\nEND:VEVENT");
        let o = c.between(day(2026, 12, 25), day(2026, 12, 26), &|m| m);
        assert_eq!(o.len(), 1);
        assert!(o[0].all_day);
        assert_eq!(o[0].title, "Natal");
        assert!(c.between(day(2026, 12, 26), day(2026, 12, 27), &|m| m).is_empty());
    }

    #[test]
    fn weekly_byday_with_exdate_and_override() {
        let c = cal(
            "BEGIN:VEVENT\r\nUID:w\r\nDTSTART;TZID=America/Sao_Paulo:20261201T090000\r\nDURATION:PT30M\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261231T235959Z\r\nEXDATE;TZID=America/Sao_Paulo:20261208T090000\r\nSUMMARY:Daily\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:w\r\nRECURRENCE-ID;TZID=America/Sao_Paulo:20261210T090000\r\nDTSTART;TZID=America/Sao_Paulo:20261210T110000\r\nDTEND;TZID=America/Sao_Paulo:20261210T113000\r\nSUMMARY:Daily (mudou)\r\nEND:VEVENT",
        );
        let o = c.between(day(2026, 12, 1), day(2026, 12, 12), &|m| m);
        let got: Vec<(u32, u32, &str)> = o.iter().map(|x| { let (_, _, d, h, _) = from_min(x.start); (d, h, x.title.as_str()) }).collect();
        // 1 (ter), 3 (qui), 8 (ter, excluído), 10 (qui, movido para 11h)
        assert_eq!(got, vec![(1, 9, "Daily"), (3, 9, "Daily"), (10, 11, "Daily (mudou)")]);
    }

    #[test]
    fn monthly_and_yearly() {
        let c = cal("BEGIN:VEVENT\r\nUID:m\r\nDTSTART;VALUE=DATE:20260131\r\nRRULE:FREQ=MONTHLY;COUNT=4\r\nSUMMARY:Fim do mês\r\nEND:VEVENT");
        let o = c.between(day(2026, 1, 1), day(2027, 1, 1), &|m| m);
        // Fevereiro não tem dia 31: COUNT conta só as que existem.
        let ds: Vec<(u32, u32)> = o.iter().map(|x| { let (_, m, d, _, _) = from_min(x.start); (m, d) }).collect();
        assert_eq!(ds, vec![(1, 31), (3, 31), (5, 31), (7, 31)]);
        let c = cal("BEGIN:VEVENT\r\nUID:n\r\nDTSTART:20260105T100000\r\nRRULE:FREQ=MONTHLY;BYDAY=-1FR\r\nSUMMARY:Última sexta\r\nEND:VEVENT");
        let o = c.between(day(2026, 12, 1), day(2027, 1, 1), &|m| m);
        assert_eq!(o.len(), 1);
        assert_eq!(from_min(o[0].start), (2026, 12, 25, 10, 0));
        let c = cal("BEGIN:VEVENT\r\nUID:y\r\nDTSTART;VALUE=DATE:19900310\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Aniversário\r\nEND:VEVENT");
        let o = c.between(day(2027, 3, 1), day(2027, 4, 1), &|m| m);
        assert_eq!(o.len(), 1);
        assert_eq!(from_min(o[0].start).2, 10);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT1H30M"), Some(90));
        assert_eq!(parse_duration("P1D"), Some(1440));
        assert_eq!(parse_duration("P1W"), Some(10080));
    }
}
