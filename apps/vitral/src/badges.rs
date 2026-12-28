//! Quantos avisos cada app mandou e você ainda não viu: o número vermelho nos ícones do dock.
//! Conta os balões do Windows que a ilha já lê (só o nome do app; o texto não é guardado).
//! O número some quando uma janela do app vem para a frente. Tudo na thread da interface.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::HWND;

use crate::apps::{self, AppRef};

/// Apps lembrados ao mesmo tempo (o mais antigo sai).
const MAX: usize = 24;

struct Entry {
    /// Nome que o balão mostrou (serve quando o app não foi achado na lista de instalados).
    name: String,
    from: Option<AppRef>,
    count: u32,
}

impl Entry {
    fn is(&self, app: &AppRef) -> bool {
        self.from.as_ref().is_some_and(|f| f.same_app(app)) || (!self.name.is_empty() && self.name.eq_ignore_ascii_case(&app.name))
    }
}

thread_local! {
    static ON: Cell<bool> = const { Cell::new(true) };
    static LIST: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
}

/// Liga ou desliga a contagem (desligar zera tudo).
pub fn set_on(on: bool) {
    ON.set(on);
    if !on {
        LIST.with_borrow_mut(|l| {
            l.clear();
            l.shrink_to_fit();
        });
    }
}

pub fn is_on() -> bool {
    ON.get()
}

/// Chegou um aviso deste app. `false`: não contou (desligado ou o app já está na frente).
pub fn add(name: &str, from: Option<&AppRef>, front: HWND) -> bool {
    if !is_on() || (name.is_empty() && from.is_none()) {
        return false;
    }
    let mut e = Entry { name: name.to_string(), from: from.cloned(), count: 1 };
    if !front.is_invalid() && e.is(&AppRef::from_window(&apps::describe(front))) {
        return false;
    }
    LIST.with_borrow_mut(|l| {
        let at = l.iter().position(|x| x.name.eq_ignore_ascii_case(name) || e.from.as_ref().is_some_and(|f| x.is(f)));
        if let Some(old) = at.map(|i| l.remove(i)) {
            e.count = old.count.saturating_add(1);
            e.from = e.from.take().or(old.from);
        } else if l.len() >= MAX {
            l.remove(0);
        }
        l.push(e);
    });
    true
}

pub fn count(app: &AppRef) -> u32 {
    LIST.with_borrow(|l| l.iter().filter(|e| e.is(app)).map(|e| e.count).sum())
}

/// O app foi visto: zera o número dele. `true` se havia algum.
pub fn clear(app: &AppRef) -> bool {
    LIST.with_borrow_mut(|l| {
        let n = l.len();
        l.retain(|e| !e.is(app));
        l.len() != n
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, id: &str) -> AppRef {
        AppRef { launch: format!("shell:AppsFolder\\{id}"), name: name.into(), exe: None, aumid: Some(id.into()) }
    }

    #[test]
    fn conta_e_zera_por_app() {
        set_on(true);
        let (zap, mail) = (app("WhatsApp", "Zap_1!App"), app("Correio", "Mail_1!App"));
        let none = HWND::default();
        assert!(add("WhatsApp", Some(&zap), none));
        assert!(add("WhatsApp", Some(&zap), none));
        assert!(add("Correio", None, none));
        assert_eq!((count(&zap), count(&mail)), (2, 1), "sem o app achado, vale o nome");
        assert!(clear(&zap));
        assert!(!clear(&zap));
        assert_eq!((count(&zap), count(&mail)), (0, 1));
        for i in 0..40 {
            add(&format!("App {i}"), None, none);
        }
        assert_eq!(LIST.with_borrow(|l| l.len()), MAX);
        set_on(false);
        assert!(!add("WhatsApp", Some(&zap), none));
        assert_eq!(count(&mail), 0);
        set_on(true);
    }
}
