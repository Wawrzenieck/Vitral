//! Perfis de áudio (saída, volume geral e volume de cada programa) e "Restaurar".
//! Guardados em %APPDATA%\Vitral\audio_perfis.txt (uma linha por perfil).

use std::path::PathBuf;

use vitral_system::audio;

pub const SLOTS: usize = 3;

/// Um retrato do som: para onde sai, o volume geral e o de cada programa.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snap {
    pub output: Option<String>,
    /// Nome curto da saída (mostrado no botão do perfil).
    pub label: String,
    pub master: Option<(f32, bool)>,
    /// (programa, volume, mudo)
    pub apps: Vec<(String, f32, bool)>,
}

fn file() -> Option<PathBuf> {
    Some(vitral_core::paths::data_dir().join("audio_perfis.txt"))
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r', ';', '='], " ")
}

impl Snap {
    /// Como está o som agora.
    pub fn now(master: Option<(f32, bool)>) -> Self {
        let outs = audio::outputs();
        let def = outs.iter().find(|o| o.default);
        Snap {
            output: def.map(|o| o.id.clone()),
            label: def.map(|o| o.name.clone()).unwrap_or_default(),
            master,
            apps: audio::app_volumes().into_iter().map(|a| (a.key, a.volume, a.muted)).collect(),
        }
    }

    /// Volta o som a este retrato (programas que não estão abertos ficam de fora).
    pub fn apply(&self, volume: Option<&vitral_system::volume::VolumeWatcher>) {
        if let Some(id) = &self.output {
            if audio::outputs().iter().any(|o| o.id == *id && !o.default) {
                audio::set_default(id);
            }
        }
        if let (Some((level, mute)), Some(v)) = (self.master, volume) {
            v.set(level);
            v.set_mute(mute);
        }
        for (key, vol, mute) in &self.apps {
            audio::set_app(key, Some(*vol), Some(*mute));
        }
    }

    fn to_line(&self) -> String {
        let master = self.master.map(|(l, m)| format!("{l:.3}{}", if m { "m" } else { "" })).unwrap_or_default();
        let apps: Vec<String> = self.apps.iter().map(|(k, v, m)| format!("{}={v:.3}{}", clean(k), if *m { "m" } else { "" })).collect();
        format!("{}\t{}\t{}\t{}", clean(&self.label), self.output.as_deref().map(clean).unwrap_or_default(), master, apps.join(";"))
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut f = line.split('\t');
        let label = f.next()?.to_string();
        let output = f.next().filter(|s| !s.is_empty()).map(str::to_string);
        let level = |s: &str| -> Option<(f32, bool)> {
            let m = s.ends_with('m');
            Some((s.trim_end_matches('m').parse().ok()?, m))
        };
        let master = f.next().and_then(level);
        let apps = f
            .next()
            .unwrap_or("")
            .split(';')
            .filter_map(|a| {
                let (k, v) = a.rsplit_once('=')?;
                let (v, m) = level(v)?;
                Some((k.to_string(), v, m))
            })
            .collect();
        Some(Snap { output, label, master, apps })
    }
}

/// Os perfis guardados (sempre `SLOTS` posições).
pub fn load() -> Vec<Option<Snap>> {
    let text = file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    let mut v: Vec<Option<Snap>> = text.lines().take(SLOTS).map(|l| if l.trim().is_empty() { None } else { Snap::from_line(l) }).collect();
    v.resize(SLOTS, None);
    v
}

pub fn save(all: &[Option<Snap>]) {
    let Some(f) = file() else { return };
    let text: Vec<String> = all.iter().map(|s| s.as_ref().map(Snap::to_line).unwrap_or_default()).collect();
    if let Err(e) = vitral_core::safefile::write(&f, text.join("\n")) {
        log::warn!("som: não deu para guardar os perfis ({e})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_line_round_trip() {
        let s = Snap {
            output: Some("{0.0.0.00000000}.{abc}".into()),
            label: "Fones".into(),
            master: Some((0.45, false)),
            apps: vec![("c:\\spotify.exe".into(), 0.8, false), (String::new(), 0.2, true)],
        };
        assert_eq!(Snap::from_line(&s.to_line()), Some(s));
        assert_eq!(Snap::from_line("Alto\t\t\t").unwrap().master, None);
    }
}
