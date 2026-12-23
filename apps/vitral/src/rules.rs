//! Regras de janela: "sempre abrir este app neste lugar".
//!
//! O usuário arruma a janela do jeito que gosta e marca no menu da barra (Janelas → Sempre
//! abrir … neste lugar). Quando aquele app abrir uma janela nova, ela vai para o mesmo lugar
//! (ou maximizada no mesmo monitor). Fica num arquivo de texto simples na pasta do Vitral.

use std::collections::HashSet;
use std::path::PathBuf;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MonitorFromRect, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{apps, sys};

pub struct Rule {
    /// ID do app (apps da loja) ou nome do executável, em minúsculas.
    pub key: String,
    pub name: String,
    /// Retângulo visível (sem a borda invisível), em pixels da tela.
    pub rect: RECT,
    pub maximized: bool,
}

pub struct Rules {
    pub list: Vec<Rule>,
    path: PathBuf,
    /// Janelas já arrumadas (não mexer de novo se ela só sumir e voltar).
    done: HashSet<isize>,
}

/// Como reconhecer o app da janela: (chave, nome para mostrar).
pub fn app_key(h: HWND) -> Option<(String, String)> {
    let w = apps::describe(h);
    let name = apps::AppRef::from_window(&w).name;
    let key = match (&w.aumid, &w.exe) {
        (Some(id), _) => id.to_lowercase(),
        (None, Some(exe)) => std::path::Path::new(exe).file_name()?.to_string_lossy().to_lowercase(),
        _ => return None,
    };
    Some((key, if name.is_empty() { w.title } else { name }))
}

impl Rules {
    pub fn load() -> Self {
        let path = vitral_core::paths::data_dir().join("regras_janelas.txt");
        let list = std::fs::read_to_string(&path).map(|t| t.lines().filter_map(parse).collect()).unwrap_or_default();
        Self { list, path, done: HashSet::new() }
    }

    fn save(&self) {
        let text: String = self
            .list
            .iter()
            .map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", r.key, r.rect.left, r.rect.top, r.rect.right, r.rect.bottom, r.maximized as u8, r.name))
            .collect();
        if let Err(e) = vitral_core::safefile::write(&self.path, text) {
            log::warn!("regras de janela: não deu para salvar ({e})");
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.list.iter().any(|r| r.key == key)
    }

    /// Liga ou desliga a regra do app desta janela. Devolve (nome do app, ligou?).
    pub fn toggle(&mut self, h: HWND) -> Option<(String, bool)> {
        let (key, name) = app_key(h)?;
        if self.has(&key) {
            self.list.retain(|r| r.key != key);
            self.save();
            log::info!("regra de janela apagada: {name}");
            return Some((name, false));
        }
        let maximized = unsafe { IsZoomed(h).as_bool() };
        let rect = if maximized {
            let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
            sys::monitor_info(mon).rcWork
        } else {
            let mut r = RECT::default();
            unsafe {
                if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).is_err() {
                    let _ = GetWindowRect(h, &mut r);
                }
            }
            r
        };
        log::info!("regra de janela: {name} abre em {},{} {}x{}{}", rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, if maximized { " (maximizada)" } else { "" });
        self.list.push(Rule { key, name: name.clone(), rect, maximized });
        self.done.insert(h.0 as isize);
        self.save();
        Some((name, true))
    }

    pub fn clear(&mut self) {
        self.list.clear();
        self.save();
    }

    /// Uma janela apareceu: se o app dela tem regra, põe no lugar.
    pub fn apply(&mut self, h: HWND) {
        if self.list.is_empty() || self.done.contains(&(h.0 as isize)) || !apps::is_app_window(h, std::process::id()) {
            return;
        }
        if self.done.len() > 300 {
            self.done.retain(|&k| unsafe { IsWindow(Some(HWND(k as *mut _))).as_bool() });
        }
        self.done.insert(h.0 as isize);
        let Some((key, _)) = app_key(h) else { return };
        let Some(rule) = self.list.iter().find(|r| r.key == key) else { return };
        // Monitor que não existe mais (desconectado): deixa a janela onde o app pôs.
        if unsafe { MonitorFromRect(&rule.rect, MONITOR_DEFAULTTONULL) }.is_invalid() {
            return;
        }
        crate::tiling::place(h, rule.rect);
        if rule.maximized {
            unsafe {
                let _ = ShowWindowAsync(h, SW_MAXIMIZE);
            }
        }
        log::info!("regra de janela aplicada: {}", rule.name);
    }
}

fn parse(line: &str) -> Option<Rule> {
    let mut f = line.splitn(7, '\t');
    let key = f.next()?.to_string();
    let mut n = || f.next()?.parse::<i32>().ok();
    let rect = RECT { left: n()?, top: n()?, right: n()?, bottom: n()? };
    let maximized = n()? != 0;
    let name = f.next().unwrap_or(&key).to_string();
    (!key.is_empty() && rect.right > rect.left && rect.bottom > rect.top).then_some(Rule { key, name, rect, maximized })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_regra() {
        let r = parse("notepad.exe\t10\t20\t810\t620\t0\tBloco de Notas").unwrap();
        assert_eq!(r.key, "notepad.exe");
        assert_eq!((r.rect.left, r.rect.bottom), (10, 620));
        assert!(!r.maximized);
        assert_eq!(r.name, "Bloco de Notas");
        assert!(parse("x\t0\t0\t0\t0\t0").is_none());
        assert!(parse("lixo").is_none());
    }
}
