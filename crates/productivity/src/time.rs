//! Datas simples em "minutos locais desde 1970" (sem fuso: quem chama converte).

/// Dias desde 1970-01-01 (calendário gregoriano).
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// (ano, mês, dia) de um número de dias desde 1970-01-01.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

/// Dia da semana (0 = domingo).
pub fn weekday(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Minutos desde 1970 de uma data e hora.
pub fn to_min(y: i32, m: u32, d: u32, hh: u32, mi: u32) -> i64 {
    days_from_civil(y, m, d) * 1440 + hh as i64 * 60 + mi as i64
}

/// (ano, mês, dia, hora, minuto).
pub fn from_min(t: i64) -> (i32, u32, u32, u32, u32) {
    let (y, m, d) = civil_from_days(t.div_euclid(1440));
    let r = t.rem_euclid(1440);
    (y, m, d, (r / 60) as u32, (r % 60) as u32)
}

pub const DIAS: [&str; 7] = ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."];

/// "15:30", "amanhã 9:00", "sex. 14:00" ou "12/01 9:00", conforme a distância de `now`.
pub fn describe(t: i64, now: i64) -> String {
    let (_, m, d, hh, mi) = from_min(t);
    let day = t.div_euclid(1440);
    let today = now.div_euclid(1440);
    let hm = format!("{hh}:{mi:02}");
    match day - today {
        0 => hm,
        1 => format!("amanhã {hm}"),
        -1 => format!("ontem {hm}"),
        2..=6 => format!("{} {hm}", DIAS[weekday(day) as usize]),
        _ => format!("{d:02}/{m:02} {hm}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(days_from_civil(2026, 12, 10)), 4);
        for z in [-1000i64, 0, 365, 19000, 20432, 80000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        let t = to_min(2026, 12, 10, 13, 45);
        assert_eq!(from_min(t), (2026, 12, 10, 13, 45));
        assert_eq!(describe(t + 1440, t), "amanhã 13:45");
        assert_eq!(describe(t, t), "13:45");
    }
}
