//! Sol: nascer e pôr do sol calculados no próprio PC (sem internet), a partir da cidade do
//! clima. Usado pelo modo claro/escuro "segue o sol" e pela luz noturna.

use std::time::Instant;

use vitral_core::settings::Settings;

/// Minutos do dia (hora local) do nascer e do pôr do sol. None perto dos polos (sol não
/// nasce ou não se põe).
pub fn sun_times(lat: f64, lon: f64, day_of_year: u32, utc_offset_min: f64) -> Option<(f64, f64)> {
    use std::f64::consts::PI;
    let g = 2.0 * PI / 365.0 * (day_of_year as f64 - 1.0);
    let eqtime = 229.18 * (0.000075 + 0.001868 * g.cos() - 0.032077 * g.sin() - 0.014615 * (2.0 * g).cos() - 0.040849 * (2.0 * g).sin());
    let decl = 0.006918 - 0.399912 * g.cos() + 0.070257 * g.sin() - 0.006758 * (2.0 * g).cos() + 0.000907 * (2.0 * g).sin()
        - 0.002697 * (3.0 * g).cos()
        + 0.00148 * (3.0 * g).sin();
    let la = lat.to_radians();
    let c = 90.833f64.to_radians().cos() / (la.cos() * decl.cos()) - la.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&c) {
        return None;
    }
    let ha = c.acos().to_degrees();
    let rise = 720.0 - 4.0 * (lon + ha) - eqtime + utc_offset_min;
    let set = 720.0 - 4.0 * (lon - ha) - eqtime + utc_offset_min;
    Some((rise.rem_euclid(1440.0), set.rem_euclid(1440.0)))
}

/// (dia do ano, minuto do dia local, diferença local − UTC em minutos).
fn now_local() -> (u32, f64, f64) {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    use windows::Win32::System::Time::SystemTimeToFileTime;
    unsafe {
        let (l, u) = (GetLocalTime(), GetSystemTime());
        let ft = |s: &SYSTEMTIME| {
            let mut f = FILETIME::default();
            let _ = SystemTimeToFileTime(s, &mut f);
            ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) as i64
        };
        let offset = ((ft(&l) - ft(&u)) as f64 / 600_000_000.0).round();
        // Dia do ano a partir do mês e do dia.
        const DAYS: [u32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        let y = l.wYear as u32;
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let m = (l.wMonth.clamp(1, 12) - 1) as usize;
        let doy = DAYS[m] + l.wDay as u32 + u32::from(leap && m >= 2);
        (doy, l.wHour as f64 * 60.0 + l.wMinute as f64 + l.wSecond as f64 / 60.0, offset)
    }
}

/// Nascer e pôr do sol de hoje para a cidade do clima (ou 6h e 18h sem cidade).
pub fn today(settings: &Settings) -> (f64, f64) {
    let (doy, _, off) = now_local();
    let coord = |k: &str| settings.get(k).and_then(|v| v.parse::<f64>().ok());
    match (coord("clima_lat"), coord("clima_lon")) {
        (Some(lat), Some(lon)) => sun_times(lat, lon, doy, off).unwrap_or((360.0, 1080.0)),
        _ => (360.0, 1080.0),
    }
}

/// É dia agora (entre o nascer e o pôr do sol)?
pub fn is_day(settings: &Settings) -> bool {
    let (rise, set) = today(settings);
    let (_, now, _) = now_local();
    now >= rise && now < set
}

/// Quanto de luz noturna agora (0 a 1) no modo "do pôr ao nascer do sol": entra aos poucos
/// em 40 minutos em volta do pôr do sol e sai do mesmo jeito em volta do nascer.
pub fn night_amount(rise: f64, set: f64, now: f64) -> f32 {
    const HALF: f64 = 20.0;
    let ramp = |x: f64| (x / (2.0 * HALF)).clamp(0.0, 1.0);
    if now >= set - HALF {
        ramp(now - (set - HALF)) as f32
    } else if now < rise + HALF {
        1.0 - ramp(now - (rise - HALF)) as f32
    } else {
        0.0
    }
}

/// Temperatura mais quente de cada força (Suave, Média, Forte).
pub fn warmest(settings: &Settings) -> f32 {
    match settings.get("luz_noturna_forca") {
        Some("suave") => 4600.0,
        Some("forte") => 3300.0,
        _ => 3900.0,
    }
}

/// Luz noturna: decide a força e aplica aos poucos.
pub struct NightLight {
    /// Força aplicada agora na tela.
    pub current: f32,
    /// Para onde está indo (o temporizador rápido anda até lá).
    pub target: f32,
    /// Última vez que a rampa foi reaplicada (o Windows às vezes a desfaz sozinho).
    last_apply: Option<Instant>,
}

impl NightLight {
    pub fn new() -> Self {
        Self { current: 0.0, target: 0.0, last_apply: None }
    }

    /// Força desejada agora segundo as configurações.
    pub fn wanted(settings: &Settings) -> f32 {
        match settings.get("luz_noturna") {
            Some("sempre") => 1.0,
            Some("sol") => {
                let (rise, set) = today(settings);
                let (_, now, _) = now_local();
                night_amount(rise, set, now)
            }
            _ => 0.0,
        }
    }

    /// Chamado a cada 2 s: devolve verdadeiro se precisa do temporizador rápido (transição).
    pub fn tick(&mut self, settings: &Settings) -> bool {
        let want = Self::wanted(settings);
        let stale = self.last_apply.is_none_or(|t| t.elapsed().as_secs() >= 60);
        if (want - self.target).abs() > 0.004 {
            self.target = want;
        }
        if (self.target - self.current).abs() > 0.004 {
            // Mudança pequena (o pôr do sol andando): aplica direto. Grande (ligou/desligou): anima.
            if (self.target - self.current).abs() <= 0.06 {
                self.set(self.target, settings);
                return false;
            }
            return true;
        }
        if stale && self.current > 0.0 {
            self.set(self.current, settings);
        }
        false
    }

    /// Um passo da transição (temporizador rápido). Devolve verdadeiro enquanto falta andar.
    pub fn step(&mut self, settings: &Settings) -> bool {
        let d = self.target - self.current;
        let next = if d.abs() <= 0.05 { self.target } else { self.current + 0.05 * d.signum() };
        self.set(next, settings);
        (self.target - self.current).abs() > 0.004
    }

    fn set(&mut self, s: f32, settings: &Settings) {
        self.current = s;
        self.last_apply = Some(Instant::now());
        if s <= 0.0 {
            vitral_shell::gamma::reset();
        } else {
            vitral_shell::gamma::apply(s, warmest(settings));
        }
    }

    /// Monitor ligado/desligado ou volta da suspensão: aplica de novo.
    pub fn reapply(&mut self, settings: &Settings) {
        if self.current > 0.0 {
            self.set(self.current, settings);
        }
    }

    /// Volta às cores normais (ao fechar o Vitral).
    pub fn off(&mut self) {
        if self.current > 0.0 || vitral_shell::gamma::flag_file().exists() {
            vitral_shell::gamma::reset();
        }
        self.current = 0.0;
        self.target = 0.0;
    }
}

/// Liga ou desliga o modo claro dos apps e do próprio Windows (opção "também no Windows").
pub fn set_windows_light(light: bool) {
    use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RegCloseKey, RegOpenKeyExW, RegSetValueExW};
    use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
    use windows_core::w;
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), None, KEY_SET_VALUE, &mut key).is_err() {
            return;
        }
        let v = u32::from(light).to_le_bytes();
        let _ = RegSetValueExW(key, w!("AppsUseLightTheme"), None, REG_DWORD, Some(&v));
        let _ = RegSetValueExW(key, w!("SystemUsesLightTheme"), None, REG_DWORD, Some(&v));
        let _ = RegCloseKey(key);
        let mut out = 0usize;
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            300,
            Some(&mut out),
        );
    }
    log::info!("tema do Windows: {}", if light { "claro" } else { "escuro" });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn murici_sun_times_are_reasonable() {
        // Murici (AL), 15 de dezembro, UTC−3: o sol nasce por volta das 5h e se põe por volta das 17h40.
        let (rise, set) = sun_times(-9.307, -35.943, 349, -180.0).unwrap();
        assert!((270.0..330.0).contains(&rise), "nascer {rise}");
        assert!((1030.0..1090.0).contains(&set), "pôr {set}");
    }

    #[test]
    fn polar_night_has_no_sunrise() {
        assert!(sun_times(80.0, 0.0, 355, 0.0).is_none());
    }

    #[test]
    fn night_ramps_around_sunset_and_sunrise() {
        let (rise, set) = (300.0, 1060.0);
        assert_eq!(night_amount(rise, set, 720.0), 0.0);
        assert_eq!(night_amount(rise, set, 1100.0), 1.0);
        assert_eq!(night_amount(rise, set, 100.0), 1.0);
        let mid = night_amount(rise, set, 1060.0);
        assert!((0.4..0.6).contains(&mid), "{mid}");
        let dawn = night_amount(rise, set, 300.0);
        assert!((0.4..0.6).contains(&dawn), "{dawn}");
    }
}
