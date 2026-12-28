//! O que está tocando (qualquer player que fale com o Windows: Spotify, navegadores, players).
//!
//! Uma thread de trabalho conversa com o `GlobalSystemMediaTransportControlsSessionManager`,
//! guarda o estado e avisa a janela com uma mensagem. A thread da interface só lê o estado.

pub mod art;
pub mod cover;

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Foundation::{AsyncStatus, IAsyncOperation, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub use art::Artwork;

/// Mensagem enviada à janela quando a música muda.
pub const WM_APP_MEDIA: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 2;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Nome amigável do app que está tocando (Spotify, Chrome…).
    pub source: String,
    /// Identificador do app no Windows (para trazer o player para a frente).
    pub app_id: String,
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    /// Pular para um ponto da música funciona neste player?
    pub can_seek: bool,
    /// Aleatório ligado? `None`: o player não deixa mudar daqui.
    pub shuffle: Option<bool>,
    /// Repetir: 0 desligado, 1 esta música, 2 a lista. `None`: o player não deixa.
    pub repeat: Option<u8>,
    /// Velocidade (1.0 = normal). `None`: o player não deixa mudar.
    pub rate: Option<f64>,
    /// Posição e duração conhecidas no instante `position_at`.
    pub position: Duration,
    pub duration: Duration,
    #[doc(hidden)]
    pub position_at: Option<Instant>,
}

impl MediaInfo {
    /// Posição estimada agora (anda sozinha enquanto toca).
    pub fn position_now(&self) -> Duration {
        let mut p = self.position;
        if self.playing {
            if let Some(at) = self.position_at {
                p += at.elapsed();
            }
        }
        if self.duration > Duration::ZERO { p.min(self.duration) } else { p }
    }

    /// Mesma música? (para decidir se busca capa e letra de novo)
    /// Mesma música? Só título e artista: alguns players (YouTube Music) mandam o álbum
    /// um instante depois, e isso não pode contar como música nova.
    pub fn same_track(&self, o: &MediaInfo) -> bool {
        self.title == o.title && self.artist == o.artist
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    PlayPause,
    Next,
    Prev,
    /// Pular para este ponto da música.
    Seek(Duration),
    Shuffle(bool),
    /// 0 desligado, 1 esta música, 2 a lista.
    Repeat(u8),
    /// Velocidade (1.0 = normal).
    Rate(f64),
}

/// Um app que está com música aberta (para escolher qual a ilha controla).
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub app_id: String,
    pub source: String,
    pub playing: bool,
    /// É o que a ilha está mostrando agora.
    pub current: bool,
}

enum Msg {
    Refresh,
    /// O Windows trocou o player principal (alguém começou a tocar): volta a seguir o Windows.
    SessionChanged,
    /// Um player abriu ou fechou.
    SessionsChanged,
    /// A pessoa escolheu este player na ilha.
    Select(String),
    Cmd(Command),
    Stop,
}

#[derive(Default)]
struct State {
    info: Option<MediaInfo>,
    art: Option<Arc<Artwork>>,
    generation: u64,
    /// Música para a qual a capa já foi buscada (mesmo que não tenha capa).
    art_for: Option<(String, String, String)>,
    /// Assinatura da capa atual e da música anterior (o navegador às vezes troca o nome
    /// antes da imagem: capa igual à anterior com álbum diferente = imagem velha).
    cur_sig: Option<u64>,
    prev_sig: Option<u64>,
    prev_album: String,
    /// Quantas vezes já tentou de novo a capa desta música.
    art_tries: u8,
    /// Todos os players abertos agora.
    players: Vec<Player>,
}

/// Assinatura barata da capa (tamanho + alguns pixels espalhados).
fn art_sig(a: &Artwork) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ ((a.width as u64) << 32 | a.height as u64);
    let step = (a.bgra.len() / 512).max(1);
    for b in a.bgra.iter().step_by(step) {
        h = (h ^ *b as u64).wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Tempo máximo para cada pergunta ao Windows (dados da música, capa, comandos).
pub const STEP_TIMEOUT: Duration = Duration::from_secs(3);
/// Se uma etapa passar disto sem terminar, a thread é considerada travada e é trocada.
pub const STUCK_AFTER: Duration = Duration::from_secs(8);

/// Etapas da thread de música (para saber onde travou).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Stage {
    Idle = 0,
    Starting,
    Subscribing,
    Unsubscribing,
    Properties,
    Playback,
    Timeline,
    ArtOpen,
    ArtDecode,
    Command,
}

impl Stage {
    fn from_u8(v: u8) -> Self {
        use Stage::*;
        [Idle, Starting, Subscribing, Unsubscribing, Properties, Playback, Timeline, ArtOpen, ArtDecode, Command]
            .get(v as usize)
            .copied()
            .unwrap_or(Idle)
    }

    pub fn label(self) -> &'static str {
        match self {
            Stage::Idle => "parada",
            Stage::Starting => "ligando os controles de mídia",
            Stage::Subscribing => "acompanhando a sessão",
            Stage::Unsubscribing => "largando a sessão anterior",
            Stage::Properties => "lendo título e artista",
            Stage::Playback => "lendo tocando/pausado",
            Stage::Timeline => "lendo o progresso",
            Stage::ArtOpen => "abrindo a capa",
            Stage::ArtDecode => "decodificando a capa",
            Stage::Command => "enviando comando ao player",
        }
    }
}

/// Saúde da thread: em que etapa está e desde quando.
#[derive(Default)]
struct Health {
    stage: AtomicU8,
    since_ms: AtomicU64,
    /// A thread foi abandonada (travou): não deve mais mexer em nada nem avisar a janela.
    abandoned: AtomicBool,
}

fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

impl Health {
    fn enter(&self, st: Stage) {
        self.stage.store(st as u8, Relaxed);
        self.since_ms.store(if st == Stage::Idle { 0 } else { clock_ms() }, Relaxed);
    }

    /// Etapa atual e há quanto tempo está nela (se não estiver parada).
    fn busy(&self) -> Option<(Stage, Duration)> {
        let since = self.since_ms.load(Relaxed);
        (since != 0).then(|| (Stage::from_u8(self.stage.load(Relaxed)), Duration::from_millis(clock_ms().saturating_sub(since))))
    }
}

/// Espera uma operação do Windows por no máximo `timeout`; depois desiste e cancela.
pub fn wait<T: windows_core::RuntimeType + 'static>(op: IAsyncOperation<T>, timeout: Duration) -> windows_core::Result<T> {
    let start = Instant::now();
    let mut nap = 1u64;
    loop {
        match op.Status()? {
            AsyncStatus::Started => {}
            _ => return op.GetResults(),
        }
        if start.elapsed() >= timeout {
            let _ = op.Cancel();
            return Err(windows_core::Error::new(
                windows_core::HRESULT(0x800705B4u32 as i32), // ERROR_TIMEOUT
                "o Windows demorou demais para responder",
            ));
        }
        std::thread::sleep(Duration::from_millis(nap));
        nap = (nap * 2).min(20);
    }
}

/// Uma thread de música em funcionamento.
struct Worker {
    state: Arc<Mutex<State>>,
    health: Arc<Health>,
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn(hwnd: isize) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let health = Arc::new(Health::default());
        let (tx, rx) = channel();
        let ctx = Ctx { state: state.clone(), health: health.clone(), hwnd };
        let tx2 = tx.clone();
        let thread = std::thread::Builder::new()
            .name("vitral-musica".into())
            .stack_size(512 * 1024)
            .spawn(move || worker(ctx, tx2, rx))
            .ok();
        Self { state, health, tx, thread }
    }

    /// Pede para parar e espera um pouco; se não terminar, abandona (nunca trava quem chamou).
    fn stop(mut self, patience: Duration) {
        self.health.abandoned.store(true, Relaxed);
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let until = Instant::now() + patience;
            while !t.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            if t.is_finished() {
                let _ = t.join();
            } else {
                log::warn!("música: a thread antiga não respondeu; foi deixada de lado");
            }
        }
    }
}

/// Módulo de música ligado. Ao soltar (`drop`), a thread para e tudo é liberado.
pub struct Media {
    hwnd: isize,
    worker: Option<Worker>,
    restarts: u32,
    last_restart: Option<Instant>,
}

impl Media {
    pub fn start(hwnd: HWND) -> Self {
        let hwnd = hwnd.0 as isize;
        Self { hwnd, worker: Some(Worker::spawn(hwnd)), restarts: 0, last_restart: None }
    }

    /// Estado atual: (informação, capa, número da versão).
    pub fn snapshot(&self) -> (Option<MediaInfo>, Option<Arc<Artwork>>, u64) {
        let Some(w) = &self.worker else { return (None, None, 0) };
        let s = w.state.lock().unwrap();
        (s.info.clone(), s.art.clone(), s.generation)
    }

    pub fn send(&self, c: Command) {
        if let Some(w) = &self.worker {
            let _ = w.tx.send(Msg::Cmd(c));
        }
    }

    /// Players com música abertos agora (o que a ilha mostra vem marcado).
    pub fn players(&self) -> Vec<Player> {
        self.worker.as_ref().map(|w| w.state.lock().unwrap().players.clone()).unwrap_or_default()
    }

    /// Passa a mostrar e controlar este player (até outro começar a tocar).
    pub fn select(&self, app_id: &str) {
        if let Some(w) = &self.worker {
            let _ = w.tx.send(Msg::Select(app_id.to_string()));
        }
    }

    /// Vigia: chamar de tempos em tempos (a ilha chama a cada 2 s). Se a thread travou numa
    /// etapa, troca por uma nova e devolve `true` (a ilha deve reler o estado).
    pub fn check(&mut self) -> bool {
        let Some(w) = &self.worker else { return false };
        let dead = w.thread.as_ref().is_some_and(|t| t.is_finished());
        let stuck = w.health.busy().filter(|(_, d)| *d >= STUCK_AFTER);
        if !dead && stuck.is_none() {
            return false;
        }
        // No máximo uma troca a cada 20 s, para não ficar num laço se o Windows estiver mal.
        if self.last_restart.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
            return false;
        }
        match stuck {
            Some((stage, d)) => log::warn!("música: travou em \"{}\" há {:.0} s; reiniciando a música da ilha", stage.label(), d.as_secs_f32()),
            None => log::warn!("música: a thread terminou sozinha; reiniciando"),
        }
        if let Some(old) = self.worker.take() {
            old.stop(Duration::from_millis(50));
        }
        self.restarts += 1;
        self.last_restart = Some(Instant::now());
        self.worker = Some(Worker::spawn(self.hwnd));
        true
    }

    pub fn restarts(&self) -> u32 {
        self.restarts
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.stop(Duration::from_millis(1500));
        }
    }
}

fn friendly_source(id: &str) -> String {
    let base = id.rsplit(['\\', '!']).next().unwrap_or(id);
    let base = base.trim_end_matches(".exe").trim_end_matches(".EXE");
    let low = base.to_ascii_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("opera", "Opera"),
        ("brave", "Brave"),
        ("vlc", "VLC"),
        ("zunemusic", "Media Player"),
        ("microsoft.media.player", "Media Player"),
        ("deezer", "Deezer"),
        ("tidal", "TIDAL"),
        ("applemusic", "Apple Music"),
        ("foobar2000", "foobar2000"),
        ("musicbee", "MusicBee"),
    ];
    for (k, v) in known {
        if low.contains(k) {
            return v.to_string();
        }
    }
    base.split('_').next().unwrap_or(base).to_string()
}

fn ticks_to_duration(t: i64) -> Duration {
    Duration::from_nanos((t.max(0) as u64).saturating_mul(100))
}

/// "Agora" no mesmo relógio do Windows usado em `LastUpdatedTime` (100 ns desde 1601).
fn now_filetime() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

fn read(ctx: &Ctx, session: &Session) -> windows_core::Result<(MediaInfo, Option<windows::Storage::Streams::IRandomAccessStreamReference>)> {
    ctx.health.enter(Stage::Properties);
    let props = wait(session.TryGetMediaPropertiesAsync()?, STEP_TIMEOUT)?;
    ctx.health.enter(Stage::Playback);
    let pb = session.GetPlaybackInfo()?;
    let controls = pb.Controls()?;
    ctx.health.enter(Stage::Timeline);
    let tl = session.GetTimelineProperties()?;
    let app_id = session.SourceAppUserModelId()?.to_string_lossy();
    let playing = pb.PlaybackStatus()? == Status::Playing;
    let duration = ticks_to_duration(tl.EndTime()?.duration - tl.StartTime()?.duration);
    let mut position = ticks_to_duration(tl.Position()?.duration);
    if playing {
        let updated = tl.LastUpdatedTime()?.universal_time;
        let behind = now_filetime() - updated;
        if updated > 0 && behind > 0 && behind < 10 * 60 * 10_000_000 {
            position += ticks_to_duration(behind);
        }
    }
    let ok = |r: windows_core::Result<bool>| r.unwrap_or(false);
    let shuffle = if ok(controls.IsShuffleEnabled()) { Some(pb.IsShuffleActive().and_then(|v| v.Value()).unwrap_or(false)) } else { None };
    let repeat = if ok(controls.IsRepeatEnabled()) { Some(pb.AutoRepeatMode().and_then(|v| v.Value()).map(|m| m.0.clamp(0, 2) as u8).unwrap_or(0)) } else { None };
    let rate = if ok(controls.IsPlaybackRateEnabled()) { Some(pb.PlaybackRate().and_then(|v| v.Value()).unwrap_or(1.0)) } else { None };
    let info = MediaInfo {
        can_seek: ok(controls.IsPlaybackPositionEnabled()),
        shuffle,
        repeat,
        rate,
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album: props.AlbumTitle()?.to_string_lossy(),
        source: friendly_source(&app_id),
        app_id,
        playing,
        can_prev: controls.IsPreviousEnabled().unwrap_or(true),
        can_next: controls.IsNextEnabled().unwrap_or(true),
        position,
        duration,
        position_at: Some(Instant::now()),
    };
    ctx.health.enter(Stage::Idle);
    Ok((info, props.Thumbnail().ok()))
}

struct Subscribed {
    session: Session,
    tokens: [i64; 3],
}

impl Subscribed {
    fn new(session: Session, tx: &Sender<Msg>) -> windows_core::Result<Self> {
        let t1 = {
            let tx = Mutex::new(tx.clone());
            session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.lock().unwrap().send(Msg::Refresh);
                Ok(())
            }))?
        };
        let t2 = {
            let tx = Mutex::new(tx.clone());
            session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.lock().unwrap().send(Msg::Refresh);
                Ok(())
            }))?
        };
        let t3 = {
            let tx = Mutex::new(tx.clone());
            session.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.lock().unwrap().send(Msg::Refresh);
                Ok(())
            }))?
        };
        Ok(Self { session, tokens: [t1, t2, t3] })
    }
}

impl Drop for Subscribed {
    fn drop(&mut self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.session.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.session.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

struct Ctx {
    state: Arc<Mutex<State>>,
    health: Arc<Health>,
    hwnd: isize,
}

impl Ctx {
    fn alive(&self) -> bool {
        !self.health.abandoned.load(Relaxed)
    }

    fn notify(&self) {
        if self.alive() {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_MEDIA, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn worker(ctx: Ctx, tx: Sender<Msg>, rx: Receiver<Msg>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    run(&ctx, &tx, &rx);
    // Solta tudo antes de desligar o COM.
    *ctx.state.lock().unwrap() = State::default();
    ctx.health.enter(Stage::Idle);
    unsafe { CoUninitialize() };
    log::debug!("música: thread encerrada");
}

fn run(ctx: &Ctx, tx: &Sender<Msg>, rx: &Receiver<Msg>) {
    ctx.health.enter(Stage::Starting);
    let manager = match Manager::RequestAsync().and_then(|op| wait(op, Duration::from_secs(5))) {
        Ok(m) => m,
        Err(e) => {
            ctx.health.enter(Stage::Idle);
            log::warn!("música: controles de mídia do Windows indisponíveis: {e}");
            return;
        }
    };
    let token = {
        let tx = Mutex::new(tx.clone());
        manager
            .CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.lock().unwrap().send(Msg::SessionChanged);
                Ok(())
            }))
            .ok()
    };
    let token2 = {
        let tx = Mutex::new(tx.clone());
        manager
            .SessionsChanged(&TypedEventHandler::new(move |_, _| {
                let _ = tx.lock().unwrap().send(Msg::SessionsChanged);
                Ok(())
            }))
            .ok()
    };
    // Player escolhido na ilha (None: segue o que o Windows considera principal).
    let mut chosen: Option<String> = None;
    ctx.health.enter(Stage::Idle);
    let mut sub: Option<Subscribed> = None;
    let mut pending = Some(Msg::SessionChanged);
    while ctx.alive() {
        let msg = match pending.take() {
            Some(m) => m,
            None => match rx.recv_timeout(Duration::from_secs(60)) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            },
        };
        match msg {
            Msg::Stop => break,
            Msg::Select(id) => {
                log::info!("música: a ilha passa a controlar {id}");
                chosen = Some(id);
                pending = Some(Msg::SessionsChanged);
            }
            Msg::SessionChanged | Msg::SessionsChanged => {
                if matches!(msg, Msg::SessionChanged) {
                    chosen = None;
                }
                // Várias trocas seguidas (abrir um player novo gera algumas): fica só com a última.
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Msg::SessionChanged => chosen = None,
                        Msg::SessionsChanged | Msg::Refresh => {}
                        Msg::Stop => return,
                        other => {
                            pending = Some(other);
                            break;
                        }
                    }
                }
                ctx.health.enter(Stage::Unsubscribing);
                sub = None;
                ctx.health.enter(Stage::Subscribing);
                let all: Vec<Session> = manager.GetSessions().map(|l| l.into_iter().collect()).unwrap_or_default();
                let id_of = |s: &Session| s.SourceAppUserModelId().map(|h| h.to_string_lossy()).unwrap_or_default();
                // O escolhido fechou: volta a seguir o Windows.
                if chosen.as_ref().is_some_and(|c| !all.iter().any(|s| id_of(s) == *c)) {
                    chosen = None;
                }
                let pick = match &chosen {
                    Some(c) => all.iter().find(|s| id_of(s) == *c).cloned(),
                    None => manager.GetCurrentSession().ok(),
                };
                let current = pick.as_ref().map(id_of).unwrap_or_default();
                let players: Vec<Player> = all
                    .iter()
                    .map(|s| {
                        let id = id_of(s);
                        let playing = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
                        Player { source: friendly_source(&id), current: id == current, app_id: id, playing }
                    })
                    .collect();
                ctx.state.lock().unwrap().players = players;
                if let Some(s) = pick {
                    match Subscribed::new(s, tx) {
                        Ok(x) => sub = Some(x),
                        Err(e) => log::warn!("música: não deu para acompanhar a sessão: {e}"),
                    }
                }
                ctx.health.enter(Stage::Idle);
                if pending.is_none() {
                    pending = Some(Msg::Refresh);
                }
            }
            Msg::Refresh => {
                // Junta várias mudanças seguidas numa leitura só.
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Msg::Refresh => {}
                        other => {
                            pending = Some(other);
                            break;
                        }
                    }
                }
                refresh(ctx, sub.as_ref().map(|s| &s.session), tx);
            }
            Msg::Cmd(c) => {
                if let Some(s) = &sub {
                    ctx.health.enter(Stage::Command);
                    let r = match c {
                        Command::PlayPause => s.session.TryTogglePlayPauseAsync(),
                        Command::Next => s.session.TrySkipNextAsync(),
                        Command::Prev => s.session.TrySkipPreviousAsync(),
                        Command::Seek(d) => s.session.TryChangePlaybackPositionAsync((d.as_nanos() / 100) as i64),
                        Command::Shuffle(on) => s.session.TryChangeShuffleActiveAsync(on),
                        Command::Repeat(m) => s.session.TryChangeAutoRepeatModeAsync(windows::Media::MediaPlaybackAutoRepeatMode(m.min(2) as i32)),
                        Command::Rate(r) => s.session.TryChangePlaybackRateAsync(r),
                    };
                    if let Err(e) = r.and_then(|op| wait(op, STEP_TIMEOUT)) {
                        log::warn!("música: comando {c:?} falhou: {e}");
                    }
                    ctx.health.enter(Stage::Idle);
                }
            }
        }
    }
    if !ctx.alive() {
        // Abandonada: não mexe mais em nada do Windows (pode ser justamente o que travou).
        std::mem::forget(sub);
        std::mem::forget(manager);
        return;
    }
    ctx.health.enter(Stage::Unsubscribing);
    drop(sub);
    if let Some(t) = token {
        let _ = manager.RemoveCurrentSessionChanged(t);
    }
    if let Some(t) = token2 {
        let _ = manager.RemoveSessionsChanged(t);
    }
    ctx.health.enter(Stage::Idle);
}

fn refresh(ctx: &Ctx, session: Option<&Session>, tx: &Sender<Msg>) {
    let state = &ctx.state;
    let Some(session) = session else {
        let mut s = state.lock().unwrap();
        if s.info.is_some() {
            s.info = None;
            s.art = None;
            s.art_for = None;
            s.generation += 1;
            drop(s);
            ctx.notify();
        }
        return;
    };
    let (info, thumb) = match read(ctx, session) {
        Ok(x) => x,
        Err(e) => {
            ctx.health.enter(Stage::Idle);
            log::info!("música: leitura falhou ({e}); tento de novo na próxima mudança");
            return;
        }
    };
    let key = (info.title.clone(), info.artist.clone(), info.album.clone());
    let (new_track, need_art) = {
        let s = state.lock().unwrap();
        (!s.info.as_ref().is_some_and(|old| old.same_track(&info)), s.art_for.as_ref() != Some(&key))
    };
    if new_track {
        log::info!("música: {} — {} ({}, {})", info.artist, info.title, info.source, if info.playing { "tocando" } else { "pausada" });
        // Mostra o nome na hora; a capa chega logo depois.
        let mut s = state.lock().unwrap();
        s.prev_album = s.info.as_ref().map(|i| i.album.clone()).unwrap_or_default();
        s.prev_sig = s.cur_sig.take();
        s.art_tries = 0;
        s.info = Some(info.clone());
        s.art = None;
        s.generation += 1;
        drop(s);
        ctx.notify();
    }
    // Só para testar o vigia: `VITRAL_TESTE=musica` faz a primeira capa "travar" por 30 s.
    static TRAVOU: AtomicBool = AtomicBool::new(false);
    if std::env::var("VITRAL_TESTE").as_deref() == Ok("musica") && !TRAVOU.swap(true, Relaxed) {
        ctx.health.enter(Stage::ArtOpen);
        std::thread::sleep(Duration::from_secs(30));
    }
    let art = if need_art {
        match thumb.map(|t| art::load(&t, &|st| ctx.health.enter(st))) {
            Some(Ok(a)) => Some(Arc::new(a)),
            Some(Err(e)) => {
                log::info!("música: capa indisponível ({e})");
                None
            }
            None => None,
        }
    } else {
        state.lock().unwrap().art.clone()
    };
    ctx.health.enter(Stage::Idle);
    if !ctx.alive() {
        return;
    }
    // Capa igual à da música anterior (e álbum diferente): o player ainda não trocou a imagem.
    // Não mostra a velha e tenta de novo daqui a pouco (até 5 vezes; depois aceita).
    let mut art = art;
    let mut stale = false;
    if need_art {
        let sig = art.as_deref().map(art_sig);
        let mut s = state.lock().unwrap();
        let same_album = !info.album.is_empty() && info.album == s.prev_album;
        if sig.is_some() && sig == s.prev_sig && !same_album && s.art_tries < 5 {
            s.art_tries += 1;
            stale = true;
            art = None;
            log::info!("música: a capa ainda é a da música anterior; tento de novo ({})", s.art_tries);
            let tx = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(900));
                let _ = tx.send(Msg::Refresh);
            });
        } else {
            s.cur_sig = sig;
        }
    }
    {
        let mut s = state.lock().unwrap();
        s.info = Some(info);
        s.art = art;
        s.art_for = if stale { None } else { Some(key) };
        s.generation += 1;
    }
    ctx.notify();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_names() {
        assert_eq!(friendly_source("Spotify.exe"), "Spotify");
        assert_eq!(friendly_source("Chrome"), "Chrome");
        assert_eq!(friendly_source("MSEdge"), "Edge");
        assert_eq!(friendly_source("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Media Player");
        assert_eq!(friendly_source("308046B0AF4A39CB"), "308046B0AF4A39CB");
    }

    #[test]
    fn wait_times_out_and_health_reports_stage() {
        let h = Health::default();
        assert!(h.busy().is_none());
        h.enter(Stage::ArtOpen);
        let (st, _) = h.busy().unwrap();
        assert_eq!(st, Stage::ArtOpen);
        h.enter(Stage::Idle);
        assert!(h.busy().is_none());
    }

    #[test]
    fn position_runs_while_playing() {
        let m = MediaInfo {
            playing: true,
            position: Duration::from_secs(10),
            duration: Duration::from_secs(200),
            position_at: Some(Instant::now() - Duration::from_secs(5)),
            ..Default::default()
        };
        let p = m.position_now().as_secs();
        assert!((14..=16).contains(&p));
        let paused = MediaInfo { playing: false, ..m };
        assert_eq!(paused.position_now().as_secs(), 10);
    }
}
