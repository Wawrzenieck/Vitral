//! Estado e formato da ilha dinâmica.
//!
//! A ilha muda de tamanho conforme o que tem para mostrar. O tamanho anima com
//! molas e o conteúdo novo aparece com um esmaecimento curto.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use vitral_glass::ShapeRect;
use vitral_ui::Spring;

/// Tamanho da janela (DIP). A ilha é desenhada dentro, centralizada no topo.
pub const WIN_W: f32 = 560.0;
pub const WIN_H: f32 = 320.0;
pub const AGENT_PAGE: usize = 4;
/// Limita a fila para que uma rajada de notificações não ocupe a ilha por minutos.
const MAX_PENDING_POPUPS: usize = 4;

/// Distância do topo da tela até a ilha (DIP).
pub const TOP: f32 = 8.0;

/// Onde a ilha fica na tela.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pos {
    Center,
    TopLeft,
    TopRight,
    SideLeft,
    SideRight,
}

impl Pos {
    pub const ALL: [Pos; 5] = [Pos::Center, Pos::TopLeft, Pos::TopRight, Pos::SideLeft, Pos::SideRight];
    pub fn key(self) -> &'static str {
        match self {
            Pos::Center => "centro",
            Pos::TopLeft => "esquerda",
            Pos::TopRight => "direita",
            Pos::SideLeft => "lateral_esquerda",
            Pos::SideRight => "lateral_direita",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Pos::Center => "No topo, no meio",
            Pos::TopLeft => "No topo, à esquerda",
            Pos::TopRight => "No topo, à direita",
            Pos::SideLeft => "Na lateral esquerda",
            Pos::SideRight => "Na lateral direita",
        }
    }
    pub fn from_key(k: Option<&str>) -> Pos {
        Pos::ALL.into_iter().find(|p| Some(p.key()) == k).unwrap_or(Pos::Center)
    }
    /// 0 = encosta à esquerda da janela, 0,5 = no meio, 1 = à direita.
    pub fn anchor(self) -> f32 {
        match self {
            Pos::Center => 0.5,
            Pos::TopLeft | Pos::SideLeft => 0.0,
            Pos::TopRight | Pos::SideRight => 1.0,
        }
    }
    /// Na lateral da tela (sem notch: o notch só existe no topo).
    pub fn side(self) -> bool {
        matches!(self, Pos::SideLeft | Pos::SideRight)
    }
}

/// Depois de pausar, a ilha compacta continua por este tempo antes de fechar.
pub const PAUSE_LINGER: Duration = Duration::from_secs(8);

/// Tempo que o mouse precisa ficar parado sobre a ilha fechada para ela abrir.
pub const HOVER_DELAY: Duration = Duration::from_millis(220);

/// Folga ao tirar o mouse: a ilha aberta espera um pouco antes de fechar (sem piscar
/// quando o mouse escorrega para fora por um instante).
pub const LEAVE_GRACE: Duration = Duration::from_millis(380);

#[derive(Clone, Debug, PartialEq)]
pub enum Popup {
    Volume { level: f32, muted: bool },
    Brightness { level: f32 },
    Device { name: String, battery: Option<u8>, connected: bool },
    Agent { name: String, working: bool, text: String },
    /// Carregador ligado/desligado ou bateria fraca.
    Battery { percent: u8, charging: bool, low: bool },
    /// Temporizador terminou.
    TimerDone { minutes: u32 },
    /// Pomodoro mudou de fase (a que acabou → a que começou).
    Pomodoro { ended: &'static str, next: &'static str, minutes: u32 },
    /// Lembrete na hora marcada.
    Reminder { text: String },
    /// A tecla do microfone ligou ou desligou o mudo.
    Mic { muted: bool, name: String },
    /// Notificação de outro app (lida do balão do Windows).
    Notice { app: String, title: String, body: String },
}

impl Popup {
    /// Controles diretos e bateria fraca dão retorno sem esperar outros avisos.
    fn immediate(&self) -> bool {
        matches!(self, Self::Volume { .. } | Self::Brightness { .. } | Self::Mic { .. } | Self::Battery { low: true, .. })
    }

    pub fn duration(&self) -> Duration {
        match self {
            Popup::Volume { .. } | Popup::Brightness { .. } => Duration::from_millis(1600),
            Popup::Device { .. } => Duration::from_millis(3500),
            Popup::Agent { working: true, .. } => Duration::from_millis(2500),
            Popup::Agent { .. } => Duration::from_millis(5000),
            Popup::Battery { low: true, .. } => Duration::from_millis(5000),
            Popup::Battery { .. } => Duration::from_millis(2500),
            Popup::TimerDone { .. } => Duration::from_millis(8000),
            Popup::Pomodoro { .. } => Duration::from_millis(6000),
            Popup::Reminder { .. } => Duration::from_millis(12000),
            Popup::Mic { .. } => Duration::from_millis(1800),
            Popup::Notice { .. } => Duration::from_millis(6000),
        }
    }
}

/// Conversão em andamento em segundo plano (após fechar a roda).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConvProgress {
    pub job: u64,
    /// Chave traduzível ("Extrair", "Reduzir", "Texto") ou formato alvo ("MP4", "PDF", "ZIP").
    pub label: &'static str,
    /// `true` quando `label` já é ação verbal; `false` para extensão/formato.
    pub verb: bool,
    /// 0 = progresso desconhecido (indicador estático); 1..=1000 = fração conhecida.
    pub permille: u16,
}

impl ConvProgress {
    pub fn percent(self) -> u32 {
        if self.permille == 0 {
            0
        } else {
            ((self.permille as u32 + 5) / 10).clamp(1, 100)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pílula pequena, sem nada acontecendo.
    Idle,
    /// Música tocando (capa + ondas) ou temporizador correndo.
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
    pending_popups: VecDeque<Popup>,
    /// Há mídia para mostrar e se ela está tocando.
    pub has_media: bool,
    /// A música atual tem letra sincronizada (a ilha aberta ganha uma linha a mais).
    pub has_lyrics: bool,
    /// Parada e sem nada para mostrar, vira só uma linha fina (não cobre as abas do navegador).
    pub slim_idle: bool,
    pub media_playing: bool,
    /// Quando a música pausou (a ilha continua compacta por um tempo, sem piscar).
    paused_at: Option<Instant>,
    pub agents_working: usize,
    pub agents_waiting: usize,
    pub agents_shown: usize,
    pub agents_panel: bool,
    pub agents_page: usize,
    /// Câmera/microfone em uso (mostra indicador na pílula).
    pub camera: bool,
    pub mic: bool,
    /// O microfone está mudo (pela tecla do microfone ou pelo Windows).
    pub mic_muted: bool,
    /// Quando o mouse saiu da ilha aberta (para a folga antes de fechar).
    left_at: Option<Instant>,
    /// Abre só com clique (senão, também ao parar o mouse em cima).
    pub open_on_click_only: bool,
    clicked: bool,
    /// Formato notch: colada na borda de cima da tela, sem cantos arredondados em cima.
    pub notch: bool,
    /// Onde a ilha fica (no meio do topo, nos cantos ou nas laterais).
    pub pos: Pos,
    /// Num canto, abaixo da barra superior: sem notch (não encosta na borda da tela).
    pub below_bar: bool,
    /// Sempre aberta (só para demonstração e fotos).
    pub pinned: bool,
    /// Temporizador: (fim, duração total).
    pub timer: Option<(Instant, Duration)>,
    /// Conversões ativas em segundo plano (ordenadas por `job`; a mais nova fica no topo).
    conversions: Vec<ConvProgress>,
}

/// O que a ilha tem para mostrar (decide o tamanho de cada estado).
#[derive(Clone, Copy, Default)]
struct Content {
    media: bool,
    lyrics: bool,
    indicators: u32,
    agents: usize,
    agents_panel: bool,
    slim: bool,
    /// O aviso atual é uma notificação (duas linhas, mais largo).
    notice: bool,
    timer: bool,
    conversion: bool,
}

fn size_of(kind: Kind, c: Content) -> (f32, f32) {
    let extra = c.indicators as f32 * 22.0;
    match kind {
        Kind::Idle if c.slim && c.indicators == 0 => (110.0, 5.0),
        Kind::Idle => (120.0 + extra, 30.0),
        Kind::Compact if !c.media && !c.timer && c.conversion => (156.0 + extra, 34.0),
        Kind::Compact if !c.media => (124.0 + extra, 34.0),
        Kind::Compact if c.lyrics => (320.0 + extra, 34.0),
        Kind::Compact => (230.0 + extra, 34.0),
        Kind::Popup if c.notice => (440.0, 62.0),
        Kind::Popup => (320.0, 50.0),
        Kind::Expanded if c.agents_panel => (430.0, 108.0 + c.agents.min(AGENT_PAGE) as f32 * 46.0),
        Kind::Expanded if c.media && c.lyrics => (440.0, 246.0),
        Kind::Expanded if c.media => (440.0, 192.0),
        Kind::Expanded => (364.0, 124.0 + c.agents.min(3) as f32 * 26.0),
    }
}

impl Island {
    pub fn new() -> Self {
        let (w, h) = size_of(Kind::Idle, Content::default());
        Self {
            w: Spring::new(w, 0.42, 0.78).with_epsilon(0.05),
            h: Spring::new(h, 0.42, 0.82).with_epsilon(0.05),
            fade: Spring::new(1.0, 0.22, 1.0).with_epsilon(0.002),
            kind: Kind::Idle,
            hovered: false,
            hover_since: None,
            popup: None,
            pending_popups: VecDeque::new(),
            has_media: false,
            has_lyrics: false,
            slim_idle: false,
            media_playing: false,
            paused_at: None,
            agents_working: 0,
            agents_waiting: 0,
            agents_shown: 0,
            agents_panel: false,
            agents_page: 0,
            camera: false,
            mic: false,
            mic_muted: false,
            left_at: None,
            open_on_click_only: false,
            clicked: false,
            notch: false,
            pos: Pos::Center,
            below_bar: false,
            pinned: false,
            timer: None,
            conversions: Vec::new(),
        }
    }

    fn content(&self) -> Content {
        Content {
            media: self.has_media,
            lyrics: self.has_lyrics,
            indicators: self.indicators(),
            agents: if self.agents_panel { self.agents_shown } else { self.agents_working + self.agents_waiting },
            agents_panel: self.agents_panel,
            slim: self.slim_idle,
            notice: matches!(self.popup, Some((Popup::Notice { .. }, _))),
            timer: self.timer.is_some(),
            conversion: self.conversion_active(),
        }
    }

    /// Tempo que falta no temporizador (None se parado).
    pub fn timer_left(&self, now: Instant) -> Option<Duration> {
        self.timer.map(|(end, _)| end.saturating_duration_since(now))
    }

    pub fn active_conversion(&self) -> Option<ConvProgress> {
        self.conversions.last().copied()
    }

    pub fn conversion_count(&self) -> usize {
        self.conversions.len()
    }

    pub fn conversion_active(&self) -> bool {
        !self.conversions.is_empty()
    }

    /// Registra uma conversão em segundo plano sem deixar o progresso diminuir.
    pub fn start_conversion(&mut self, mut c: ConvProgress) -> bool {
        c.permille = c.permille.min(1000);
        if c.job == 0 {
            return false;
        }
        let is_top = self.active_conversion().is_some_and(|top| top.job == c.job);
        if let Some(existing) = self.conversions.iter_mut().find(|x| x.job == c.job) {
            if c.permille > existing.permille {
                let old_pct = existing.percent();
                existing.permille = c.permille;
                return is_top && existing.percent() != old_pct;
            }
            return false;
        }
        let pos = self.conversions.partition_point(|x| x.job < c.job);
        self.conversions.insert(pos, c);
        true
    }

    /// Atualiza o progresso de uma conversão ativa em segundo plano (monotônico; ignora atrasados).
    pub fn update_conversion(&mut self, job: u64, permille: u16) -> bool {
        let permille = permille.min(1000);

        let is_top = self.active_conversion().is_some_and(|top| top.job == job);
        let Some(existing) = self.conversions.iter_mut().find(|x| x.job == job) else {
            return false;
        };
        if permille <= existing.permille {
            return false;
        }
        let old_pct = existing.percent();
        existing.permille = permille;
        is_top && existing.percent() != old_pct
    }

    /// Remove a conversão concluída. A ilha volta a mostrar o trabalho anterior, se houver.
    pub fn finish_conversion(&mut self, job: u64) -> bool {
        if job == 0 {
            return false;
        }

        let before = self.conversions.len();
        self.conversions.retain(|c| c.job != job);
        self.conversions.len() != before
    }

    /// Ícones pequenos na pílula: câmera, microfone, agente, temporizador (com música) e conversão em paralelo.
    pub fn indicators(&self) -> u32 {
        self.camera as u32
            + (self.mic || self.mic_muted) as u32
            + self.agents_active() as u32
            + (self.timer.is_some() && self.has_media) as u32
            + (self.conversion_active() && (self.compact_media() || self.timer.is_some())) as u32
    }

    pub fn agents_active(&self) -> bool {
        self.agents_working + self.agents_waiting > 0
    }

    pub fn compact_media(&self) -> bool {
        self.has_media && (self.media_playing || self.paused_at.is_some())
    }

    pub fn agent_summary(&self) -> String {
        match (self.agents_working, self.agents_waiting) {
            (0, 0) => "Sessões recentes".into(),
            (n, 0) => format!("{n} trabalhando"),
            (0, n) => format!("{n} aguardando"),
            (busy, wait) => format!("{busy} trabalhando · {wait} aguardando"),
        }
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

    pub fn show_popup(&mut self, popup: Popup, now: Instant) {
        if popup.immediate() {
            if let Some((previous, until)) = self.popup.take() {
                if until > now && !previous.immediate() {
                    self.pending_popups.truncate(MAX_PENDING_POPUPS - 1);
                    self.pending_popups.push_front(previous);
                }
            }
            self.set_popup(popup, now);
            return;
        }

        self.advance_popup(now);
        if self.popup.is_none() {
            self.set_popup(popup, now);
        } else {
            if self.pending_popups.len() == MAX_PENDING_POPUPS {
                self.pending_popups.pop_front();
            }
            self.pending_popups.push_back(popup);
        }
    }

    fn set_popup(&mut self, popup: Popup, now: Instant) {
        let until = now + popup.duration();
        self.popup = Some((popup, until));
    }

    /// Um aviso da fila começa a contar quando chega à tela.
    fn advance_popup(&mut self, now: Instant) -> bool {
        if self.popup.as_ref().is_none_or(|(_, until)| now < *until) {
            return false;
        }
        self.popup = None;
        if let Some(next) = self.pending_popups.pop_front() {
            self.set_popup(next, now);
        }
        true
    }

    pub fn set_hovered(&mut self, hovered: bool, now: Instant) {
        if hovered && !self.hovered {
            self.hover_since = Some(now);
            self.left_at = None;
        }
        if !hovered && self.hovered {
            self.hover_since = None;
            if self.kind == Kind::Expanded {
                self.left_at = Some(now);
            }
            self.clicked = false;
        }
        self.hovered = hovered;
    }

    /// Abre na hora (clique), sem esperar o atraso do mouse.
    pub fn open_now(&mut self) {
        self.hover_since = Some(Instant::now() - HOVER_DELAY);
        self.clicked = true;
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
            if self.kind != Kind::Expanded && !self.open_on_click_only {
                let t = since + HOVER_DELAY;
                d = Some(d.map_or(t, |x| x.min(t)));
            }
        }
        if let Some(t) = self.left_at {
            let t = t + LEAVE_GRACE;
            d = Some(d.map_or(t, |x| x.min(t)));
        }
        if let Some((end, _)) = self.timer {
            d = Some(d.map_or(end, |x| x.min(end)));
        }
        d
    }

    fn wanted_kind(&self, now: Instant) -> Kind {
        if self.pinned {
            return Kind::Expanded;
        }
        let hover_open = !self.open_on_click_only && self.hover_since.is_some_and(|s| now.duration_since(s) >= HOVER_DELAY);
        let grace = self.left_at.is_some_and(|t| now.duration_since(t) < LEAVE_GRACE);
        let open = (self.hovered && (hover_open || self.clicked || self.kind == Kind::Expanded)) || grace;
        // Aviso que chegou com a ilha aberta (ex.: volume pela rodinha) passa na frente.
        let fresh_popup = self.popup.as_ref().is_some_and(|(p, until)| *until > now + p.duration() - Duration::from_millis(1500));
        if self.popup.is_some() && (!open || fresh_popup) {
            Kind::Popup
        } else if open {
            Kind::Expanded
        } else if self.has_media && (self.media_playing || self.paused_recently(now)) {
            Kind::Compact
        } else if self.timer.is_some() || self.conversion_active() {
            Kind::Compact
        } else {
            Kind::Idle
        }
    }

    /// Avança a animação. Devolve `true` se algo mudou de alvo.
    pub fn update(&mut self, now: Instant) -> bool {
        let popup_changed = self.advance_popup(now);
        if self.left_at.is_some_and(|t| now.duration_since(t) >= LEAVE_GRACE) {
            self.left_at = None;
            self.agents_panel = false;
        }
        if self.paused_at.is_some_and(|t| now.duration_since(t) >= PAUSE_LINGER) {
            self.paused_at = None;
        }
        let kind = if self.agents_panel { Kind::Expanded } else { self.wanted_kind(now) };
        let mut content = self.content();
        if kind == Kind::Compact {
            content.media = self.compact_media();
        }
        let (tw, th) = size_of(kind, content);
        let changed = popup_changed || kind != self.kind || tw != self.w.target || th != self.h.target;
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
        // Nos cantos e nas laterais, a ilha cresce a partir da borda (com uma folga pequena).
        let a = self.pos.anchor();
        let gap = if a == 0.5 { 0.0 } else if self.pos.side() { 0.0 } else { TOP * 2.0 * scale };
        let x = (gap + (win_w - w - 2.0 * gap) * a).round();
        if self.notch && !self.pos.side() && !self.below_bar {
            // Notch: a forma sobe além da borda da tela; os cantos de cima ficam escondidos.
            let r = self.corner_radius() * scale;
            return ShapeRect { x, y: -r.round(), w: w.round(), h: (h + r).round() };
        }
        if self.pos.side() {
            // Lateral: a forma passa da borda da tela (só o lado de dentro fica arredondado).
            let r = self.corner_radius() * scale;
            let x = if a == 0.0 { -r.round() } else { (win_w - w).round() };
            return ShapeRect { x, y: 0.0, w: (w + r).round(), h: h.round() };
        }
        // A linha fina encosta no topo da tela (fácil de achar com o mouse); maior, desce até TOP.
        let top = TOP * ((self.h.value - 5.0) / 25.0).clamp(0.0, 1.0);
        ShapeRect { x, y: (top * scale).round(), w: w.round(), h: h.round() }
    }

    /// Parte visível da forma (no notch, sem o pedaço escondido acima da tela).
    pub fn visible(&self, win_w: f32, scale: f32) -> ShapeRect {
        let s = self.shape(win_w, scale);
        let s = if s.y < 0.0 { ShapeRect { y: 0.0, h: s.h + s.y, ..s } } else { s };
        if s.x < 0.0 { ShapeRect { x: 0.0, w: s.w + s.x, ..s } } else if s.x + s.w > win_w { ShapeRect { w: win_w - s.x, ..s } } else { s }
    }

    /// Raio dos cantos em DIP: pílula quando baixa, cantos maiores quando alta.
    pub fn corner_radius(&self) -> f32 {
        let h = self.h.value;
        if self.notch {
            // Notch: cantos de baixo mais discretos, como um recorte da tela.
            return if h <= 56.0 { h * 0.42 } else { (h * 0.42).min(20.0 + (h - 56.0) * 0.04) };
        }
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
        i.update(t0 + Duration::from_secs(1) + LEAVE_GRACE);
        assert_eq!(i.kind, Kind::Idle);
    }

    #[test]
    fn pending_popup_redraws_even_with_the_same_size() {
        let mut island = Island::new();
        let now = Instant::now();
        let first = Popup::Reminder { text: "Primeiro".into() };
        let second = Popup::Reminder { text: "Segundo".into() };
        island.show_popup(first.clone(), now);
        island.update(now);
        island.show_popup(second.clone(), now);
        assert_eq!(island.popup.as_ref().map(|(popup, _)| popup), Some(&first));

        let promoted_at = now + first.duration();
        assert!(island.update(promoted_at));
        assert_eq!(island.popup, Some((second.clone(), promoted_at + second.duration())));
    }

    #[test]
    fn volume_is_immediate_and_returns_to_the_interrupted_notice() {
        let mut island = Island::new();
        let now = Instant::now();
        let reminder = Popup::Reminder { text: "Lembrete".into() };
        let later = Popup::TimerDone { minutes: 2 };
        let volume = Popup::Volume { level: 0.5, muted: false };
        island.show_popup(reminder.clone(), now);
        island.show_popup(later.clone(), now);
        island.show_popup(volume.clone(), now);
        assert_eq!(island.popup, Some((volume.clone(), now + volume.duration())));

        let resumed_at = now + volume.duration();
        island.update(resumed_at);
        assert_eq!(island.popup, Some((reminder.clone(), resumed_at + reminder.duration())));
        island.update(resumed_at + reminder.duration());
        assert_eq!(island.popup.as_ref().map(|(popup, _)| popup), Some(&later));
    }

    #[test]
    fn pending_notifications_keep_only_the_latest_when_the_queue_fills() {
        let mut island = Island::new();
        let now = Instant::now();
        let first = Popup::TimerDone { minutes: 0 };
        island.show_popup(first.clone(), now);
        for minutes in 1..=MAX_PENDING_POPUPS as u32 + 1 {
            island.show_popup(Popup::TimerDone { minutes }, now);
        }
        assert_eq!(island.pending_popups.len(), MAX_PENDING_POPUPS);
        island.update(now + first.duration());
        assert!(matches!(island.popup, Some((Popup::TimerDone { minutes: 2 }, _))));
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
        assert_eq!(i.next_deadline(), None);
    }

    #[test]
    fn agents_keep_their_indicator_after_music_pauses() {
        let mut i = Island::new();
        let now = Instant::now();
        i.agents_working = 2;
        i.agents_waiting = 1;
        i.set_media(true, true, now);
        i.update(now);
        assert!(i.compact_media());
        i.set_media(true, false, now);
        i.update(now + PAUSE_LINGER);
        assert_eq!(i.kind, Kind::Idle);
        assert_eq!(i.indicators(), 1);
        assert!(!i.compact_media());
        assert_eq!(i.agent_summary(), "2 trabalhando · 1 aguardando");
    }

    #[test]
    fn leaving_has_grace_and_click_mode_needs_click() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.set_hovered(true, t0);
        i.update(t0 + HOVER_DELAY);
        assert_eq!(i.kind, Kind::Expanded);
        let t1 = t0 + Duration::from_secs(1);
        i.set_hovered(false, t1);
        i.update(t1 + Duration::from_millis(100));
        assert_eq!(i.kind, Kind::Expanded, "folga ao sair");
        i.update(t1 + LEAVE_GRACE + Duration::from_millis(1));
        assert_eq!(i.kind, Kind::Idle);

        let mut c = Island::new();
        c.open_on_click_only = true;
        c.set_hovered(true, t0);
        c.update(t0 + Duration::from_secs(2));
        assert_eq!(c.kind, Kind::Idle, "modo clique não abre só com o mouse");
        c.open_now();
        c.update(t0 + Duration::from_secs(2));
        assert_eq!(c.kind, Kind::Expanded);
    }

    #[test]
    fn timer_shows_compact_and_notch_hides_top_corners() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.timer = Some((t0 + Duration::from_secs(60), Duration::from_secs(60)));
        i.update(t0);
        assert_eq!(i.kind, Kind::Compact);
        i.notch = true;
        let s = i.shape(560.0, 1.0);
        assert!(s.y < 0.0);
        let v = i.visible(560.0, 1.0);
        assert_eq!(v.y, 0.0);
        assert!((v.h - i.h.value).abs() < 1.0);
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

    #[test]
    fn background_conversion_shows_compact_without_idle_deadline() {
        let mut i = Island::new();
        let t0 = Instant::now();
        assert_eq!(i.kind, Kind::Idle);
        assert_eq!(i.next_deadline(), None);

        assert!(i.start_conversion(ConvProgress { job: 1, label: "MP4", verb: false, permille: 0 }));
        assert!(i.update(t0));
        assert_eq!(i.kind, Kind::Compact);
        assert_eq!(i.next_deadline(), None);

        assert!(i.update_conversion(1, 450));
        assert_eq!(i.active_conversion().map(|c| c.percent()), Some(45));
        assert!(!i.update_conversion(1, 450));
        assert!(!i.update_conversion(1, 451));

        assert!(i.finish_conversion(1));
        assert!(i.update(t0));
        assert_eq!(i.kind, Kind::Idle);
        assert_eq!(i.next_deadline(), None);
    }

    #[test]
    fn finished_or_regressed_conversion_events_are_ignored() {
        let mut i = Island::new();
        assert!(i.start_conversion(ConvProgress { job: 1, label: "PDF", verb: false, permille: 600 }));
        // Regressão de progresso é ignorada.
        assert!(!i.update_conversion(1, 400));
        assert_eq!(i.active_conversion().map(|c| c.permille), Some(600));

        // Job concluído não pode ressurgir por evento atrasado.
        assert!(i.finish_conversion(1));

        assert!(!i.update_conversion(1, 800));
        assert_eq!(i.active_conversion(), None);

        // Progresso órfão sem job iniciado não cria indicador.
        assert!(!i.update_conversion(99, 500));
        assert_eq!(i.active_conversion(), None);
    }

    #[test]
    fn multiple_background_jobs_fall_back_to_previous_active_job() {
        let mut i = Island::new();
        let t0 = Instant::now();
        assert!(i.start_conversion(ConvProgress { job: 1, label: "MP4", verb: false, permille: 200 }));
        assert!(i.start_conversion(ConvProgress { job: 2, label: "Extrair", verb: true, permille: 0 }));
        assert_eq!(i.conversion_count(), 2);
        assert_eq!(i.active_conversion().map(|c| c.job), Some(2));

        // Job 1 avança em silêncio atrás do job 2 (sem disparar redesenho do topo).
        assert!(!i.update_conversion(1, 750));

        // Quando o job mais novo termina, a ilha volta a exibir o job 1 com o progresso atual.
        assert!(i.finish_conversion(2));
        assert_eq!(i.conversion_count(), 1);
        assert_eq!(i.active_conversion(), Some(ConvProgress { job: 1, label: "MP4", verb: false, permille: 750 }));

        // Com mídia tocando, a conversão passa para o indicador lateral.
        i.set_media(true, true, t0);
        i.update(t0);
        assert!(i.compact_media());
        assert_eq!(i.indicators(), 1);

        assert!(i.finish_conversion(1));
        assert_eq!(i.indicators(), 0);
        assert_eq!(i.active_conversion(), None);
    }
}
