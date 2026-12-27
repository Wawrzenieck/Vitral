//! "Desfazer" das Configurações: antes de cada mudança, guarda o valor que a opção mostrava.
//! Desfazer aplica a mesma opção de novo até ela voltar àquele valor (assim cada parte do
//! Vitral se ajusta pelo mesmo caminho de sempre). Opções que abrem listas ou janelas voltam
//! direto pela chave da configuração. A lista é esquecida quando a janela fecha.

use super::App;
use crate::preferences::Action;

/// No máximo tantas mudanças guardadas.
const LIMIT: usize = 40;

pub(super) enum Undo {
    /// Aplicar a opção de novo até mostrar este valor.
    Repeat(Action, String),
    /// Devolver a chave da configuração a este valor.
    Key(Action, &'static str, Option<String>),
}

/// Ações que não dá para desfazer: abrem janelas, apagam coisas ou são botões.
fn undoable(a: Action) -> bool {
    use Action::*;
    !matches!(
        a,
        Browser
            | PhonePair
            | PhoneKey
            | Export
            | Import
            | RestoreSettings
            | Usage
            | RestartPart
            | FlowNew
            | FlowRecipes
            | DeskOrganize
            | DeskTemp
            | DeskEditGroups
            | DeskVirtual
            | TextExpanderEdit
            | ClipIgnored
            | TweakReset
            | BarReset
            | WallpaperVideo
            | DemoGenie
            | DemoOverview
            | DemoNotice
            | DemoSnow
            | DemoSearch
            | DemoControl
    )
}

/// Opções que mostram uma lista ou podem abrir uma janela: voltam pela chave.
fn key_of(a: Action) -> Option<&'static str> {
    match a {
        Action::Language => Some("idioma"),
        Action::Wallpaper => Some("papel_de_parede"),
        Action::Theme => Some("tema"),
        _ => None,
    }
}

impl App {
    fn pref_value(&self, a: Action) -> String {
        self.preferences_snapshot().values.into_iter().find(|(x, _)| *x == a).map(|(_, v)| v).unwrap_or_default()
    }

    /// Aplica a opção e guarda como desfazer, se ela mudou alguma coisa.
    pub(super) fn apply_preference_tracked(&mut self, a: Action) {
        if !undoable(a) {
            self.apply_preference(a);
            return;
        }
        let entry = match key_of(a) {
            Some(key) => {
                let before = self.settings.get(key).map(str::to_string);
                self.apply_preference(a);
                (self.settings.get(key).map(str::to_string) != before).then_some(Undo::Key(a, key, before))
            }
            None => {
                let before = self.pref_value(a);
                self.apply_preference(a);
                (self.pref_value(a) != before).then_some(Undo::Repeat(a, before))
            }
        };
        if let Some(entry) = entry {
            self.pref_undo.push(entry);
            if self.pref_undo.len() > LIMIT {
                self.pref_undo.remove(0);
            }
            self.sync_preferences();
        }
    }

    pub(super) fn undo_preference(&mut self) {
        let Some(entry) = self.pref_undo.pop() else { return };
        match entry {
            Undo::Repeat(a, before) => {
                // Cada opção tem poucos valores em roda; 24 voltas sobram.
                for _ in 0..24 {
                    self.apply_preference(a);
                    if self.pref_value(a) == before {
                        break;
                    }
                }
                log::info!("configurações: desfeito ({before})");
            }
            Undo::Key(a, key, before) => {
                let value = before.unwrap_or_else(|| match a {
                    Action::Language => "auto".into(),
                    Action::Wallpaper => "windows".into(),
                    _ => "vidro_liquido".into(),
                });
                self.settings.set(key, &value);
                self.save_settings();
                match a {
                    Action::Language => {
                        vitral_core::i18n::apply_setting(self.settings.get("idioma"));
                        crate::preferences::relabel();
                        crate::explorer::relabel();
                    }
                    Action::Wallpaper => self.sync_desktop(),
                    _ => crate::appearance::refresh_look(&self.settings),
                }
                self.redraw_everything();
                log::info!("configurações: {key} de volta para {value}");
            }
        }
        self.sync_preferences();
    }
}
