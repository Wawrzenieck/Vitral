//! Avisos em cima do dock: quando a ilha está escondida, o que ela mostraria (notificação,
//! lembrete, volume, fim do temporizador…) aparece num cartão de vidro acima do dock.
//! O cartão só existe enquanto o aviso dura.

use std::cell::RefCell;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::*;

use vitral_core::i18n::tr;
use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::rect;
use crate::glasswin::{GlassWin, panel_params};
use crate::island::Popup;
use crate::text::{self, glyph};

const W: f32 = 340.0;
const H: f32 = 64.0;
/// Folga entre o cartão e o dock (já contando os ícones ampliados).
const LIFT: f32 = 14.0;

/// O que o cartão mostra.
#[derive(Clone, Debug, PartialEq)]
struct Note {
    icon: &'static str,
    title: String,
    body: String,
    /// Barra (volume, brilho), de 0 a 1.
    level: Option<f32>,
}

fn note(p: &Popup) -> Note {
    let n = |icon, title: String, body: String| Note { icon, title, body, level: None };
    let t = |s: &str| tr(s).into_owned();
    let pct = |x: f32| (x.clamp(0.0, 1.0) * 100.0).round() as u32;
    match p {
        Popup::Volume { level, muted } => Note {
            icon: if *muted { glyph::MUTE } else { glyph::VOLUME },
            title: if *muted { t("Sem som") } else { format!("{} {}%", t("Volume"), pct(*level)) },
            body: String::new(),
            level: Some(if *muted { 0.0 } else { *level }),
        },
        Popup::Brightness { level } => Note { icon: glyph::BRIGHTNESS, title: format!("{} {}%", t("Brilho"), pct(*level)), body: String::new(), level: Some(*level) },
        Popup::Device { name, battery, connected } => {
            let state = t(if *connected { "Conectado" } else { "Desconectado" });
            n(glyph::HEADPHONE, name.clone(), battery.map_or(state.clone(), |b| format!("{state} · {b}%")))
        }
        Popup::Agent { name, text, .. } => n(glyph::ROBOT, name.clone(), text.clone()),
        Popup::Battery { percent, charging, low } => n(glyph::BOLT, format!("{} {percent}%", t("Bateria")), t(if *low { "Bateria fraca" } else if *charging { "Carregando" } else { "Fora da tomada" })),
        Popup::TimerDone { minutes } => n(glyph::TIMER, t("Tempo esgotado"), format!("{minutes} min")),
        Popup::Pomodoro { next, minutes, .. } => n(glyph::TIMER, t(next), format!("{minutes} min")),
        Popup::Ask { name, kind, lines, .. } => n(glyph::ROBOT, crate::text::trf(kind.phrase(), name), lines.first().cloned().unwrap_or_default()),
        Popup::Meeting { title, when, .. } => n(glyph::VIDEO, title.clone(), when.clone()),
        Popup::Reminder { text, .. } => n(glyph::BELL, t("Lembrete"), text.clone()),
        Popup::Mic { muted, name } => n(if *muted { glyph::MIC_OFF } else { glyph::MIC }, t(if *muted { "Microfone mudo" } else { "Microfone ligado" }), name.clone()),
        Popup::Notice { app, title, body, mic, .. } => {
            let title = if title.is_empty() { app.clone() } else { title.clone() };
            n(if *mic { glyph::MIC } else { glyph::BELL }, title, if body.is_empty() { app.clone() } else { body.clone() })
        }
        Popup::Lock { caps, on } => n(glyph::KEYBOARD, (if *caps { "Caps Lock" } else { "Num Lock" }).into(), t(if *on { "Ligado" } else { "Desligado" })),
        Popup::Drive { letter, label, connected } => {
            let name = if label.is_empty() { format!("{letter}:") } else { format!("{label} ({letter}:)") };
            n(glyph::USB, name, t(if *connected { "Conectado" } else { "Desconectado" }))
        }
        Popup::LowBattery { name, percent } => n(glyph::BOLT, name.clone(), format!("{} · {percent}%", t("Bateria fraca"))),
        Popup::Flow { title, text, .. } => n(glyph::CHECK, title.clone(), text.clone()),
        Popup::Offer { name, .. } => n(glyph::PICTURE, t("Imagem baixada"), name.clone()),
    }
}

struct Card {
    win: GlassWin,
    note: Note,
    dirty: bool,
}

thread_local! {
    static C: RefCell<Option<Card>> = const { RefCell::new(None) };
}

pub fn hwnd() -> Option<HWND> {
    C.with(|c| c.try_borrow().ok().and_then(|c| c.as_ref().map(|c| c.win.hwnd)))
}

pub fn dirty() -> bool {
    C.with_borrow(|c| c.as_ref().is_some_and(|c| c.dirty))
}

pub fn close() {
    if let Some(c) = C.take() {
        crate::fadeout::push(c.win, 0.5, 1.0);
    }
}

/// Fecha sem animação (placa de vídeo trocada).
pub fn drop_now() {
    C.take();
}

/// Mostra o aviso da vez (`None` fecha). `above`: centro e topo do dock na tela; `scale`: do monitor.
pub fn sync(gpu: &Gpu, popup: Option<&Popup>, above: POINT, scale: f32, prints: bool) -> windows_core::Result<()> {
    let Some(p) = popup else {
        if hwnd().is_some() {
            close();
        }
        return Ok(());
    };
    let note = note(p);
    let same = C.with_borrow_mut(|c| {
        let Some(c) = c else { return false };
        if (c.win.scale - scale).abs() > 0.01 {
            return false;
        }
        if c.note != note {
            c.note = note.clone();
            c.dirty = true;
        }
        true
    });
    if same {
        return Ok(());
    }
    let (w, h) = ((W * scale) as i32, (H * scale) as i32);
    let bottom = above.y - (LIFT * scale) as i32;
    let r = RECT { left: above.x - w / 2, top: bottom - h, right: above.x - w / 2 + w, bottom };
    let win = GlassWin::new(gpu, r, scale, false, prints, panel_params(20.0))?;
    win.show_animated(false, 0.5, 1.0);
    C.set(Some(Card { win, note, dirty: true }));
    Ok(())
}

pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
    C.with_borrow_mut(|c| {
        let Some(c) = c else { return Ok(()) };
        c.dirty = false;
        let (w, h) = c.win.size_px();
        let n = c.note.clone();
        c.win.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, None, |c| {
            let sr = |x: f32, y: f32, w: f32, h: f32| rect(c.s(x), c.s(y), c.s(w), c.s(h));
            c.white(0.12);
            c.fill_round(sr(14.0, 14.0, 36.0, 36.0), c.s(18.0));
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.icon, c.brush, n.icon, sr(14.0, 14.0, 36.0, 36.0));
            let one = n.body.is_empty();
            let line = |fmt, t: &str, r: D2D_RECT_F| unsafe {
                let u: Vec<u16> = t.encode_utf16().collect();
                c.d2d.DrawText(&u, fmt, &r, c.brush, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
            };
            line(&c.fonts.title, &n.title, sr(62.0, if one && n.level.is_none() { 20.0 } else { 11.0 }, W - 78.0, 24.0));
            if let Some(l) = n.level {
                c.white(0.18);
                c.fill_round(sr(62.0, 42.0, W - 82.0, 5.0), c.s(2.5));
                c.white(0.95);
                c.fill_round(sr(62.0, 42.0, (W - 82.0) * l.clamp(0.0, 1.0), 5.0), c.s(2.5));
            } else if !one {
                c.white(0.72);
                line(&c.fonts.small, &n.body, sr(62.0, 34.0, W - 78.0, 20.0));
            }
        })
    })
}

/// Clique no cartão: o app decide (igual a clicar no aviso da ilha).
pub fn clicked(msg: u32) -> bool {
    msg == WM_LBUTTONUP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_aviso_vira_um_cartao_com_titulo() {
        let list = [
            Popup::Volume { level: 0.456, muted: false },
            Popup::Volume { level: 0.5, muted: true },
            Popup::Notice { app: "WhatsApp".into(), title: String::new(), body: "oi".into(), mic: false, icon: String::new() },
            Popup::TimerDone { minutes: 5 },
            Popup::Drive { letter: 'E', label: String::new(), connected: true },
            Popup::Battery { percent: 9, charging: false, low: true },
        ];
        for p in &list {
            assert!(!note(p).title.is_empty(), "{p:?}");
        }
        assert!(note(&list[0]).title.ends_with("46%"));
        assert_eq!(note(&list[1]).level, Some(0.0));
        assert_eq!(note(&list[2]).title, "WhatsApp");
    }
}
