//! Opções de linha de comando.
//!
//! `--quality baixo|medio|alto|economia`, `--backend dda|wgc`, `--monitor N`,
//! `--quit-after SEGUNDOS` (medições). Para agentes de IA:
//! `vitral.exe --agente "Claude Code" trabalhando|pronto|erro ["texto"]`.

use vitral_glass::Quality;
use vitral_glass::capture::BackendKind;

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub backend: Option<BackendKind>,
    pub quality: Quality,
    /// `--quality` foi passado (senão vale o que está salvo nas configurações).
    pub quality_set: bool,
    pub monitor: Option<usize>,
    pub quit_after: Option<f32>,
    /// Começa aparecendo nos prints (vidro estático). Útil para fotos de tela.
    pub prints: bool,
    /// Força um estado para demonstração: `aberta`, `volume`, `agente`, `fone`.
    pub demo: Option<String>,
    /// Idioma só desta vez (`--idioma ja`), sem mudar a configuração. Útil para fotos de tela.
    pub idioma: Option<String>,
    /// (nome, estado, texto) quando chamado como aviso de agente.
    pub agent: Option<(String, String, String)>,
    pub agent_project: Option<String>,
    pub agent_session: Option<String>,
    /// Quantas vezes a ilha já se reiniciou sozinha nesta sessão (`--reinicio N`).
    pub restart: u32,
    /// Aberto pelo Windows ao entrar na conta (`--inicio`).
    pub at_login: bool,
    /// Arquivos para a roda de conversão (`--converter "arquivo"`, chamado pelo botão direito do Explorer).
    pub convert: Vec<std::path::PathBuf>,
    /// Programa para pôr nos apps do Vitral (`--adicionar-app "arquivo"`) e se também vai para o
    /// dock (`--fixar-dock "arquivo"`). Chamado pelo botão direito do Explorer.
    pub add_app: Option<(std::path::PathBuf, bool)>,
    /// Visualizador de fotos (`--ver "foto" ["outra"]`; sem foto, abre vazio).
    pub viewer: bool,
    pub view: Vec<std::path::PathBuf>,
}

impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Self {
        let args: Vec<String> = args.collect();
        let mut o = Options { quality: Quality::Alto, ..Default::default() };
        let mut i = 0;
        let next = |i: &mut usize| -> Option<String> {
            *i += 1;
            args.get(*i).cloned()
        };
        while i < args.len() {
            match args[i].as_str() {
                "--backend" => {
                    o.backend = match next(&mut i).as_deref() {
                        Some("dda") => Some(BackendKind::Dda),
                        Some("wgc") => Some(BackendKind::Wgc),
                        _ => None,
                    }
                }
                "--quality" => {
                    o.quality_set = true;
                    o.quality = match next(&mut i).as_deref() {
                        Some("baixo") => Quality::Baixo,
                        Some("medio") => Quality::Medio,
                        Some("economia") => Quality::Economia,
                        _ => Quality::Alto,
                    }
                }
                "--monitor" => o.monitor = next(&mut i).and_then(|s| s.parse().ok()),
                "--quit-after" => o.quit_after = next(&mut i).and_then(|s| s.parse().ok()),
                "--prints" => o.prints = true,
                "--demo" => o.demo = next(&mut i),
                "--idioma" => o.idioma = next(&mut i),
                "--inicio" => o.at_login = true,
                "--converter" => {
                    while let Some(f) = args.get(i + 1).filter(|s| !s.starts_with("--")) {
                        o.convert.push(f.into());
                        i += 1;
                    }
                }
                "--ver" => {
                    o.viewer = true;
                    while let Some(f) = args.get(i + 1).filter(|s| !s.starts_with("--")) {
                        o.view.push(f.into());
                        i += 1;
                    }
                }
                "--adicionar-app" => o.add_app = next(&mut i).map(|f| (f.into(), false)),
                "--fixar-dock" => o.add_app = next(&mut i).map(|f| (f.into(), true)),
                "--reinicio" => o.restart = next(&mut i).and_then(|s| s.parse().ok()).unwrap_or(1),
                "--projeto" => o.agent_project = next(&mut i),
                "--sessao" => o.agent_session = next(&mut i),
                "--agente" => {
                    let name = next(&mut i).unwrap_or_else(|| "Agente".into());
                    let state = next(&mut i).unwrap_or_else(|| "pronto".into());
                    let text = args.get(i + 1).filter(|s| !s.starts_with("--")).cloned();
                    if text.is_some() {
                        i += 1;
                    }
                    o.agent = Some((name, state, text.unwrap_or_default()));
                }
                other => log::warn!("opção desconhecida: {other}"),
            }
            i += 1;
        }
        o
    }
}

/// Demonstração com hora para fechar: pode abrir ao lado do Vitral de verdade, então não mexe
/// em nada do Windows (espaço reservado, barra de tarefas).
static SIDE_DEMO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_side_demo() {
    SIDE_DEMO.store(true, std::sync::atomic::Ordering::Relaxed);
}

pub fn side_demo() -> bool {
    SIDE_DEMO.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Options {
        Options::parse(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn agent_with_and_without_text() {
        let o = p(&["--agente", "Claude Code", "pronto", "Terminou a tarefa"]);
        assert_eq!(o.agent, Some(("Claude Code".into(), "pronto".into(), "Terminou a tarefa".into())));
        let o = p(&["--agente", "Claude Code", "trabalhando"]);
        assert_eq!(o.agent, Some(("Claude Code".into(), "trabalhando".into(), String::new())));
    }

    #[test]
    fn quality_default_alto() {
        assert_eq!(p(&[]).quality, Quality::Alto);
        assert_eq!(p(&["--quality", "baixo"]).quality, Quality::Baixo);
    }
}
