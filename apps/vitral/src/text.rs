//! Fontes e desenho de texto (DirectWrite).

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, ID2D1DeviceContext, ID2D1SolidColorBrush};
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{PCWSTR, w};

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub small: IDWriteTextFormat,
    pub clock: IDWriteTextFormat,
    pub icon: IDWriteTextFormat,
    pub icon_big: IDWriteTextFormat,
    /// Letra da música: semibold, centralizada.
    pub lyric: IDWriteTextFormat,
    /// Próxima linha da letra (menor).
    pub lyric_next: IDWriteTextFormat,
    /// Texto de botão (centralizado).
    pub button: IDWriteTextFormat,
    /// Título alinhado à direita (porcentagens).
    pub title_right: IDWriteTextFormat,
    /// Ícone pequeno (raio dentro da bateria).
    pub small_icon: IDWriteTextFormat,
    /// Texto pequeno centralizado e alinhado à direita (fileira de controles do player).
    pub small_center: IDWriteTextFormat,
    pub small_right: IDWriteTextFormat,
    /// O "10" miudinho dos botões de voltar/avançar 10 s.
    pub tiny_center: IDWriteTextFormat,
    /// Texto normal alinhado à direita (relógio da barra).
    pub body_right: IDWriteTextFormat,
    /// Texto normal centralizado (calendário).
    pub body_center: IDWriteTextFormat,
    /// Número grande (Pomodoro, temperatura).
    pub big: IDWriteTextFormat,
    /// Letras de largura igual (comandos dos agentes).
    pub mono: IDWriteTextFormat,
}

pub(crate) fn format(
    f: &IDWriteFactory,
    family: PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    align: DWRITE_TEXT_ALIGNMENT,
) -> windows_core::Result<IDWriteTextFormat> {
    // O idioma da fonte escolhe a forma certa dos ideogramas (japonês × chinês).
    let locale: Vec<u16> = vitral_core::i18n::current().code().encode_utf16().chain(Some(0)).collect();
    unsafe {
        let tf = f.CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )?;
        tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        tf.SetTextAlignment(align)?;
        tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let sign = f.CreateEllipsisTrimmingSign(&tf)?;
        let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        tf.SetTrimming(&trimming, &sign)?;
        Ok(tf)
    }
}

impl Fonts {
    pub fn new(f: &IDWriteFactory, scale: f32) -> windows_core::Result<Self> {
        let ui = w!("Segoe UI");
        let icons = w!("Segoe MDL2 Assets");
        let l = DWRITE_TEXT_ALIGNMENT_LEADING;
        let c = DWRITE_TEXT_ALIGNMENT_CENTER;
        Ok(Self {
            title: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0 * scale, l)?,
            body: format(f, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.5 * scale, l)?,
            small: format(f, ui, DWRITE_FONT_WEIGHT_NORMAL, 11.0 * scale, l)?,
            clock: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_LIGHT, 28.0 * scale, l)?,
            icon: format(f, icons, DWRITE_FONT_WEIGHT_NORMAL, 14.0 * scale, c)?,
            icon_big: format(f, icons, DWRITE_FONT_WEIGHT_NORMAL, 18.0 * scale, c)?,
            lyric: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0 * scale, c)?,
            lyric_next: format(f, ui, DWRITE_FONT_WEIGHT_NORMAL, 13.0 * scale, c)?,
            button: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.5 * scale, c)?,
            title_right: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 14.0 * scale, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            small_icon: format(f, icons, DWRITE_FONT_WEIGHT_NORMAL, 9.0 * scale, c)?,
            small_center: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.0 * scale, c)?,
            small_right: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 11.0 * scale, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            tiny_center: format(f, ui, DWRITE_FONT_WEIGHT_BOLD, 7.5 * scale, c)?,
            body_right: format(f, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.5 * scale, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
            body_center: format(f, ui, DWRITE_FONT_WEIGHT_NORMAL, 12.5 * scale, c)?,
            mono: format(f, w!("Consolas"), DWRITE_FONT_WEIGHT_NORMAL, 12.0 * scale, l)?,
            big: format(f, ui, DWRITE_FONT_WEIGHT_SEMI_LIGHT, 40.0 * scale, c)?,
        })
    }
}

/// Desenha `text` dentro de `rect` (corta com reticências se não couber).
pub fn draw(
    d2d: &ID2D1DeviceContext,
    fmt: &IDWriteTextFormat,
    brush: &ID2D1SolidColorBrush,
    text: &str,
    rect: D2D_RECT_F,
) {
    draw_raw(d2d, fmt, brush, &vitral_core::i18n::tr(text), rect);
}

/// Igual ao `draw`, sem traduzir (comandos: têm de aparecer como são).
pub fn draw_raw(d2d: &ID2D1DeviceContext, fmt: &IDWriteTextFormat, brush: &ID2D1SolidColorBrush, text: &str, rect: D2D_RECT_F) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        d2d.DrawText(&wide, fmt, &rect, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
}

/// Texto traduzido pronto para menus e janelas do Windows.
pub fn tw(text: &str) -> windows_core::HSTRING {
    windows_core::HSTRING::from(&*vitral_core::i18n::tr(text))
}

/// Traduz um texto com "{}" e coloca o nome no lugar (nomes de apps, arquivos, teclas).
pub fn trf(template: &str, value: &str) -> String {
    vitral_core::i18n::tr(template).replacen("{}", value, 1)
}

/// Glifos da fonte Segoe MDL2 Assets (vem com o Windows 10 e 11).
pub mod glyph {
    pub const PLAY: &str = "\u{E768}";
    pub const VIDEO: &str = "\u{E714}";
    pub const PAUSE: &str = "\u{E769}";
    pub const PREV: &str = "\u{E892}";
    pub const NEXT: &str = "\u{E893}";
    pub const VOLUME: &str = "\u{E767}";
    pub const MUTE: &str = "\u{E74F}";
    pub const CAMERA: &str = "\u{E722}";
    pub const MIC: &str = "\u{E720}";
    pub const MIC_OFF: &str = "\u{EC54}";
    pub const HEADPHONE: &str = "\u{E7F6}";
    pub const ROBOT: &str = "\u{E99A}";
    pub const CHECK: &str = "\u{E73E}";
    pub const MUSIC: &str = "\u{E8D6}";
    pub const BRIGHTNESS: &str = "\u{E706}";
    pub const TIMER: &str = "\u{E916}";
    pub const BOLT: &str = "\u{E945}";
    pub const WIFI: &str = "\u{E701}";
    pub const ETHERNET: &str = "\u{E839}";
    pub const CELL: &str = "\u{EC05}";
    pub const PHONE: &str = "\u{E8EA}";
    pub const BLUETOOTH: &str = "\u{E702}";
    pub const VOL0: &str = "\u{E992}";
    pub const VOL1: &str = "\u{E993}";
    pub const VOL2: &str = "\u{E994}";
    pub const VOL3: &str = "\u{E995}";
    pub const LEFT: &str = "\u{E76B}";
    pub const RIGHT: &str = "\u{E76C}";
    pub const BELL: &str = "\u{EA8F}";
    pub const REPEAT: &str = "\u{E8EE}";
    pub const TASKS: &str = "\u{E9D5}";
    pub const ADD: &str = "\u{E710}";
    pub const CLOSE: &str = "\u{E711}";
    pub const DELETE: &str = "\u{E74D}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const BACK: &str = "\u{E72B}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const COPY: &str = "\u{E8C8}";
    pub const INSTALL: &str = "\u{E7B8}";
    pub const STOPWATCH: &str = "\u{E916}";
    pub const CALENDAR: &str = "\u{E787}";
    pub const PIN: &str = "\u{E718}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const USB: &str = "\u{E88E}";
    pub const CONVERT: &str = "\u{E8AB}";
    pub const PICTURE: &str = "\u{E91B}";
}
