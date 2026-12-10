//! Busca rápida (Alt+Espaço): apps, projetos recentes, prompts prontos, histórico do que foi
//! copiado, contas, comandos e pesquisa na web.
//!
//! A janela só existe enquanto está aberta (fechada, não gasta nada). Ficam na memória só a
//! lista de apps (texto), o histórico de cópias (até 40) e os prompts.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, ID2D1Bitmap1};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_productivity::clips::{History, Kind, Prompts};
use vitral_productivity::projects::Project;
use vitral_productivity::{calc, search};
use vitral_render::Gpu;

use crate::apps::{self, AppRef};
use crate::draw::rect;
use crate::glasswin::{GlassWin, panel_params};
use crate::sys;
use crate::textedit::{KeyResult, TextEdit};
use crate::text;

/// Dados novos (apps ou projetos) chegaram do thread de leitura.
pub const WM_APP_SEARCH_DATA: u32 = WM_APP + 45;

const W: f32 = 680.0;
const ROW: f32 = 48.0;
const ROWS: usize = 9;
const TOP: f32 = 70.0;
const H: f32 = TOP + ROW * ROWS as f32 + 40.0;

const G_SEARCH: &str = "\u{E721}";
const G_FOLDER: &str = "\u{E8B7}";
const G_PROMPT: &str = "\u{E82F}";
const G_PASTE: &str = "\u{E77F}";
const G_CODE: &str = "\u{E943}";
const G_ERROR: &str = "\u{E783}";
const G_LINK: &str = "\u{E71B}";
const G_CALC: &str = "\u{E8EF}";
const G_WEB: &str = "\u{E774}";
const G_CLIP: &str = "\u{E8C6}";
const G_ADD: &str = "\u{E710}";
const G_PIN: &str = "\u{E718}";
const G_APP: &str = "\u{ECAA}";

/// Projeto com o que o git diz (mudanças não salvas num commit).
#[derive(Clone, Debug)]
pub struct ProjInfo {
    pub p: Project,
    pub changes: Option<u32>,
}

/// O que fica na memória entre uma busca e outra.
pub struct SearchData {
    pub history: History,
    pub prompts: Prompts,
    apps: Arc<Mutex<Vec<(String, String)>>>,
    apps_at: Option<Instant>,
    projects: Arc<Mutex<Vec<ProjInfo>>>,
    /// Quantas vezes cada coisa foi escolhida (para subir na lista).
    usage: HashMap<String, u32>,
    usage_path: PathBuf,
    /// Hora do último "recortar a tela" (para avisar quando a imagem chegar).
    pub snip_at: Option<Instant>,
}

impl SearchData {
    pub fn load() -> Self {
        let dir = vitral_core::paths::data_dir();
        let usage_path = dir.join("busca_uso.txt");
        let usage = std::fs::read_to_string(&usage_path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('\t').and_then(|(n, k)| Some((k.to_string(), n.parse().ok()?))))
            .collect();
        Self {
            history: History::load(Some(dir.join("copias_fixadas.txt"))),
            prompts: Prompts::load(Some(dir.join("prompts.txt"))),
            apps: Arc::new(Mutex::new(Vec::new())),
            apps_at: None,
            projects: Arc::new(Mutex::new(Vec::new())),
            usage,
            usage_path,
            snip_at: None,
        }
    }

    fn used(&mut self, key: &str) {
        *self.usage.entry(key.to_string()).or_insert(0) += 1;
        let mut v: Vec<(&String, &u32)> = self.usage.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        let body: String = v.iter().take(300).map(|(k, n)| format!("{n}\t{k}\n")).collect();
        let _ = std::fs::write(&self.usage_path, body);
    }

    /// Relê apps (se a lista tem mais de 5 min) e projetos, num thread à parte.
    fn refresh(&mut self, notify: HWND) {
        let apps_old = self.apps_at.is_none_or(|t| t.elapsed() > Duration::from_secs(300));
        if apps_old {
            self.apps_at = Some(Instant::now());
        }
        let (apps, projects) = (self.apps.clone(), self.projects.clone());
        let notify = notify.0 as isize;
        let _ = std::thread::Builder::new().name("busca".into()).stack_size(512 * 1024).spawn(move || {
            let post = || unsafe {
                let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_APP_SEARCH_DATA, WPARAM(0), LPARAM(0));
            };
            if apps_old {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                }
                let mut list = apps::all_apps();
                list.sort_by_key(|a| a.0.to_lowercase());
                list.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
                *apps.lock().unwrap() = list;
                post();
            }
            let mut ps: Vec<ProjInfo> = vitral_productivity::projects::recent(12).into_iter().map(|p| ProjInfo { p, changes: None }).collect();
            *projects.lock().unwrap() = ps.clone();
            post();
            // Mudanças do git: só dos primeiros, e só onde há git.
            for pi in ps.iter_mut().take(8) {
                if pi.p.path.join(".git").exists() {
                    pi.changes = git_changes(&pi.p.path);
                }
            }
            *projects.lock().unwrap() = ps;
            post();
        });
    }
}

/// Quantos arquivos mudaram desde o último commit (`git status --porcelain`).
fn git_changes(dir: &Path) -> Option<u32> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["status", "--porcelain"])
        .creation_flags(0x0800_0000) // sem janela
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().count() as u32)
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    App { name: String, id: String },
    Project(usize),
    Prompt(usize),
    Clip(usize),
    SavePrompt(String),
    Calc(f64),
    Web(String),
    Snip,
    Settings(&'static str, &'static str),
}

/// O que fazer depois de fechar (fora do borrow da busca).
pub enum After {
    None,
    /// Colar na janela que estava na frente.
    Paste(HWND),
}

pub struct Launcher {
    pub win: GlassWin,
    edit: TextEdit,
    prev_fg: HWND,
    /// Janela principal do Vitral (dona do que a busca copia, pois a da busca fecha).
    notify: HWND,
    items: Vec<(Item, u32)>,
    sel: usize,
    first: usize,
    mouse: Option<(f32, f32)>,
    hits: Vec<(usize, D2D_RECT_F)>,
    icons: HashMap<String, Option<ID2D1Bitmap1>>,
    pub dirty: bool,
    opened: Instant,
    surrogate: Option<u16>,
    hint: Option<String>,
    query: String,
}

impl Launcher {
    pub fn open(gpu: &Gpu, data: &mut SearchData, notify: HWND, prints: bool) -> windows_core::Result<Self> {
        let prev_fg = unsafe { GetForegroundWindow() };
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        let m = sys::monitor_info(hmon).rcWork;
        let s = sys::monitor_scale(hmon);
        let (w, h) = ((W * s) as i32, (H * s) as i32);
        let left = m.left + ((m.right - m.left) - w) / 2;
        let top = m.top + ((m.bottom - m.top) as f32 * 0.18) as i32;
        let rc = RECT { left, top, right: left + w, bottom: (top + h).min(m.bottom - 8) };
        let mut params = panel_params(18.0);
        params.tint = [0.04, 0.045, 0.06, 0.72];
        let win = GlassWin::new(gpu, rc, s, true, prints, params)?;
        win.show(true);
        unsafe {
            let _ = SetForegroundWindow(win.hwnd);
            let _ = SetFocus(Some(win.hwnd));
        }
        data.refresh(notify);
        let mut l = Self {
            win,
            edit: TextEdit::new("Buscar apps, projetos, prompts, copiados… ou faça uma conta", false),
            prev_fg,
            notify,
            items: Vec::new(),
            sel: 0,
            first: 0,
            mouse: None,
            hits: Vec::new(),
            icons: HashMap::new(),
            dirty: true,
            opened: Instant::now(),
            surrogate: None,
            hint: None,
            query: String::new(),
        };
        l.rebuild(data);
        Ok(l)
    }

    pub fn hwnd(&self) -> HWND {
        self.win.hwnd
    }

    /// Refaz a lista para o texto digitado.
    pub fn rebuild(&mut self, data: &SearchData) {
        let raw = self.edit.text.clone();
        let q = search::normalize(raw.trim());
        let mut v: Vec<(Item, u32)> = Vec::new();
        let boost = |key: &str| data.usage.get(key).map_or(0, |n| (*n).min(20) * 2);
        let projects = data.projects.lock().unwrap().clone();
        if q.is_empty() {
            v.push((Item::Snip, 0));
            for (i, _) in projects.iter().enumerate().take(4) {
                v.push((Item::Project(i), 0));
            }
            for (i, _) in data.prompts.items.iter().enumerate().take(3) {
                v.push((Item::Prompt(i), 0));
            }
            for (i, _) in data.history.items.iter().enumerate().take(8) {
                v.push((Item::Clip(i), 0));
            }
        } else {
            if let Some(r) = calc::eval(raw.trim()) {
                v.push((Item::Calc(r), 1000));
            }
            for (name, id) in data.apps.lock().unwrap().iter() {
                let sc = search::score(&q, &search::normalize(name));
                if sc > 0 {
                    v.push((Item::App { name: name.clone(), id: id.clone() }, sc + 6 + boost(id)));
                }
            }
            for (i, p) in projects.iter().enumerate() {
                let sc = search::score(&q, &search::normalize(&p.p.name));
                if sc > 0 {
                    v.push((Item::Project(i), sc + 4 + boost(&p.p.path.to_string_lossy())));
                }
            }
            for (i, t) in data.prompts.items.iter().enumerate() {
                let sc = search::score(&q, &search::normalize(t)).min(60);
                if sc >= 60 {
                    v.push((Item::Prompt(i), sc));
                }
            }
            for (i, c) in data.history.items.iter().enumerate() {
                if search::normalize(&c.text).contains(&q) {
                    v.push((Item::Clip(i), 65 + if c.pinned { 5 } else { 0 }));
                }
            }
            for (label, words, uri) in COMMANDS {
                let sc = words.split(' ').map(|w| search::score(&q, w)).max().unwrap_or(0).max(search::score(&q, &search::normalize(label)));
                if sc > 0 {
                    v.push((Item::Settings(label, uri), sc));
                }
            }
            if ["recortar", "print", "captura", "screenshot", "tela"].iter().any(|w| search::score(&q, w) >= 80) {
                v.push((Item::Snip, 75));
            }
            v.sort_by(|a, b| b.1.cmp(&a.1));
            v.truncate(30);
            v.push((Item::Web(raw.trim().to_string()), 1));
            if raw.trim().chars().count() >= 8 {
                v.push((Item::SavePrompt(raw.trim().to_string()), 0));
            }
        }
        self.items = v;
        self.query = raw;
        self.sel = 0;
        self.first = 0;
        self.dirty = true;
    }

    fn label(&self, data: &SearchData, it: &Item) -> (String, String, &'static str) {
        let one = |t: &str| -> String {
            let line: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if line.chars().count() > 90 { line.chars().take(88).collect::<String>() + "…" } else { line }
        };
        let projects = data.projects.lock().unwrap();
        match it {
            Item::App { name, .. } => (name.clone(), "App".into(), G_APP),
            Item::Project(i) => match projects.get(*i) {
                Some(p) => {
                    let mut sub = String::from("Projeto");
                    if let Some(b) = &p.p.branch {
                        sub.push_str(&format!(" · {b}"));
                    }
                    match p.changes {
                        Some(0) => sub.push_str(" · tudo salvo no git"),
                        Some(1) => sub.push_str(" · 1 arquivo mudado"),
                        Some(n) => sub.push_str(&format!(" · {n} arquivos mudados")),
                        None => {}
                    }
                    sub.push_str(&format!(" · {}", p.p.path.display()));
                    (p.p.name.clone(), sub, G_FOLDER)
                }
                None => (String::new(), String::new(), G_FOLDER),
            },
            Item::Prompt(i) => (one(data.prompts.items.get(*i).map_or("", |s| s)), "Prompt pronto · Enter cola".into(), G_PROMPT),
            Item::Clip(i) => match data.history.items.get(*i) {
                Some(c) => {
                    let (k, g) = match c.kind {
                        Kind::Code => ("código", G_CODE),
                        Kind::Error => ("erro", G_ERROR),
                        Kind::Link => ("link", G_LINK),
                        Kind::Text => ("texto", G_PASTE),
                    };
                    let lines = c.text.lines().count();
                    let extra = if lines > 1 { format!(" · {lines} linhas") } else { String::new() };
                    let pin = if c.pinned { " · fixado" } else { "" };
                    (one(&c.text), format!("Copiado · {k}{extra}{pin}"), if c.pinned { G_PIN } else { g })
                }
                None => (String::new(), String::new(), G_PASTE),
            },
            Item::SavePrompt(t) => (format!("Guardar como prompt: {}", one(t)), "Fica na lista de prompts prontos".into(), G_ADD),
            Item::Calc(r) => (format!("= {}", calc::format(*r)), "Conta · Enter copia o resultado".into(), G_CALC),
            Item::Web(t) => (format!("Pesquisar na web: {}", one(t)), "Abre no navegador".into(), G_WEB),
            Item::Snip => ("Recortar a tela para a IA".into(), "Escolha a área; a imagem fica pronta para colar (Ctrl+V)".into(), G_CLIP),
            Item::Settings(label, _) => ((*label).into(), "Configurações do Windows".into(), "\u{E713}"),
        }
    }

    fn hint_for(&self, it: Option<&Item>) -> &'static str {
        match it {
            Some(Item::Project(_)) => "Enter editor  ·  Shift+Enter terminal  ·  Alt+Enter Claude Code  ·  Ctrl+Enter pasta",
            Some(Item::Clip(_)) => "Enter cola  ·  Ctrl+Enter só copia  ·  Ctrl+P fixa  ·  Ctrl+Del apaga",
            Some(Item::Prompt(_)) => "Enter cola  ·  Ctrl+Enter só copia  ·  Ctrl+Del apaga",
            _ => "Enter abre  ·  ↑ ↓ escolhe  ·  Esc fecha",
        }
    }

    pub fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality, data: &SearchData) -> windows_core::Result<()> {
        // A janela cresce e encolhe com o número de resultados.
        let s = self.win.scale;
        let ph = TOP + ROW * self.items.len().clamp(1, ROWS) as f32 + 40.0;
        let mut rc = self.win.rect;
        rc.bottom = rc.top + (ph * s) as i32;
        self.win.move_to(gpu, rc)?;
        let (w, h) = self.win.size_px();
        let shape = ShapeRect { x: 0.0, y: 0.0, w, h };
        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        let rows: Vec<(String, String, &'static str, Option<String>)> = self
            .items
            .iter()
            .skip(self.first)
            .take(ROWS)
            .map(|(it, _)| {
                let (a, b, g) = self.label(data, it);
                let icon = match it {
                    Item::App { id, .. } => Some(id.clone()),
                    _ => None,
                };
                (a, b, g, icon)
            })
            .collect();
        // Ícones dos apps visíveis (carregados só quando aparecem).
        let px = (30.0 * s) as u32;
        for (_, _, _, icon) in &rows {
            if let Some(id) = icon {
                if !self.icons.contains_key(id) {
                    let launch = format!("shell:AppsFolder\\{id}");
                    let r = AppRef { launch, name: String::new(), exe: None, aumid: Some(id.clone()) };
                    self.icons.insert(id.clone(), apps::load_icon(gpu, &r, px));
                }
            }
        }
        let sel = self.sel.saturating_sub(self.first);
        let hover = self.mouse.and_then(|(x, y)| self.hits.iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(i, _)| *i));
        let hint = self.hint.clone().unwrap_or_else(|| self.hint_for(self.items.get(self.sel).map(|x| &x.0)).to_string());
        let dw = gpu.dwrite.clone();
        let icons = &self.icons;
        let edit = &mut self.edit;
        let mut hits = Vec::new();
        let first = self.first;
        let total = self.items.len();
        self.win.draw(gpu, capture, quality, shape, cursor, |c| {
            let sr = |r: D2D_RECT_F| D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) };
            // Caixa de busca.
            c.white(0.55);
            text::draw(c.d2d, &c.fonts.icon, c.brush, G_SEARCH, sr(rect(20.0, 14.0, 30.0, 40.0)));
            edit.draw(c, &dw, &c.fonts.title, sr(rect(54.0, 18.0, W - 74.0, 32.0)), true, false);
            c.white(0.1);
            c.fill_round(sr(rect(16.0, TOP - 6.0, W - 32.0, 1.0)), 0.0);
            for (k, (title, sub, glyph, icon)) in rows.iter().enumerate() {
                let y = TOP + k as f32 * ROW;
                let r = rect(10.0, y, W - 20.0, ROW - 4.0);
                if k == sel || hover == Some(first + k) {
                    c.white(if k == sel { 0.14 } else { 0.08 });
                    c.fill_round(sr(r), c.s(10.0));
                }
                hits.push((first + k, r));
                let ir = rect(24.0, y + 7.0, 30.0, 30.0);
                match icon.as_ref().and_then(|id| icons.get(id)).and_then(|b| b.as_ref()) {
                    Some(bmp) => unsafe {
                        c.d2d.DrawBitmap(bmp, Some(&sr(ir)), c.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    },
                    None => {
                        c.white(0.08);
                        c.fill_round(sr(ir), c.s(8.0));
                        c.white(0.85);
                        text::draw(c.d2d, &c.fonts.icon, c.brush, glyph, sr(rect(24.0, y + 5.0, 30.0, 34.0)));
                    }
                }
                c.white(0.95);
                text::draw(c.d2d, &c.fonts.body, c.brush, title, sr(rect(66.0, y + 5.0, W - 100.0, 20.0)));
                c.white(0.5);
                text::draw(c.d2d, &c.fonts.small, c.brush, sub, sr(rect(66.0, y + 25.0, W - 100.0, 16.0)));
            }
            if total > ROWS {
                // Barrinha de rolagem.
                let track = ROW * ROWS as f32 - 8.0;
                let hh = (track * ROWS as f32 / total as f32).max(18.0);
                let yy = TOP + (track - hh) * first as f32 / (total - ROWS) as f32;
                c.white(0.18);
                c.fill_round(sr(rect(W - 8.0, yy, 3.0, hh)), c.s(1.5));
            }
            c.white(0.42);
            text::draw(c.d2d, &c.fonts.small, c.brush, &hint, sr(rect(24.0, ph - 30.0, W - 48.0, 18.0)));
        })?;
        self.hits = hits;
        // Logo ao abrir a captura ainda está chegando: redesenha o fundo por um instante.
        let fresh = self.opened.elapsed() < Duration::from_millis(500);
        self.dirty = fresh;
        if fresh {
            self.win.bg_dirty = true;
        }
        Ok(())
    }

    fn ensure_visible(&mut self) {
        if self.sel < self.first {
            self.first = self.sel;
        } else if self.sel >= self.first + ROWS {
            self.first = self.sel + 1 - ROWS;
        }
    }

    /// Mensagens da janela. Devolve (resposta, fechar?, depois).
    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, data: &mut SearchData) -> (Option<LRESULT>, bool, After) {
        let s = self.win.scale;
        let done = Some(LRESULT(0));
        let pt = ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        match msg {
            WM_ACTIVATE => {
                let lost = (wp.0 & 0xffff) as u32 == WA_INACTIVE && self.opened.elapsed() > Duration::from_millis(200);
                (done, lost, After::None)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = VIRTUAL_KEY(wp.0 as u16);
                let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
                let (ctrl, shift, alt) = (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU));
                self.hint = None;
                match vk {
                    VK_ESCAPE => {
                        if self.edit.text.is_empty() {
                            return (done, true, After::None);
                        }
                        self.edit.set("");
                        self.rebuild(data);
                    }
                    VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR => {
                        let n = self.items.len();
                        if n > 0 {
                            self.sel = match vk {
                                VK_DOWN => (self.sel + 1) % n,
                                VK_UP => (self.sel + n - 1) % n,
                                VK_NEXT => (self.sel + ROWS).min(n - 1),
                                _ => self.sel.saturating_sub(ROWS),
                            };
                            self.ensure_visible();
                        }
                    }
                    VK_RETURN => {
                        let m = if alt { Mod::Alt } else if ctrl { Mod::Ctrl } else if shift { Mod::Shift } else { Mod::None };
                        return self.act(self.sel, m, data);
                    }
                    VK_P if ctrl => {
                        if let Some((Item::Clip(i), _)) = self.items.get(self.sel).cloned() {
                            data.history.toggle_pin(i);
                            self.hint = Some("Fixados ficam guardados mesmo depois de reiniciar o PC.".into());
                        }
                    }
                    VK_DELETE if ctrl => match self.items.get(self.sel).cloned() {
                        Some((Item::Clip(i), _)) => {
                            data.history.remove(i);
                            self.rebuild_keep(data);
                        }
                        Some((Item::Prompt(i), _)) => {
                            data.prompts.remove(i);
                            self.rebuild_keep(data);
                        }
                        _ => {}
                    },
                    _ if msg == WM_SYSKEYDOWN => return (None, false, After::None),
                    _ => match self.edit.key(vk.0, self.win.hwnd) {
                        KeyResult::Changed => self.rebuild(data),
                        KeyResult::Enter => return self.act(self.sel, Mod::None, data),
                        KeyResult::Moved => {}
                        KeyResult::Ignored => return (None, false, After::None),
                    },
                }
                self.dirty = true;
                (done, false, After::None)
            }
            WM_SYSCHAR => (done, false, After::None),
            WM_CHAR => {
                let u = wp.0 as u16;
                if u < 0x20 {
                    return (done, false, After::None);
                }
                if (0xD800..0xDC00).contains(&u) {
                    self.surrogate = Some(u);
                    return (done, false, After::None);
                }
                let ch = if (0xDC00..0xE000).contains(&u) {
                    self.surrogate.take().and_then(|hi| char::decode_utf16([hi, u]).next()).and_then(|r| r.ok())
                } else {
                    char::from_u32(u as u32)
                };
                if let Some(ch) = ch {
                    if self.edit.char(ch) {
                        self.rebuild(data);
                    }
                }
                (done, false, After::None)
            }
            WM_MOUSEMOVE => {
                self.mouse = Some(pt);
                unsafe {
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.win.hwnd, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                }
                self.dirty = true;
                (done, false, After::None)
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                self.mouse = None;
                self.dirty = true;
                (done, false, After::None)
            }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xffff) as i16;
                let max = self.items.len().saturating_sub(ROWS);
                self.first = if d < 0 { (self.first + 2).min(max) } else { self.first.saturating_sub(2) };
                self.dirty = true;
                (done, false, After::None)
            }
            WM_LBUTTONUP => {
                if let Some(i) = self.hits.iter().find(|(_, r)| pt.0 >= r.left && pt.0 < r.right && pt.1 >= r.top && pt.1 < r.bottom).map(|(i, _)| *i) {
                    self.sel = i;
                    return self.act(i, Mod::None, data);
                }
                (done, false, After::None)
            }
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_ACTIVATE as isize)), false, After::None),
            _ => (None, false, After::None),
        }
    }

    pub fn rebuild_keep(&mut self, data: &SearchData) {
        let sel = self.sel;
        self.rebuild(data);
        self.sel = sel.min(self.items.len().saturating_sub(1));
        self.ensure_visible();
    }

    fn act(&mut self, i: usize, m: Mod, data: &mut SearchData) -> (Option<LRESULT>, bool, After) {
        let done = Some(LRESULT(0));
        let Some((it, _)) = self.items.get(i).cloned() else { return (done, false, After::None) };
        let hwnd = self.notify;
        let paste = |text: &str, m: Mod, prev: HWND| -> After {
            crate::textedit::copy(hwnd, text);
            if m == Mod::Ctrl || prev.is_invalid() { After::None } else { After::Paste(prev) }
        };
        let after = match it {
            Item::App { name, id } => {
                log::info!("busca: abrindo {name}");
                data.used(&id);
                apps::launch(&format!("shell:AppsFolder\\{id}"));
                After::None
            }
            Item::Project(k) => {
                let Some(p) = data.projects.lock().unwrap().get(k).map(|p| p.p.path.clone()) else { return (done, false, After::None) };
                data.used(&p.to_string_lossy());
                open_project(&p, m);
                After::None
            }
            Item::Prompt(k) => {
                let Some(t) = data.prompts.items.get(k).cloned() else { return (done, false, After::None) };
                paste(&t, m, self.prev_fg)
            }
            Item::Clip(k) => {
                let Some(t) = data.history.items.get(k).map(|c| c.text.clone()) else { return (done, false, After::None) };
                paste(&t, m, self.prev_fg)
            }
            Item::SavePrompt(t) => {
                data.prompts.add(&t);
                self.edit.set("");
                self.rebuild(data);
                self.hint = Some("Prompt guardado. Ele aparece aqui quando a busca está vazia.".into());
                return (done, false, After::None);
            }
            Item::Calc(r) => {
                crate::textedit::copy(hwnd, &calc::format(r));
                After::None
            }
            Item::Web(t) => {
                shell_open(&format!("https://www.google.com/search?q={}", vitral_core::http::encode(&t)), None, None);
                After::None
            }
            Item::Snip => {
                data.snip_at = Some(Instant::now());
                shell_open("ms-screenclip:", None, None);
                After::None
            }
            Item::Settings(_, uri) => {
                shell_open(uri, None, None);
                After::None
            }
        };
        (done, true, after)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mod {
    None,
    Shift,
    Ctrl,
    Alt,
}

const COMMANDS: &[(&str, &str, &str)] = &[
    ("Configurações do Windows", "configuracoes ajustes settings", "ms-settings:"),
    ("Wi-Fi e rede", "wifi rede internet", "ms-settings:network"),
    ("Bluetooth e dispositivos", "bluetooth fone mouse", "ms-settings:bluetooth"),
    ("Som", "som volume audio", "ms-settings:sound"),
    ("Tela e resolução", "tela monitor resolucao brilho", "ms-settings:display"),
    ("Apps instalados", "desinstalar apps programas", "ms-settings:appsfeatures"),
    ("Windows Update", "atualizar update", "ms-settings:windowsupdate"),
    ("Energia e bateria", "bateria energia", "ms-settings:powersleep"),
];

fn shell_open(target: &str, args: Option<&str>, dir: Option<&Path>) -> bool {
    let a = args.map(HSTRING::from);
    let d = dir.map(|d| HSTRING::from(d.as_os_str()));
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            a.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
            d.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            SW_SHOWNORMAL,
        )
    };
    (r.0 as isize) > 32
}

/// Primeiro editor instalado (VS Code, Cursor, Antigravity, Windsurf).
fn editor() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_default();
    [
        local.join("Programs\\Microsoft VS Code\\Code.exe"),
        pf.join("Microsoft VS Code\\Code.exe"),
        local.join("Programs\\cursor\\Cursor.exe"),
        local.join("Programs\\antigravity\\Antigravity.exe"),
        local.join("Programs\\Windsurf\\Windsurf.exe"),
    ]
    .into_iter()
    .find(|p| p.exists())
}

fn wt() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Microsoft\\WindowsApps\\wt.exe");
    p.exists().then_some(p)
}

fn open_project(p: &Path, m: Mod) {
    let q = format!("\"{}\"", p.display());
    match m {
        Mod::Ctrl => {
            shell_open(&p.to_string_lossy(), None, None);
        }
        Mod::Shift | Mod::Alt => {
            let claude = m == Mod::Alt;
            let ok = match wt() {
                Some(t) => {
                    let args = if claude { format!("-d {q} cmd /k claude") } else { format!("-d {q}") };
                    shell_open(&t.to_string_lossy(), Some(&args), Some(p))
                }
                None => false,
            };
            if !ok {
                if claude {
                    shell_open("cmd.exe", Some("/k claude"), Some(p));
                } else {
                    shell_open("powershell.exe", Some("-NoExit"), Some(p));
                }
            }
        }
        Mod::None => match editor() {
            Some(e) => {
                shell_open(&e.to_string_lossy(), Some(&q), Some(p));
            }
            None => {
                shell_open(&p.to_string_lossy(), None, None);
            }
        },
    }
}

/// Cola (Ctrl+V) na janela que estava na frente antes da busca.
pub fn send_paste() {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    // Teclas que ainda estejam apertadas (Shift, Alt do atalho) atrapalhariam o Ctrl+V.
    let mods = [VK_SHIFT, VK_MENU, VK_LWIN].map(|k| key(k, true));
    unsafe {
        SendInput(&mods, size_of::<INPUT>() as i32);
        let n = SendInput(&inputs, size_of::<INPUT>() as i32);
        log::info!("busca: colando ({n} teclas enviadas)");
    }
}

// ---------- área de transferência ----------

/// Lê o texto copiado agora, respeitando quem pede para não guardar (gerenciadores de senha).
pub fn read_clipboard_text(owner: HWND) -> Option<String> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        let fmt = |n: PCWSTR| RegisterClipboardFormatW(n);
        let exclude = fmt(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let viewer_ignore = fmt(w!("Clipboard Viewer Ignore"));
        let history = fmt(w!("CanIncludeInClipboardHistory"));
        if IsClipboardFormatAvailable(exclude).is_ok() || IsClipboardFormatAvailable(viewer_ignore).is_ok() {
            return None;
        }
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return None;
        }
        // Algumas vezes outro programa ainda está com a área aberta: tenta de novo rapidinho.
        let mut opened = false;
        for _ in 0..4 {
            if OpenClipboard(Some(owner)).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if !opened {
            return None;
        }
        let mut out = None;
        let mut allowed = true;
        if let Ok(h) = GetClipboardData(history) {
            let p = GlobalLock(HGLOBAL(h.0)) as *const u32;
            if !p.is_null() {
                allowed = *p != 0;
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        if allowed {
            if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
                let g = HGLOBAL(h.0);
                let p = GlobalLock(g) as *const u16;
                if !p.is_null() {
                    let max = GlobalSize(g) / 2;
                    let n = (0..max).take_while(|i| *p.add(*i) != 0).count();
                    if n <= vitral_productivity::clips::MAX_TEXT {
                        out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)).replace("\r\n", "\n"));
                    }
                    let _ = GlobalUnlock(g);
                }
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// Tem imagem na área de transferência?
pub fn clipboard_has_image() -> bool {
    use windows::Win32::System::DataExchange::IsClipboardFormatAvailable;
    unsafe { IsClipboardFormatAvailable(8 /* CF_DIB */).is_ok() }
}
