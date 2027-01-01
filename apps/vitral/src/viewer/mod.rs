//! Visualizador de fotos do Vitral.
//!
//! Roda num processo à parte (`vitral --ver "foto.jpg"`): fechado não gasta nada, e uma foto
//! estragada nunca derruba o dock. Abrir, ampliar e gravar são fora da thread da tela (`work`);
//! a edição é só uma lista do que fazer (`edit`), e a foto original não é tocada.

pub mod assoc;
mod act;
mod edit;
mod marks;
mod paint;
mod view;
mod work;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{PCWSTR, w};

use vitral_convert::photo::{self, Area, Kind, SaveAs};
use vitral_core::settings::Settings;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::explorer::work::{self as files, PicJob, PicKey, Undo};
use crate::glasswin::{GlassWin, panel_params};
use crate::hoverfx;
use crate::textedit::TextEdit;
use edit::{Edit, Filter, Mark, Mat, Pt, Rc, Tone, Tool};
use paint::{Bmp, Painter};
use work::{Meta, Order};

pub const CLASS_NAME: PCWSTR = w!("VitralFoto");
const TIMER_FRAME: usize = 1;
const TIMER_FOLDER: usize = 2;
const MIN_W: f32 = 560.0;
const MIN_H: f32 = 400.0;
const RADIUS: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Crop,
    Light,
    Draw,
    Size,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Field {
    Text,
    Wide,
    Tall,
}

/// Cada controle deslizante.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sl {
    Angle,
    Light,
    Contrast,
    Highlights,
    Shadows,
    Whites,
    Blacks,
    Warmth,
    Tint,
    Saturation,
    Sharp,
    Vignette,
    Thick,
    Letter,
}

impl Sl {
    fn range(self) -> (f32, f32) {
        match self {
            Sl::Angle => (-45.0, 45.0),
            Sl::Sharp | Sl::Vignette => (0.0, 1.0),
            Sl::Thick => (1.0, 40.0),
            Sl::Letter => (12.0, 240.0),
            _ => (-1.0, 1.0),
        }
    }
    /// Onde fica parado (clique duplo volta para cá).
    fn rest(self) -> f32 {
        match self {
            Sl::Thick => 6.0,
            Sl::Letter => 50.0,
            _ => 0.0,
        }
    }
    fn text(self, v: f32) -> String {
        match self {
            Sl::Angle => {
                let t = format!("{v:.1}°");
                if comma() { t.replace('.', ",") } else { t }
            }
            Sl::Thick | Sl::Letter => format!("{v:.0}"),
            _ => format!("{:+.0}", v * 100.0).replace("+0", "0").replace("-0", "0"),
        }
    }
}

/// Os números deste idioma usam vírgula?
fn comma() -> bool {
    use vitral_core::i18n::Lang;
    !matches!(vitral_core::i18n::current(), Lang::En | Lang::Ja | Lang::Zh)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Close,
    Max,
    Min,
    Menu,
    Info,
    Open,
    Prev,
    Next,
    SidePrev,
    SideNext,
    ZoomOut,
    ZoomIn,
    ZoomText,
    Play,
    PageUp,
    PageDown,
    TurnLeft,
    TurnRight,
    Mirror,
    MirrorDown,
    Edit,
    Compare,
    Slider,
    Swap,
    Other,
    Slides,
    Trash,
    Full,
    Thumb(u32),
    Map,
    Store(u8),
    Tab(Tab),
    Undo,
    Redo,
    Before,
    Reset,
    Done,
    SaveCopy,
    SaveOver,
    SaveMenu,
    Aspect(u8),
    Slide(Sl),
    Auto,
    Filter(u8),
    Tool(u8),
    Color(u8),
    Fill,
    Field(Field),
    Unmark,
    Lock,
    Size(u8),
    Toast,
    LeaveStay,
    LeaveLose,
    LeaveSave,
    /// Fora da caixa que está perguntando.
    Outside,
    /// Fundo de barra ou painel: não faz nada, mas o clique não vai para a foto.
    Nothing,
}

impl Hit {
    fn tip(self) -> Option<&'static str> {
        Some(match self {
            Hit::Prev => "Foto anterior",
            Hit::Next => "Próxima foto",
            Hit::ZoomOut => "Afastar",
            Hit::ZoomIn => "Aproximar",
            Hit::ZoomText => "Caber na janela ou tamanho real",
            Hit::Play => "Parar ou continuar",
            Hit::PageUp => "Página anterior",
            Hit::PageDown => "Próxima página",
            Hit::TurnLeft => "Girar para a esquerda",
            Hit::TurnRight => "Girar para a direita",
            Hit::Mirror => "Espelhar",
            Hit::Edit => "Editar",
            Hit::Compare => "Comparar duas fotos",
            Hit::Slider => "Uma por cima da outra",
            Hit::Swap => "Trocar os lados",
            Hit::Other => "Escolher a outra foto…",
            Hit::Slides => "Apresentação",
            Hit::Trash => "Mandar para a lixeira",
            Hit::Full => "Tela cheia",
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Back {
    #[default]
    Glass,
    Black,
    Gray,
    White,
}

impl Back {
    const ALL: [Back; 4] = [Back::Glass, Back::Black, Back::Gray, Back::White];
    fn key(self) -> &'static str {
        ["vidro", "preto", "cinza", "branco"][self as usize]
    }
    fn name(self) -> &'static str {
        ["Do tema", "Preto", "Cinza", "Branco"][self as usize]
    }
    fn gray(self) -> Option<f32> {
        [None, Some(0.0), Some(0.46), Some(1.0)][self as usize]
    }
}

struct Prefs {
    back: Back,
    order: Order,
    /// A roda do mouse troca de foto (e com Ctrl amplia), em vez de ampliar.
    wheel_turns: bool,
    /// Segundos de cada foto na apresentação.
    secs: u32,
    quality: f32,
    keep_data: bool,
    /// Cada foto aberta pelo Windows em uma janela nova.
    new_window: bool,
}

struct Pic {
    path: PathBuf,
    page: u32,
    ticket: u64,
    meta: Option<Meta>,
    /// A foto reduzida ao tamanho da tela.
    proxy: Option<Bmp>,
    /// O pedaço à vista, em mais detalhe.
    patch: Option<(Area, Bmp)>,
    /// Pedido feito e ainda não atendido.
    asked: bool,
    error: Option<(String, Option<&'static str>)>,
    /// O que aparece ainda é a prévia da câmera.
    rough: bool,
    since: Instant,
    bytes: u64,
    hist: Option<Box<[u32; 256]>>,
}

/// A foto de antes, sumindo.
struct Fade {
    bmp: Bmp,
    size: (f32, f32),
    to_frame: Mat,
    to_screen: Mat,
    view: Rc,
    started: Option<Instant>,
    secs: f32,
}

struct Compare {
    /// Uma por cima da outra, com uma linha que anda.
    slider: bool,
    at: f32,
}

enum Press {
    None,
    Button(Hit),
    Slide(Sl),
    /// Arrastar a foto (ou, se ela cabe inteira, levar o arquivo para outro programa).
    Canvas { at: Pt, center: Pt, moved: bool },
    Crop { edge: (i8, i8), start: Rc, from: Pt },
    Draw { from: Pt },
    /// Mover um desenho.
    Mark { last: Pt, moved: bool },
    /// Puxar uma ponta dele.
    End { first: bool, moved: bool },
    Split,
    Strip { at: f32, start: f32, moved: bool },
}

struct Toast {
    text: String,
    at: Instant,
    secs: f32,
    act: Option<Act>,
}

enum Act {
    /// Trazer de volta da lixeira.
    Restore(Undo),
    /// Desfazer uma gravação por cima da foto.
    Unsave { path: PathBuf, undo: Undo, turn: Option<u16> },
    Show(PathBuf),
}

impl Act {
    fn name(&self) -> &'static str {
        match self {
            Act::Restore(_) | Act::Unsave { .. } => "Desfazer",
            Act::Show(_) => "Abrir",
        }
    }
}

/// Para onde ir depois da pergunta "salvar as mudanças?".
#[derive(Clone, Debug, PartialEq)]
enum Go {
    Photo(PathBuf),
    Close,
}

/// O que roda sem a janela emprestada (menus, caixas do Windows, mudar de tamanho).
enum After {
    Menu(POINT),
    SaveMenu(POINT),
    Drag(PathBuf),
    OpenDialog(usize),
    SaveAs,
    Close,
    Minimize,
    ToggleMax,
    Full(bool),
    OpenWith(PathBuf),
    Rebuild,
    /// Outra escala de tela: o Windows sugeriu este lugar.
    Move(RECT),
}

struct Full {
    place: WINDOWPLACEMENT,
    style: isize,
}

struct Viewer {
    win: Option<GlassWin>,
    hwnd: HWND,
    gpu: &'static Gpu,
    size: (f32, f32),
    s: f32,
    zoomed: bool,
    full: Option<Full>,
    settings: Settings,
    prefs: Prefs,
    painter: Option<Painter>,
    /// Tamanho da tela desta janela: o da foto reduzida.
    max: (u32, u32),

    files: Vec<PathBuf>,
    index: usize,
    folder: Option<PathBuf>,
    folder_ticket: u64,
    watch: Option<u32>,
    watch_ticket: u64,
    pics: [Option<Pic>; 2],
    ticket: u64,
    /// A última direção (para preparar a foto certa).
    forward: bool,
    fade: Option<Fade>,
    compare: Option<Compare>,
    paused: bool,
    frame_due: bool,

    zoom: f32,
    zoom_to: f32,
    /// Ponto da tela que não sai do lugar ao ampliar.
    anchor: Option<Pt>,
    center: Pt,
    fitted: bool,
    moving: bool,
    glide: Pt,
    settle: Instant,
    held: Option<Instant>,

    edit: Edit,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// O que já foi salvo numa cópia.
    kept: Option<Edit>,
    panel: Option<Tab>,
    aspect: u8,
    before: bool,
    tool: Option<Tool>,
    ink: [f32; 3],
    fill: bool,
    thick: f32,
    letter: f32,
    drawing: Option<Mark>,
    picked: Option<usize>,
    words: TextEdit,
    wide: TextEdit,
    tall: TextEdit,
    typing: Option<Field>,
    locked: bool,
    saving: bool,
    /// O que está sendo gravado.
    saving_edit: Edit,
    /// A foto mudou no disco: quando abrir de novo, a edição recomeça.
    reload: bool,
    leave: Option<Go>,
    /// Assim que a gravação terminar.
    then_go: Option<Go>,

    strip: bool,
    strip_at: f32,
    /// A pessoa rolou as miniaturas: elas param de seguir a foto até trocar.
    strip_free: bool,
    strip_x0: f32,
    thumbs: HashMap<PathBuf, (Option<Bmp>, u64)>,
    tick: u64,
    show_info: bool,
    info: Option<(PathBuf, Vec<(String, String)>, Option<(f64, f64)>)>,
    side_scroll: f32,
    side_tall: f32,
    help: bool,
    slides: Option<Instant>,
    slides_full: bool,
    toast: Option<Toast>,
    trashed: Option<PathBuf>,

    hits: Vec<(Hit, D2D_RECT_F)>,
    tracks: Vec<(Sl, f32, f32)>,
    hover: Option<Hit>,
    mouse: Option<Pt>,
    tracking: bool,
    press: Press,
    wheel: f32,
    last_move: Instant,
    ui: f32,
    dirty: bool,
    wake_soon: bool,
    last_frame: Instant,
    busy_at: Instant,
    trimmed: bool,
    after: Vec<After>,
    demo: Option<String>,
}

thread_local! {
    static OPEN: RefCell<Option<Viewer>> = const { RefCell::new(None) };
}

/// Em tela cheia o "maximizar" não corta a janela na área de trabalho.
static FULL: AtomicBool = AtomicBool::new(false);
/// Trocando a janela por outra (placa de vídeo refeita): fechar a velha não termina o programa.
static SWAPPING: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut Viewer) -> R) -> Option<R> {
    OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut o| o.as_mut().map(f)))
}

/// O visualizador está neste processo? (o menu em vidro usa a placa dele)
pub fn menu_env<'a>() -> Option<crate::menu::Env<'a>> {
    let gpu = GPU.get()?;
    Some(crate::menu::Env { gpu, capture: None, quality: Quality::Economia, prints: true })
}

thread_local! {
    static GPU: std::cell::Cell<Option<&'static Gpu>> = const { std::cell::Cell::new(None) };
}

/// Uma placa para o processo inteiro (vive até o fim; só é trocada se o driver reiniciar).
fn new_gpu(hmon: HMONITOR) -> windows_core::Result<&'static Gpu> {
    let g: &'static Gpu = Box::leak(Box::new(Gpu::for_monitor(hmon)?));
    GPU.set(Some(g));
    Ok(g)
}

fn load_settings() -> Settings {
    Settings::load_from(vitral_core::paths::data_dir().join("visualizador.ini"))
}

/// Manda a foto para a janela já aberta. Falso se ela não quis (edição sem salvar) ou não existe.
fn hand_over(files: &[PathBuf]) -> bool {
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS_NAME, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let list: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
        let payload = format!("abrir\x1f{}", list.join("\x1f"));
        let cds = COPYDATASTRUCT { dwData: crate::COPYDATA_MAGIC, cbData: payload.len() as u32, lpData: payload.as_ptr() as *mut _ };
        let mut r = 0usize;
        SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut r)).0 != 0 && r == 1
    }
}

/// As imagens do explorador do Vitral abrem aqui? (configuração "fotos_vitral")
pub static HERE: AtomicBool = AtomicBool::new(false);

/// O que o explorador abre: imagens aqui, se a pessoa quis; o resto no programa de sempre.
pub fn open_or_launch(p: &Path) {
    if HERE.load(Relaxed) && photo::can_open(p) {
        launch(&[p.to_path_buf()]);
    } else {
        crate::apps::launch(&p.to_string_lossy());
    }
}

/// Abre a foto noutro processo, a partir do Vitral (explorador, busca…).
pub fn launch(files: &[PathBuf]) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut c = std::process::Command::new(exe);
    c.arg("--ver").args(files);
    // O novo programa pode vir para a frente.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    if let Err(e) = c.spawn() {
        log::warn!("visualizador não abriu ({e})");
    }
}

/// O programa inteiro do visualizador. Devolve o código de saída.
pub fn run(opts: crate::options::Options) -> i32 {
    let level = if std::env::var_os("VITRAL_DEBUG").is_some() { log::LevelFilter::Debug } else { log::LevelFilter::Info };
    vitral_core::logging::init("visualizador", level);
    std::panic::set_hook(Box::new(|info| {
        log::error!("PANIC: {info}");
        log::logger().flush();
    }));
    let files: Vec<PathBuf> = opts.view.iter().map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone())).collect();
    let settings = load_settings();
    let demo = opts.demo.is_some() || opts.quit_after.is_some();
    // Dois cliques rápidos não abrem duas janelas: um espera o outro terminar de abrir.
    let turn = unsafe { CreateMutexW(None, false, w!("Local\\VitralFotoAbrindo")).ok() };
    if let Some(m) = turn {
        unsafe {
            WaitForSingleObject(m, 4000);
        }
    }
    if !demo && !settings.get_bool("janela_nova", false) && hand_over(&files) {
        return 0;
    }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Já entra o OLE (arrastar para fora).
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w!("Vitral.Visualizador"));
    }
    let main = Settings::load();
    vitral_core::i18n::apply_setting(opts.idioma.as_deref().or(main.get("idioma")));
    crate::appearance::refresh(&main);
    crate::appearance::refresh_look(&main);
    if let Some(d) = &opts.demo {
        crate::appearance::set_light(d.ends_with("-claro"));
    }
    if let Err(e) = open(settings, files, &opts) {
        log::error!("visualizador: a janela não abriu ({e})");
        return 1;
    }
    if let Some(m) = turn {
        unsafe {
            let _ = ReleaseMutex(m);
            let _ = CloseHandle(m);
        }
    }
    let end = opts.quit_after.map(|s| Instant::now() + Duration::from_secs_f32(s));
    let code = pump(end);
    vitral_core::settings::flush();
    // Uma gravação ou exclusão começada termina antes de sair.
    files::wait_finish();
    log::logger().flush();
    code
}

/// Largura (ou altura) ao abrir: a pedida, nem menor que o mínimo nem maior que o monitor. Num monitor
/// onde nem o mínimo cabe, quem manda é o monitor.
fn first_size(want: f32, min: f32, room: f32, s: f32) -> f32 {
    let most = (room - 16.0 * s).max(1.0);
    crate::sys::limit(want, (min * s).min(most), most)
}

fn open(settings: Settings, files: Vec<PathBuf>, opts: &crate::options::Options) -> windows_core::Result<()> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
        // O ícone do Vitral é o recurso 1 do programa.
        let icon = LoadIconW(Some(hinst), PCWSTR(1 as *const u16)).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS_NAME,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
    let quiet = opts.demo.is_some() || opts.quit_after.is_some();
    let hmon = match opts.monitor {
        Some(i) => crate::sys::monitors().get(i).copied().unwrap_or_else(crate::sys::primary_monitor),
        None => unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)
        },
    };
    let area = crate::sys::monitor_info(hmon).rcWork;
    let s = crate::sys::monitor_scale(hmon);
    let num = |k: &str| settings.get(k).and_then(|v| v.parse::<f32>().ok());
    let (aw, ah) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
    let w = first_size(num("largura").map_or(aw * 0.62, |v| v * s), MIN_W, aw, s) as i32;
    let h = first_size(num("altura").map_or(ah * 0.80, |v| v * s), MIN_H, ah, s) as i32;
    let (left, top) = (area.left + (aw as i32 - w) / 2, area.top + (ah as i32 - h) / 2);
    let rect = RECT { left, top, right: left + w, bottom: top + h };
    let gpu = new_gpu(hmon)?;
    let win = make_window(gpu, rect, s)?;
    let maximize = settings.get_bool("maximizada", false) && !quiet;
    let v = Viewer::new(gpu, win, settings, s, opts.demo.clone());
    let hwnd = v.hwnd;
    OPEN.with(|o| *o.borrow_mut() = Some(v));
    with(|v| {
        v.begin(files);
        // O primeiro quadro já com a janela pronta, sem piscar.
        v.draw();
    });
    unsafe {
        let show = if quiet { SW_SHOWNOACTIVATE } else if maximize { SW_SHOWMAXIMIZED } else { SW_SHOW };
        let _ = ShowWindow(hwnd, show);
        if !quiet {
            let _ = SetForegroundWindow(hwnd);
        }
    }
    after();
    Ok(())
}

/// Janela sem moldura, mas com tudo o que o Windows faz por uma janela comum: encaixar nos lados,
/// maximizar arrastando, animações, Alt+Tab.
fn make_window(gpu: &'static Gpu, rect: RECT, s: f32) -> windows_core::Result<GlassWin> {
    let mut params = panel_params(RADIUS);
    params.tint = [0.05, 0.055, 0.07, 0.97];
    params.body_alpha = 1.0;
    params.cursor_radius = 160.0;
    params.cursor_intensity = 0.0;
    let mut win = GlassWin::new_class(CLASS_NAME, gpu, rect, s, true, true, params)?;
    win.set_topmost(false);
    unsafe {
        let h = win.hwnd;
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(h, GWL_EXSTYLE, ((ex & !(WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0)) | WS_EX_APPWINDOW.0) as isize);
        SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_THICKFRAME | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX).0 as isize);
        SetWindowPos(h, None, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE)?;
        DragAcceptFiles(h, true);
    }
    work::set_window(win.hwnd);
    files::set_window(win.hwnd);
    Ok(win)
}

/// Recebe mensagens e desenha quando algo muda; parado, dorme.
fn pump(end: Option<Instant>) -> i32 {
    let mut msg = MSG::default();
    loop {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return msg.wParam.0 as i32;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if end.is_some_and(|e| Instant::now() >= e) {
            OPEN.with(|o| *o.borrow_mut() = None);
            return 0;
        }
        let (wait, handle) = with(|v| v.next()).unwrap_or((None, None));
        after();
        let left = end.map(|e| e.saturating_duration_since(Instant::now()).as_millis() as u32 + 1);
        unsafe {
            match (wait, handle) {
                // Vai desenhar: espera a tela pedir o próximo quadro.
                (Some(0), Some(h)) => {
                    if MsgWaitForMultipleObjectsEx(Some(&[h]), 100, QS_ALLINPUT, MWMO_INPUTAVAILABLE) == WAIT_OBJECT_0 {
                        with(|v| v.draw());
                        after();
                    }
                }
                (w, _) => {
                    let ms = w.unwrap_or(INFINITE).min(left.unwrap_or(INFINITE));
                    MsgWaitForMultipleObjectsEx(None, ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
        }
    }
}

/// Faz o que não pode ser feito com a janela emprestada.
fn after() {
    while let Some(a) = with(|v| if v.after.is_empty() { None } else { Some(v.after.remove(0)) }).flatten() {
        let Some(hwnd) = with(|v| v.hwnd) else { return };
        // Enquanto um menu ou uma caixa está aberta, a janela continua se desenhando.
        let timer = |on: bool| unsafe {
            if on {
                SetTimer(Some(hwnd), TIMER_FRAME, 15, None);
            } else {
                let _ = KillTimer(Some(hwnd), TIMER_FRAME);
            }
        };
        unsafe {
            match a {
                After::Menu(at) => {
                    timer(true);
                    act::context_menu(hwnd, at);
                    timer(false);
                }
                After::SaveMenu(at) => {
                    timer(true);
                    act::save_menu(hwnd, at);
                    timer(false);
                }
                After::Drag(p) => {
                    crate::dragout::drag_files(&[p]);
                    with(|v| {
                        v.press = Press::None;
                        v.dirty = true;
                    });
                }
                After::OpenDialog(slot) => {
                    timer(true);
                    if let Some(p) = act::choose(hwnd) {
                        with(|v| if slot == 0 { v.go(Go::Photo(p)) } else { v.show(1, p, 0) });
                    }
                    timer(false);
                }
                After::SaveAs => {
                    timer(true);
                    if let Some((src, fmt)) = with(|v| v.save_as_start()).flatten() {
                        if let Some((out, fmt)) = act::choose_save(hwnd, &src, fmt) {
                            with(|v| v.save(work::What::Copy(out), Some(fmt)));
                        }
                    }
                    timer(false);
                }
                After::OpenWith(p) => crate::explorer::open_with(p),
                After::Minimize => {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
                After::ToggleMax => {
                    let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
                After::Full(on) => full_screen(hwnd, on),
                After::Move(r) => {
                    let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                After::Rebuild => rebuild(),
                After::Close => {
                    with(|v| v.save_place());
                    let v = OPEN.with(|o| o.borrow_mut().take());
                    work::stop();
                    drop(v);
                    return;
                }
            }
        }
    }
}

fn full_screen(hwnd: HWND, on: bool) {
    unsafe {
        if on {
            let mut place = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(hwnd, &mut place);
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            with(|v| v.full = Some(Full { place, style }));
            FULL.store(true, Relaxed);
            let m = crate::sys::monitor_info(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)).rcMonitor;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style & !((WS_THICKFRAME | WS_CAPTION | WS_MAXIMIZE).0 as isize));
            let _ = SetWindowPos(hwnd, None, m.left, m.top, m.right - m.left, m.bottom - m.top, SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
        } else if let Some(f) = with(|v| v.full.take()).flatten() {
            FULL.store(false, Relaxed);
            SetWindowLongPtrW(hwnd, GWL_STYLE, f.style);
            let _ = SetWindowPlacement(hwnd, &f.place);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
        }
    }
    with(|v| {
        v.follow();
        v.last_move = Instant::now();
        v.dirty = true;
        v.draw();
    });
}

/// A placa de vídeo reiniciou: outra placa e outra janela, com a mesma foto e a mesma edição.
fn rebuild() {
    let Some((rect, s, old)) = with(|v| (v.win.as_ref().map_or(RECT::default(), |w| w.rect), v.s, v.win.take())) else { return };
    log::warn!("visualizador: refazendo a parte gráfica");
    let hmon = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) };
    SWAPPING.store(true, Relaxed);
    drop(old);
    SWAPPING.store(false, Relaxed);
    crate::menu::gpu_changed();
    let made = new_gpu(hmon).and_then(|g| Ok((g, make_window(g, rect, s)?)));
    match made {
        Ok((gpu, win)) => {
            let hwnd = win.hwnd;
            with(|v| v.regained(gpu, win));
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        Err(e) => {
            log::error!("visualizador: sem placa de vídeo ({e})");
            unsafe { PostQuitMessage(1) };
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // Sem moldura do Windows: a janela inteira é nossa.
            WM_NCCALCSIZE if wp.0 != 0 => return LRESULT(0),
            WM_NCPAINT => return LRESULT(0),
            WM_NCACTIVATE => {
                with(|v| v.dirty = true);
                return LRESULT(1);
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let _ = ValidateRect(Some(hwnd), None);
                with(|v| v.dirty = true);
                return LRESULT(0);
            }
            // Maximizada: exatamente a área livre do monitor (sem isto, passa das bordas).
            WM_WINDOWPOSCHANGING => {
                let p = &mut *(lp.0 as *mut WINDOWPOS);
                if IsZoomed(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !FULL.load(Relaxed) && !p.flags.contains(SWP_NOSIZE) {
                    let r = RECT { left: p.x, top: p.y, right: p.x + p.cx, bottom: p.y + p.cy };
                    let a = crate::sys::monitor_info(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST)).rcWork;
                    (p.x, p.y, p.cx, p.cy) = (a.left, a.top, a.right - a.left, a.bottom - a.top);
                }
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let m = &mut *(lp.0 as *mut MINMAXINFO);
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let (s, a) = (crate::sys::monitor_scale(mon), crate::sys::monitor_info(mon).rcWork);
                let least = |min: f32, room: i32| first_size(0.0, min, room as f32, s) as i32;
                m.ptMinTrackSize = POINT { x: least(MIN_W, a.right - a.left), y: least(MIN_H, a.bottom - a.top) };
                return LRESULT(0);
            }
            // Movendo ou esticando: o Windows roda o próprio laço, e nós seguimos animando.
            WM_ENTERSIZEMOVE => {
                SetTimer(Some(hwnd), TIMER_FRAME, 15, None);
                return LRESULT(0);
            }
            WM_EXITSIZEMOVE => {
                let _ = KillTimer(Some(hwnd), TIMER_FRAME);
                return LRESULT(0);
            }
            WM_DESTROY => {
                if !SWAPPING.load(Relaxed) {
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            // O Windows avisa em voz alta quando uma tecla de menu não acha dono.
            WM_SYSCHAR => return LRESULT(0),
            WM_SYSCOMMAND if wp.0 & 0xfff0 == SC_KEYMENU as usize => return LRESULT(0),
            _ => {}
        }
        let r = with(|v| if v.hwnd == hwnd { v.handle(msg, wp, lp) } else { None }).flatten();
        // Dentro de outro laço (menu, mover a janela) o que depende do laço principal espera.
        // (WM_NULL é o próprio aviso: responder a ele com outro não acabaria nunca.)
        if msg != WM_TIMER && msg != WM_NULL {
            after_soon(hwnd);
        }
        r.unwrap_or_else(|| DefWindowProcW(hwnd, msg, wp, lp))
    }
}

/// Acorda o laço principal se há algo para fazer fora da janela emprestada.
fn after_soon(hwnd: HWND) {
    if with(|v| !v.after.is_empty()).unwrap_or(false) {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abre_em_qualquer_monitor() {
        // Em pé (1080 de largura) a 200%: o mínimo (1120) não cabe, e a janela fica na tela.
        assert_eq!(first_size(1080.0 * 0.62, MIN_W, 1080.0, 2.0), 1048.0);
        for room in [480.0, 720.0, 768.0, 1080.0, 1440.0, 2560.0, 3840.0f32] {
            for s in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 5.0f32] {
                for want in [0.0, room * 0.62, room * 3.0] {
                    for min in [MIN_W, MIN_H] {
                        let v = first_size(want, min, room, s);
                        assert!(v >= 1.0 && v <= room, "{room} a {s}: {v}");
                        assert!(min * s > room - 16.0 * s || v >= min * s);
                    }
                }
            }
        }
        // Com espaço de sobra, nada muda.
        assert_eq!(first_size(900.0, MIN_W, 1920.0, 1.0), 900.0);
    }

    #[test]
    fn limite_sem_espaco_fica_no_comeco() {
        use crate::sys::limit;
        assert_eq!((limit(5, 0, 10), limit(-3, 0, 10), limit(30, 0, 10), limit(5, 8, 2)), (5, 0, 10, 8));
    }
}
