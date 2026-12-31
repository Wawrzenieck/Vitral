//! Estado e formato da ilha dinâmica.
//!
//! A ilha muda de tamanho conforme o que tem para mostrar. O tamanho anima com
//! molas e o conteúdo novo aparece com um esmaecimento curto.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use vitral_glass::ShapeRect;
use vitral_ui::Spring;

use crate::activity::{Task, TaskKind};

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
    /// Lembrete na hora marcada (`items`: os textos, para Adiar).
    Reminder { text: String, items: Vec<String> },
    /// Reunião com chamada de vídeo começando: botões "Entrar" e "Agora não".
    Meeting { title: String, when: String, link: String },
    /// A tecla do microfone ligou ou desligou o mudo.
    Mic { muted: bool, name: String },
    /// Notificação de outro app (lida do balão do Windows) ou app usando o microfone (`mic`).
    /// `icon`: chave do ícone do app já carregado (vazia = sem ícone).
    Notice { app: String, title: String, body: String, mic: bool, icon: String },
    /// Caps Lock ou Num Lock mudou.
    Lock { caps: bool, on: bool },
    /// Pendrive ou disco externo conectado/removido (letra da unidade).
    Drive { letter: char, label: String, connected: bool },
    /// Bateria fraca num periférico (mouse, teclado, fone).
    LowBattery { name: String, percent: u8 },
    /// Aviso de uma regra do Vitral Flow (clique abre o arquivo, se houver).
    Flow { title: String, text: String, path: Option<std::path::PathBuf> },
    /// Um agente de IA pede permissão: botões Permitir e Negar (`cut`: o pedido não coube inteiro).
    Ask { id: u64, name: String, project: String, kind: crate::ask::Kind, lines: Vec<String>, cut: bool },
    /// Imagem baixada: botões Converter e Organizar.
    Offer { path: std::path::PathBuf, name: String },
}

impl Popup {
    /// Controles diretos e bateria fraca dão retorno sem esperar outros avisos.
    fn immediate(&self) -> bool {
        matches!(self, Self::Volume { .. } | Self::Brightness { .. } | Self::Mic { .. } | Self::Lock { .. } | Self::Battery { low: true, .. })
    }

    /// Tem botões: não some nem vira a ilha aberta só porque o mouse passou por cima.
    fn has_buttons(&self) -> bool {
        matches!(self, Self::Reminder { .. } | Self::Meeting { .. } | Self::Offer { .. } | Self::Ask { .. })
    }

    pub fn duration(&self) -> Duration {
        match self {
            Popup::Ask { .. } => crate::ask::WAIT,
            Popup::Volume { .. } | Popup::Brightness { .. } => Duration::from_millis(1600),
            Popup::Device { .. } => Duration::from_millis(3500),
            Popup::Agent { working: true, .. } => Duration::from_millis(2500),
            Popup::Agent { .. } => Duration::from_millis(5000),
            Popup::Battery { low: true, .. } => Duration::from_millis(5000),
            Popup::Battery { .. } => Duration::from_millis(2500),
            Popup::TimerDone { .. } => Duration::from_millis(8000),
            Popup::Pomodoro { .. } => Duration::from_millis(6000),
            Popup::Reminder { .. } => Duration::from_millis(20000),
            Popup::Meeting { .. } => Duration::from_millis(40000),
            Popup::Mic { .. } => Duration::from_millis(1800),
            Popup::Lock { .. } => Duration::from_millis(1400),
            Popup::Notice { mic: true, .. } => Duration::from_millis(3500),
            Popup::Notice { .. } => Duration::from_millis(6000),
            Popup::Drive { connected: true, .. } => Duration::from_millis(5000),
            Popup::Drive { .. } => Duration::from_millis(2500),
            Popup::LowBattery { .. } => Duration::from_millis(6000),
            Popup::Flow { .. } => Duration::from_millis(6000),
            Popup::Offer { .. } => Duration::from_millis(9000),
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

/// Uma atividade que a ilha pode mostrar (várias ao mesmo tempo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActKey {
    Media,
    Timer,
    Conv(u64),
    Task(TaskKind, u64),
    Stopwatch(u32),
    /// Chamada em andamento (um app usando o microfone há algum tempo).
    Call,
    Event,
    /// Agentes de IA (só como linha da ilha aberta com música; sem música, a tela inicial já lista).
    Agents,
}

/// Microfone em uso por menos que isso não vira chamada (ditado por voz, teste de som).
pub const CALL_MIN: Duration = Duration::from_secs(10);

/// Duração da entrada suave de uma atividade nova (linha ou etiqueta).
pub const APPEAR: Duration = Duration::from_millis(220);

/// Qual grupo de atividades aparece primeiro na pílula.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Media,
    Progress,
    Time,
}

impl Priority {
    pub const ALL: [Priority; 3] = [Priority::Media, Priority::Progress, Priority::Time];
    pub fn key(self) -> &'static str {
        match self {
            Priority::Media => "musica",
            Priority::Progress => "progresso",
            Priority::Time => "tempo",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Priority::Media => "Música primeiro",
            Priority::Progress => "Progresso primeiro",
            Priority::Time => "Tempo primeiro",
        }
    }
    pub fn from_key(k: Option<&str>) -> Priority {
        Priority::ALL.into_iter().find(|p| Some(p.key()) == k).unwrap_or(Priority::Media)
    }
}

/// Máximo de cronômetros ao mesmo tempo.
pub const MAX_STOPWATCHES: usize = 5;
/// Linhas de atividades na ilha aberta.
pub const MAX_ROWS: usize = 4;
/// Altura de cada linha de atividade (DIP).
pub const ROW_H: f32 = 36.0;
/// Largura da etiqueta da segunda atividade na pílula (DIP).
pub const CHIP_W: f32 = 82.0;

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

/// Abas da ilha aberta (a fileira de ícones no topo).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    /// Escolhe sozinha: música se houver, senão o início.
    Auto,
    Music,
    Home,
    /// Atalhos de links (textos, playlists, vídeos, sites).
    Links,
    /// Notas escritas na própria ilha.
    Notes,
    Clips,
    Shelf,
    Controls,
    Audio,
}

impl Default for Tab {
    fn default() -> Self {
        Tab::Auto
    }
}

/// Pedido de permissão: altura sem as linhas do comando e altura de cada linha (DIP).
pub const ASK_BASE: f32 = 106.0;
pub const ASK_LINE: f32 = 16.0;

/// Altura da fileira de abas (DIP).
pub const TAB_H: f32 = 36.0;
/// Altura de cada linha das listas (avisos, copiados, prateleira, saídas de som).
pub const LIST_ROW: f32 = 40.0;
/// Altura da caixa de texto da aba de notas.
pub const NOTE_BOX: f32 = 104.0;
/// Quantas outras notas aparecem embaixo da caixa.
pub const NOTE_ROWS: usize = 3;
/// Quantas linhas as listas mostram.
pub const LIST_MAX: usize = 7;

pub struct Island {
    /// Aba escolhida na ilha aberta (volta a `Auto` quando ela fecha).
    pub tab: Tab,
    /// Quantas linhas a aba de lista atual tem (decide a altura).
    pub tab_rows: usize,
    /// Posição (DIP, a partir da esquerda da ilha) do tracinho da aba: desliza até a aba nova.
    pub tab_ind: Spring,
    /// Fica aberta mesmo sem o mouse em cima (escrevendo uma nota).
    pub hold: bool,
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
    /// Só com música: depois deste tempo vira a linha fina (`None` = nunca).
    pub tuck_after: Option<Duration>,
    /// A música que toca apareceu na ilha neste momento (começou ou mudou).
    media_since: Option<Instant>,
    /// Encolhida agora por causa disso.
    pub tucked: bool,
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
    /// Cópias, instalações e downloads em andamento (vindos de `activity`).
    pub tasks: Vec<Task>,
    /// Cronômetros: (número, início).
    pub stopwatches: Vec<(u32, Instant)>,
    /// Microfone em uso desde quando, e por qual app (cronômetro de chamada).
    pub call: Option<(Instant, String)>,
    next_stopwatch: u32,
    /// Próximo compromisso perto de começar: (título, horário).
    pub event: Option<(String, String)>,
    /// Caps Lock ligado (indicador na pílula).
    pub caps: bool,
    /// Atividade escolhida com Shift + rodinha (vale até ela acabar).
    pub focus: Option<ActKey>,
    /// Atividade fixada (fica na frente das outras).
    pub pin: Option<ActKey>,
    pub priority: Priority,
    /// Nome do temporizador ("Temporizador", ou a fase do Pomodoro: "Foco restante"…).
    pub timer_label: &'static str,
    /// Quando cada atividade apareceu (para a entrada suave).
    appeared: Vec<(ActKey, Instant)>,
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
    /// Encolhida com música tocando: linha fina, mesmo com indicadores.
    tucked: bool,
    /// O aviso atual é uma notificação (duas linhas, mais largo).
    notice: bool,
    /// Linhas do pedido de permissão que está na tela.
    ask: Option<usize>,
    /// O que a pílula mostra primeiro e se há uma segunda atividade ao lado.
    primary: Option<ActKey>,
    chip: bool,
    /// Linhas de atividades na ilha aberta.
    rows: usize,
    /// Aba mostrada na ilha aberta e quantas linhas a lista dela tem.
    view: Tab,
    tab_rows: usize,
}

fn size_of(kind: Kind, c: Content) -> (f32, f32) {
    let extra = c.indicators as f32 * 22.0;
    match kind {
        Kind::Idle if c.tucked => (110.0, 5.0),
        Kind::Idle if c.slim && c.indicators == 0 => (110.0, 5.0),
        Kind::Idle => (120.0 + extra, 30.0),
        Kind::Compact => {
            let chip = if c.chip { CHIP_W } else { 0.0 };
            let base = match c.primary {
                Some(ActKey::Media) if c.lyrics => 320.0,
                Some(ActKey::Media) => 230.0,
                Some(ActKey::Timer | ActKey::Stopwatch(_)) | None => 124.0,
                Some(_) => 200.0,
            };
            (base + chip + extra, 34.0)
        }
        Kind::Popup if c.ask.is_some() => (468.0, ASK_BASE + c.ask.unwrap_or(1) as f32 * ASK_LINE),
        Kind::Popup if c.notice => (440.0, 62.0),
        Kind::Popup => (320.0, 50.0),
        Kind::Expanded if c.agents_panel => (430.0, 108.0 + c.agents.min(AGENT_PAGE) as f32 * 46.0),
        Kind::Expanded => {
            let (w, h) = match c.view {
                Tab::Links | Tab::Clips | Tab::Shelf | Tab::Audio => (440.0, 16.0 + c.tab_rows.clamp(1, LIST_MAX) as f32 * LIST_ROW),
                Tab::Controls => (440.0, 132.0),
                Tab::Notes => (440.0, NOTE_BOX + 12.0 + c.tab_rows.clamp(1, NOTE_ROWS + 1) as f32 * LIST_ROW),
                _ => {
                    let rows = if c.rows > 0 { 6.0 + c.rows.min(MAX_ROWS) as f32 * ROW_H } else { 0.0 };
                    let (w, h) = if c.view == Tab::Music && c.lyrics {
                        (440.0, 228.0)
                    } else if c.view == Tab::Music {
                        (440.0, 176.0)
                    } else {
                        (440.0, 124.0 + c.agents.min(3) as f32 * 26.0)
                    };
                    (w, h + rows)
                }
            };
            (w, h + TAB_H)
        }
    }
}

impl Island {
    pub fn new() -> Self {
        let (w, h) = size_of(Kind::Idle, Content::default());
        Self {
            tab: Tab::Auto,
            tab_rows: 0,
            tab_ind: Spring::new(0.0, 0.28, 0.9).with_epsilon(0.05),
            hold: false,
            w: Spring::new(w, 0.40, 0.84).with_epsilon(0.05),
            h: Spring::new(h, 0.40, 0.88).with_epsilon(0.05),
            fade: Spring::new(1.0, 0.26, 1.0).with_epsilon(0.002),
            kind: Kind::Idle,
            hovered: false,
            hover_since: None,
            popup: None,
            pending_popups: VecDeque::new(),
            has_media: false,
            has_lyrics: false,
            slim_idle: false,
            tuck_after: None,
            media_since: None,
            tucked: false,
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
            tasks: Vec::new(),
            stopwatches: Vec::new(),
            call: None,
            next_stopwatch: 1,
            event: None,
            caps: false,
            focus: None,
            pin: None,
            priority: Priority::Media,
            timer_label: "Temporizador",
            appeared: Vec::new(),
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
            tucked: self.tucked,
            notice: matches!(self.popup, Some((Popup::Notice { .. } | Popup::Flow { .. } | Popup::Offer { .. } | Popup::Reminder { .. } | Popup::Meeting { .. }, _))),
            ask: match &self.popup {
                Some((Popup::Ask { lines, .. }, _)) => Some(lines.len()),
                _ => None,
            },
            primary: None,
            chip: false,
            rows: self.rows().len(),
            view: self.view(),
            tab_rows: self.tab_rows,
        }
    }

    /// A aba que aparece de verdade (resolve "automática" e música sem nada tocando).
    pub fn view(&self) -> Tab {
        match self.tab {
            Tab::Auto | Tab::Music if self.has_media => Tab::Music,
            Tab::Auto | Tab::Music => Tab::Home,
            t => t,
        }
    }

    /// Todas as atividades, na ordem em que aparecem (a primeira vai na pílula).
    pub fn activities(&self) -> Vec<ActKey> {
        let media: Vec<ActKey> = if self.compact_media() { vec![ActKey::Media] } else { Vec::new() };
        let mut time: Vec<ActKey> = Vec::new();
        if self.call_shown(Instant::now()) {
            time.push(ActKey::Call);
        }
        if self.timer.is_some() {
            time.push(ActKey::Timer);
        }
        time.extend(self.stopwatches.iter().map(|(id, _)| ActKey::Stopwatch(*id)));
        if self.event.is_some() {
            time.push(ActKey::Event);
        }
        let mut progress: Vec<ActKey> = self.conversions.iter().rev().map(|c| ActKey::Conv(c.job)).collect();
        progress.extend(self.tasks.iter().map(|t| ActKey::Task(t.kind, t.id)));
        let groups = match self.priority {
            Priority::Media => [media, time, progress],
            Priority::Progress => [progress, media, time],
            Priority::Time => [time, media, progress],
        };
        let mut v: Vec<ActKey> = groups.into_iter().flatten().collect();
        for k in [self.pin, self.focus].into_iter().flatten() {
            if let Some(i) = v.iter().position(|x| *x == k) {
                let k = v.remove(i);
                v.insert(0, k);
            }
        }
        v
    }

    /// A chamada já passou do tempo mínimo para aparecer?
    pub fn call_shown(&self, now: Instant) -> bool {
        self.call.as_ref().is_some_and(|(s, _)| now.saturating_duration_since(*s) >= CALL_MIN)
    }

    /// O microfone começou ou parou de ser usado (`app` = quem usa).
    pub fn set_call(&mut self, app: Option<&str>, now: Instant) {
        match (app, &mut self.call) {
            (Some(a), Some((_, name))) => {
                if name != a {
                    *name = a.to_string();
                }
            }
            (Some(a), None) => self.call = Some((now, a.to_string())),
            (None, _) => self.call = None,
        }
    }

    /// Linhas da ilha aberta: as atividades que a parte de cima não mostra.
    pub fn rows(&self) -> Vec<ActKey> {
        let home = self.view() != Tab::Music;
        let mut v: Vec<ActKey> = self.activities().into_iter().filter(|k| *k != ActKey::Media && !(home && *k == ActKey::Timer)).collect();
        if !home && self.agents_active() {
            v.insert(v.len().min(MAX_ROWS - 1), ActKey::Agents);
        }
        v.truncate(MAX_ROWS);
        v
    }

    /// Opacidade da entrada suave (0 → 1 em `APPEAR`).
    pub fn appear(&self, k: ActKey, now: Instant) -> f32 {
        self.appeared
            .iter()
            .find(|(x, _)| *x == k)
            .map_or(1.0, |(_, t)| (now.saturating_duration_since(*t).as_secs_f32() / APPEAR.as_secs_f32()).clamp(0.0, 1.0))
    }

    fn track_appearances(&mut self, now: Instant) {
        let mut keys = self.activities();
        keys.extend(self.rows());
        self.appeared.retain(|(k, _)| keys.contains(k));
        for k in keys {
            if !self.appeared.iter().any(|(x, _)| *x == k) {
                self.appeared.push((k, now));
            }
        }
    }

    fn appearing(&self, now: Instant) -> bool {
        self.appeared.iter().any(|(_, t)| now.saturating_duration_since(*t) < APPEAR)
    }

    pub fn task(&self, kind: TaskKind, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.kind == kind && t.id == id)
    }

    pub fn conversion(&self, job: u64) -> Option<ConvProgress> {
        self.conversions.iter().find(|c| c.job == job).copied()
    }

    /// Esquece escolhas de atividades que já acabaram.
    fn prune_choices(&mut self) {
        let acts = self.activities();
        if self.focus.is_some_and(|k| !acts.contains(&k)) {
            self.focus = None;
        }
        if self.pin.is_some_and(|k| !acts.contains(&k)) {
            self.pin = None;
        }
    }

    /// Shift + rodinha: passa para a próxima (ou anterior) atividade.
    pub fn cycle(&mut self, forward: bool) -> bool {
        let shown = self.activities();
        if shown.len() < 2 {
            return false;
        }
        // Gira na ordem "natural" (sem a escolha atual na frente), para ser previsível.
        let (focus, pin) = (self.focus.take(), self.pin.take());
        let natural = self.activities();
        self.pin = pin;
        let current = focus.or(shown.first().copied());
        let i = current.and_then(|c| natural.iter().position(|x| *x == c)).unwrap_or(0);
        let n = natural.len();
        let next = if forward { (i + 1) % n } else { (i + n - 1) % n };
        self.focus = Some(natural[next]);
        true
    }

    /// Fixa (ou solta) uma atividade.
    pub fn toggle_pin(&mut self, k: ActKey) {
        self.pin = if self.pin == Some(k) { None } else { Some(k) };
        self.focus = None;
    }

    /// Começa um cronômetro novo (até `MAX_STOPWATCHES`).
    pub fn add_stopwatch(&mut self, now: Instant) -> bool {
        if self.stopwatches.len() >= MAX_STOPWATCHES {
            return false;
        }
        let id = self.next_stopwatch;
        self.next_stopwatch += 1;
        self.stopwatches.push((id, now));
        true
    }

    pub fn remove_stopwatch(&mut self, id: u32) {
        self.stopwatches.retain(|(x, _)| *x != id);
        self.prune_choices();
    }

    /// Número mostrado do cronômetro (1, 2, 3… na ordem em que estão).
    pub fn stopwatch_number(&self, id: u32) -> usize {
        self.stopwatches.iter().position(|(x, _)| *x == id).map_or(0, |i| i + 1)
    }

    /// Tempo que falta no temporizador (None se parado).
    pub fn timer_left(&self, now: Instant) -> Option<Duration> {
        self.timer.map(|(end, _)| end.saturating_duration_since(now))
    }

    pub fn active_conversion(&self) -> Option<ConvProgress> {
        self.conversions.last().copied()
    }

    #[cfg(test)]
    pub fn conversion_count(&self) -> usize {
        self.conversions.len()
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

    /// Ícones pequenos na pílula: câmera, microfone, agente e Caps Lock.
    pub fn indicators(&self) -> u32 {
        self.camera as u32 + self.mic as u32 + self.agents_active() as u32 + self.caps as u32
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
        if !(has && playing) {
            self.media_since = None;
        } else if self.media_since.is_none() {
            self.media_since = Some(now);
        }
        if playing || !has {
            self.paused_at = None;
        }
        self.has_media = has;
        self.media_playing = has && playing;
    }

    /// Outra música começou: a ilha volta a aparecer por um tempo.
    pub fn media_changed(&mut self, now: Instant) {
        if self.media_playing {
            self.media_since = Some(now);
        }
    }

    /// Só há música tocando e ela já ficou à mostra o bastante? Outra atividade, câmera ou
    /// microfone em uso e música fixada (botão do meio) mantêm a ilha à mostra.
    fn tucks(&self, now: Instant) -> bool {
        let (Some(after), Some(since)) = (self.tuck_after, self.media_since) else { return false };
        // Aberta só por clique: parar o mouse na linha mostra a música.
        let asked = self.open_on_click_only && self.hover_since.is_some_and(|s| now.saturating_duration_since(s) >= HOVER_DELAY);
        self.media_playing
            && now.saturating_duration_since(since) >= after
            && !asked
            && !self.camera
            && !self.mic
            && self.pin != Some(ActKey::Media)
            && self.activities() == [ActKey::Media]
    }

    fn paused_recently(&self, now: Instant) -> bool {
        self.paused_at.is_some_and(|t| now.duration_since(t) < PAUSE_LINGER)
    }

    pub fn show_popup(&mut self, popup: Popup, now: Instant) {
        // Um pedido de permissão passa na frente dos avisos (menos de outro pedido).
        let ask = matches!(popup, Popup::Ask { .. }) && !matches!(self.popup, Some((Popup::Ask { .. }, _)));
        if popup.immediate() || ask {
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
            // Pedidos de permissão vão para o começo da fila, na ordem em que chegaram.
            if matches!(popup, Popup::Ask { .. }) {
                let i = self.pending_popups.iter().take_while(|p| matches!(p, Popup::Ask { .. })).count();
                self.pending_popups.insert(i, popup);
            } else {
                self.pending_popups.push_back(popup);
            }
        }
    }

    fn set_popup(&mut self, popup: Popup, now: Instant) {
        let until = now + popup.duration();
        self.popup = Some((popup, until));
    }

    /// Tira os pedidos de permissão que não estão mais esperando (os números em `open` ficam).
    pub fn keep_asks(&mut self, open: &[u64], now: Instant) {
        let gone = |p: &Popup| matches!(p, Popup::Ask { id, .. } if !open.contains(id));
        self.pending_popups.retain(|p| !gone(p));
        if self.popup.as_ref().is_some_and(|(p, _)| gone(p)) {
            self.popup.as_mut().unwrap().1 = now;
            self.advance_popup(now);
        }
    }

    /// Esse pedido está na tela ou na fila?
    pub fn has_ask(&self, id: u64) -> bool {
        self.popup.iter().map(|(p, _)| p).chain(&self.pending_popups).any(|p| matches!(p, Popup::Ask { id: x, .. } if *x == id))
    }

    /// Há quanto tempo o aviso atual está na tela.
    pub fn popup_age(&self, now: Instant) -> Duration {
        self.popup.as_ref().map_or(Duration::ZERO, |(p, until)| p.duration().saturating_sub(until.saturating_duration_since(now)))
    }

    /// Até quando o aviso atual passa na frente da ilha aberta (`None` = até ele acabar).
    fn popup_front_until(&self) -> Option<Instant> {
        let (p, until) = self.popup.as_ref()?;
        if p.has_buttons() && !self.clicked { None } else { Some(*until - p.duration() + Duration::from_millis(1500)) }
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
                let mut t = Some(since + HOVER_DELAY);
                // O mouse já esperou, mas um aviso está na frente: a ilha só abre depois dele.
                if self.popup.is_some() && since.elapsed() >= HOVER_DELAY {
                    t = self.popup_front_until();
                }
                if let Some(t) = t {
                    d = Some(d.map_or(t, |x| x.min(t)));
                }
            }
        }
        if let (Some(after), Some(since)) = (self.tuck_after, self.media_since) {
            // Hora de encolher; ou o mouse parado na linha, com a ilha aberta só por clique.
            let t = if !self.tucked { Some(since + after) } else { self.hover_since.filter(|_| self.open_on_click_only).map(|s| s + HOVER_DELAY) };
            if let Some(t) = t.filter(|t| *t > Instant::now()) {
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
        // Cronômetros e chamada na tela: redesenha quando o segundo mostrado muda.
        let now = Instant::now();
        if let Some((start, _)) = &self.call {
            if !self.call_shown(now) {
                let t = *start + CALL_MIN;
                d = Some(d.map_or(t, |x| x.min(t)));
            }
        }
        if matches!(self.kind, Kind::Compact | Kind::Expanded) {
            let starts = self.stopwatches.first().map(|(_, s)| *s).into_iter().chain(self.call.as_ref().filter(|_| self.call_shown(now)).map(|(s, _)| *s));
            for start in starts {
                let frac = now.saturating_duration_since(start).as_secs_f64().fract();
                let t = now + Duration::from_secs_f64((1.0 - frac).max(0.002)) + Duration::from_millis(2);
                d = Some(d.map_or(t, |x| x.min(t)));
            }
        }
        d
    }

    fn wanted_kind(&self, now: Instant) -> Kind {
        if self.pinned || self.hold {
            return Kind::Expanded;
        }
        let hover_open = !self.open_on_click_only && self.hover_since.is_some_and(|s| now.duration_since(s) >= HOVER_DELAY);
        let grace = self.left_at.is_some_and(|t| now.duration_since(t) < LEAVE_GRACE);
        let open = (self.hovered && (hover_open || self.clicked || self.kind == Kind::Expanded)) || grace;
        // Aviso que chegou com a ilha aberta (ex.: volume pela rodinha) passa na frente.
        // Os que têm botões ficam até o fim, para dar tempo de clicar.
        let fresh_popup = self.popup.is_some() && self.popup_front_until().is_none_or(|t| now < t);
        if self.popup.is_some() && (!open || fresh_popup) {
            Kind::Popup
        } else if open {
            Kind::Expanded
        } else if self.tucks(now) {
            Kind::Idle
        } else if self.has_media && (self.media_playing || self.paused_recently(now)) {
            Kind::Compact
        } else if !self.activities().is_empty() {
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
        self.prune_choices();
        self.track_appearances(now);
        let kind = if self.agents_panel { Kind::Expanded } else { self.wanted_kind(now) };
        self.tucked = kind == Kind::Idle && self.tucks(now);
        let mut content = self.content();
        if kind == Kind::Compact {
            content.media = self.compact_media();
            let acts = self.activities();
            content.primary = acts.first().copied();
            content.chip = acts.len() > 1;
        }
        if kind != Kind::Expanded {
            self.tab = Tab::Auto;
        }
        let (tw, th) = size_of(kind, content);
        let changed = popup_changed || kind != self.kind || tw != self.w.target || th != self.h.target;
        if kind != self.kind {
            self.kind = kind;
            self.fade.value = 0.0;
            self.fade.velocity = 0.0;
            self.fade.target = 1.0;
        } else if kind == Kind::Popup && popup_changed {
            // Um aviso da fila substitui outro: troca com um esmaecer curto em vez de pular.
            self.fade.value = self.fade.value.min(0.3);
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
        self.tab_ind.step(dt);
    }

    /// Troca de aba: o conteúdo novo entra esmaecendo (o tamanho anda sozinho pela mola).
    pub fn set_tab(&mut self, t: Tab) {
        if self.tab == t {
            return;
        }
        let before = self.view();
        self.tab = t;
        if self.view() != before {
            self.fade.value = self.fade.value.min(0.15);
            self.fade.velocity = 0.0;
            self.fade.target = 1.0;
        }
    }

    /// Opacidade do conteúdo: a forma muda primeiro e o conteúdo entra quando ela está quase do
    /// tamanho certo (abrindo ou fechando), em vez de aparecer espremido.
    pub fn content_alpha(&self) -> f32 {
        let off = |s: &Spring| (s.value - s.target).abs() / s.value.max(s.target).max(1.0);
        let left = off(&self.w).max(off(&self.h));
        let shape = 1.0 - ((left - 0.10) / 0.35).clamp(0.0, 1.0);
        (self.fade.value.clamp(0.0, 1.0) * shape * shape).clamp(0.0, 1.0)
    }

    /// Chega logo ao tamanho certo (ilha escondida: ninguém vê a animação).
    pub fn settle(&mut self) {
        self.w.snap(self.w.target);
        self.h.snap(self.h.target);
        self.fade.snap(1.0);
        self.tab_ind.snap(self.tab_ind.target);
    }

    pub fn is_animating(&self) -> bool {
        !(self.w.is_settled() && self.h.is_settled() && self.fade.is_settled() && self.tab_ind.is_settled()) || self.appearing(Instant::now())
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
    fn pedido_passa_na_frente_e_espera_o_mouse() {
        let ask = |id| Popup::Ask { id, name: "IA".into(), project: String::new(), kind: crate::ask::Kind::Shell, lines: vec!["ls".into()], cut: false };
        let t0 = Instant::now();
        let mut i = Island::new();
        i.show_popup(Popup::Reminder { text: "Chá".into(), items: Vec::new() }, t0);
        i.show_popup(ask(1), t0);
        i.show_popup(ask(2), t0);
        assert!(matches!(i.popup, Some((Popup::Ask { id: 1, .. }, _))) && i.has_ask(2));
        // Com o mouse em cima por muito tempo, os botões continuam lá.
        i.set_hovered(true, t0);
        i.update(t0 + Duration::from_secs(10));
        assert_eq!(i.kind, Kind::Popup);
        // Respondido o primeiro, vem o segundo; sem nenhum, volta o lembrete.
        i.keep_asks(&[2], t0 + Duration::from_secs(11));
        assert!(matches!(i.popup, Some((Popup::Ask { id: 2, .. }, _))));
        i.keep_asks(&[], t0 + Duration::from_secs(12));
        assert!(matches!(i.popup, Some((Popup::Reminder { .. }, _))));
        assert!(!i.has_ask(1) && !i.has_ask(2));
    }

    #[test]
    fn music_tucks_away_and_comes_back() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        let mut i = Island::new();
        i.set_media(true, true, t0);
        i.update(t0 + s(600));
        assert_eq!((i.kind, i.tucked), (Kind::Compact, false), "sem a opção, fica à mostra");
        i.tuck_after = Some(s(5));
        i.media_changed(t0);
        i.update(t0 + s(4));
        assert_eq!(i.kind, Kind::Compact);
        assert!(i.next_deadline().is_some_and(|d| d <= t0 + s(5)), "acorda na hora de encolher");
        i.update(t0 + s(5));
        assert_eq!((i.kind, i.tucked, i.h.target), (Kind::Idle, true, 5.0));
        // Repetir o mesmo estado não traz de volta; outra música traz.
        i.set_media(true, true, t0 + s(20));
        i.update(t0 + s(20));
        assert!(i.tucked);
        i.media_changed(t0 + s(30));
        i.update(t0 + s(31));
        assert_eq!(i.kind, Kind::Compact);
        // Passar o mouse abre; ao sair, volta direto para a linha.
        i.update(t0 + s(40));
        i.set_hovered(true, t0 + s(41));
        i.update(t0 + s(41));
        assert!(i.tucked, "só passar pela borda não abre");
        i.update(t0 + s(42));
        assert_eq!(i.kind, Kind::Expanded);
        i.set_hovered(false, t0 + s(50));
        i.update(t0 + s(51));
        assert!(i.tucked);
        // Um aviso aparece normalmente e a linha volta depois.
        i.show_popup(Popup::Volume { level: 0.5, muted: false }, t0 + s(60));
        i.update(t0 + s(60));
        assert_eq!(i.kind, Kind::Popup);
        i.update(t0 + s(63));
        assert!(i.tucked);
        // Microfone em uso, temporizador ou música fixada: fica à mostra.
        i.mic = true;
        i.update(t0 + s(64));
        assert!(!i.tucked);
        i.mic = false;
        i.timer = Some((t0 + s(900), s(900)));
        i.update(t0 + s(65));
        assert_eq!(i.kind, Kind::Compact);
        i.timer = None;
        i.toggle_pin(ActKey::Media);
        i.update(t0 + s(66));
        assert_eq!(i.kind, Kind::Compact);
        i.toggle_pin(ActKey::Media);
        // Pausar mostra a ilha por um instante, como antes.
        i.set_media(true, false, t0 + s(70));
        i.update(t0 + s(70));
        assert_eq!((i.kind, i.tucked), (Kind::Compact, false));
    }

    #[test]
    fn click_only_island_shows_the_music_when_the_mouse_rests() {
        let t0 = Instant::now();
        let mut i = Island::new();
        i.open_on_click_only = true;
        i.tuck_after = Some(Duration::from_secs(3));
        i.set_media(true, true, t0);
        let t = t0 + Duration::from_secs(10);
        i.update(t);
        i.set_hovered(true, t);
        i.update(t);
        assert!(i.tucked);
        assert!(i.next_deadline().is_some_and(|d| d <= t + HOVER_DELAY));
        i.update(t + HOVER_DELAY);
        assert_eq!(i.kind, Kind::Compact);
        i.set_hovered(false, t + Duration::from_secs(1));
        i.update(t + Duration::from_secs(1));
        assert!(i.tucked);
    }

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
    fn conteudo_espera_a_forma_ao_abrir_e_ao_fechar() {
        let mut i = Island::new();
        i.fade.snap(1.0);
        i.w.snap(120.0);
        i.h.snap(30.0);
        assert_eq!(i.content_alpha(), 1.0);
        i.w.target = 380.0;
        i.h.target = 190.0;
        assert_eq!(i.content_alpha(), 0.0, "ainda pequena");
        while !(i.w.is_settled() && i.h.is_settled()) {
            i.w.step(1.0 / 60.0);
            i.h.step(1.0 / 60.0);
        }
        assert_eq!(i.content_alpha(), 1.0);
        i.h.target = 30.0;
        i.w.target = 120.0;
        assert_eq!(i.content_alpha(), 0.0, "o conteúdo some antes de encolher");
        i.settle();
        assert_eq!(i.content_alpha(), 1.0);
        assert!(!i.is_animating());
    }

    #[test]
    fn pending_popup_redraws_even_with_the_same_size() {
        let mut island = Island::new();
        let now = Instant::now();
        let first = Popup::Reminder { text: "Primeiro".into(), items: Vec::new() };
        let second = Popup::Reminder { text: "Segundo".into(), items: Vec::new() };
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
        let reminder = Popup::Reminder { text: "Lembrete".into(), items: Vec::new() };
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
        assert_eq!(i.activities(), vec![ActKey::Media, ActKey::Conv(1)]);

        assert!(i.finish_conversion(1));
        assert_eq!(i.activities(), vec![ActKey::Media]);
        assert_eq!(i.active_conversion(), None);
    }

    fn task(kind: TaskKind, id: u64) -> Task {
        Task { kind, id, label: "x".into(), detail: String::new(), permille: 500 }
    }

    #[test]
    fn activities_follow_priority_pin_and_focus() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.set_media(true, true, t0);
        i.tasks = vec![task(TaskKind::Download, 1), task(TaskKind::Copy, 2)];
        assert!(i.add_stopwatch(t0));
        let dl = ActKey::Task(TaskKind::Download, 1);
        let cp = ActKey::Task(TaskKind::Copy, 2);
        let sw = ActKey::Stopwatch(1);
        assert_eq!(i.activities(), vec![ActKey::Media, sw, dl, cp]);
        i.priority = Priority::Progress;
        assert_eq!(i.activities(), vec![dl, cp, ActKey::Media, sw]);
        i.priority = Priority::Time;
        assert_eq!(i.activities()[0], sw);

        // Shift + rodinha gira na ordem natural.
        i.priority = Priority::Media;
        assert!(i.cycle(true));
        assert_eq!(i.activities()[0], sw);
        assert!(i.cycle(true));
        assert_eq!(i.activities()[0], dl);
        assert!(i.cycle(false));
        assert_eq!(i.activities()[0], sw);

        // A fixada vence a escolhida; a escolha some quando a atividade acaba.
        i.toggle_pin(cp);
        assert_eq!(i.activities()[0], cp);
        i.tasks.retain(|t| t.id != 2);
        i.update(t0);
        assert_eq!(i.pin, None);
        assert_eq!(i.activities()[0], ActKey::Media);

        // Linhas da ilha aberta: sem a música (já aparece em cima).
        assert_eq!(i.rows(), vec![sw, dl]);
        i.remove_stopwatch(1);
        assert_eq!(i.rows(), vec![dl]);
    }

    #[test]
    fn agents_join_the_rows_with_music_and_new_rows_fade_in() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.set_media(true, true, t0);
        i.agents_working = 1;
        assert_eq!(i.rows(), vec![ActKey::Agents]);
        i.tasks = vec![task(TaskKind::Download, 1)];
        assert_eq!(i.rows(), vec![ActKey::Task(TaskKind::Download, 1), ActKey::Agents]);
        i.update(t0);
        assert_eq!(i.appear(ActKey::Agents, t0), 0.0);
        assert_eq!(i.appear(ActKey::Agents, t0 + APPEAR), 1.0);
        // Sem música, a tela inicial já lista os agentes.
        i.set_media(false, false, t0);
        assert!(!i.rows().contains(&ActKey::Agents));
    }

    #[test]
    fn progress_alone_keeps_the_island_compact_and_sized() {
        let mut i = Island::new();
        let t0 = Instant::now();
        i.update(t0);
        assert_ne!(i.kind, Kind::Compact);
        i.tasks = vec![task(TaskKind::Download, 1)];
        i.update(t0);
        assert_eq!(i.kind, Kind::Compact);
        let dl = Some(ActKey::Task(TaskKind::Download, 1));
        let one = size_of(Kind::Compact, Content { primary: dl, chip: false, ..i.content() });
        let two = size_of(Kind::Compact, Content { primary: dl, chip: true, ..i.content() });
        assert_eq!(two.0 - one.0, CHIP_W);
        let mut many = Island::new();
        for _ in 0..MAX_STOPWATCHES {
            assert!(many.add_stopwatch(t0));
        }
        assert!(!many.add_stopwatch(t0));
    }
}
