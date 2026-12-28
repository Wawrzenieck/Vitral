//! Calendário do próprio Windows (contas de Outlook, Google etc. adicionadas ao Windows).
//! A API exige identidade de pacote: funciona no Vitral instalado pelo MSIX; fora dele o
//! Windows nega o acesso e a agenda fica só com os links ICS (sem aviso, só no log).

use vitral_productivity::ics::Occurrence;
use windows::ApplicationModel::Appointments::{AppointmentManager, AppointmentProperties, AppointmentStoreAccessType, FindAppointmentsOptions};
use windows::Foundation::{DateTime, TimeSpan};

/// Minutos UTC (desde 1970) → `DateTime` do WinRT (100 ns desde 1601).
fn to_datetime(utc_min: i64) -> DateTime {
    DateTime { universal_time: (utc_min + EPOCH_1601_MIN) * 600_000_000 }
}

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Minutos entre 1601-01-01 e 1970-01-01.
const EPOCH_1601_MIN: i64 = 134_774 * 1440;

fn utc_min(dt: DateTime) -> i64 {
    dt.universal_time.div_euclid(600_000_000) - EPOCH_1601_MIN
}

/// Eventos dos próximos `days` dias, em minutos locais. `None` quando o Windows nega o acesso.
pub fn upcoming(now_utc_min: i64, days: i64, to_local: &dyn Fn(i64) -> i64) -> Option<Vec<Occurrence>> {
    let store = match AppointmentManager::RequestStoreAsync(AppointmentStoreAccessType::AllCalendarsReadOnly).and_then(|op| vitral_media::wait(op, WAIT)) {
        Ok(s) => s,
        Err(e) => {
            log::debug!("calendário do Windows: {:#010x} {}", e.code().0, e.message());
            return None;
        }
    };
    let opts = FindAppointmentsOptions::new().ok()?;
    let _ = opts.SetMaxCount(300);
    if let Ok(props) = opts.FetchProperties() {
        for p in [
            AppointmentProperties::Subject(),
            AppointmentProperties::Location(),
            AppointmentProperties::StartTime(),
            AppointmentProperties::Duration(),
            AppointmentProperties::AllDay(),
            AppointmentProperties::Details(),
            AppointmentProperties::OnlineMeetingLink(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = props.Append(&p);
        }
    }
    let start = to_datetime(now_utc_min - 1440);
    let span = TimeSpan { duration: (days + 1) * 86_400 * 10_000_000 };
    let list = vitral_media::wait(store.FindAppointmentsAsyncWithOptions(start, span, &opts).ok()?, WAIT).ok()?;
    let mut out = Vec::new();
    for a in list {
        let (Ok(st), Ok(dur)) = (a.StartTime(), a.Duration()) else { continue };
        let all_day = a.AllDay().unwrap_or(false);
        let s = utc_min(st);
        let e = s + dur.duration / 600_000_000;
        // Eventos de dia inteiro já vêm na meia-noite local; os outros, em UTC.
        let (start, end) = if all_day { (to_local(s), to_local(s) + (e - s).max(1440)) } else { (to_local(s), to_local(e)) };
        let text = |s: windows_core::Result<windows_core::HSTRING>| s.map(|s| s.to_string_lossy()).unwrap_or_default();
        let link = [a.OnlineMeetingLink(), a.Location(), a.Details()].into_iter().find_map(|s| vitral_productivity::meet::find(&text(s)));
        out.push(Occurrence {
            link,
            start,
            end,
            all_day,
            title: a.Subject().map(|s| s.to_string_lossy()).unwrap_or_default(),
            location: a.Location().map(|s| s.to_string_lossy()).unwrap_or_default(),
        });
    }
    out.sort_by_key(|o| o.start);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datetime_roundtrip_and_epoch() {
        // 2026-12-11 12:00 UTC
        let m = vitral_productivity::time::to_min(2026, 12, 11, 12, 0);
        assert_eq!(utc_min(to_datetime(m)), m);
        // 1970-01-01 em ticks de 1601 é 116444736000000000.
        assert_eq!(to_datetime(0).universal_time, 116_444_736_000_000_000);
    }
}
