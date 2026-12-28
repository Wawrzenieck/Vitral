//! Área de trabalho do Vitral: papel de parede animado (cenas), em vídeo, e widgets atrás dos
//! ícones. Uma thread própria, que só existe enquanto o módulo está ligado e que dorme quando
//! nada aparece (janela maximizada por cima, tela cheia, economia de bateria).

mod cards;
mod host;
mod place;
mod scene;
mod video;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{CreateEventW, GetSystemTimes, SetEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

pub use place::{Place, Size, Style, complete, find_spot, load as load_places, save as save_places, snap};
pub use scene::{Lines, monitor_name};
/// Janela do Explorer atrás dos ícones (para desenhar como filha dela).
pub use host::worker;

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// O papel de parede do próprio Windows (o Vitral só desenha se houver widgets).
    Windows,
    /// Ondas lentas de cor.
    Scene(Scene),
    /// Um arquivo de vídeo, mudo e em repetição.
    Video(PathBuf),
}

/// Cada widget que pode aparecer na área de trabalho (de cima para baixo, nesta ordem).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Clock,
    Date,
    Weather,
    World,
    Reminder,
    Tasks,
    Timer,
    Batteries,
    System,
    Music,
    Photo,
}

impl Item {
    pub const ALL: [Item; 11] = [
        Item::Clock,
        Item::Date,
        Item::Weather,
        Item::World,
        Item::Reminder,
        Item::Tasks,
        Item::Timer,
        Item::Batteries,
        Item::System,
        Item::Music,
        Item::Photo,
    ];

    /// Nome mostrado.
    pub fn name(self) -> &'static str {
        match self {
            Item::Clock => "Relógio",
            Item::Date => "Data",
            Item::Weather => "Clima",
            Item::World => "Relógio mundial",
            Item::Reminder => "Próximo lembrete",
            Item::Tasks => "Tarefas",
            Item::Timer => "Temporizador",
            Item::Batteries => "Baterias",
            Item::System => "Sistema",
            Item::Music => "Música",
            Item::Photo => "Foto",
        }
    }

    /// Chave nas configurações e se vem ligado.
    pub fn setting(self) -> (&'static str, bool) {
        match self {
            Item::Clock => ("widget_relogio", true),
            Item::Date => ("widget_data", true),
            Item::Weather => ("widget_clima", true),
            Item::World => ("widget_mundial", false),
            Item::Reminder => ("widget_lembrete", true),
            Item::Tasks => ("widget_tarefas", false),
            Item::Timer => ("widget_temporizador", true),
            Item::Batteries => ("widget_baterias", false),
            Item::System => ("widget_sistema", true),
            Item::Music => ("widget_musica", true),
            Item::Photo => ("widget_foto", false),
        }
    }
}

/// Altura (DIP) da camada dos widgets para essa escolha.
pub fn layer_height(items: &[Item], cities: usize) -> f32 {
    let has = |i: Item| items.contains(&i);
    let mut h = 16.0;
    if has(Item::Clock) {
        h += 92.0;
    }
    if has(Item::Date) {
        h += 44.0;
    }
    let rows: usize = items
        .iter()
        .map(|i| match i {
            Item::World => cities,
            Item::Weather | Item::Reminder | Item::Tasks | Item::Timer | Item::Batteries | Item::System | Item::Music => 1,
            _ => 0,
        })
        .sum();
    if rows > 0 {
        h += 14.0 + 26.0 * rows as f32 + 12.0;
    }
    if has(Item::Photo) {
        h += scene::PHOTO_H + 12.0;
    }
    h
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub mode: Mode,
    pub widgets: bool,
    /// Quais widgets mostrar.
    pub items: Vec<Item>,
    /// Relógio mundial: (nome da cidade, fuso do Windows).
    pub cities: Vec<(String, String)>,
    /// Pasta das fotos do widget de foto.
    pub photos: Option<PathBuf>,
    /// Widgets sobre um cartão de vidro translúcido (desligado: só o texto com sombra).
    pub card: bool,
    /// Fora da tomada, o vídeo e as cenas param (a imagem fica parada).
    pub pause_on_battery: bool,
}

/// Cenas animadas desenhadas na hora pela placa de vídeo (sem arquivo e quase sem memória).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Aurora,
    Waves,
    Stars,
    Lights,
    Silk,
}

impl Scene {
    pub const ALL: [Scene; 5] = [Scene::Aurora, Scene::Waves, Scene::Stars, Scene::Lights, Scene::Silk];

    /// (valor guardado na configuração, nome mostrado)
    pub fn info(self) -> (&'static str, &'static str) {
        match self {
            Scene::Aurora => ("aurora", "Aurora"),
            Scene::Waves => ("ondas", "Ondas"),
            Scene::Stars => ("estrelas", "Noite estrelada"),
            Scene::Lights => ("luzes", "Luzes"),
            Scene::Silk => ("seda", "Seda"),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.info().0 == key)
    }
}

impl Config {
    /// O módulo precisa rodar? (No modo Windows sem widgets, não: memória zero.)
    pub fn active(&self) -> bool {
        self.mode != Mode::Windows || self.widgets
    }
}

/// O que o resto do app sabe e os widgets mostram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub weather: Option<String>,
    pub music: Option<String>,
    /// Próximo lembrete ("Lembrete 15:30 · Ligar").
    pub reminder: Option<String>,
    pub tasks: Option<String>,
    pub timer: Option<String>,
    pub batteries: Option<String>,
    pub detail: Detail,
}

/// Só nas demonstrações: num monitor secundário e na frente das janelas, para tirar a foto.
pub static FRONT: AtomicBool = AtomicBool::new(false);

/// O desenho do céu no widget do clima.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sky {
    Sun,
    Moon,
    Partly,
    Cloud,
    Fog,
    Rain,
    Snow,
    Storm,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeatherNow {
    pub temp: i32,
    pub sky: Sky,
    pub desc: String,
    pub place: String,
    /// Máxima e mínima de hoje.
    pub range: Option<(i32, i32)>,
}

/// As mesmas informações em partes, para os widgets soltos (cada um tem o próprio desenho).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub weather: Option<WeatherNow>,
    /// Título e artista.
    pub music: Option<(String, String)>,
    /// Quando e o quê.
    pub reminder: Option<(String, String)>,
    pub open_tasks: usize,
    pub tasks: Vec<String>,
    /// Hora em que o temporizador termina.
    pub timer: Option<String>,
    /// Nome, porcentagem e se está carregando.
    pub batteries: Vec<(String, u8, bool)>,
}

/// Os widgets soltos: onde ficam, a cor de destaque e se a pessoa está arrumando agora.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Free {
    /// Vazio: juntos no canto direito.
    pub places: Vec<Place>,
    pub accent: [f32; 3],
    /// Arrumando: os que não têm nada a mostrar aparecem mesmo assim.
    pub arranging: bool,
}

#[derive(Default)]
struct Inbox {
    free: Option<Free>,
    config: Option<Config>,
    info: Option<Info>,
    rebuild: bool,
    stop: bool,
}

struct Shared {
    inbox: Mutex<Inbox>,
    /// Evento que acorda a thread (guardado como número para poder passar entre threads).
    event: usize,
}

impl Shared {
    fn wake(&self) {
        unsafe {
            let _ = SetEvent(HANDLE(self.event as *mut _));
        }
    }
}

/// Memória das imagens de tela do papel de parede agora (bytes).
pub fn screen_bytes() -> usize {
    scene::BYTES.load(std::sync::atomic::Ordering::Relaxed)
}

pub struct Desktop {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    config: Config,
    info: Info,
    free: Free,
}

impl Desktop {
    pub fn start(config: Config, info: Info, free: Free) -> Option<Self> {
        let event = unsafe { CreateEventW(None, false, false, None).ok()? };
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox { config: Some(config.clone()), info: Some(info.clone()), free: Some(free.clone()), ..Default::default() }),
            event: event.0 as usize,
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name("papel de parede".into())
            .stack_size(512 * 1024)
            .spawn(move || run(s))
            .ok()?;
        log::info!("papel de parede: ligado ({config:?})");
        Some(Self { shared, thread: Some(thread), config, info, free })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn set_config(&mut self, config: Config) {
        if config != self.config {
            self.config = config.clone();
            self.shared.inbox.lock().unwrap().config = Some(config);
            self.shared.wake();
        }
    }

    pub fn set_free(&mut self, free: Free) {
        if free != self.free {
            self.free = free.clone();
            self.shared.inbox.lock().unwrap().free = Some(free);
            self.shared.wake();
        }
    }

    pub fn set_info(&mut self, info: Info) {
        if info != self.info {
            self.info = info.clone();
            self.shared.inbox.lock().unwrap().info = Some(info);
            self.shared.wake();
        }
    }

    /// Monitores mudaram ou o Explorer reiniciou: refazer as janelas.
    pub fn rebuild(&self) {
        self.shared.inbox.lock().unwrap().rebuild = true;
        self.shared.wake();
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        self.shared.inbox.lock().unwrap().stop = true;
        self.shared.wake();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(HANDLE(self.shared.event as *mut _));
        }
        log::info!("papel de parede: desligado");
    }
}


fn now_lines() -> (String, String, u32) {
    let t = unsafe { GetLocalTime() };
    let time = format!("{:02}:{:02}", t.wHour, t.wMinute);
    let date = vitral_core::i18n::long_date(t.wDayOfWeek as usize, t.wDay as u32, t.wMonth as u32);
    (time, date, t.wHour as u32 * 60 + t.wMinute as u32)
}

/// Uso de CPU e memória (para o widget de sistema).
struct Stats {
    last: Option<(u64, u64)>,
    /// Últimas porcentagens de processador e memória.
    now: Option<(u32, u32)>,
}

impl Stats {
    fn line(&mut self) -> Option<String> {
        let ft = |f: windows::Win32::Foundation::FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        let (mut idle, mut kernel, mut user) = Default::default();
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let (busy_total, idle_total) = (ft(kernel) + ft(user), ft(idle));
        let cpu = self.last.replace((busy_total, idle_total)).map(|(b, i)| {
            let (db, di) = (busy_total.saturating_sub(b), idle_total.saturating_sub(i));
            if db == 0 { 0 } else { ((db - di.min(db)) * 100 / db) as u32 }
        })?;
        let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { GlobalMemoryStatusEx(&mut mem).ok()? };
        self.now = Some((cpu, mem.dwMemoryLoad));
        Some(format!("Processador {cpu}%  ·  Memória {}%", mem.dwMemoryLoad))
    }
}

/// Nome e hora de uma cidade ("Tóquio", "03:05 +1"), pelo fuso do Windows.
fn world_line(name: &str, tz_key: &str) -> Option<(String, String)> {
    use windows::Win32::System::Time::{DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, SystemTimeToTzSpecificLocalTimeEx};
    unsafe {
        for i in 0..400 {
            let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if EnumDynamicTimeZoneInformation(i, &mut z) != 0 {
                return None;
            }
            let end = z.TimeZoneKeyName.iter().position(|c| *c == 0).unwrap_or(z.TimeZoneKeyName.len());
            let key = String::from_utf16_lossy(&z.TimeZoneKeyName[..end]);
            if key != tz_key {
                continue;
            }
            let utc = windows::Win32::System::SystemInformation::GetSystemTime();
            let mut t = Default::default();
            SystemTimeToTzSpecificLocalTimeEx(Some(&z), &utc, &mut t).ok()?;
            let local = GetLocalTime();
            let day = (t.wYear, t.wMonth, t.wDay).cmp(&(local.wYear, local.wMonth, local.wDay)) as i32;
            let mark = match day {
                1 => " +1",
                -1 => " −1",
                _ => "",
            };
            return Some((vitral_core::i18n::tr(name).into_owned(), format!("{:02}:{:02}{mark}", t.wHour, t.wMinute)));
        }
        None
    }
}

/// O que um widget solto mostra agora (`None`: nada, e ele some até ter o que mostrar).
fn content(item: Item, info: &Info, lines: &Lines, world: &[(String, String)], usage: Option<(u32, u32)>, arranging: bool) -> Option<cards::Content> {
    use cards::Content as C;
    let t = unsafe { GetLocalTime() };
    let d = &info.detail;
    let c = match item {
        Item::Clock => Some(C::Clock(t.wHour as u32, t.wMinute as u32)),
        Item::Date => Some(C::Date(t.wDayOfWeek as usize, t.wDay as u32, t.wMonth as u32)),
        Item::Weather => d.weather.clone().map(C::Weather),
        Item::World => (!world.is_empty()).then(|| C::World(world.to_vec())),
        Item::Reminder => d.reminder.clone().map(|(when, what)| C::Reminder(what, when)),
        Item::Tasks => (d.open_tasks > 0).then(|| C::Tasks(d.open_tasks, d.tasks.clone())),
        Item::Timer => d.timer.clone().map(C::Timer),
        Item::Batteries => (!d.batteries.is_empty()).then(|| C::Batteries(d.batteries.clone())),
        Item::System => usage.map(|(cpu, mem)| C::System(cpu, mem)),
        Item::Music => d.music.clone().map(|(title, artist)| C::Music(title, artist)),
        Item::Photo => lines.photo.clone().map(C::Photo),
    };
    c.or_else(|| arranging.then_some(C::Empty(item)))
}

/// Uma foto qualquer da pasta (diferente da atual, se houver outra).
fn pick_photo(dir: &std::path::Path, current: Option<&std::path::Path>) -> Option<PathBuf> {
    let list: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png" | "bmp" | "gif" | "tif" | "tiff" | "heic" | "webp"))
        })
        .take(5000)
        .collect();
    if list.is_empty() {
        return None;
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize ^ d.as_secs() as usize).unwrap_or(0);
    let mut i = seed.wrapping_mul(2654435761) % list.len();
    if list.len() > 1 && current == Some(list[i].as_path()) {
        i = (i + 1) % list.len();
    }
    Some(list[i].clone())
}

/// Economia de bateria ligada, ou (se pedido) o notebook está fora da tomada.
fn battery_saver(pause_on_battery: bool) -> bool {
    let mut s = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut s).is_err() } {
        return false;
    }
    // ACLineStatus 0 = na bateria; BatteryFlag 128 = sem bateria (PC de mesa).
    s.SystemStatusFlag == 1 || (pause_on_battery && s.ACLineStatus == 0 && s.BatteryFlag != 128)
}

/// Caminho do papel de parede atual do Windows e a cor de fundo (para quando não há imagem).
fn windows_wallpaper() -> (Option<PathBuf>, [f32; 3]) {
    let mut buf = [0u16; 520];
    let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) }.is_ok();
    let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
    let mut path = ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..end]))).filter(|p| p.is_file());
    if path.is_none() {
        let t = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"));
        path = t.filter(|p| p.is_file());
    }
    let c = unsafe { windows::Win32::Graphics::Gdi::GetSysColor(windows::Win32::Graphics::Gdi::COLOR_DESKTOP) };
    (path, [(c & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, ((c >> 16) & 0xFF) as f32 / 255.0])
}

/// Imagem de cada monitor (quando o Windows tem uma por monitor) e se está em modo panorâmico.
/// Pela interface pública `IDesktopWallpaper`; sem ela, fica a imagem única de antes.
fn windows_layout() -> (Vec<(windows::Win32::Foundation::RECT, PathBuf)>, bool) {
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::{DWPOS_SPAN, DesktopWallpaper, IDesktopWallpaper};
    let mut out = Vec::new();
    unsafe {
        let Ok(w) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) else { return (out, false) };
        let span = w.GetPosition().is_ok_and(|p| p == DWPOS_SPAN);
        let n = w.GetMonitorDevicePathCount().unwrap_or(0);
        for i in 0..n {
            let Ok(id) = w.GetMonitorDevicePathAt(i) else { continue };
            let s = windows_core::HSTRING::from_wide(id.as_wide());
            CoTaskMemFree(Some(id.0 as *const _));
            let (Ok(rect), Ok(file)) = (w.GetMonitorRECT(&s), w.GetWallpaper(&s)) else { continue };
            let path = PathBuf::from(file.to_string().unwrap_or_default());
            CoTaskMemFree(Some(file.0 as *const _));
            if path.is_file() {
                out.push((rect, path));
            }
        }
        (out, span)
    }
}

/// Tamanho do buffer de cada monitor. Cenas animadas: metade (a imagem é suave). Vídeo:
/// no máximo o pedaço do vídeo que aparece (ampliar antes só gastaria memória). Com widgets o
/// monitor principal fica na resolução inteira, para o texto sair nítido.
/// Os widgets têm camada própria, então o fundo pode ser menor que a tela (a composição amplia).
fn buffer_size(config: &Config, _primary: bool, screen: (u32, u32), video: Option<(u32, u32)>) -> (u32, u32) {
    match (&config.mode, video) {
        (Mode::Scene(_), _) => (screen.0.div_ceil(2), screen.1.div_ceil(2)),
        (Mode::Video(_), Some((vw, vh))) if vw > 0 && vh > 0 => {
            let (sa, va) = (screen.0 as f32 / screen.1.max(1) as f32, vw as f32 / vh as f32);
            // Largura do pedaço do vídeo que cobre a tela (mesma proporção da tela).
            let used = if va > sa { vh as f32 * sa } else { vw as f32 };
            let k = (used / screen.0.max(1) as f32).min(1.0);
            (((screen.0 as f32 * k).round() as u32).max(1), ((screen.1 as f32 * k).round() as u32).max(1))
        }
        _ => screen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_clock_finds_the_zones() {
        for (city, zone) in [("Nova York", "Eastern Standard Time"), ("Londres", "GMT Standard Time"), ("Tóquio", "Tokyo Standard Time")] {
            assert!(world_line(city, zone).is_some_and(|(_, t)| t.contains(':')), "{zone}");
        }
        assert!(world_line("x", "Fuso que não existe").is_none());
    }

    #[test]
    fn buffers_never_bigger_than_needed() {
        let video = Config { mode: Mode::Video("v.mp4".into()), widgets: false, items: Vec::new(), cities: Vec::new(), photos: None, card: true, pause_on_battery: true };
        // Vídeo 1920×1080 numa tela 2560×1080: usa 1920×810 do vídeo.
        assert_eq!(buffer_size(&video, true, (2560, 1080), Some((1920, 1080))), (1920, 810));
        // Tela 1080×1920 em pé: usa 608×1080 do vídeo.
        assert_eq!(buffer_size(&video, false, (1080, 1920), Some((1920, 1080))), (608, 1080));
        // Vídeo maior que a tela: a tela manda.
        assert_eq!(buffer_size(&video, false, (1920, 1080), Some((3840, 2160))), (1920, 1080));
        let aurora = Config { mode: Mode::Scene(Scene::Aurora), widgets: true, items: Item::ALL.to_vec(), cities: Vec::new(), photos: None, card: true, pause_on_battery: true };
        assert_eq!(buffer_size(&aurora, true, (2560, 1080), None), (1280, 540));
        assert_eq!(buffer_size(&aurora, false, (1920, 1080), None), (960, 540));
    }
}

fn run(shared: Arc<Shared>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let gfx = match scene::Gfx::new() {
        Ok(g) => g,
        Err(e) => {
            log::warn!("papel de parede: sem placa de vídeo ({e})");
            unsafe { CoUninitialize() };
            return;
        }
    };
    let event = HANDLE(shared.event as *mut _);
    let start = Instant::now();
    let mut config = Config { mode: Mode::Windows, widgets: false, items: Vec::new(), cities: Vec::new(), photos: None, card: true, pause_on_battery: true };
    // Foto do widget: qual está na tela e quando trocar.
    let mut photo: Option<PathBuf> = None;
    let mut next_photo = Instant::now();
    // Relógio mundial: refeito só quando o minuto muda.
    let mut world: (String, Vec<(String, String)>) = (String::new(), Vec::new());
    let mut info = Info::default();
    let mut free = Free::default();
    // Há algo a conferir nos widgets soltos.
    let mut cards_dirty = true;
    let mut screens: Vec<scene::Screen> = Vec::new();
    let mut parent: Option<HWND> = None;
    let mut origin = (0, 0);
    // Tamanho de todos os monitores juntos (papel de parede panorâmico).
    let mut virtual_size = (0, 0);
    let mut video: Option<video::Video> = None;
    let mut wallpaper: (Option<PathBuf>, [f32; 3]) = (None, [0.0; 3]);
    let mut layout: (Vec<(windows::Win32::Foundation::RECT, PathBuf)>, bool) = (Vec::new(), false);
    let mut covered: Vec<bool> = Vec::new();
    let mut last_cover = Instant::now() - Duration::from_secs(60);
    let mut saver = false;
    let mut last_saver = last_cover;
    let mut stats = Stats { last: None, now: None };
    let mut last_stats = last_cover;
    let mut lines = Lines::default();
    let mut retry_at: Option<Instant> = None;
    let mut need_build = true;
    let mut sized_for_video = false;
    loop {
        // Mensagens das nossas janelas (a fila fica ligada à do Explorer: nunca demorar aqui).
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let inbox = std::mem::take(&mut *shared.inbox.lock().unwrap());
        if inbox.stop {
            break;
        }
        let now = Instant::now();
        if let Some(c) = inbox.config {
            let video_changed = c.mode != config.mode;
            // As cenas usam meia resolução: mudar o modo refaz as janelas.
            need_build |= c.mode != config.mode
                || c.widgets != config.widgets
                || layer_height(&c.items, c.cities.len()) != layer_height(&config.items, config.cities.len());
            if c.card != config.card || c.items != config.items || c.cities != config.cities {
                screens.iter_mut().for_each(|s| s.widgets_dirty = true);
            }
            world.0.clear();
            cards_dirty = true;
            if c.photos != config.photos || !c.items.contains(&Item::Photo) {
                photo = None;
                next_photo = now;
            }
            config = c;
            if video_changed {
                video = None;
                if let Mode::Video(path) = &config.mode {
                    match video::Video::open(gfx.device(), path) {
                        Ok(v) => video = Some(v),
                        Err(e) => log::warn!("papel de parede: vídeo {} não abriu: {e}", path.display()),
                    }
                }
            }
            if config.mode == Mode::Windows {
                wallpaper = windows_wallpaper();
                layout = windows_layout();
            }
            for s in &mut screens {
                s.forget_image();
                s.dirty = true;
                s.cards_fresh = true;
            }
        }
        if let Some(i) = inbox.info {
            info = i;
            cards_dirty = true;
        }
        if let Some(f) = inbox.free {
            // Juntos no canto ou soltos: a camada do canto só existe no primeiro caso.
            need_build |= f.places.is_empty() != free.places.is_empty();
            free = f;
            cards_dirty = true;
        }
        if inbox.rebuild && config.mode == Mode::Windows {
            // O papel de parede do Windows pode ter mudado (por monitor ou panorâmico).
            wallpaper = windows_wallpaper();
            layout = windows_layout();
        }
        need_build |= inbox.rebuild || screens.iter().any(|s| !s.alive());
        if need_build && retry_at.is_none_or(|t| now >= t) {
            screens.clear();
            parent = host::worker();
            match parent {
                Some(p) => {
                    let mut mons = scene::monitors();
                    if FRONT.load(Ordering::Relaxed) {
                        mons.retain(|m| !m.1 && m.0.right - m.0.left > m.0.bottom - m.0.top);
                        mons.iter_mut().for_each(|m| m.1 = true);
                    }
                    origin = (mons.iter().map(|m| m.0.left).min().unwrap_or(0), mons.iter().map(|m| m.0.top).min().unwrap_or(0));
                    virtual_size = (mons.iter().map(|m| m.0.right).max().unwrap_or(0) - origin.0, mons.iter().map(|m| m.0.bottom).max().unwrap_or(0) - origin.1);
                    let video_size = video.as_ref().and_then(|v| v.size());
                    for (rect, primary, hmon) in mons {
                        let full = ((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
                        let buffer = buffer_size(&config, primary, full, video_size);
                        let layer = (config.widgets && primary && free.places.is_empty()).then(|| layer_height(&config.items, config.cities.len()));
                        match scene::Screen::new(&gfx, p, rect, primary, hmon, buffer, layer) {
                            Ok(s) => screens.push(s),
                            Err(e) => log::warn!("papel de parede: monitor sem janela ({e})"),
                        }
                    }
                    log::info!("papel de parede: {} monitor(es) atrás dos ícones", screens.len());
                    covered = vec![false; screens.len()];
                    cards_dirty = true;
                    last_cover = now - Duration::from_secs(60);
                    need_build = false;
                    retry_at = None;
                }
                None => retry_at = Some(now + Duration::from_secs(3)),
            }
        }
        // Coberto por janela maximizada / tela cheia?
        let animated = matches!(config.mode, Mode::Scene(_) | Mode::Video(_));
        if now.duration_since(last_cover) >= Duration::from_millis(if animated { 700 } else { 1500 }) {
            last_cover = now;
            let rects: Vec<_> = screens.iter().map(|s| s.rect).collect();
            let fresh = if FRONT.load(Ordering::Relaxed) { vec![false; rects.len()] } else { host::covered(&rects) };
            for (i, s) in screens.iter_mut().enumerate() {
                if covered.get(i) == Some(&true) && !fresh[i] {
                    s.dirty = true;
                    cards_dirty = true;
                }
            }
            covered = fresh;
        }
        if now.duration_since(last_saver) >= Duration::from_secs(5) {
            last_saver = now;
            let s = battery_saver(config.pause_on_battery);
            if s != saver {
                saver = s;
                screens.iter_mut().for_each(|s| s.dirty = true);
            }
        }
        // Textos dos widgets.
        if config.widgets {
            let (time, date, _) = now_lines();
            let has = |i: Item| config.items.contains(&i);
            // A primeira leitura precisa de duas amostras: não faz esperar 10 s por ela.
            let every = Duration::from_secs(if lines.system.is_some() { 5 } else { 1 });
            if has(Item::System) && now.duration_since(last_stats) >= every {
                last_stats = now;
                lines.system = stats.line().or(lines.system.take());
            }
            if has(Item::Photo) && now >= next_photo {
                next_photo = now + Duration::from_secs(15 * 60);
                photo = config.photos.as_deref().and_then(|d| pick_photo(d, photo.as_deref()));
            }
            let mut rows: Vec<String> = Vec::new();
            for item in &config.items {
                match item {
                    Item::Weather => rows.extend(info.weather.clone()),
                    Item::World => {
                        if world.0 != time {
                            world = (time.clone(), config.cities.iter().filter_map(|(name, tz)| world_line(name, tz)).collect());
                        }
                        rows.extend(world.1.iter().map(|(n, t)| format!("{n}  {t}")));
                    }
                    Item::Reminder => rows.extend(info.reminder.clone()),
                    Item::Tasks => rows.extend(info.tasks.clone()),
                    Item::Timer => rows.extend(info.timer.clone()),
                    Item::Batteries => rows.extend(info.batteries.clone()),
                    Item::System => rows.extend(lines.system.clone()),
                    Item::Music => rows.extend(info.music.clone()),
                    Item::Clock | Item::Date | Item::Photo => {}
                }
            }
            let fresh = Lines {
                time: if has(Item::Clock) { time } else { String::new() },
                date: if has(Item::Date) { date } else { String::new() },
                system: lines.system.clone(),
                rows,
                photo: if has(Item::Photo) { photo.clone() } else { None },
            };
            if fresh != lines {
                lines = fresh;
                cards_dirty = true;
                screens.iter_mut().filter(|s| s.primary).for_each(|s| s.widgets_dirty = true);
            }
        }
        // O tamanho do vídeo chegou: refaz os buffers do tamanho certo (nem maiores que o vídeo).
        if let Some(v) = &video {
            if v.size().is_some() && !sized_for_video {
                sized_for_video = true;
                need_build = true;
            }
        } else {
            sized_for_video = false;
        }
        let visible = screens.iter().enumerate().any(|(i, _)| !covered.get(i).copied().unwrap_or(false));
        let mut new_frame = false;
        if let Some(v) = &mut video {
            v.set_playing(visible && !saver);
            if v.failed() {
                video = None;
            } else if v.playing {
                new_frame = v.tick();
            }
        }
        let scene_live = matches!(config.mode, Mode::Scene(_)) && !saver;
        let time = start.elapsed().as_secs_f32();
        for (i, s) in screens.iter_mut().enumerate() {
            if covered.get(i).copied().unwrap_or(false) {
                continue;
            }
            let draw = match &config.mode {
                Mode::Scene(_) => scene_live || s.dirty,
                Mode::Video(_) => new_frame || s.dirty,
                Mode::Windows => s.dirty,
            };
            if s.widgets_dirty && config.widgets && s.primary {
                s.widgets(&gfx, &lines, config.card);
                s.present_widgets();
                s.widgets_dirty = false;
            }
            if !draw {
                continue;
            }
            match (&config.mode, &video) {
                (Mode::Video(_), Some(v)) => {
                    if let Some(back) = s.back() {
                        v.draw(&back, s.w, s.h);
                    }
                }
                (Mode::Windows, _) => {
                    // Panorâmico: a imagem cobre todos os monitores juntos e cada um mostra o seu pedaço.
                    let span = layout.1.then(|| (origin, virtual_size));
                    let own = if layout.1 { None } else { layout.0.iter().find(|(r, _)| *r == s.rect).map(|(_, p)| p.as_path()) };
                    s.image(&gfx, own.or(wallpaper.0.as_deref()), wallpaper.1, span)
                }
                // Vídeo que não abriu: a Aurora parada no lugar.
                (Mode::Scene(k), _) => s.scene(&gfx, *k, origin, time),
                _ => s.scene(&gfx, Scene::Aurora, origin, 0.0),
            }
            s.present();
            s.dirty = false;
        }
        // Depois do fundo: o vidro dos cartões mostra o papel de parede que já foi desenhado.
        if cards_dirty && !screens.is_empty() {
            cards_dirty = false;
            let on = if config.widgets { &free.places[..] } else { &[] };
            let mut wants: Vec<Vec<cards::Want>> = screens.iter().map(|_| Vec::new()).collect();
            let main = screens.iter().position(|s| s.primary).unwrap_or(0);
            for p in on.iter().filter(|p| config.items.contains(&p.item)) {
                // O monitor saiu: o widget espera no principal e volta quando ele voltar.
                let i = screens.iter().position(|s| !p.monitor.is_empty() && s.name == p.monitor).unwrap_or(main);
                let Some(content) = content(p.item, &info, &lines, &world.1, stats.now, free.arranging) else { continue };
                let s = &screens[i];
                let rect = p.rect((s.rect.right - s.rect.left, s.rect.bottom - s.rect.top), s.dpi, config.cities.len());
                wants[i].push(cards::Want { item: p.item, style: p.style, rect, k: s.dpi * p.size.k(), content, accent: free.accent });
            }
            for ((i, s), w) in screens.iter_mut().enumerate().zip(wants) {
                if covered.get(i).copied().unwrap_or(false) {
                    // Ninguém vê: confere quando a janela que cobre sair.
                    continue;
                }
                s.sync_cards(&gfx, w);
            }
        }
        // Dormir até o próximo quadro, a próxima checagem ou um aviso do app.
        let timeout = if !visible || saver {
            1500
        } else if scene_live {
            33
        } else if video.as_ref().is_some_and(|v| v.playing) {
            15
        } else {
            1000
        };
        unsafe {
            MsgWaitForMultipleObjects(Some(&[event]), false, timeout, QS_ALLINPUT);
        }
    }
    drop(video);
    screens.clear();
    // O Explorer volta a pintar o papel de parede dele onde estavam as nossas janelas.
    if let Some(p) = parent {
        unsafe {
            let _ = RedrawWindow(Some(p), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }
    drop(gfx);
    unsafe { CoUninitialize() };
}
