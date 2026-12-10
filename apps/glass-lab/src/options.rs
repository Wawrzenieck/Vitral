//! Opções de linha de comando do laboratório.
//!
//! `--backend dda|wgc`           captura (padrão: automático pela versão do Windows)
//! `--quality baixo|medio|alto|economia`
//! `--hud`                       painel de medições ligado
//! `--monitor N`                 monitor (0 = primeiro da lista do Windows)
//! `--quit-after S`              fecha sozinho depois de S segundos e grava o resumo no log
//! `--animate`                   cursor virtual passeando pelo dock (mede o custo da animação)
//! `--selftest`                  testa se a janela some da captura e sai (código 0 = ok)
//! `--plain`                     só o vidro, sem os ícones (mede o vidro puro)

use vitral_glass::Quality;
use vitral_glass::capture::BackendKind;

#[derive(Debug, Clone)]
pub struct Options {
    pub backend: Option<BackendKind>,
    pub quality: Quality,
    pub hud: bool,
    pub monitor: Option<usize>,
    pub quit_after: Option<f32>,
    pub animate: bool,
    pub selftest: bool,
    pub plain: bool,
}

impl Options {
    pub fn parse(mut args: impl Iterator<Item = String>) -> Self {
        let mut o = Options {
            backend: None,
            quality: Quality::Alto,
            hud: false,
            monitor: None,
            quit_after: None,
            animate: false,
            selftest: false,
            plain: false,
        };
        while let Some(a) = args.next() {
            match a.as_str() {
                "--backend" => {
                    o.backend = match args.next().as_deref() {
                        Some("dda") => Some(BackendKind::Dda),
                        Some("wgc") => Some(BackendKind::Wgc),
                        _ => None,
                    }
                }
                "--quality" => {
                    o.quality = match args.next().as_deref() {
                        Some("baixo") => Quality::Baixo,
                        Some("medio") => Quality::Medio,
                        Some("economia") => Quality::Economia,
                        _ => Quality::Alto,
                    }
                }
                "--hud" => o.hud = true,
                "--monitor" => o.monitor = args.next().and_then(|s| s.parse().ok()),
                "--quit-after" => o.quit_after = args.next().and_then(|s| s.parse().ok()),
                "--animate" => o.animate = true,
                "--selftest" => o.selftest = true,
                "--plain" => o.plain = true,
                other => log::warn!("opção desconhecida: {other}"),
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all() {
        let o = Options::parse(
            ["--backend", "wgc", "--quality", "baixo", "--hud", "--monitor", "2", "--quit-after", "1.5", "--animate"]
                .into_iter()
                .map(String::from),
        );
        assert_eq!(o.backend, Some(BackendKind::Wgc));
        assert_eq!(o.quality, Quality::Baixo);
        assert!(o.hud && o.animate && !o.selftest);
        assert_eq!(o.monitor, Some(2));
        assert_eq!(o.quit_after, Some(1.5));
    }
}
