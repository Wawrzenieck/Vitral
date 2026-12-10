//! O que está tocando (qualquer player que fale com o Windows: Spotify, navegadores, players).
//!
//! Uma thread de trabalho conversa com o `GlobalSystemMediaTransportControlsSessionManager`,
//! guarda o estado e avisa a janela com uma mensagem. A thread da interface só lê o estado.

pub mod art;

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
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
    pub playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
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
    pub fn same_track(&self, o: &MediaInfo) -> bool {
        self.title == o.title && self.artist == o.artist && self.album == o.album
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Command {
    PlayPause,
    Next,
    Prev,
}

enum Msg {
    Refresh,
    SessionChanged,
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
}

/// Módulo de música ligado. Ao soltar (`drop`), a thread para e tudo é liberado.
pub struct Media {
    state: Arc<Mutex<State>>,
    tx: Sender<Msg>,
    thread: Option<JoinHandle<()>>,
}

impl Media {
    pub fn start(hwnd: HWND) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let st = state.clone();
        let tx2 = tx.clone();
        let hwnd = hwnd.0 as isize;
        let thread = std::thread::Builder::new()
            .name("vitral-musica".into())
            .stack_size(512 * 1024)
            .spawn(move || worker(st, tx2, rx, hwnd))
            .ok();
        Self { state, tx, thread }
    }

    /// Estado atual: (informação, capa, número da versão).
    pub fn snapshot(&self) -> (Option<MediaInfo>, Option<Arc<Artwork>>, u64) {
        let s = self.state.lock().unwrap();
        (s.info.clone(), s.art.clone(), s.generation)
    }

    pub fn send(&self, c: Command) {
        let _ = self.tx.send(Msg::Cmd(c));
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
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

fn read(session: &Session) -> windows_core::Result<(MediaInfo, Option<windows::Storage::Streams::IRandomAccessStreamReference>)> {
    let props = session.TryGetMediaPropertiesAsync()?.join()?;
    let pb = session.GetPlaybackInfo()?;
    let controls = pb.Controls()?;
    let tl = session.GetTimelineProperties()?;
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
    let info = MediaInfo {
        title: props.Title()?.to_string_lossy(),
        artist: props.Artist()?.to_string_lossy(),
        album: props.AlbumTitle()?.to_string_lossy(),
        source: friendly_source(&session.SourceAppUserModelId()?.to_string_lossy()),
        playing,
        can_prev: controls.IsPreviousEnabled().unwrap_or(true),
        can_next: controls.IsNextEnabled().unwrap_or(true),
        position,
        duration,
        position_at: Some(Instant::now()),
    };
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

fn worker(state: Arc<Mutex<State>>, tx: Sender<Msg>, rx: Receiver<Msg>, hwnd: isize) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    run(&state, &tx, &rx, hwnd);
    // Solta tudo antes de desligar o COM.
    *state.lock().unwrap() = State::default();
    unsafe { CoUninitialize() };
    log::debug!("música: thread encerrada");
}

fn notify(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_MEDIA, WPARAM(0), LPARAM(0));
    }
}

fn run(state: &Arc<Mutex<State>>, tx: &Sender<Msg>, rx: &Receiver<Msg>, hwnd: isize) {
    let manager = match Manager::RequestAsync().and_then(|op| op.join()) {
        Ok(m) => m,
        Err(e) => {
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
    let mut sub: Option<Subscribed> = None;
    let mut pending = Some(Msg::SessionChanged);
    loop {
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
            Msg::SessionChanged => {
                sub = None;
                if let Ok(s) = manager.GetCurrentSession() {
                    match Subscribed::new(s, tx) {
                        Ok(x) => sub = Some(x),
                        Err(e) => log::warn!("música: não deu para acompanhar a sessão: {e}"),
                    }
                }
                pending = Some(Msg::Refresh);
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
                refresh(state, sub.as_ref().map(|s| &s.session), hwnd);
            }
            Msg::Cmd(c) => {
                if let Some(s) = &sub {
                    let r = match c {
                        Command::PlayPause => s.session.TryTogglePlayPauseAsync(),
                        Command::Next => s.session.TrySkipNextAsync(),
                        Command::Prev => s.session.TrySkipPreviousAsync(),
                    };
                    if let Err(e) = r.and_then(|op| op.join()) {
                        log::warn!("música: comando {c:?} falhou: {e}");
                    }
                }
            }
        }
    }
    drop(sub);
    if let Some(t) = token {
        let _ = manager.RemoveCurrentSessionChanged(t);
    }
}

fn refresh(state: &Arc<Mutex<State>>, session: Option<&Session>, hwnd: isize) {
    let Some(session) = session else {
        let mut s = state.lock().unwrap();
        if s.info.is_some() {
            s.info = None;
            s.art = None;
            s.art_for = None;
            s.generation += 1;
            drop(s);
            notify(hwnd);
        }
        return;
    };
    let (info, thumb) = match read(session) {
        Ok(x) => x,
        Err(e) => {
            log::debug!("música: leitura falhou: {e}");
            return;
        }
    };
    let key = (info.title.clone(), info.artist.clone(), info.album.clone());
    let (new_track, need_art) = {
        let s = state.lock().unwrap();
        (!s.info.as_ref().is_some_and(|old| old.same_track(&info)), s.art_for.as_ref() != Some(&key))
    };
    let art = if need_art {
        match thumb.map(|t| art::load(&t)) {
            Some(Ok(a)) => Some(Arc::new(a)),
            Some(Err(e)) => {
                log::debug!("música: capa indisponível: {e}");
                None
            }
            None => None,
        }
    } else {
        state.lock().unwrap().art.clone()
    };
    {
        let mut s = state.lock().unwrap();
        if new_track {
            log::info!("música: {} — {} ({}, {})", info.artist, info.title, info.source, if info.playing { "tocando" } else { "pausada" });
        }
        s.info = Some(info);
        s.art = art;
        s.art_for = Some(key);
        s.generation += 1;
    }
    notify(hwnd);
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
