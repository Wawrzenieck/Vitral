//! Estado e formato da ilha dinâmica.
//!
//! A ilha muda de tamanho conforme o que tem para mostrar. O tamanho anima com
//! molas e o conteúdo novo aparece com um esmaecimento curto.

use std::time::{Duration, Instant};

use vitral_glass::ShapeRect;
use vitral_ui::Spring;

/// Tamanho da janela (DIP). A ilha é desenhada dentro, centralizada no topo.
pub const WIN_W: f32 = 560.0;
pub const WIN_H: f32 = 240.0;
/// Distância do topo da tela até a ilha (DIP).
pub const TOP: f32 = 8.0;

/// Depois de pausar, a ilha compacta continua por este tempo antes de fechar.
pub const PAUSE_LINGER: Duration = Duration::from_secs(8);

/// Tempo que o mouse precisa ficar parado sobre a ilha fechada para ela abrir.
pub const HOVER_DELAY: Duration = Duration::from_millis(220);

#[derive(Clone, Debug, PartialEq)]
pub enum Popup {
    Volume { level: f32, muted: bool },
    Brightness { level: f32 },
    Device { name: String, battery: Option<u8>, connected: bool },
    Agent { name: String, working: bool, text: String },
}

impl Popup {
    pub fn duration(&self) -> Duration {
        match self {
            Popup::Volume { .. } | Popup::Brightness { .. } => Duration::from_millis(1600),
            Popup::Device { .. } => Duration::from_millis(3500),
            Popup::Agent { working: true, .. } => Duration::from_millis(2500),
            Popup::Agent { .. } => Duration::from_millis(5000),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pílula pequena, sem nada acontecendo.
    Idle,
    /// Música tocando (capa + ondas).
    Compact,
    /// Aviso rápido (volume, fone, agente).
    Popup,
    /// Aberta pelo mouse.
    Expanded,
}

pub struct Island {
    pub w: Spring,
    pub h: Spring,
    pub fade: Spring,
    pub kind: Kind,
    pub hovered: bool,
    hover_since: Option<Instant>,
    pub popup: Option<(Popup, Instant)>,
    /// Há mídia para mostrar e se ela está tocando.
    pub has_media: bool,
    /// A música atual tem letra sincronizada (a ilha aberta ganha uma linha a mais).
    pub has_lyrics: bool,
    /// Parada e sem nada para mostrar, vira só uma linha fina (não cobre as abas do navegador).
    pub slim_idle: bool,
    pub media_playing: bool,
    /// Quando a música pausou (a ilha continua compacta por um tempo, sem piscar).
    paused_at: Option<Instant>,
    /// Há um agente de IA trabalhando (mostra indicador na pílula).
    pub agent_busy: bool,
    /// Câmera/microfone em uso (mostra indicador na pílula).
    pub camera: bool,
    pub mic: bool,
}

fn size_of(kind: Kind, has_media: bool, lyrics: bool, indicators: u32, slim: bool) -> (f32, f32) {
    let extra = indicators as f32 * 22.0;
    match kind {
        Kind::Idle if slim && indicators == 0 => (110.0, 5.0),
        Kind::Idle => (120.0 + extra, 30.0),
        Kind::Compact if lyrics => (320.0 + extra, 34.0),
        Kind::Compact => (230.0 + extra, 34.0),
        Kind::Popup => (320.0, 50.0),
        Kind::Expanded if has_media && lyrics => (440.0, 228.0),
        Kind::Expanded if has_media => (440.0, 192.0),
        Kind::Expanded => (320.0, 78.0),
    }
}

impl Island {
    pub fn new() -> Self {
        let (w, h) = size_of(Kind::Idle, false, false, 0, false);
        Self {
            w: Spring::new(w, 0.42, 0.78).with_epsilon(0.05),
            h: Spring::new(h, 0.42, 0.82).with_epsilon(0.05),
            fade: Spring::new(1.0, 0.22, 1.0).with_epsilon(0.002),
            kind: Kind::Idle,
            hovered: false,
            hover_since: None,
            popup: None,
            has_media: false,
            has_lyrics: false,
            slim_idle: false,
            media_playing: false,
            paused_at: None,
            agent_busy: false,
            camera: false,
            mic: false,
        }
    }

    pub fn indicators(&self) -> u32 {
        self.camera as u32 + self.mic as u32 + self.agent_busy as u32
    }

    /// Atualiza a música. Pausas curtas não fecham a ilha compacta.
    pub fn set_media(&mut self, has: bool, playing: bool, now: Instant) {
        if self.media_playing && !playing {
            self.paused_at = Some(now);
        }
        if playing || !has {
            self.paused_at = None;
        }
        self.has_media = has;
        self.media_playing = has && playing;
    }

    fn paused_recently(&self, now: Instant) -> bool {
        self.paused_at.is_some_and(|t| now.duration_since(t) < PAUSE_LINGER)
    }

    pub fn show_popup(&mut self, p: Popup, now: Instant) {
        let until = now + p.duration();
        self.popup = Some((p, until));
    }

    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if hovered && !self.hovered {
            self.hover_since = Some(now);
        }
        if !hovered {
            self.hover_since = None;
        }
        self.hovered = hovered;
    }

    /// Abre na hora (clique), sem esperar o atraso do mouse.
    pub fn open_now(&mut self) {
        self.hover_since = Some(Instant::now() - HOVER_DELAY);
    }

    /// Quando o próximo evento de tempo acontece (fim do aviso, atraso do mouse).
    pub fn next_deadline(&self) -> Option<Instant> {
        let mut d: Option<Instant> = None;
        if let Some((_, until)) = &self.popup {
            d = Some(*until);
        }
        if let Some(t) = self.paused_at {
            let t = t + PAUSE_LINGER;
            d = Some(d.map_or(t, |x| x.min(t)));
        }
        if let Some(since) = self.hover_since {
            if self.kind != Kind::Expanded {
                let t = since + HOVER_DELAY;
                d = Some(d.map_or(t, |x| x.min(t)));
            }
        }
        d
    }

    fn wanted_kind(&self, now: Instant) -> Kind {
        let hover_open = self.hover_since.is_some_and(|s| now.duration_since(s) >= HOVER_DELAY);
        if self.hovered && (hover_open || self.kind == Kind::Expanded) {
            Kind::Expanded
        } else if self.popup.is_some() {
            Kind::Popup
        } else if self.has_media && (self.media_playing || self.paused_recently(now)) {
            Kind::Compact
        } else {
            Kind::Idle
        }
    }

    /// Avança a animação. Devolve `true` se algo mudou de alvo.
    pub fn update(&mut self, now: Instant) -> bool {
        if let Some((_, until)) = &self.popup {
            if now >= *until {
                self.popup = None;
            }
        }
        let kind = self.wanted_kind(now);
        let (tw, th) = size_of(kind, self.has_media, self.has_lyrics, self.indicators(), self.slim_idle);
        let changed = kind != self.kind || tw != self.w.target || th != self.h.target;
        if kind != self.kind {
            self.kind = kind;
            self.fade.value = 0.0;
            self.fade.velocity = 0.0;
            self.fade.target = 1.0;
        }
        self.w.target = tw;
        self.h.target = th;
        changed
    }

    pub fn step(&mut self, dt: f32) {
        self.w.step(dt);
        self.h.step(dt);
        self.fade.step(dt);
    }

    pub fn is_animating(&self) -> bool {
        !(self.w.is_settled() && self.h.is_settled() && self.fade.is_settled())
    }

    /// Forma da ilha em pixels, dentro da janela de largura `win_w` px.
    pub fn shape(&self, win_w: f32, scale: f32) -> ShapeRect {
        let w = self.w.value.max(20.0) * scale;
        let h = self.h.value.max(4.0) * scale;
        // A linha fina encosta no topo da tela (fácil de achar com o mouse); maior, desce até TOP.
        let top = TOP * ((self.h.value - 5.0) / 25.0).clamp(0.0, 1.0);
        ShapeRect { x: ((win_w - w) * 0.5).round(), y: (top * scale).round(), w: w.round(), h: h.round() }
    }

    /// Raio dos cantos em DIP: pílula quando baixa, cantos maiores quando alta.
    pub fn corner_radius(&self) -> f32 {
        let h = self.h.value;
        if h <= 56.0 { h * 0.5 } else { (h * 0.5).min(22.0 + (h - 56.0) * 0.05) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_needs_delay_then_expands() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.set_hovered(true, t0);
        i.update(t0);
        assert_eq!(i.kind, Kind::Idle);
        i.update(t0 + HOVER_DELAY + Duration::from_millis(1));
        assert_eq!(i.kind, Kind::Expanded);
        i.set_hovered(false, t0 + Duration::from_secs(1));
        i.update(t0 + Duration::from_secs(1));
        assert_eq!(i.kind, Kind::Idle);
    }

    #[test]
    fn popup_expires() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.show_popup(Popup::Volume { level: 0.5, muted: false }, t0);
        i.update(t0);
        assert_eq!(i.kind, Kind::Popup);
        i.update(t0 + Duration::from_secs(5));
        assert_eq!(i.kind, Kind::Idle);
    }

    #[test]
    fn playing_media_is_compact_and_short_pauses_dont_close() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.set_media(true, true, t0);
        i.update(t0);
        assert_eq!(i.kind, Kind::Compact);
        i.set_media(true, false, t0);
        i.update(t0 + Duration::from_secs(2));
        assert_eq!(i.kind, Kind::Compact);
        i.update(t0 + PAUSE_LINGER + Duration::from_secs(1));
        assert_eq!(i.kind, Kind::Idle);
    }

    #[test]
    fn animation_settles() {
        let mut i = Island::new();
        i.show_popup(Popup::Volume { level: 0.5, muted: false }, Instant::now());
        i.update(Instant::now());
        for _ in 0..600 {
            i.step(1.0 / 60.0);
        }
        assert!(!i.is_animating());
        assert!((i.w.value - 320.0).abs() < 0.1);
    }
}
