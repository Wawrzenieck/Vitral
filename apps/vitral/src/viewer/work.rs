//! O que demora fica fora da thread da tela: abrir fotos, buscar o pedaço ampliado, tocar as
//! animações, ler a pasta, gravar.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_core::HSTRING;

use vitral_convert::photo::{self, Area, Image, Kind, Movie, Photo, SaveAs};

use super::edit::{self, Edit, Tool};
use crate::explorer::model::natural;
use crate::explorer::work::{Op, Undo, run, run_undo, with_com};

/// Há resultados em `take`.
pub const WM_APP_VIEWER: u32 = WM_APP + 75;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

pub fn set_window(h: HWND) {
    WINDOW.store(h.0 as isize, Ordering::Release);
}

#[derive(Clone, Debug)]
pub struct Meta {
    pub w: u32,
    pub h: u32,
    pub kind: Kind,
    pub format: String,
    pub alpha: bool,
}

pub enum Done {
    Opened {
        slot: usize,
        ticket: u64,
        meta: Meta,
        image: Image,
        hist: Box<[u32; 256]>,
        /// Prévia da câmera: a foto de verdade ainda vem.
        rough: bool,
    },
    Failed { slot: usize, ticket: u64, why: String, store: Option<&'static str> },
    Patch { slot: usize, ticket: u64, area: Area, image: Option<Image> },
    Frame { ticket: u64, image: Image },
    Folder { ticket: u64, files: Vec<PathBuf> },
    Saved(Box<Saved>),
    /// Uma gravação por cima foi desfeita (ou não deu).
    Back { path: PathBuf, ok: bool },
    Info { path: PathBuf, rows: Vec<(String, String)>, place: Option<(f64, f64)> },
}

static DONE: Mutex<Vec<Done>> = Mutex::new(Vec::new());

pub fn take() -> Vec<Done> {
    std::mem::take(&mut *DONE.lock().unwrap())
}

fn send(d: Done) {
    DONE.lock().unwrap().push(d);
    let h = WINDOW.load(Ordering::Acquire);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_VIEWER, WPARAM(0), LPARAM(0));
        }
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).stack_size(1 << 20).spawn(f) {
        log::warn!("visualizador: sem thread para {name} ({e})");
    }
}

// ---------- abrir e ampliar ----------

enum Ask {
    Open { slot: usize, ticket: u64, path: PathBuf, page: u32, max: (u32, u32) },
    Patch { slot: usize, ticket: u64, area: Area, w: u32, h: u32 },
    /// O zoom acabou: solta a foto inteira.
    Release(usize),
    Close(usize),
}

struct Queue {
    asks: VecDeque<Ask>,
    /// A foto que deve vir em seguida (preparada quando não há mais nada a fazer).
    next: Option<(PathBuf, (u32, u32))>,
    running: bool,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { asks: VecDeque::new(), next: None, running: false });
static MORE: Condvar = Condvar::new();

fn ask(a: Ask) {
    let mut q = QUEUE.lock().unwrap();
    // O pedido novo toma o lugar do antigo que ainda não começou.
    q.asks.retain(|o| match (&a, o) {
        (Ask::Open { slot, .. } | Ask::Close(slot), Ask::Open { slot: s, .. } | Ask::Patch { slot: s, .. } | Ask::Release(s)) => slot != s,
        (Ask::Patch { slot, .. }, Ask::Patch { slot: s, .. }) => slot != s,
        _ => true,
    });
    q.asks.push_back(a);
    if !q.running {
        q.running = true;
        spawn("fotos", || with_com(open_loop));
    }
    MORE.notify_all();
}

/// Abre a foto reduzida para caber em `max` (largura e altura da tela).
pub fn open(slot: usize, ticket: u64, path: PathBuf, page: u32, max: (u32, u32)) {
    ask(Ask::Open { slot, ticket, path, page, max });
}

pub fn patch(slot: usize, ticket: u64, area: Area, w: u32, h: u32) {
    ask(Ask::Patch { slot, ticket, area, w, h });
}

pub fn release(slot: usize) {
    ask(Ask::Release(slot));
}

pub fn close(slot: usize) {
    ask(Ask::Close(slot));
}

/// Deixa a próxima foto pronta (as setas ficam instantâneas).
pub fn prepare(path: PathBuf, max: (u32, u32)) {
    let mut q = QUEUE.lock().unwrap();
    q.next = Some((path, max));
    MORE.notify_all();
}

struct Ready {
    path: PathBuf,
    max: (u32, u32),
    date: Option<std::time::SystemTime>,
    photo: Photo,
    image: Image,
    hist: Box<[u32; 256]>,
    at: Instant,
}

fn date_of(p: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Quantos pixels há em cada nível de brilho (uma amostra basta).
pub fn histogram(im: &Image) -> Box<[u32; 256]> {
    let mut h = Box::new([0u32; 256]);
    let step = (im.bgra.len() / 4 / 200_000).max(1);
    for p in im.bgra.chunks_exact(4).step_by(step) {
        if p[3] > 200 {
            h[(p[2] as usize * 54 + p[1] as usize * 183 + p[0] as usize * 19) >> 8] += 1;
        }
    }
    h
}

fn load(path: &Path, page: u32, max: (u32, u32), early: impl FnOnce(&Photo)) -> vitral_convert::Result<(Photo, Image)> {
    let p = Photo::open(path, page)?;
    early(&p);
    // Animações são pequenas: vão inteiras.
    let max = if p.kind == Kind::Moving { (max.0.max(4096), max.1.max(4096)) } else { max };
    let im = p.small(max.0, max.1)?;
    Ok((p, im))
}

fn meta(p: &Photo) -> Meta {
    Meta { w: p.w, h: p.h, kind: p.kind, format: p.format.clone(), alpha: p.alpha }
}

fn open_loop() {
    let mut slots: [Option<Photo>; 2] = [None, None];
    let mut ready: Option<Ready> = None;
    loop {
        let mut q = QUEUE.lock().unwrap();
        let a = loop {
            if let Some(a) = q.asks.pop_front() {
                break Some(a);
            }
            if q.next.is_some() {
                break None;
            }
            // A foto preparada e não usada não fica ocupando memória.
            if ready.as_ref().is_some_and(|r| r.at.elapsed() > Duration::from_secs(20)) {
                ready = None;
            }
            q = if ready.is_some() { MORE.wait_timeout(q, Duration::from_secs(5)).unwrap().0 } else { MORE.wait(q).unwrap() };
        };
        let next = if a.is_none() { q.next.take() } else { None };
        drop(q);
        if let Some((path, max)) = next {
            if ready.as_ref().is_some_and(|r| r.path == path && r.max == max) {
                continue;
            }
            ready = None;
            let date = date_of(&path);
            if let Ok((p, image)) = load(&path, 0, max, |_| {}) {
                p.release();
                ready = Some(Ready { hist: histogram(&image), path, max, date, photo: p, image, at: Instant::now() });
            }
            continue;
        }
        match a {
            Some(Ask::Open { slot, ticket, path, page, max }) => {
                slots[slot] = None;
                if let Some(r) = ready.take().filter(|r| page == 0 && r.path == path && r.max == max && r.date == date_of(&path)) {
                    send(Done::Opened { slot, ticket, meta: meta(&r.photo), image: r.image, hist: r.hist, rough: false });
                    slots[slot] = Some(r.photo);
                    continue;
                }
                let r = load(&path, page, max, |p| {
                    if let Some(im) = p.preview(max.0.max(max.1)) {
                        send(Done::Opened { slot, ticket, meta: meta(p), hist: histogram(&im), image: im, rough: true });
                    }
                });
                match r {
                    Ok((p, im)) => {
                        // Formatos nossos guardam a foto inteira ao abrir; parada, ela não precisa ficar.
                        p.release();
                        send(Done::Opened { slot, ticket, meta: meta(&p), hist: histogram(&im), image: im, rough: false });
                        slots[slot] = Some(p);
                    }
                    Err(e) => {
                        log::info!("visualizador: não abriu ({e:?})");
                        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                        let store = if std::fs::metadata(&path).is_ok_and(|m| m.len() > 0) { photo::missing_extension(&ext) } else { None };
                        send(Done::Failed { slot, ticket, why: e.message.to_string(), store });
                    }
                }
            }
            Some(Ask::Patch { slot, ticket, area, w, h }) => {
                let image = slots[slot].as_ref().and_then(|p| {
                    p.hold();
                    p.read(area, w, h).map_err(|e| log::warn!("visualizador: pedaço da foto não veio ({e:?})")).ok()
                });
                send(Done::Patch { slot, ticket, area, image });
            }
            Some(Ask::Release(slot)) => {
                if let Some(p) = &slots[slot] {
                    p.release();
                }
            }
            Some(Ask::Close(slot)) => slots[slot] = None,
            None => {}
        }
    }
}

// ---------- animação ----------

/// Muda a cada animação nova: a thread da antiga vê e termina.
static PLAYING: AtomicU64 = AtomicU64::new(0);
/// (parada, quadros a avançar mesmo parada, a tela já mostrou o último)
static REEL: Mutex<(bool, u32, bool)> = Mutex::new((false, 0, true));
static REEL_MOVED: Condvar = Condvar::new();

pub fn play(path: PathBuf, ticket: u64) {
    PLAYING.store(ticket, Ordering::Release);
    *REEL.lock().unwrap() = (false, 0, true);
    spawn("animação", move || {
        with_com(|| {
            let mut m = match Movie::open(&path) {
                Ok(m) => m,
                Err(e) => return log::warn!("visualizador: animação não abriu ({e:?})"),
            };
            let mut due = Instant::now();
            while PLAYING.load(Ordering::Acquire) == ticket {
                let Ok((image, ms)) = m.step() else { return };
                // Espera a hora deste quadro, a vez da tela e a pausa.
                let mut g = REEL.lock().unwrap();
                while PLAYING.load(Ordering::Acquire) == ticket {
                    if g.2 && g.1 > 0 {
                        g.1 -= 1;
                        break;
                    }
                    let wait = due.saturating_duration_since(Instant::now());
                    if !g.0 && g.2 && wait.is_zero() {
                        break;
                    }
                    let ms = if g.0 || !g.2 { Duration::from_millis(500) } else { wait };
                    (g, _) = REEL_MOVED.wait_timeout(g, ms).unwrap();
                }
                if PLAYING.load(Ordering::Acquire) != ticket {
                    return;
                }
                g.2 = false;
                drop(g);
                due = Instant::now().max(due) + Duration::from_millis(ms as u64);
                send(Done::Frame { ticket, image });
            }
        })
    });
}

pub fn stop() {
    PLAYING.store(0, Ordering::Release);
    REEL_MOVED.notify_all();
}

pub fn pause(on: bool) {
    REEL.lock().unwrap().0 = on;
    REEL_MOVED.notify_all();
}

pub fn one_frame() {
    REEL.lock().unwrap().1 += 1;
    REEL_MOVED.notify_all();
}

/// O quadro foi desenhado: pode vir o próximo.
pub fn frame_shown() {
    REEL.lock().unwrap().2 = true;
    REEL_MOVED.notify_all();
}

// ---------- a pasta ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Order {
    #[default]
    Name,
    Newest,
    Oldest,
}

impl Order {
    pub const ALL: [Order; 3] = [Order::Name, Order::Newest, Order::Oldest];
    pub fn key(self) -> &'static str {
        ["nome", "novas", "antigas"][self as usize]
    }
    pub fn name(self) -> &'static str {
        ["Nome", "Mais novas primeiro", "Mais antigas primeiro"][self as usize]
    }
}

pub fn list(dir: PathBuf, order: Order, ticket: u64) {
    spawn("pasta", move || {
        let files = pictures(&dir, order);
        send(Done::Folder { ticket, files });
    });
}

pub fn pictures(dir: &Path, order: Order) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(String, u64, PathBuf)> = read
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if !photo::can_open(&p) {
                return None;
            }
            let m = e.metadata().ok()?;
            // Pastas e arquivos escondidos ou do sistema ficam de fora.
            (!m.is_dir() && m.file_attributes() & 6 == 0).then(|| (e.file_name().to_string_lossy().to_lowercase(), m.last_write_time(), p))
        })
        .collect();
    v.sort_by(|a, b| {
        let name = || natural(&a.0, &b.0);
        match order {
            Order::Name => name(),
            Order::Newest => b.1.cmp(&a.1).then_with(name),
            Order::Oldest => a.1.cmp(&b.1).then_with(name),
        }
    });
    v.into_iter().map(|x| x.2).collect()
}

// ---------- gravar ----------

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Uma cópia (ou "salvar como").
    Copy(PathBuf),
    /// No lugar da original, que vai para a lixeira.
    Over,
    /// Para a área de transferência.
    Clipboard,
    /// Num arquivo temporário, para outro uso.
    Temp(Then),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Then {
    Print,
    /// Papel de parede: 0 = todos, 1.. = um monitor, 255 = atravessando todos.
    Wallpaper(u8),
}

pub struct SaveJob {
    pub src: PathBuf,
    pub page: u32,
    pub edit: Edit,
    pub what: What,
    pub format: SaveAs,
    pub quality: f32,
    /// Leva junto data, lugar e câmera.
    pub keep_data: bool,
}

pub struct Saved {
    pub src: PathBuf,
    pub what: What,
    /// O arquivo gravado.
    pub out: Option<PathBuf>,
    /// Para a área de transferência (BGRA sem multiplicar).
    pub image: Option<Image>,
    pub undo: Undo,
    pub error: Option<String>,
}

pub fn save(job: SaveJob) {
    spawn("salvar", move || {
        let r = with_com(|| do_save(&job));
        let mut s = Saved { src: job.src, what: job.what, out: None, image: None, undo: Vec::new(), error: None };
        match r {
            Ok((out, image, undo)) => (s.out, s.image, s.undo) = (out, image, undo),
            Err(e) => {
                log::warn!("visualizador: não salvou ({e:?})");
                s.error = Some(e.message.to_string());
            }
        }
        send(Done::Saved(Box::new(s)));
    });
}

/// Volta a foto ao que era antes de gravar por cima.
pub fn unsave(path: PathBuf, undo: Undo, turn: Option<u16>) {
    spawn("desfazer", move || {
        let ok = with_com(|| match turn {
            Some(t) => photo::turn_in_place(&path, t),
            None => {
                run(&Op::Recycle(vec![path.clone()]));
                !path.exists() && !run_undo(&undo).failed
            }
        });
        send(Done::Back { path, ok });
    });
}

pub fn temp_dir() -> PathBuf {
    std::env::temp_dir().join("Vitral").join("Fotos")
}

type Out = (Option<PathBuf>, Option<Image>, Undo);

pub fn do_save(j: &SaveJob) -> vitral_convert::Result<Out> {
    // JPEG só girado: troca a marca de posição, sem gravar a foto de novo (não perde nada).
    if j.what == What::Over && j.edit.only_turned() && photo::turn_in_place(&j.src, j.edit.as_exif()) {
        return Ok((Some(j.src.clone()), None, Vec::new()));
    }
    let src = Photo::open(&j.src, j.page)?;
    let full = src.full()?;
    drop(src);
    let (mut im, m) = edit::bake(full, &j.edit);
    super::marks::burn(&mut im, &j.edit.marks, &m).map_err(|e| vitral_convert::Error::new("Não deu para gravar os desenhos na foto.", e))?;
    let from = j.keep_data.then_some(j.src.as_path());
    match &j.what {
        What::Clipboard => {
            // Em PNG também, para quem aceita transparência.
            let dir = temp_dir();
            let _ = std::fs::create_dir_all(&dir);
            let out = dir.join(format!("copia-{}.png", std::process::id()));
            let same = Image { w: im.w, h: im.h, bgra: im.bgra.clone() };
            let png = photo::save(&out, same, SaveAs::Png, 1.0, None).is_ok().then_some(out);
            Ok((png, Some(im), Vec::new()))
        }
        What::Copy(out) => {
            photo::save(out, im, j.format, j.quality, from)?;
            Ok((Some(out.clone()), None, Vec::new()))
        }
        What::Temp(Then::Print) => {
            let dir = temp_dir();
            let _ = std::fs::create_dir_all(&dir);
            let name = j.src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "foto".into());
            let out = dir.join(format!("{name}.{}", j.format.ext()));
            photo::save(&out, im, j.format, j.quality, None)?;
            Ok((Some(out), None, Vec::new()))
        }
        What::Temp(Then::Wallpaper(n)) => {
            // O Windows lê o arquivo de novo quando quer: ele tem de continuar existindo. O de antes
            // (do mesmo monitor) sai.
            let dir = vitral_core::paths::data_dir().join("papel");
            let _ = std::fs::create_dir_all(&dir);
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let start = format!("foto-{n}-");
            let out = dir.join(format!("{start}{at}.{}", j.format.ext()));
            photo::save(&out, im, j.format, 0.95, None)?;
            for old in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                if old.path() != out && old.file_name().to_string_lossy().starts_with(&start) {
                    let _ = std::fs::remove_file(old.path());
                }
            }
            Ok((Some(out), None, Vec::new()))
        }
        What::Over => {
            // Primeiro grava a nova ao lado; só então a original sai (para a lixeira).
            let new = free_name(&j.src.with_extension(format!("novo.{}", j.format.ext())));
            photo::save(&new, im, j.format, j.quality, from)?;
            let undo = run(&Op::Recycle(vec![j.src.clone()])).undo;
            if j.src.exists() {
                let _ = std::fs::remove_file(&new);
                return Err(vitral_convert::Error::new("A foto original não pôde ir para a lixeira, então ela ficou como estava. Salve uma cópia.", "ainda existe"));
            }
            std::fs::rename(&new, &j.src).map_err(|e| vitral_convert::Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
            Ok((Some(j.src.clone()), None, undo))
        }
    }
}

/// Um nome que ainda não existe: "foto (editada).jpg", "foto (editada 2).jpg"…
pub fn copy_name(src: &Path, fmt: SaveAs) -> PathBuf {
    let stem = src.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "foto".into());
    let word = vitral_core::i18n::tr("editada").into_owned();
    // Editar uma editada não vira "(editada) (editada)".
    let base = stem.rfind(&format!(" ({word}")).filter(|_| stem.ends_with(')')).map_or(stem.as_str(), |i| &stem[..i]).to_string();
    (1..)
        .map(|i| src.with_file_name(if i == 1 { format!("{base} ({word}).{}", fmt.ext()) } else { format!("{base} ({word} {i}).{}", fmt.ext()) }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| src.to_path_buf())
}

fn free_name(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let (stem, ext) = (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p.extension().unwrap_or_default().to_string_lossy().into_owned());
    (2..).map(|i| p.with_file_name(format!("{stem}{i}.{ext}"))).find(|q| !q.exists()).unwrap_or_else(|| p.to_path_buf())
}

/// O tipo em que esta edição será gravada: o mesmo da foto quando dá.
pub fn save_type(src: &Path, alpha: bool) -> SaveAs {
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match SaveAs::from_ext(&ext) {
        // GIF e ícone perderiam cores ou tamanho.
        Some(SaveAs::Gif | SaveAs::Ico) => SaveAs::Png,
        Some(f) => f,
        None if alpha || ext == "svg" => SaveAs::Png,
        None => SaveAs::Jpg,
    }
}

/// A foto de um desenho escondido não pode continuar na cópia: a miniatura guardada nos dados da
/// câmera mostraria. Com tarja ou quadradinhos, os dados da câmera não vão junto.
pub fn hides_something(e: &Edit) -> bool {
    e.marks.iter().any(|m| matches!(m.tool, Tool::Mosaic | Tool::Cover))
}

// ---------- dados da foto ----------

pub fn info(path: PathBuf) {
    spawn("dados", move || {
        let (rows, place) = with_com(|| read_info(&path));
        send(Done::Info { path, rows, place });
    });
}

/// (nome no Windows, nosso título)
const FIELDS: [(&str, &str); 16] = [
    ("System.Photo.DateTaken", "Tirada em"),
    ("System.Photo.CameraManufacturer", "Marca"),
    ("System.Photo.CameraModel", "Câmera"),
    ("System.Photo.LensModel", "Lente"),
    ("System.Photo.FNumber", "Abertura"),
    ("System.Photo.ExposureTime", "Exposição"),
    ("System.Photo.ISOSpeed", "ISO"),
    ("System.Photo.FocalLength", "Distância focal"),
    ("System.Photo.Flash", "Flash"),
    ("System.Photo.WhiteBalance", "Balanço de branco"),
    ("System.Image.BitDepth", "Bits por pixel"),
    ("System.Image.HorizontalResolution", "Pontos por polegada"),
    ("System.Title", "Título"),
    ("System.Author", "Autor"),
    ("System.Copyright", "Direitos"),
    ("System.ApplicationName", "Programa"),
];

pub fn read_info(path: &Path) -> (Vec<(String, String)>, Option<(f64, f64)>) {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToDouble};
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
    use windows::Win32::System::Variant::VT_EMPTY;
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_BESTEFFORT, IPropertyStore, PDFF_DEFAULT, PSFormatForDisplayAlloc, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName};
    let mut rows = Vec::new();
    unsafe {
        let Ok(store) = SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(&HSTRING::from(path.as_os_str()), None::<&IBindCtx>, GPS_BESTEFFORT) else { return (rows, None) };
        let get = |name: &str| {
            let mut k = PROPERTYKEY::default();
            PSGetPropertyKeyFromName(&HSTRING::from(name), &mut k).ok()?;
            let v = store.GetValue(&k).ok()?;
            (v.Anonymous.Anonymous.vt != VT_EMPTY).then_some((k, v))
        };
        for (name, label) in FIELDS {
            let Some((k, mut v)) = get(name) else { continue };
            if let Ok(t) = PSFormatForDisplayAlloc(&k, &v, PDFF_DEFAULT) {
                let text: String = t.to_string().unwrap_or_default().chars().filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\0')).collect();
                CoTaskMemFree(Some(t.0 as *const _));
                if !text.trim().is_empty() {
                    rows.push((label.to_string(), text.trim().to_string()));
                }
            }
            let _ = PropVariantClear(&mut v);
        }
        let number = |name: &str| {
            let (_, mut v) = get(name)?;
            let n = PropVariantToDouble(&v).ok();
            let _ = PropVariantClear(&mut v);
            n
        };
        let place = number("System.GPS.LatitudeDecimal").zip(number("System.GPS.LongitudeDecimal")).filter(|p| *p != (0.0, 0.0));
        (rows, place)
    }
}

#[cfg(test)]
mod tests {
    use super::super::edit::{Mark, Rc};
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vitral-ver-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    fn picture(w: u32, h: u32) -> Image {
        Image { w, h, bgra: (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 128, 255]).collect() }
    }

    #[test]
    fn only_pictures_in_human_order() {
        let d = dir("ordem");
        for n in ["foto10.JPG", "foto2.jpg", "notas.txt", "b.psd", "filme.mp4"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        std::fs::create_dir(d.join("pasta.jpg")).unwrap();
        let names: Vec<_> = pictures(&d, Order::Name).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["b.psd", "foto2.jpg", "foto10.JPG"]);
        assert_eq!(pictures(&d, Order::Newest).len(), 3);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn copies_never_replace_anything() {
        let d = dir("copia");
        let src = d.join("praia.jpg");
        let a = copy_name(&src, SaveAs::Jpg);
        std::fs::write(&a, "x").unwrap();
        let b = copy_name(&src, SaveAs::Jpg);
        assert!(a != b && !b.exists() && b.parent() == Some(d.as_path()));
        // A cópia de uma cópia não repete a palavra.
        let c = copy_name(&a, SaveAs::Png);
        assert_eq!(c.file_stem().unwrap().to_string_lossy().matches('(').count(), 1);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn an_edited_copy_has_everything_and_the_original_is_untouched() {
        com();
        let d = dir("editada");
        let src = d.join("a.png");
        photo::save(&src, picture(80, 60), SaveAs::Png, 0.9, None).unwrap();
        let before = std::fs::read(&src).unwrap();
        let mut e = Edit { crop: Some(Rc { x: 10.0, y: 10.0, w: 40.0, h: 20.0 }), ..Edit::default() };
        e.marks = std::sync::Arc::new(vec![Mark { tool: Tool::Cover, pts: vec![(10.0, 10.0), (20.0, 20.0)], color: [1.0; 3], size: 2.0, fill: false, text: String::new() }]);
        e.turn_right(80.0, 60.0);
        let out = copy_name(&src, SaveAs::Png);
        let job = SaveJob { src: src.clone(), page: 0, edit: e, what: What::Copy(out.clone()), format: SaveAs::Png, quality: 0.9, keep_data: true };
        do_save(&job).unwrap();
        let im = Photo::open(&out, 0).unwrap().full().unwrap();
        assert_eq!((im.w, im.h), (20, 40));
        // A tarja girou junto: agora está em cima, à direita.
        assert_eq!(im.bgra[(2 * 20 + 15) * 4..][..4], [255; 4]);
        assert_ne!(im.bgra[(30 * 20 + 5) * 4..][..4], [255; 4]);
        assert_eq!(std::fs::read(&src).unwrap(), before);
        assert!(hides_something(&job.edit) && !hides_something(&Edit::default()));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn right_type_for_each_photo() {
        let t = |n: &str, a| save_type(Path::new(n), a);
        assert_eq!((t("a.jpeg", false), t("a.PNG", true), t("a.gif", true)), (SaveAs::Jpg, SaveAs::Png, SaveAs::Png));
        assert_eq!((t("a.webp", false), t("a.webp", true), t("a.nef", false), t("a.svg", false)), (SaveAs::Jpg, SaveAs::Png, SaveAs::Jpg, SaveAs::Png));
    }

    #[test]
    fn the_histogram_counts_light() {
        let h = histogram(&Image { w: 10, h: 10, bgra: [[0u8, 0, 0, 255], [255, 255, 255, 255]].concat().repeat(50) });
        assert_eq!((h[0], h[255]), (50, 50));
    }
}
