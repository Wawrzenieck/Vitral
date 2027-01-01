//! O que o visualizador faz: mouse, teclado, menus, animações, salvar.

use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_core::HSTRING;

use vitral_core::i18n::tr;

use super::paint::{self, on_screen, overlap, seen_area};
use super::view::{ASPECTS, COLORS, SIZES, THUMB, TITLE, TOOLS};
use super::work::{Done, SaveJob, Then, What};
use super::*;
use crate::text::{trf, tw};
use crate::textedit::KeyResult;

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Tamanho da tela onde a janela está: a foto não precisa de mais que isso até alguém dar zoom.
fn screen_box(hwnd: HWND) -> (u32, u32) {
    let r = crate::sys::monitor_info(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }).rcMonitor;
    (((r.right - r.left) as u32).clamp(800, 4096), ((r.bottom - r.top) as u32).clamp(800, 4096))
}

fn has(r: &D2D_RECT_F, p: Pt) -> bool {
    p.0 >= r.left && p.0 < r.right && p.1 >= r.top && p.1 < r.bottom
}

fn down(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}

/// O corte depois de puxar uma borda, um canto (`edge`: −1, 0 ou 1 em cada direção) ou o meio.
pub(super) fn drag_crop(start: Rc, edge: (i8, i8), dx: f32, dy: f32, aspect: f32) -> Rc {
    const MIN: f32 = 16.0;
    if edge == (0, 0) {
        return Rc { x: start.x + dx, y: start.y + dy, ..start };
    }
    let mut w = (start.w + dx * edge.0 as f32).max(MIN);
    let mut h = (start.h + dy * edge.1 as f32).max(MIN);
    if aspect > 0.0 {
        // Nos cantos manda o lado que mais cresceu; nas bordas, o que foi puxado.
        let by_width = if edge.1 == 0 { true } else if edge.0 == 0 { false } else { w / start.w >= h / start.h };
        if by_width { h = w / aspect } else { w = h * aspect }
        if w.min(h) < MIN {
            let k = MIN / w.min(h);
            (w, h) = (w * k, h * k);
        }
    }
    // O lado oposto não sai do lugar; na direção que não foi puxada, cresce para os dois lados.
    let place = |s: f32, old: f32, new: f32, e: i8| match e {
        -1 => s + old - new,
        1 => s,
        _ => s + (old - new) / 2.0,
    };
    Rc { x: place(start.x, start.w, w, edge.0), y: place(start.y, start.h, h, edge.1), w, h }
}

/// Deixa reto: linhas de 45 em 45 graus, formas com lados iguais.
pub(super) fn straight(tool: Tool, a: Pt, b: Pt) -> Pt {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    match tool {
        Tool::Line | Tool::Arrow => {
            let (d, step) = (dx.hypot(dy), std::f32::consts::FRAC_PI_4);
            let t = (dy.atan2(dx) / step).round() * step;
            (a.0 + d * t.cos(), a.1 + d * t.sin())
        }
        _ => {
            let k = dx.abs().max(dy.abs());
            (a.0 + k * if dx < 0.0 { -1.0 } else { 1.0 }, a.1 + k * if dy < 0.0 { -1.0 } else { 1.0 })
        }
    }
}

/// O giro que desfaz este (no jeito do EXIF).
fn unturn(t: u16) -> u16 {
    match t {
        6 => 8,
        8 => 6,
        t => t,
    }
}

impl Viewer {
    pub(super) fn new(gpu: &'static Gpu, win: GlassWin, settings: Settings, s: f32, demo: Option<String>) -> Self {
        let now = Instant::now();
        let get = |k: &str| settings.get(k).unwrap_or("").to_string();
        let prefs = Prefs {
            back: Back::ALL.into_iter().find(|b| b.key() == get("fundo")).unwrap_or_default(),
            order: Order::ALL.into_iter().find(|b| b.key() == get("ordem")).unwrap_or_default(),
            wheel_turns: settings.get_bool("roda_troca", false),
            secs: get("segundos").parse().ok().filter(|s| (1..=60).contains(s)).unwrap_or(4),
            quality: get("qualidade").parse::<f32>().ok().filter(|q| (10.0..=100.0).contains(q)).unwrap_or(92.0) / 100.0,
            keep_data: settings.get_bool("manter_dados", true),
            new_window: settings.get_bool("janela_nova", false),
        };
        let max = screen_box(win.hwnd);
        let strip = settings.get_bool("miniaturas", true);
        let show_info = settings.get_bool("dados", false);
        Self {
            hwnd: win.hwnd,
            size: win.size_px(),
            win: Some(win),
            painter: Painter::new(gpu).map_err(|e| log::error!("visualizador: sem desenho ({e})")).ok(),
            gpu,
            s,
            zoomed: false,
            full: None,
            settings,
            prefs,
            max,
            files: Vec::new(),
            index: 0,
            folder: None,
            folder_ticket: 0,
            watch: None,
            watch_ticket: 0,
            pics: [None, None],
            ticket: 0,
            forward: true,
            fade: None,
            compare: None,
            paused: false,
            frame_due: false,
            zoom: 1.0,
            zoom_to: 1.0,
            anchor: None,
            center: (0.0, 0.0),
            fitted: true,
            moving: false,
            glide: (0.0, 0.0),
            settle: now,
            held: None,
            edit: Edit::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            kept: None,
            panel: None,
            aspect: 0,
            before: false,
            tool: Some(Tool::Pen),
            ink: COLORS[0],
            fill: false,
            thick: 6.0,
            letter: 50.0,
            drawing: None,
            picked: None,
            words: TextEdit::new("Escreva aqui", true),
            wide: TextEdit::new("", false),
            tall: TextEdit::new("", false),
            typing: None,
            locked: true,
            saving: false,
            saving_edit: Edit::default(),
            reload: false,
            leave: None,
            then_go: None,
            strip,
            strip_at: 0.0,
            strip_free: false,
            strip_x0: 0.0,
            thumbs: HashMap::new(),
            tick: 0,
            show_info,
            info: None,
            side_scroll: 0.0,
            side_tall: 0.0,
            help: false,
            slides: None,
            slides_full: false,
            toast: None,
            trashed: None,
            hits: Vec::new(),
            tracks: Vec::new(),
            hover: None,
            mouse: None,
            tracking: false,
            press: Press::None,
            wheel: 0.0,
            last_move: now,
            ui: 1.0,
            dirty: true,
            wake_soon: false,
            last_frame: now,
            busy_at: now,
            trimmed: false,
            after: Vec::new(),
            demo,
        }
    }

    pub(super) fn begin(&mut self, files: Vec<PathBuf>) {
        let mut it = files.into_iter();
        if let Some(p) = it.next() {
            self.show(0, p, 0);
        }
        if let Some(p) = it.next() {
            self.start_compare(p);
        }
    }

    fn say(&mut self, text: impl Into<String>, act: Option<Act>) {
        let secs = if act.is_some() { 6.0 } else { 3.0 };
        self.toast = Some(Toast { text: text.into(), at: Instant::now(), secs, act });
        self.dirty = true;
    }

    fn path(&self) -> Option<&PathBuf> {
        self.pics[0].as_ref().map(|p| &p.path)
    }

    fn meta(&self) -> Option<&Meta> {
        self.pics[0].as_ref().and_then(|p| p.meta.as_ref())
    }

    fn photo_size(&self) -> Option<(f32, f32)> {
        self.meta().map(|m| (m.w as f32, m.h as f32))
    }

    pub(super) fn slides_on(&self) -> bool {
        self.slides.is_some()
    }

    // ---------- abrir ----------

    pub(super) fn show(&mut self, slot: usize, path: PathBuf, page: u32) {
        self.ticket += 1;
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if slot == 0 {
            work::stop();
            // A de agora some aos poucos enquanto a nova aparece.
            self.fade = match (&self.pics[0], self.photo_size()) {
                (Some(Pic { proxy: Some(b), .. }), Some(size)) if !crate::appearance::reduced_motion() && self.compare.is_none() => Some(Fade {
                    bmp: b.clone(),
                    size,
                    to_frame: self.edit.matrix(size.0, size.1),
                    to_screen: self.to_screen(0),
                    view: self.view_of(0),
                    started: None,
                    secs: if self.slides_on() { 0.7 } else { 0.12 },
                }),
                _ => None,
            };
            self.edit = Edit::default();
            self.kept = None;
            self.undo.clear();
            self.redo.clear();
            self.picked = None;
            self.drawing = None;
            self.before = false;
            self.typing = None;
            self.paused = false;
            self.reload = false;
            self.strip_free = false;
            unsafe {
                let _ = SetWindowTextW(self.hwnd, &HSTRING::from(format!("{} – Vitral", name_of(&path))));
            }
        }
        self.pics[slot] = Some(Pic { path: path.clone(), page, ticket: self.ticket, meta: None, proxy: None, patch: None, asked: false, error: None, rough: false, since: Instant::now(), bytes, hist: None });
        work::open(slot, self.ticket, path.clone(), page, self.max);
        if slot == 0 {
            self.enter_folder(&path);
            if self.show_info {
                work::info(path);
            }
        }
        self.dirty = true;
    }

    /// Lê a pasta da foto (para as setas e as miniaturas).
    fn enter_folder(&mut self, path: &Path) {
        if let Some(i) = self.files.iter().position(|f| files::same_path(f, path)) {
            self.index = i;
        } else {
            self.files = vec![path.to_path_buf()];
            self.index = 0;
            self.strip_at = 0.0;
        }
        let dir = path.parent().map(Path::to_path_buf);
        if dir != self.folder {
            self.folder = dir;
            self.thumbs.clear();
            self.list_folder();
            if let Some(w) = self.watch.take() {
                files::unwatch(w);
            }
            self.watch_ticket += 1;
            if let Some(d) = self.folder.clone() {
                files::watch(self.hwnd, d, self.watch_ticket);
            }
        }
    }

    fn list_folder(&mut self) {
        self.folder_ticket += 1;
        if let Some(d) = self.folder.clone() {
            work::list(d, self.prefs.order, self.folder_ticket);
        }
    }

    fn on_folder(&mut self, mut list: Vec<PathBuf>) {
        let Some(now) = self.path().cloned() else { return };
        let old = self.index;
        match list.iter().position(|f| files::same_path(f, &now)) {
            Some(i) => {
                let first = self.files.len() <= 1;
                self.index = i;
                if first {
                    self.strip_at = i as f32;
                }
                self.files = list;
            }
            // Outro programa apagou ou mudou de lugar a foto aberta: passa para a vizinha.
            None if !now.exists() && !self.saving && !self.reload => {
                self.files = list;
                self.open_near(old);
            }
            None => {
                list.insert(old.min(list.len()), now);
                self.index = old.min(list.len() - 1);
                self.files = list;
            }
        }
        self.prepare_next();
        self.dirty = true;
    }

    /// Abre a foto que ficou neste lugar da lista (depois de apagar a que estava).
    fn open_near(&mut self, i: usize) {
        if self.files.is_empty() {
            work::stop();
            work::close(0);
            self.pics[0] = None;
            self.edit = Edit::default();
            self.index = 0;
            self.panel = None;
            self.show_info = false;
            self.fade = None;
            self.stop_slides();
            unsafe {
                let _ = SetWindowTextW(self.hwnd, windows_core::w!("Vitral"));
            }
            return;
        }
        let p = self.files[i.min(self.files.len() - 1)].clone();
        self.show(0, p, 0);
    }

    fn prepare_next(&mut self) {
        if self.files.len() < 2 || self.compare.is_some() || self.pics[0].as_ref().is_none_or(|p| p.meta.is_none()) {
            return;
        }
        let n = self.files.len();
        let i = if self.forward { (self.index + 1) % n } else { (self.index + n - 1) % n };
        work::prepare(self.files[i].clone(), self.max);
    }

    pub(super) fn dirty_edit(&self) -> bool {
        self.edit.changed() && self.kept.as_ref() != Some(&self.edit)
    }

    /// Dá para gravar por cima: mesmo tipo de arquivo e nada se perde (animação, páginas, RAW…).
    pub(super) fn can_overwrite(&self) -> bool {
        let Some(p) = &self.pics[0] else { return false };
        let ext = p.path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        p.meta.as_ref().is_some_and(|m| m.kind == Kind::Still) && matches!(SaveAs::from_ext(&ext), Some(SaveAs::Jpg | SaveAs::Png | SaveAs::Bmp | SaveAs::Tiff))
    }

    /// Vai para outra foto ou fecha, perguntando antes se há edição sem salvar. Só girar para ver
    /// não conta.
    pub(super) fn go(&mut self, to: Go) {
        if self.saving {
            self.then_go = Some(to);
        } else if self.dirty_edit() && !self.edit.only_turned() {
            self.leave = Some(to);
            self.stop_slides();
        } else {
            self.leave_now(to);
        }
        self.dirty = true;
    }

    fn leave_now(&mut self, to: Go) {
        match to {
            Go::Photo(p) => self.show(0, p, 0),
            Go::Close => self.after.push(After::Close),
        }
    }

    fn step(&mut self, forward: bool) {
        let n = self.files.len();
        if n < 2 {
            return;
        }
        self.forward = forward;
        let next = |i: usize| if forward { (i + 1) % n } else { (i + n - 1) % n };
        if self.compare.is_some() {
            // Comparando, as setas trocam a foto da direita.
            let now = self.pics[1].as_ref().and_then(|p| self.files.iter().position(|f| *f == p.path)).unwrap_or(self.index);
            let i = Some(next(now)).map(|i| if i == self.index { next(i) } else { i }).unwrap_or(0);
            let p = self.files[i].clone();
            return self.show(1, p, 0);
        }
        let p = self.files[next(self.index)].clone();
        self.go(Go::Photo(p));
    }

    fn turn_page(&mut self, d: i32) {
        let Some(p) = &self.pics[0] else { return };
        let Some(Kind::Pages(n)) = p.meta.as_ref().map(|m| m.kind) else { return };
        let to = p.page as i32 + d;
        if (0..n as i32).contains(&to) {
            let path = p.path.clone();
            self.show(0, path, to as u32);
        }
    }

    fn start_compare(&mut self, other: PathBuf) {
        self.panel = None;
        self.stop_slides();
        self.compare = Some(Compare { slider: false, at: 0.5 });
        self.fade = None;
        self.show(1, other, 0);
        self.fit(false);
    }

    fn stop_compare(&mut self) {
        self.compare = None;
        self.pics[1] = None;
        work::close(1);
        self.fit(false);
    }

    // ---------- resultados ----------

    fn receive(&mut self) {
        for d in work::take() {
            self.dirty = true;
            match d {
                Done::Opened { slot, ticket, meta, image, hist, rough } => {
                    let bmp = paint::upload(self.gpu, &image);
                    let Some(p) = self.pics[slot].as_mut().filter(|p| p.ticket == ticket) else { continue };
                    let Some(bmp) = bmp else {
                        p.error = Some(("A placa de vídeo não aceitou esta foto.".into(), None));
                        continue;
                    };
                    let first = p.meta.is_none() || (slot == 0 && self.reload);
                    let moving = meta.kind == Kind::Moving;
                    (p.proxy, p.patch, p.asked, p.error) = (Some(bmp), None, false, None);
                    (p.meta, p.hist, p.rough) = (Some(meta), Some(hist), rough);
                    let path = p.path.clone();
                    if slot == 0 && first {
                        if self.reload {
                            self.reload = false;
                            self.edit = Edit::default();
                            self.undo.clear();
                            self.redo.clear();
                            self.kept = None;
                            self.picked = None;
                        }
                        self.fit(false);
                        if let Some(f) = &mut self.fade {
                            f.started = Some(Instant::now());
                        }
                        if self.slides_on() {
                            self.slides = Some(Instant::now() + Duration::from_secs(self.prefs.secs as u64));
                        }
                        if moving {
                            work::play(path, ticket);
                        }
                        self.size_fields();
                    } else if self.compare.is_some() && first {
                        self.fit(false);
                    }
                    if slot == 0 && !rough {
                        self.prepare_next();
                        self.play_demo();
                    }
                }
                Done::Failed { slot, ticket, why, store } => {
                    let Some(p) = self.pics[slot].as_mut().filter(|p| p.ticket == ticket) else { continue };
                    p.error = Some((why, store));
                    if slot == 0 {
                        self.fade = None;
                        self.panel = None;
                        if self.slides_on() {
                            self.slides = Some(Instant::now() + Duration::from_millis(800));
                        }
                    }
                }
                Done::Patch { slot, ticket, area, image } => {
                    let bmp = image.and_then(|i| paint::upload(self.gpu, &i));
                    let Some(p) = self.pics[slot].as_mut().filter(|p| p.ticket == ticket) else { continue };
                    p.asked = false;
                    if let Some(b) = bmp {
                        p.patch = Some((area, b));
                    }
                }
                Done::Frame { ticket, image } => {
                    let bmp = paint::upload(self.gpu, &image);
                    if let Some(p) = self.pics[0].as_mut().filter(|p| p.ticket == ticket) {
                        if bmp.is_some() {
                            p.proxy = bmp;
                        }
                    }
                    self.frame_due = true;
                }
                Done::Folder { ticket, files } if ticket == self.folder_ticket => self.on_folder(files),
                Done::Folder { .. } => {}
                Done::Info { path, rows, place } => self.info = Some((path, rows, place)),
                Done::Saved(s) => self.on_saved(*s),
                Done::Back { path, ok } => {
                    if ok {
                        self.say(tr("Pronto, a foto voltou a ser como era."), None);
                    } else {
                        self.say(tr("Não deu para desfazer. A foto original está na lixeira."), None);
                    }
                    if self.path().is_some_and(|p| *p == path) {
                        self.refresh_photo();
                    }
                }
            }
        }
    }

    /// Lê de novo o arquivo aberto, sem piscar.
    fn refresh_photo(&mut self) {
        let Some(p) = &mut self.pics[0] else { return };
        self.ticket += 1;
        p.ticket = self.ticket;
        p.bytes = std::fs::metadata(&p.path).map(|m| m.len()).unwrap_or(0);
        self.reload = true;
        self.thumbs.remove(&p.path);
        work::open(0, self.ticket, p.path.clone(), p.page, self.max);
        if self.show_info {
            work::info(p.path.clone());
        }
    }

    fn receive_files(&mut self) {
        for p in files::take_pics() {
            let PicKey::File(path, _) = p.key else { continue };
            let bmp = p.image.and_then(|(w, h, px)| crate::apps::bitmap_from_bgra_raw(self.gpu, w, h, &px).map(|b| Bmp { b, w: w as f32, h: h as f32 }));
            self.thumbs.insert(path, (bmp, self.tick));
            self.dirty = true;
        }
        for (t, id) in files::take_watches() {
            if t == self.watch_ticket { self.watch = Some(id) } else { files::unwatch(id) }
        }
        for d in files::take_done() {
            self.dirty = true;
            match self.trashed.take() {
                Some(path) if d.failed || path.exists() => {
                    // Desfez, ou não foi: a foto existe, mostra de novo.
                    if d.failed {
                        self.say(tr("Não deu para apagar esta foto."), None);
                    }
                    self.list_folder();
                    if !self.dirty_edit() {
                        self.show(0, path, 0);
                    }
                }
                Some(path) => {
                    let act = (!d.undo.is_empty()).then(|| Act::Restore(d.undo));
                    self.say(trf("{} foi para a lixeira.", &name_of(&path)), act);
                    self.list_folder();
                }
                None => self.list_folder(),
            }
        }
    }

    // ---------- zoom ----------

    pub(super) fn fit(&mut self, smooth: bool) {
        self.fitted = true;
        self.zoom_to = self.fit_of(0);
        let v = self.view_of(0);
        if !smooth || crate::appearance::reduced_motion() {
            self.zoom = self.zoom_to;
            self.center = v.center();
        }
        self.anchor = None;
        self.glide = (0.0, 0.0);
        self.settle = Instant::now();
        self.dirty = true;
    }

    fn zoom_by(&mut self, k: f32, at: Option<Pt>) {
        self.zoom_at(self.zoom_to * k, at);
    }

    fn zoom_at(&mut self, z: f32, at: Option<Pt>) {
        if self.meta().is_none() {
            return;
        }
        let fit = self.fit_of(0);
        let z = z.clamp(fit.min(1.0) * 0.25, fit.max(48.0));
        self.fitted = (z / fit - 1.0).abs() < 0.015;
        self.zoom_to = if self.fitted { fit } else { z };
        // Sobre a foto da direita: o mesmo ponto na da esquerda.
        self.anchor = at.map(|p| {
            let (a, b) = (self.canvas_of(0), self.canvas_of(1));
            if self.compare.is_some() && has(&b, p) && !has(&a, p) { (p.0 - b.left + a.left, p.1) } else { p }
        });
        self.glide = (0.0, 0.0);
        if crate::appearance::reduced_motion() {
            let z = self.zoom_to;
            self.set_zoom(z);
        }
        self.settle = Instant::now();
        self.dirty = true;
    }

    /// Muda o zoom sem tirar o ponto marcado do lugar.
    fn set_zoom(&mut self, z: f32) {
        let c = self.canvas_of(0);
        let mid = ((c.left + c.right) / 2.0, (c.top + c.bottom) / 2.0);
        let at = self.anchor.unwrap_or(mid);
        let d = (at.0 - mid.0, at.1 - mid.1);
        let p = (self.center.0 + d.0 / self.zoom, self.center.1 + d.1 / self.zoom);
        self.zoom = z;
        self.center = (p.0 - d.0 / z, p.1 - d.1 / z);
        self.keep_near();
    }

    /// A foto não foge da janela; menor que ela, fica no meio.
    fn keep_near(&mut self) {
        let (c, v, z) = (self.canvas_of(0), self.view_of(0), self.zoom);
        let one = |at: f32, from: f32, len: f32, room: f32| {
            let half = room / 2.0 / z;
            if len <= half * 2.0 { from + len / 2.0 } else { crate::sys::limit(at, from + half, from + len - half) }
        };
        self.center = (one(self.center.0, v.x, v.w, c.right - c.left), one(self.center.1, v.y, v.h, c.bottom - c.top));
    }

    fn toggle_zoom(&mut self, at: Option<Pt>) {
        let fit = self.fit_of(0);
        if self.fitted && (fit - 1.0).abs() > 0.01 {
            self.zoom_at(1.0, at);
        } else if self.fitted {
            self.zoom_at(2.0, at);
        } else {
            self.zoom_at(fit, at);
        }
    }

    /// A foto passa das bordas da janela?
    fn overflows(&self) -> bool {
        let (c, v, z) = (self.canvas_of(0), self.view_of(0), self.zoom);
        v.w * z > c.right - c.left + 1.0 || v.h * z > c.bottom - c.top + 1.0
    }

    /// Com zoom, busca só o pedaço à vista em mais detalhe.
    fn sharpen(&mut self) {
        for slot in 0..2 {
            let (canvas, view, z, to) = (self.canvas_of(slot), self.view_of(slot), self.zoom_of(slot), self.to_screen(slot));
            let plain = Edit::default();
            let e = if slot == 0 { &self.edit } else { &plain };
            let Some(p) = &self.pics[slot] else { continue };
            let (Some(m), Some(b)) = (&p.meta, &p.proxy) else { continue };
            if p.asked || p.rough || m.kind == Kind::Moving {
                continue;
            }
            let size = (m.w as f32, m.h as f32);
            let vector = m.kind == Kind::Vector;
            let have = b.w / size.0;
            let need = if vector { z } else { z.min(1.0) };
            let Some(seen) = overlap(&on_screen(&to, &view), &canvas) else { continue };
            if need <= have * 1.06 {
                if p.patch.is_some() || p.asked {
                    self.pics[slot].as_mut().unwrap().patch = None;
                    self.held = Some(Instant::now());
                    self.dirty = true;
                }
                continue;
            }
            let a = seen_area(&e.matrix(size.0, size.1).then(&to), &seen, size);
            if a.w < 1.0 || a.h < 1.0 {
                continue;
            }
            if let Some((h, b)) = &p.patch {
                let covers = h.x as f32 <= a.x + 0.5 && h.y as f32 <= a.y + 0.5 && (h.x + h.w) as f32 >= a.x + a.w - 0.5 && (h.y + h.h) as f32 >= a.y + a.h - 0.5;
                if covers && b.w / h.w as f32 >= need * 0.9 {
                    continue;
                }
            }
            // Uma folga em volta: mover um pouco não pede outro pedaço.
            let (mx, my) = (a.w * 0.15, a.h * 0.15);
            let (x0, y0) = ((a.x - mx).max(0.0).floor(), (a.y - my).max(0.0).floor());
            let (x1, y1) = ((a.x + a.w + mx).min(size.0).ceil(), (a.y + a.h + my).min(size.1).ceil());
            let area = Area { x: x0 as u32, y: y0 as u32, w: ((x1 - x0) as u32).max(1), h: ((y1 - y0) as u32).max(1) };
            let k = need.min(4096.0 / area.w as f32).min(4096.0 / area.h as f32);
            let (w, h) = (((area.w as f32 * k).ceil() as u32).max(1), ((area.h as f32 * k).ceil() as u32).max(1));
            work::patch(slot, p.ticket, area, w, h);
            self.pics[slot].as_mut().unwrap().asked = true;
            // A foto inteira fica à mão enquanto a pessoa passeia por ela.
            self.held = Some(Instant::now());
        }
    }

    // ---------- quadros ----------

    fn iconic(&self) -> bool {
        unsafe { IsIconic(self.hwnd).as_bool() }
    }

    /// O que falta fazer: (quanto esperar em ms, o relógio da tela). 0 = desenhar agora.
    pub(super) fn next(&mut self) -> (Option<u32>, Option<HANDLE>) {
        if self.iconic() {
            return (None, None);
        }
        let now = Instant::now();
        let mut due: Option<Instant> = None;
        let mut at = |t: Instant| due = Some(due.map_or(t, |d| d.min(t)));
        if let Some(t) = self.slides {
            if t <= now {
                // Só marca a próxima quando esta terminar de abrir.
                self.slides = Some(now + Duration::from_secs(30));
                self.step(true);
            } else {
                at(t);
            }
        }
        if self.full.is_some() && !self.keep_ui() && self.ui > 0.0 {
            self.dirty = true;
        } else if self.full.is_some() && self.ui > 0.0 {
            at(self.last_move + Duration::from_millis(2510));
        }
        if let Some(t) = &self.toast {
            // Os últimos instantes são o sumiço, quadro a quadro.
            let fades = t.at + Duration::from_secs_f32((t.secs - 0.25).max(0.0));
            if fades <= now { self.dirty = true } else { at(fades) }
        }
        if !self.moving && matches!(self.press, Press::None | Press::Button(_)) || self.settle.elapsed().as_millis() > 70 {
            let quiet = self.settle + Duration::from_millis(70);
            if quiet <= now { self.sharpen() } else { at(quiet) }
        }
        if let Some(t) = self.held {
            let end = t + Duration::from_secs(5);
            if end <= now {
                self.held = None;
                work::release(0);
                work::release(1);
            } else {
                at(end);
            }
        }
        if self.pics.iter().flatten().any(|p| p.proxy.is_none() && p.error.is_none()) {
            at(now + Duration::from_millis(230));
            if self.pics.iter().flatten().any(|p| p.proxy.is_none() && p.error.is_none() && p.since.elapsed().as_millis() > 220) {
                self.dirty = true;
            }
        }
        // Uma animação tocando não conta como uso: a memória é devolvida do mesmo jeito.
        if self.dirty && !self.frame_due {
            self.busy_at = now;
            self.trimmed = false;
        }
        // Parado há alguns segundos: devolve ao Windows o que só serviu para abrir.
        if !self.trimmed {
            let end = self.busy_at + Duration::from_secs(3);
            if end <= now {
                self.trimmed = true;
                self.gpu.trim();
                unsafe {
                    let _ = windows::Win32::System::ProcessStatus::EmptyWorkingSet(windows::Win32::System::Threading::GetCurrentProcess());
                }
            } else {
                at(end);
            }
        }
        if self.dirty {
            return (Some(0), self.win.as_ref().map(|w| w.waitable()));
        }
        (due.map(|d| d.saturating_duration_since(now).as_millis() as u32 + 1), None)
    }

    /// Em tela cheia, os botões ficam enquanto o mouse mexe ou está em cima deles.
    fn keep_ui(&self) -> bool {
        self.full.is_none() || self.panel.is_some() || self.leave.is_some() || self.last_move.elapsed().as_millis() < 2500 || self.hover.is_some_and(|h| !matches!(h, Hit::SidePrev | Hit::SideNext))
    }

    fn animate(&mut self, dt: f32) -> bool {
        let mut busy = false;
        let r = (self.zoom_to / self.zoom).ln();
        let was = self.moving;
        self.moving = r.abs() > 0.0008;
        if self.moving {
            let k = 1.0 - (-dt * 17.0).exp();
            let z = self.zoom * (r * k).exp();
            self.set_zoom(z);
            self.settle = Instant::now();
            busy = true;
        } else if was || self.zoom != self.zoom_to {
            let z = self.zoom_to;
            self.set_zoom(z);
            busy = true;
        }
        // Solta e continua deslizando um pouco.
        if self.glide != (0.0, 0.0) && matches!(self.press, Press::None) {
            let before = self.center;
            self.center = (self.center.0 - self.glide.0 * dt / self.zoom, self.center.1 - self.glide.1 * dt / self.zoom);
            self.keep_near();
            let k = (-dt * 6.0).exp();
            self.glide = (self.glide.0 * k, self.glide.1 * k);
            self.settle = Instant::now();
            if self.glide.0.hypot(self.glide.1) < 25.0 || self.center == before {
                self.glide = (0.0, 0.0);
            }
            busy = true;
        }
        if !self.strip_free {
            let d = self.index as f32 - self.strip_at;
            if d.abs() > 40.0 || crate::appearance::reduced_motion() {
                self.strip_at = self.index as f32;
            } else if d.abs() > 0.004 {
                self.strip_at += d * (1.0 - (-dt * 14.0).exp());
                busy = true;
            } else {
                self.strip_at = self.index as f32;
            }
        }
        if let Some(f) = &self.fade {
            match f.started {
                Some(t) if t.elapsed().as_secs_f32() >= f.secs => self.fade = None,
                Some(_) => {}
                None => {}
            }
            busy |= self.fade.as_ref().is_some_and(|f| f.started.is_some());
        }
        let goal = if self.keep_ui() { 1.0 } else { 0.0 };
        if self.ui != goal {
            let step = dt * if goal > self.ui { 9.0 } else { 4.0 };
            self.ui = if goal > self.ui { (self.ui + step).min(1.0) } else { (self.ui - step).max(0.0) };
            busy = true;
        }
        busy
    }

    pub(super) fn draw(&mut self) {
        let Some(mut win) = self.win.take() else { return };
        self.dirty = false;
        self.wake_soon = false;
        let dt = crate::frameclock::dt(&mut self.last_frame, Instant::now()).min(0.05);
        let busy = self.animate(dt);
        win.params.corner_radius = if self.zoomed || self.full.is_some() { 0.0 } else { RADIUS };
        let shape = ShapeRect { x: 0.0, y: 0.0, w: self.size.0, h: self.size.1 };
        let r = win.draw(self.gpu, None, Quality::Economia, shape, None, |c| self.paint(c));
        self.win = Some(win);
        if let Err(e) = r {
            log::warn!("visualizador: erro ao desenhar ({e})");
            self.after.push(After::Rebuild);
            return;
        }
        if std::mem::take(&mut self.frame_due) {
            work::frame_shown();
        }
        self.dirty |= busy || self.wake_soon || hoverfx::busy();
    }

    /// Acompanha a janela, que o Windows mudou de tamanho ou de lugar.
    pub(super) fn follow(&mut self) {
        let mut r = RECT::default();
        unsafe {
            if self.iconic() || GetWindowRect(self.hwnd, &mut r).is_err() {
                return;
            }
        }
        let s = crate::sys::monitor_scale(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) });
        let Some(win) = &mut self.win else { return };
        if (s - self.s).abs() > 0.001 {
            let _ = win.set_scale(self.gpu, s);
            self.s = s;
        }
        let zoomed = unsafe { IsZoomed(self.hwnd).as_bool() };
        let resized = (r.right - r.left, r.bottom - r.top) != (win.rect.right - win.rect.left, win.rect.bottom - win.rect.top);
        if let Err(e) = win.follow(self.gpu, r) {
            log::warn!("visualizador: a janela não mudou de tamanho ({e})");
            self.after.push(After::Rebuild);
        }
        self.size = win.size_px();
        self.max = screen_box(self.hwnd);
        if resized || zoomed != self.zoomed {
            self.zoomed = zoomed;
            if self.fitted { self.fit(false) } else { self.keep_near() }
            self.settle = Instant::now();
            // Já no tamanho novo, sem esperar: esticar a janela não mostra borda vazia.
            self.draw();
        }
    }

    pub(super) fn regained(&mut self, gpu: &'static Gpu, win: GlassWin) {
        self.gpu = gpu;
        self.hwnd = win.hwnd;
        self.size = win.size_px();
        self.win = Some(win);
        self.full = None;
        FULL.store(false, Relaxed);
        self.painter = Painter::new(gpu).ok();
        self.thumbs.clear();
        self.fade = None;
        self.tracking = false;
        self.watch = None;
        for slot in 0..2 {
            if let Some(p) = &mut self.pics[slot] {
                self.ticket += 1;
                (p.ticket, p.proxy, p.patch, p.asked) = (self.ticket, None, None, false);
                work::open(slot, self.ticket, p.path.clone(), p.page, self.max);
            }
        }
        self.watch_ticket += 1;
        if let Some(d) = self.folder.clone() {
            files::watch(self.hwnd, d, self.watch_ticket);
        }
        self.dirty = true;
    }

    pub(super) fn save_place(&mut self) {
        if self.demo.is_some() {
            return;
        }
        let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe {
            match &self.full {
                Some(f) => p = f.place,
                None => {
                    let _ = GetWindowPlacement(self.hwnd, &mut p);
                }
            }
        }
        let r = p.rcNormalPosition;
        self.settings.set("largura", &format!("{:.2}", (r.right - r.left) as f32 / self.s));
        self.settings.set("altura", &format!("{:.2}", (r.bottom - r.top) as f32 / self.s));
        self.settings.set_bool("maximizada", p.showCmd == SW_SHOWMAXIMIZED.0 as u32);
        self.settings.save_later();
        if let Some(w) = self.watch.take() {
            files::unwatch(w);
        }
        self.stop_slides();
    }

    fn keep(&mut self, k: &str, v: &str) {
        self.settings.set(k, v);
        if self.demo.is_none() {
            self.settings.save_later();
        }
    }

    // ---------- editar ----------

    /// Guarda como está, para o Ctrl+Z.
    fn mark_undo(&mut self) {
        self.undo.push(self.edit.clone());
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Nada mudou desde o último ponto: ele não conta.
    fn drop_same(&mut self) {
        if self.undo.last() == Some(&self.edit) {
            self.undo.pop();
        }
    }

    fn change(&mut self, f: impl FnOnce(&mut Edit, f32, f32)) {
        let Some((w, h)) = self.photo_size() else { return };
        self.mark_undo();
        f(&mut self.edit, w, h);
        self.drop_same();
        self.edited();
    }

    /// A edição mudou o formato da foto: ajeita o que aparece.
    fn edited(&mut self) {
        if self.fitted { self.fit(false) } else { self.keep_near() }
        self.settle = Instant::now();
        self.size_fields();
        self.dirty = true;
    }

    fn travel(&mut self, back: bool) {
        self.typing = None;
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(e) = from.pop() else { return };
        let now = std::mem::replace(&mut self.edit, e);
        if back { self.redo.push(now) } else { self.undo.push(now) }
        if self.picked.is_some_and(|i| i >= self.edit.marks.len()) {
            self.picked = None;
        }
        self.edited();
    }

    fn size_fields(&mut self) {
        let Some(m) = self.meta() else { return };
        let (w, h) = self.edit.output(m.w, m.h);
        for (f, v) in [(Field::Wide, w), (Field::Tall, h)] {
            if self.typing != Some(f) {
                if f == Field::Wide { self.wide.set(&v.to_string()) } else { self.tall.set(&v.to_string()) }
            }
        }
    }

    fn typed_size(&mut self) {
        let Some((mw, mh)) = self.meta().map(|m| (m.w, m.h)) else { return };
        let (nw, nh) = self.edit.natural(mw, mh);
        let (ow, oh) = self.edit.output(mw, mh);
        let ratio = nw as f32 / nh as f32;
        let read = |t: &TextEdit| t.text.trim().parse::<u32>().ok().filter(|v| (1..=30_000).contains(v));
        let new = match self.typing {
            Some(Field::Wide) => read(&self.wide).map(|w| (w, if self.locked { ((w as f32 / ratio).round() as u32).max(1) } else { oh })),
            Some(Field::Tall) => read(&self.tall).map(|h| (if self.locked { ((h as f32 * ratio).round() as u32).max(1) } else { ow }, h)),
            _ => None,
        };
        if let Some(n) = new {
            self.edit.size = (n != (nw, nh)).then_some(n);
        }
        self.size_fields();
        self.dirty = true;
    }

    fn tone(&mut self, k: Sl) -> Option<&mut f32> {
        let t = &mut self.edit.tone;
        Some(match k {
            Sl::Light => &mut t.light,
            Sl::Contrast => &mut t.contrast,
            Sl::Highlights => &mut t.highlights,
            Sl::Shadows => &mut t.shadows,
            Sl::Whites => &mut t.whites,
            Sl::Blacks => &mut t.blacks,
            Sl::Warmth => &mut t.warmth,
            Sl::Tint => &mut t.tint,
            Sl::Saturation => &mut t.saturation,
            Sl::Sharp => &mut t.sharp,
            Sl::Vignette => &mut t.vignette,
            _ => return None,
        })
    }

    /// Pixels do quadro para cada ponto dos controles de grossura e letra.
    fn unit(&self) -> f32 {
        self.photo_size().map_or(1.0, |(w, h)| w.min(h) / 1000.0).max(0.02)
    }

    pub(super) fn slider_value(&mut self, k: Sl) -> f32 {
        match k {
            Sl::Angle => self.edit.angle,
            Sl::Thick | Sl::Letter => {
                let u = self.unit();
                match self.picked.and_then(|i| self.edit.marks.get(i)) {
                    Some(m) => (m.size / u).clamp(k.range().0, k.range().1),
                    None if k == Sl::Thick => self.thick,
                    None => self.letter,
                }
            }
            k => self.tone(k).map_or(0.0, |v| *v),
        }
    }

    fn set_slider(&mut self, k: Sl, v: f32) {
        let (lo, hi) = k.range();
        let v = v.clamp(lo, hi);
        // Perto do meio, encosta nele.
        let v = if (v - k.rest()).abs() < (hi - lo) * 0.008 && !matches!(k, Sl::Thick | Sl::Letter) { k.rest() } else { v };
        match k {
            Sl::Angle => {
                if let Some((w, h)) = self.photo_size() {
                    self.edit.straighten((v * 10.0).round() / 10.0, w, h);
                    self.settle = Instant::now();
                    self.size_fields();
                }
            }
            Sl::Thick | Sl::Letter => {
                if k == Sl::Thick { self.thick = v } else { self.letter = v }
                let size = v * self.unit();
                self.on_mark(|m| m.size = size);
            }
            k => {
                if let Some(t) = self.tone(k) {
                    *t = v;
                }
            }
        }
        self.dirty = true;
    }

    fn on_mark(&mut self, f: impl FnOnce(&mut Mark)) {
        if let Some(i) = self.picked.filter(|i| *i < self.edit.marks.len()) {
            f(&mut std::sync::Arc::make_mut(&mut self.edit.marks)[i]);
        }
    }

    fn set_aspect(&mut self, i: u8) {
        self.aspect = i;
        let Some((w, h)) = self.photo_size() else { return };
        let (fw, fh) = self.edit.frame(w, h);
        let a = self.ratio();
        self.change(|e, w, h| {
            if a <= 0.0 {
                return;
            }
            let v = e.view(w, h);
            // O maior com esta proporção dentro do corte de agora (ou da foto, se não havia corte).
            e.crop = Some(if e.crop.is_none() {
                edit::largest(fw, fh, e.angle, a)
            } else {
                let (cw, ch) = if v.w / v.h > a { (v.h * a, v.h) } else { (v.w, v.w / a) };
                Rc { x: v.x + (v.w - cw) / 2.0, y: v.y + (v.h - ch) / 2.0, w: cw, h: ch }
            });
            e.size = None;
        });
    }

    /// A proporção escolhida (0 = livre).
    fn ratio(&self) -> f32 {
        match ASPECTS[self.aspect as usize].1 {
            a if a < 0.0 => self.photo_size().map_or(0.0, |(w, h)| {
                let (a, b) = self.edit.frame(w, h);
                a / b
            }),
            a => a,
        }
    }

    pub(super) fn open_panel(&mut self, t: Option<Tab>) {
        if t.is_some() && (self.meta().is_none() || self.pics[0].as_ref().is_some_and(|p| p.rough)) {
            return;
        }
        if t.is_some() && self.compare.is_some() {
            self.stop_compare();
        }
        self.stop_slides();
        self.panel = t;
        self.typing = None;
        self.picked = None;
        self.side_scroll = 0.0;
        self.before = false;
        if t.is_some() && self.meta().is_some_and(|m| m.kind == Kind::Moving) && !self.paused {
            self.paused = true;
            work::pause(true);
        }
        self.fit(false);
        self.size_fields();
    }

    // ---------- salvar ----------

    fn save_as_format(&self) -> SaveAs {
        match self.path() {
            Some(p) => work::save_type(p, self.meta().is_some_and(|m| m.alpha)),
            None => SaveAs::Png,
        }
    }

    pub(super) fn save_as_start(&mut self) -> Option<(PathBuf, SaveAs)> {
        self.meta()?;
        let f = self.save_as_format();
        Some((work::copy_name(self.path()?, f), f))
    }

    pub(super) fn save(&mut self, what: What, format: Option<SaveAs>) {
        if self.saving || self.meta().is_none() {
            return;
        }
        let Some(p) = &self.pics[0] else { return };
        let (src, page) = (p.path.clone(), p.page);
        self.typing = None;
        self.saving = true;
        self.saving_edit = self.edit.clone();
        let format = format.unwrap_or_else(|| if what == What::Over { SaveAs::from_ext(&src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()).unwrap_or(SaveAs::Png) } else { self.save_as_format() });
        work::save(SaveJob { src, page, what, format, quality: self.prefs.quality, keep_data: self.prefs.keep_data && !work::hides_something(&self.edit), edit: self.edit.clone() });
        self.dirty = true;
    }

    fn save_copy(&mut self) {
        let Some((out, f)) = self.save_as_start() else { return };
        self.save(What::Copy(out), Some(f));
    }

    fn on_saved(&mut self, s: work::Saved) {
        self.saving = false;
        let go = self.then_go.take();
        if let Some(e) = s.error {
            return self.say(tr(&e), None);
        }
        let same = self.path().is_some_and(|p| *p == s.src);
        match s.what {
            What::Copy(out) => {
                if same {
                    self.kept = Some(self.saving_edit.clone());
                }
                let still = self.meta().is_some_and(|m| m.kind == Kind::Moving);
                let text = if still { trf("Cópia salva, só com o quadro parado: {}", &name_of(&out)) } else { trf("Cópia salva: {}", &name_of(&out)) };
                self.say(text, Some(Act::Show(out)));
                self.list_folder();
            }
            What::Over => {
                let turn = (s.undo.is_empty() && self.saving_edit.only_turned()).then(|| self.saving_edit.as_exif());
                let act = (turn.is_some() || !s.undo.is_empty()).then_some(Act::Unsave { path: s.src, undo: s.undo, turn });
                self.say(tr("Foto salva."), act);
                if same {
                    self.refresh_photo();
                }
            }
            What::Clipboard => {
                let ok = s.image.is_some_and(|im| put_on_clipboard(self.hwnd, im, s.out.as_deref()));
                self.say(tr(if ok { "Imagem copiada." } else { "Não deu para copiar. Tente de novo." }), None);
            }
            What::Temp(t) => {
                if let Some(p) = s.out {
                    self.use_file(t, p);
                }
            }
        }
        if let Some(g) = go {
            self.leave_now(g);
        }
    }

    /// Imprime ou põe de papel de parede. A foto sem edição, de um tipo comum, vai ela mesma.
    fn hand_out(&mut self, t: Then) {
        let Some(p) = self.path().cloned() else { return };
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !self.edit.changed() && matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp") {
            self.use_file(t, p);
        } else {
            self.save(What::Temp(t), Some(if self.meta().is_some_and(|m| m.alpha) { SaveAs::Png } else { SaveAs::Jpg }));
        }
    }

    fn use_file(&mut self, t: Then, p: PathBuf) {
        match t {
            Then::Print => {
                let h = self.hwnd.0 as isize;
                crate::apps::shell_async("print", p.display().to_string(), String::new(), move |r| {
                    if r <= 32 {
                        log::warn!("visualizador: sem impressão para este tipo (código {r})");
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_APP_NO_PRINT, WPARAM(0), LPARAM(0));
                        }
                    }
                });
            }
            Then::Wallpaper(n) => {
                let path = p.display().to_string();
                let r = match n {
                    0 => crate::wallpapers::set_all(&path),
                    255 => crate::wallpapers::set_span(&path),
                    n => crate::wallpapers::set_on_monitor(n as usize, &path),
                };
                match r {
                    Ok(()) => self.say(tr("Papel de parede trocado."), None),
                    Err(e) => self.say(tr(e), None),
                }
            }
        }
    }

    fn trash(&mut self) {
        let Some(p) = self.path().cloned() else { return };
        if self.trashed.is_some() || self.saving {
            return;
        }
        // Solta o arquivo e já mostra a próxima.
        work::stop();
        work::close(0);
        self.trashed = Some(p.clone());
        let i = self.index;
        self.files.retain(|f| *f != p);
        self.edit = Edit::default();
        self.thumbs.remove(&p);
        if self.compare.is_some() {
            self.stop_compare();
        }
        self.open_near(i);
        files::start(files::Op::Recycle(vec![p]));
        self.dirty = true;
    }

    fn do_act(&mut self) {
        let Some(t) = self.toast.take() else { return };
        match t.act {
            Some(Act::Restore(u)) => {
                self.trashed = u.first().map(|x| x.1.clone());
                files::undo(u);
            }
            Some(Act::Unsave { path, undo, turn }) => work::unsave(path, undo, turn.map(unturn)),
            Some(Act::Show(p)) => self.go(Go::Photo(p)),
            None => {}
        }
        self.dirty = true;
    }

    // ---------- apresentação e tela cheia ----------

    fn start_slides(&mut self) {
        if self.files.len() < 2 || self.meta().is_none() {
            return;
        }
        if self.compare.is_some() {
            self.stop_compare();
        }
        self.panel = None;
        self.slides_full = self.full.is_none();
        self.slides = Some(Instant::now() + Duration::from_secs(self.prefs.secs as u64));
        if self.slides_full {
            self.after.push(After::Full(true));
        }
        self.fit(false);
        // A tela não apaga durante a apresentação.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        }
    }

    pub(super) fn stop_slides(&mut self) {
        if self.slides.take().is_none() {
            return;
        }
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
        if self.slides_full && self.full.is_some() {
            self.after.push(After::Full(false));
        }
        self.dirty = true;
    }

    fn toggle_full(&mut self) {
        if self.slides_on() {
            self.stop_slides();
        }
        self.after.push(After::Full(self.full.is_none()));
    }

    // ---------- botões ----------

    fn act(&mut self, h: Hit) {
        self.dirty = true;
        match h {
            Hit::Close => self.go(Go::Close),
            Hit::Max => self.after.push(After::ToggleMax),
            Hit::Min => self.after.push(After::Minimize),
            Hit::Menu => {
                let r = self.hits.iter().find(|x| x.0 == Hit::Menu).map(|x| x.1).unwrap_or_default();
                self.menu_at((r.left, r.bottom));
            }
            Hit::Info => {
                self.show_info = !self.show_info;
                let on = self.show_info;
                self.keep("dados", if on { "sim" } else { "nao" });
                self.side_scroll = 0.0;
                if let Some(p) = self.path().cloned().filter(|_| on) {
                    work::info(p);
                }
                if self.fitted {
                    self.fit(false);
                }
            }
            Hit::Open => self.after.push(After::OpenDialog(0)),
            Hit::Other => self.after.push(After::OpenDialog(1)),
            Hit::Prev | Hit::SidePrev => self.step(false),
            Hit::Next | Hit::SideNext => self.step(true),
            Hit::ZoomIn => self.zoom_by(1.35, None),
            Hit::ZoomOut => self.zoom_by(1.0 / 1.35, None),
            Hit::ZoomText => self.toggle_zoom(None),
            Hit::Play => {
                self.paused = !self.paused;
                work::pause(self.paused);
            }
            Hit::PageUp => self.turn_page(-1),
            Hit::PageDown => self.turn_page(1),
            Hit::TurnLeft => self.change(|e, w, h| e.turn_left(w, h)),
            Hit::TurnRight => self.change(|e, w, h| e.turn_right(w, h)),
            Hit::Mirror => self.change(|e, w, h| e.mirror(w, h)),
            Hit::MirrorDown => self.change(|e, w, h| e.mirror_down(w, h)),
            Hit::Edit => {
                let to = if self.panel.is_some() { None } else { Some(Tab::Light) };
                self.open_panel(to);
            }
            Hit::Tab(t) => self.open_panel(Some(t)),
            Hit::Done => self.open_panel(None),
            Hit::Compare if self.compare.is_some() => self.stop_compare(),
            Hit::Compare => {
                let n = self.files.len();
                if n > 1 {
                    let p = self.files[(self.index + 1) % n].clone();
                    self.start_compare(p);
                }
            }
            Hit::Slider => {
                if let Some(k) = &mut self.compare {
                    k.slider = !k.slider;
                }
                self.fit(false);
            }
            Hit::Swap => {
                if let (Some(a), Some(b)) = (self.pics[0].as_ref().map(|p| p.path.clone()), self.pics[1].as_ref().map(|p| p.path.clone())) {
                    if self.dirty_edit() && !self.edit.only_turned() {
                        self.leave = Some(Go::Photo(b));
                    } else {
                        self.show(0, b, 0);
                        self.show(1, a, 0);
                    }
                }
            }
            Hit::Slides if self.slides_on() => self.stop_slides(),
            Hit::Slides => self.start_slides(),
            Hit::Trash => self.trash(),
            Hit::Full => self.toggle_full(),
            Hit::Thumb(i) => {
                if let Some(p) = self.files.get(i as usize).cloned() {
                    self.forward = i as usize >= self.index;
                    if self.compare.is_some() {
                        self.show(1, p, 0);
                    } else if i as usize != self.index {
                        self.go(Go::Photo(p));
                    }
                }
            }
            Hit::Map => {
                if let Some((a, b)) = self.info.as_ref().and_then(|i| i.2) {
                    crate::apps::shell_async("open", format!("https://www.openstreetmap.org/?mlat={a:.6}&mlon={b:.6}#map=15/{a:.6}/{b:.6}"), String::new(), |_| {});
                }
            }
            Hit::Store(slot) => {
                if let Some(u) = self.pics[slot as usize].as_ref().and_then(|p| p.error.as_ref()).and_then(|e| e.1) {
                    crate::apps::shell_async("open", u.to_string(), String::new(), |_| {});
                }
            }
            Hit::Undo => self.travel(true),
            Hit::Redo => self.travel(false),
            Hit::Before => {}
            Hit::Reset => {
                self.picked = None;
                self.typing = None;
                self.aspect = 0;
                self.change(|e, _, _| *e = Edit::default());
            }
            Hit::SaveCopy => self.save_copy(),
            Hit::SaveOver => self.save(What::Over, None),
            Hit::SaveMenu => {
                let r = self.hits.iter().find(|x| x.0 == Hit::SaveMenu).map(|x| x.1).unwrap_or_default();
                let at = self.to_desk((r.left, r.top));
                self.after.push(After::SaveMenu(at));
            }
            Hit::Aspect(i) => self.set_aspect(i),
            Hit::Auto => {
                if let Some(hist) = self.pics[0].as_ref().and_then(|p| p.hist.clone()) {
                    self.change(|e, _, _| e.tone = e.tone.auto(&hist));
                }
            }
            Hit::Filter(i) => self.change(|e, _, _| e.tone.filter = Filter::ALL[i as usize]),
            Hit::Tool(i) => {
                self.tool = TOOLS[i as usize].0;
                self.picked = None;
                self.typing = None;
            }
            Hit::Color(i) => {
                self.ink = COLORS[i as usize];
                let c = self.ink;
                self.mark_undo();
                self.on_mark(|m| m.color = c);
                self.drop_same();
            }
            Hit::Fill => {
                self.fill = !self.fill;
                let f = self.fill;
                self.mark_undo();
                self.on_mark(|m| m.fill = f);
                self.drop_same();
            }
            Hit::Unmark => self.unmark(),
            Hit::Lock => {
                self.locked = !self.locked;
            }
            Hit::Size(i) => {
                let v = SIZES[i as usize].1;
                let Some(m) = self.meta() else { return };
                let (w, h) = self.edit.natural(m.w, m.h);
                let k = if v <= 1.0 { v } else { v / w.max(h) as f32 };
                let n = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
                self.typing = None;
                self.change(|e, _, _| e.size = (n != (w, h)).then_some(n));
            }
            Hit::Toast => self.do_act(),
            Hit::Outside => self.help = false,
            Hit::LeaveStay => {
                self.leave = None;
            }
            Hit::LeaveLose => {
                if let Some(g) = self.leave.take() {
                    self.edit = Edit::default();
                    self.leave_now(g);
                }
            }
            Hit::LeaveSave => {
                self.then_go = self.leave.take();
                self.save_copy();
            }
            Hit::Field(_) | Hit::Slide(_) | Hit::Nothing => {}
        }
    }

    fn unmark(&mut self) {
        if let Some(i) = self.picked.take().filter(|i| *i < self.edit.marks.len()) {
            self.mark_undo();
            std::sync::Arc::make_mut(&mut self.edit.marks).remove(i);
            self.typing = None;
            self.dirty = true;
        }
    }

    fn to_desk(&self, p: Pt) -> POINT {
        let r = self.win.as_ref().map(|w| w.rect).unwrap_or_default();
        POINT { x: r.left + p.0 as i32, y: r.top + p.1 as i32 }
    }

    fn menu_at(&mut self, p: Pt) {
        let at = self.to_desk(p);
        self.after.push(After::Menu(at));
    }

    // ---------- mouse ----------

    fn hit_at(&self, p: Pt) -> Option<Hit> {
        self.hits.iter().rev().find(|(_, r)| has(r, p)).map(|(h, _)| *h)
    }

    /// O ponto da foto (pixels do quadro) sob o mouse.
    fn frame_at(&self, p: Pt) -> Pt {
        self.to_screen(0).back().at(p)
    }

    /// Que borda do corte está sob o mouse.
    fn crop_edge(&self, p: Pt) -> Option<(i8, i8)> {
        let (w, h) = self.photo_size()?;
        let r = on_screen(&self.to_screen(0), &self.edit.view(w, h));
        let k = 12.0 * self.s;
        if !has(&D2D_RECT_F { left: r.left - k, top: r.top - k, right: r.right + k, bottom: r.bottom + k }, p) {
            return None;
        }
        let side = |v: f32, a: f32, b: f32| if (v - a).abs() <= k { -1 } else if (v - b).abs() <= k { 1 } else { 0 };
        Some((side(p.0, r.left, r.right), side(p.1, r.top, r.bottom)))
    }

    /// Ponta do desenho escolhido sob o mouse.
    fn mark_end(&self, p: Pt) -> Option<bool> {
        let m = self.picked.and_then(|i| self.edit.marks.get(i)).filter(|m| Mark::two_points(m.tool))?;
        let to = self.to_screen(0);
        let near = |q: Pt| {
            let q = to.at(q);
            (q.0 - p.0).hypot(q.1 - p.1) < 13.0 * self.s
        };
        if near(m.pts[m.pts.len() - 1]) { Some(false) } else if near(m.pts[0]) { Some(true) } else { None }
    }

    fn mark_under(&self, p: Pt) -> Option<usize> {
        let q = self.frame_at(p);
        let slack = 7.0 * self.s / self.zoom;
        self.edit.marks.iter().rposition(|m| if m.tool == Tool::Text { self.text_box(m).has(q, slack) } else { m.touches(q, slack) })
    }

    fn mouse_down(&mut self, p: Pt, double: bool) {
        self.glide = (0.0, 0.0);
        self.dirty = true;
        let hit = self.hit_at(p);
        if !matches!(hit, Some(Hit::Field(_) | Hit::Unmark | Hit::Color(_) | Hit::Fill | Hit::Slide(_))) {
            self.typing = None;
        }
        unsafe {
            SetCapture(self.hwnd);
        }
        match hit {
            Some(Hit::Nothing) => return,
            Some(Hit::Slide(k)) => {
                self.mark_undo();
                if double {
                    self.set_slider(k, k.rest());
                } else {
                    self.press = Press::Slide(k);
                    self.slide_to(k, p.0);
                }
                return;
            }
            Some(Hit::Field(f)) => {
                self.focus(f, p);
                return;
            }
            Some(Hit::Before) => {
                self.before = true;
                self.press = Press::Button(Hit::Before);
                return;
            }
            Some(Hit::Thumb(_)) => {
                self.press = Press::Strip { at: p.0, start: self.strip_at, moved: false };
                return;
            }
            Some(h) => {
                self.press = Press::Button(h);
                return;
            }
            None => {}
        }
        if !has(&self.layout().canvas, p) || self.meta().is_none() {
            return;
        }
        if let Some(k) = self.compare.as_ref().filter(|k| k.slider) {
            let c = self.canvas_of(0);
            if (c.left + (c.right - c.left) * k.at - p.0).abs() < 20.0 * self.s {
                self.press = Press::Split;
                return;
            }
        }
        match self.panel {
            Some(Tab::Crop) => {
                if let (Some(edge), Some((w, h))) = (self.crop_edge(p), self.photo_size()) {
                    self.mark_undo();
                    self.press = Press::Crop { edge, start: self.edit.view(w, h), from: self.frame_at(p) };
                    return;
                }
            }
            Some(Tab::Draw) => {
                if let Some(first) = self.mark_end(p) {
                    self.mark_undo();
                    self.press = Press::End { first, moved: false };
                    return;
                }
                if self.draw_down(p, double) {
                    return;
                }
            }
            _ if double => return self.toggle_zoom(Some(p)),
            _ => {}
        }
        self.press = Press::Canvas { at: p, center: self.center, moved: false };
    }

    /// Começa um desenho ou escolhe um. Falso: o clique é para mover a foto.
    fn draw_down(&mut self, p: Pt, double: bool) -> bool {
        let q = self.frame_at(p);
        let under = self.mark_under(p);
        let base = |tool, size, pts, text| Mark { tool, pts, color: self.ink, size, fill: self.fill, text };
        // O desenho já escolhido se move mesmo com uma ferramenta na mão.
        if let Some(i) = under.filter(|i| self.tool.is_none() || self.picked == Some(*i)) {
            self.picked = Some(i);
            let m = &self.edit.marks[i];
            (self.ink, self.fill) = (m.color, m.fill);
            if m.tool == Tool::Text {
                let t = m.text.clone();
                self.words.set(&t);
                if double {
                    self.typing = Some(Field::Text);
                }
            }
            self.mark_undo();
            self.press = Press::Mark { last: q, moved: false };
            return true;
        }
        self.picked = None;
        let Some(tool) = self.tool else { return false };
        let u = self.unit();
        match tool {
            Tool::Text => {
                let typed = self.words.text.trim().to_string();
                let blank = typed.is_empty();
                let text = if blank { tr("Texto").into_owned() } else { self.words.text.clone() };
                let size = self.letter * u;
                let m = base(tool, size, vec![(q.0, q.1 - size * 0.65)], text.clone());
                self.add_mark(m);
                self.picked = Some(self.edit.marks.len() - 1);
                self.words.set(&text);
                if blank {
                    self.words.select(0, text.len());
                }
                self.typing = Some(Field::Text);
            }
            Tool::Number => {
                let n = self.edit.marks.iter().filter(|m| m.tool == Tool::Number).count() + 1;
                let m = base(tool, self.thick * u, vec![q], n.to_string());
                self.add_mark(m);
            }
            _ => {
                self.drawing = Some(base(tool, self.thick * u, vec![q, q], String::new()));
                self.press = Press::Draw { from: q };
            }
        }
        true
    }

    fn add_mark(&mut self, m: Mark) {
        self.mark_undo();
        std::sync::Arc::make_mut(&mut self.edit.marks).push(m);
        self.dirty = true;
    }

    fn slide_to(&mut self, k: Sl, x: f32) {
        if let Some((_, a, b)) = self.tracks.iter().find(|t| t.0 == k).copied() {
            let (lo, hi) = k.range();
            self.set_slider(k, lo + (x - a) / (b - a) * (hi - lo));
        }
    }

    fn focus(&mut self, f: Field, p: Pt) {
        if self.typing != Some(f) && f != Field::Text {
            self.mark_undo();
        }
        self.typing = Some(f);
        let Some(win) = &self.win else { return };
        let shift = down(VK_SHIFT);
        let e = match f {
            Field::Text => &mut self.words,
            Field::Wide => &mut self.wide,
            Field::Tall => &mut self.tall,
        };
        e.click(p.0, p.1, shift, &self.gpu.dwrite, &win.fonts.body, self.s);
    }

    fn mouse_move(&mut self, p: Pt) {
        if self.mouse == Some(p) {
            return;
        }
        let old = self.mouse.replace(p);
        self.last_move = Instant::now();
        if !self.tracking {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            self.tracking = unsafe { TrackMouseEvent(&mut t).is_ok() };
        }
        let hover = self.hit_at(p);
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
        if self.ui < 1.0 {
            self.dirty = true;
        }
        // As setas laterais acendem quando o mouse chega perto.
        let c = self.layout().canvas;
        let edge = 150.0 * self.s;
        let near = |q: Pt| q.0 < c.left + edge || q.0 > c.right - edge;
        if near(p) || old.is_some_and(near) {
            self.dirty = true;
        }
        let shift = down(VK_SHIFT);
        match &mut self.press {
            Press::Slide(k) => {
                let k = *k;
                self.slide_to(k, p.0);
            }
            Press::Canvas { at, center, moved } => {
                let (dx, dy) = (p.0 - at.0, p.1 - at.1);
                if !*moved && dx.hypot(dy) < 5.0 * self.s {
                    return;
                }
                *moved = true;
                let from = *center;
                if self.overflows() {
                    let now = Instant::now();
                    let dt = now.duration_since(self.settle).as_secs_f32().clamp(0.004, 0.1);
                    if let Some(o) = old {
                        // Média com a de antes: o fim do gesto não dá um tranco.
                        let v = ((p.0 - o.0) / dt, (p.1 - o.1) / dt);
                        self.glide = (self.glide.0 * 0.6 + v.0 * 0.4, self.glide.1 * 0.6 + v.1 * 0.4);
                    }
                    self.center = (from.0 - dx / self.zoom, from.1 - dy / self.zoom);
                    self.zoom_to = self.zoom;
                    self.fitted = false;
                    self.keep_near();
                    self.settle = now;
                    self.dirty = true;
                } else if self.panel.is_none() && self.compare.is_none() && dx.hypot(dy) > 12.0 * self.s {
                    // Cabe inteira: arrastar leva o arquivo.
                    self.press = Press::None;
                    if let Some(f) = self.path().cloned() {
                        self.after.push(After::Drag(f));
                    }
                }
            }
            Press::Crop { edge, start, from } => {
                let (edge, start, from) = (*edge, *start, *from);
                let q = self.frame_at(p);
                let Some((w, h)) = self.photo_size() else { return };
                let (fw, fh) = self.edit.frame(w, h);
                let ratio = if shift && self.ratio() <= 0.0 { start.w / start.h } else { self.ratio() };
                let mut want = drag_crop(start, edge, q.0 - from.0, q.1 - from.1, ratio);
                let a = self.edit.angle;
                if a == 0.0 && edge == (0, 0) {
                    want.x = crate::sys::limit(want.x, 0.0, fw - want.w);
                    want.y = crate::sys::limit(want.y, 0.0, fh - want.h);
                } else if a == 0.0 && ratio <= 0.0 {
                    let (r, b) = ((want.x + want.w).min(fw), (want.y + want.h).min(fh));
                    (want.x, want.y) = (want.x.max(0.0), want.y.max(0.0));
                    (want.w, want.h) = (r - want.x, b - want.y);
                }
                self.edit.crop = Some(edit::between(start, want, fw, fh, a));
                self.edit.size = None;
                self.dirty = true;
            }
            Press::Draw { from } => {
                let from = *from;
                let q = self.frame_at(p);
                let gap = 1.5 / self.zoom;
                if let Some(m) = &mut self.drawing {
                    if Mark::two_points(m.tool) {
                        m.pts[1] = if shift { straight(m.tool, from, q) } else { q };
                    } else if shift {
                        m.pts = vec![from, straight(Tool::Line, from, q)];
                    } else if m.pts.last().is_none_or(|l| (l.0 - q.0).hypot(l.1 - q.1) > gap) {
                        m.pts.push(q);
                    }
                }
                self.dirty = true;
            }
            Press::Mark { last, moved } => {
                let from = *last;
                *moved = true;
                let q = self.frame_at(p);
                if let Press::Mark { last, .. } = &mut self.press {
                    *last = q;
                }
                self.on_mark(|m| m.shift(q.0 - from.0, q.1 - from.1));
                self.dirty = true;
            }
            Press::End { first, moved } => {
                *moved = true;
                let first = *first;
                let q = self.frame_at(p);
                self.on_mark(|m| {
                    let n = m.pts.len() - 1;
                    let (i, other) = if first { (0, m.pts[n]) } else { (n, m.pts[0]) };
                    m.pts[i] = if shift { straight(m.tool, other, q) } else { q };
                });
                self.dirty = true;
            }
            Press::Split => {
                let c = self.canvas_of(0);
                if let Some(k) = &mut self.compare {
                    k.at = ((p.0 - c.left) / (c.right - c.left)).clamp(0.02, 0.98);
                }
                self.dirty = true;
            }
            Press::Strip { at, start, moved } => {
                let d = p.0 - *at;
                if *moved || d.abs() > 6.0 * self.s {
                    *moved = true;
                    let start = *start;
                    self.strip_free = true;
                    self.strip_at = (start - d / ((THUMB + 6.0) * self.s)).clamp(0.0, self.files.len().saturating_sub(1) as f32);
                    self.dirty = true;
                }
            }
            Press::None | Press::Button(_) => {}
        }
    }

    fn mouse_up(&mut self, p: Pt) {
        let press = std::mem::replace(&mut self.press, Press::None);
        self.dirty = true;
        match press {
            Press::Button(Hit::Before) => self.before = false,
            Press::Button(h) if self.hit_at(p) == Some(h) => self.act(h),
            Press::Slide(_) => {
                self.drop_same();
                self.edited();
            }
            Press::Strip { moved: false, .. } => {
                if let Some(h) = self.hit_at(p) {
                    self.act(h);
                }
            }
            Press::Canvas { moved, .. } => {
                // Parou antes de soltar: não desliza.
                if !moved || self.settle.elapsed().as_millis() > 60 || crate::appearance::reduced_motion() {
                    self.glide = (0.0, 0.0);
                }
            }
            Press::Crop { .. } | Press::Mark { .. } | Press::End { .. } => {
                self.drop_same();
                self.size_fields();
            }
            Press::Draw { from } => {
                if let Some(m) = self.drawing.take() {
                    let far = m.pts.iter().any(|q| (q.0 - from.0).hypot(q.1 - from.1) * self.zoom > 4.0);
                    // Um clique sem arrastar: ponto com a caneta, nada com as formas.
                    if far || matches!(m.tool, Tool::Pen | Tool::Marker) {
                        self.add_mark(m);
                    }
                }
            }
            _ => {}
        }
        self.hover = self.hit_at(p);
    }

    fn wheel(&mut self, delta: f32, sideways: bool) {
        self.last_move = Instant::now();
        let Some(p) = self.mouse else { return };
        let l = self.layout();
        self.dirty = true;
        if self.leave.is_some() || self.help {
            return;
        }
        if l.panel.is_some_and(|r| has(&r, p)) {
            let room = l.panel.map_or(0.0, |r| r.bottom - r.top);
            self.side_scroll = (self.side_scroll - delta * 70.0 * self.s).clamp(0.0, (self.side_tall - room + 66.0 * self.s).max(0.0));
            return;
        }
        if l.strip.is_some_and(|r| has(&r, p)) {
            self.strip_free = true;
            self.strip_at = (self.strip_at - delta * 3.0).clamp(0.0, self.files.len().saturating_sub(1) as f32);
            return;
        }
        let ctrl = down(VK_CONTROL);
        if sideways || (ctrl != self.prefs.wheel_turns && self.panel.is_none()) {
            self.wheel += delta;
            if self.wheel.abs() >= 0.99 {
                let forward = (self.wheel < 0.0) != sideways;
                self.wheel = 0.0;
                self.step(forward);
            }
            return;
        }
        self.zoom_by(1.22f32.powf(delta), Some(p));
    }

    // ---------- teclado ----------

    fn typed(&mut self, vk: u16) -> bool {
        let Some(f) = self.typing else { return false };
        if vk == VK_ESCAPE.0 || vk == VK_TAB.0 {
            self.typing = match (f, vk == VK_TAB.0) {
                (Field::Wide, true) => Some(Field::Tall),
                (Field::Tall, true) => Some(Field::Wide),
                _ => None,
            };
            self.drop_same();
            self.size_fields();
            self.dirty = true;
            return true;
        }
        let e = match f {
            Field::Text => &mut self.words,
            Field::Wide => &mut self.wide,
            Field::Tall => &mut self.tall,
        };
        match e.key(vk, self.hwnd) {
            KeyResult::Changed => self.typed_text(),
            KeyResult::Enter => {
                self.typing = None;
                self.drop_same();
                self.size_fields();
            }
            // Um atalho com Ctrl que a caixa não usa segue adiante; o resto é dela.
            KeyResult::Ignored if down(VK_CONTROL) => return false,
            _ => {}
        }
        self.dirty = true;
        true
    }

    fn typed_text(&mut self) {
        if self.typing == Some(Field::Text) {
            let t = self.words.text.clone();
            self.on_mark(|m| if m.tool == Tool::Text { m.text = t });
        } else {
            self.typed_size();
        }
    }

    fn key(&mut self, vk: u16, alt: bool, held: bool) -> bool {
        let (ctrl, shift) = (down(VK_CONTROL), down(VK_SHIFT));
        self.dirty = true;
        if self.leave.is_some() {
            match VIRTUAL_KEY(vk) {
                VK_ESCAPE => self.act(Hit::LeaveStay),
                VK_RETURN => self.act(Hit::LeaveSave),
                _ => {}
            }
            return true;
        }
        if self.help {
            self.help = false;
            return true;
        }
        if !alt && self.typed(vk) {
            return true;
        }
        if alt {
            return match VIRTUAL_KEY(vk) {
                VK_RETURN => {
                    self.toggle_full();
                    true
                }
                _ => false,
            };
        }
        let c = vk as u8 as char;
        if ctrl {
            match c {
                'S' if shift && !held => self.after.push(After::SaveAs),
                'S' if !held => self.save_copy(),
                'C' if shift && !held => self.copy_file(),
                'C' if !held => self.save(What::Clipboard, Some(SaveAs::Png)),
                'V' if !held => self.paste(),
                'O' if !held => self.after.push(After::OpenDialog(0)),
                'Z' if shift => self.travel(false),
                'Z' => self.travel(true),
                'Y' => self.travel(false),
                'P' if !held => self.hand_out(Then::Print),
                'W' if !held => self.go(Go::Close),
                '0' => self.fit(true),
                '1' => self.zoom_at(1.0, None),
                _ => match VIRTUAL_KEY(vk) {
                    VK_ADD | VK_OEM_PLUS => self.zoom_by(1.35, None),
                    VK_SUBTRACT | VK_OEM_MINUS => self.zoom_by(1.0 / 1.35, None),
                    _ => return false,
                },
            }
            return true;
        }
        let pages = self.meta().is_some_and(|m| matches!(m.kind, Kind::Pages(_)));
        let movie = self.meta().is_some_and(|m| m.kind == Kind::Moving);
        match VIRTUAL_KEY(vk) {
            VK_LEFT => self.step(false),
            VK_RIGHT => self.step(true),
            VK_UP => self.push(0.0, 1.0),
            VK_DOWN => self.push(0.0, -1.0),
            VK_PRIOR if pages => self.turn_page(-1),
            VK_NEXT if pages => self.turn_page(1),
            VK_PRIOR => self.step(false),
            VK_NEXT => self.step(true),
            VK_HOME | VK_END if !self.files.is_empty() => {
                let i = if vk == VK_HOME.0 { 0 } else { self.files.len() - 1 };
                self.act(Hit::Thumb(i as u32));
            }
            VK_SPACE if movie => self.act(Hit::Play),
            VK_SPACE => self.step(true),
            VK_BACK => self.step(false),
            VK_ADD | VK_OEM_PLUS => self.zoom_by(1.35, None),
            VK_SUBTRACT | VK_OEM_MINUS => self.zoom_by(1.0 / 1.35, None),
            VK_NUMPAD0 | VK_0 => self.fit(true),
            VK_NUMPAD1 | VK_1 => self.zoom_at(1.0, None),
            VK_OEM_PERIOD if movie => work::one_frame(),
            VK_DELETE if held => {}
            VK_DELETE if self.picked.is_some() && self.panel == Some(Tab::Draw) => self.unmark(),
            VK_DELETE => self.trash(),
            VK_F1 => self.help = true,
            VK_F5 if !held => self.act(Hit::Slides),
            VK_F11 if !held => self.toggle_full(),
            VK_RETURN if self.panel == Some(Tab::Crop) => self.open_panel(None),
            VK_ESCAPE => self.escape(),
            _ if held && !matches!(c, 'O') => {}
            _ => match c {
                'F' => self.toggle_full(),
                'R' => self.act(Hit::TurnRight),
                'L' => self.act(Hit::TurnLeft),
                'H' => self.act(Hit::Mirror),
                'V' => self.act(Hit::MirrorDown),
                'E' => self.act(Hit::Edit),
                'C' => {
                    let to = if self.panel == Some(Tab::Crop) { None } else { Some(Tab::Crop) };
                    self.open_panel(to);
                }
                'O' => self.before = true,
                'I' => self.act(Hit::Info),
                'T' => self.toggle_strip(),
                _ => return false,
            },
        }
        true
    }

    fn escape(&mut self) {
        if self.picked.take().is_some() || self.drawing.take().is_some() {
            self.press = Press::None;
        } else if self.panel.is_some() {
            self.open_panel(None);
        } else if self.compare.is_some() {
            self.stop_compare();
        } else if self.slides_on() {
            self.stop_slides();
        } else if self.full.is_some() {
            self.after.push(After::Full(false));
        } else {
            self.go(Go::Close);
        }
    }

    /// Anda pela foto ampliada com as setas.
    fn push(&mut self, x: f32, y: f32) {
        let k = 90.0 * self.s / self.zoom;
        self.center = (self.center.0 - x * k, self.center.1 - y * k);
        self.keep_near();
        self.settle = Instant::now();
    }

    fn toggle_strip(&mut self) {
        self.strip = !self.strip;
        let on = self.strip;
        self.keep("miniaturas", if on { "sim" } else { "nao" });
        if self.fitted {
            self.fit(false);
        }
    }

    fn copy_file(&mut self) {
        if let Some(p) = self.path().cloned() {
            let ok = files::copy_files(self.hwnd, &[p], false);
            self.say(tr(if ok { "Arquivo copiado." } else { "Não deu para copiar. Tente de novo." }), None);
        }
    }

    fn paste(&mut self) {
        let (list, _) = files::clipboard_files(self.hwnd);
        if let Some(p) = list.into_iter().find(|p| photo::can_open(p)) {
            return self.go(Go::Photo(p));
        }
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        match crate::shelf::save_clipboard_image(self.hwnd, n) {
            Some(i) => self.go(Go::Photo(i.path)),
            None => self.say(tr("Não há imagem para colar."), None),
        }
    }

    // ---------- mensagens ----------

    fn cursor(&self) -> Option<PCWSTR> {
        if self.full.is_some() && self.ui <= 0.01 && self.panel.is_none() {
            return None;
        }
        let p = self.mouse?;
        if self.leave.is_some() || self.help {
            return Some(IDC_ARROW);
        }
        let edge = |e: (i8, i8)| match e {
            (0, 0) => IDC_SIZEALL,
            (0, _) => IDC_SIZENS,
            (_, 0) => IDC_SIZEWE,
            (a, b) if a == b => IDC_SIZENWSE,
            _ => IDC_SIZENESW,
        };
        match &self.press {
            Press::Crop { edge: e, .. } => return Some(edge(*e)),
            Press::Canvas { moved: true, .. } if self.overflows() => return Some(IDC_SIZEALL),
            Press::Split => return Some(IDC_SIZEWE),
            Press::Draw { .. } => return Some(IDC_CROSS),
            _ => {}
        }
        match self.hit_at(p) {
            Some(Hit::Field(_)) => return Some(IDC_IBEAM),
            Some(_) => return Some(IDC_ARROW),
            None => {}
        }
        if !has(&self.layout().canvas, p) {
            return Some(IDC_ARROW);
        }
        if let Some(k) = self.compare.as_ref().filter(|k| k.slider) {
            let c = self.canvas_of(0);
            if (c.left + (c.right - c.left) * k.at - p.0).abs() < 20.0 * self.s {
                return Some(IDC_SIZEWE);
            }
        }
        Some(match self.panel {
            Some(Tab::Crop) => self.crop_edge(p).map_or(IDC_ARROW, edge),
            Some(Tab::Draw) if self.mark_end(p).is_some() => IDC_SIZEALL,
            Some(Tab::Draw) => match (self.tool, self.mark_under(p)) {
                (_, Some(i)) if self.tool.is_none() || self.picked == Some(i) => IDC_SIZEALL,
                (Some(Tool::Text), _) => IDC_IBEAM,
                (Some(_), _) => IDC_CROSS,
                _ => IDC_ARROW,
            },
            _ => IDC_ARROW,
        })
    }

    /// Bordas (esticar), título (mover) ou o resto.
    fn part_at(&self, x: i32, y: i32) -> u32 {
        let Some(w) = &self.win else { return HTCLIENT };
        let p = ((x - w.rect.left) as f32, (y - w.rect.top) as f32);
        let k = 6.0 * self.s;
        if self.full.is_none() && !self.zoomed {
            let (l, r) = (p.0 < k, p.0 >= self.size.0 - k);
            let (t, b) = (p.1 < k, p.1 >= self.size.1 - k);
            let corner = 16.0 * self.s;
            let (nl, nr, nt, nb) = (p.0 < corner, p.0 >= self.size.0 - corner, p.1 < corner, p.1 >= self.size.1 - corner);
            match () {
                _ if (t && nl) || (l && nt) => return HTTOPLEFT,
                _ if (t && nr) || (r && nt) => return HTTOPRIGHT,
                _ if (b && nl) || (l && nb) => return HTBOTTOMLEFT,
                _ if (b && nr) || (r && nb) => return HTBOTTOMRIGHT,
                _ if l => return HTLEFT,
                _ if r => return HTRIGHT,
                _ if t => return HTTOP,
                _ if b => return HTBOTTOM,
                _ => {}
            }
        }
        if self.full.is_none() && p.1 < TITLE * self.s && self.hit_at(p).is_none() && self.leave.is_none() && !self.help { HTCAPTION } else { HTCLIENT }
    }

    pub(super) fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let p = ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
        let done = Some(LRESULT(0));
        match msg {
            work::WM_APP_VIEWER => {
                self.receive();
                done
            }
            files::WM_APP_EXPLORER => {
                self.receive_files();
                done
            }
            // Avisos em rajada (uma câmera descarregando fotos…) viram uma leitura só.
            files::WM_APP_FOLDER => {
                unsafe {
                    SetTimer(Some(self.hwnd), TIMER_FOLDER, 500, None);
                }
                done
            }
            WM_APP_NO_PRINT => {
                self.say(tr("O Windows não tem como imprimir esta foto."), None);
                done
            }
            WM_TIMER => {
                match wp.0 {
                    TIMER_FOLDER => {
                        unsafe {
                            let _ = KillTimer(Some(self.hwnd), TIMER_FOLDER);
                        }
                        self.list_folder();
                    }
                    // Só chega aqui com outro laço rodando (menu aberto, janela sendo movida).
                    TIMER_FRAME => {
                        if self.next().0 == Some(0) {
                            self.draw();
                        }
                    }
                    _ => {}
                }
                done
            }
            WM_WINDOWPOSCHANGED => {
                self.follow();
                done
            }
            WM_DPICHANGED => {
                let r = unsafe { *(lp.0 as *const RECT) };
                self.after.push(After::Move(r));
                done
            }
            WM_SIZE => {
                // Minimizada: a animação para de gastar.
                let min = wp.0 as u32 == SIZE_MINIMIZED;
                work::pause(min || self.paused);
                self.dirty = true;
                done
            }
            WM_ACTIVATE => {
                if (wp.0 & 0xffff) as u32 == WA_INACTIVE {
                    self.before = false;
                }
                self.dirty = true;
                None
            }
            WM_SETTINGCHANGE => {
                let main = Settings::load();
                crate::appearance::refresh(&main);
                if self.demo.is_none() {
                    crate::appearance::refresh_look(&main);
                }
                self.dirty = true;
                None
            }
            WM_NCHITTEST => Some(LRESULT(self.part_at(p.0 as i32, p.1 as i32) as isize)),
            WM_NCMOUSEMOVE => {
                if self.hover.take().is_some() || self.mouse.take().is_some() {
                    self.dirty = true;
                }
                None
            }
            WM_NCRBUTTONUP => {
                let r = self.win.as_ref().map(|w| w.rect).unwrap_or_default();
                self.menu_at((p.0 - r.left as f32, p.1 - r.top as f32));
                done
            }
            WM_SETCURSOR if (lp.0 & 0xffff) as u32 == HTCLIENT => {
                unsafe {
                    SetCursor(self.cursor().and_then(|c| LoadCursorW(None, c).ok()));
                }
                Some(LRESULT(1))
            }
            WM_MOUSEMOVE => {
                self.mouse_move(p);
                done
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.mouse = None;
                self.hover = None;
                self.dirty = true;
                done
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.mouse_move(p);
                self.mouse_down(p, msg == WM_LBUTTONDBLCLK);
                done
            }
            WM_LBUTTONUP => {
                self.mouse_up(p);
                unsafe {
                    if GetCapture() == self.hwnd {
                        let _ = ReleaseCapture();
                    }
                }
                done
            }
            WM_CAPTURECHANGED => {
                if !matches!(self.press, Press::None) {
                    self.press = Press::None;
                    self.drawing = None;
                    self.before = false;
                    self.drop_same();
                    self.dirty = true;
                }
                done
            }
            WM_RBUTTONUP => {
                if self.leave.is_none() && !self.help {
                    self.menu_at(p);
                }
                done
            }
            WM_MBUTTONUP => {
                self.toggle_zoom(Some(p));
                done
            }
            WM_XBUTTONUP => {
                self.step((wp.0 >> 16) & 0xffff != 1);
                Some(LRESULT(1))
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                self.wheel((wp.0 >> 16) as i16 as f32 / 120.0, msg == WM_MOUSEHWHEEL);
                done
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let alt = msg == WM_SYSKEYDOWN && down(VK_MENU);
                self.key(wp.0 as u16, alt, lp.0 & (1 << 30) != 0).then_some(LRESULT(0))
            }
            WM_KEYUP if wp.0 == 'O' as usize => {
                self.before = false;
                self.dirty = true;
                done
            }
            WM_CHAR => {
                self.typed_char(wp.0 as u32);
                done
            }
            WM_DROPFILES => {
                self.dropped(HDROP(wp.0 as *mut _));
                done
            }
            WM_COPYDATA => {
                let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
                let parts = crate::app::parse_copydata(cds).filter(|p| p.len() > 1 && p[0] == "abrir")?;
                // Uma edição sem salvar não some por causa de outra foto: ela abre em outra janela.
                if self.prefs.new_window || self.saving || self.leave.is_some() || (self.dirty_edit() && !self.edit.only_turned()) {
                    return Some(LRESULT(2));
                }
                let list: Vec<PathBuf> = parts[1..].iter().filter(|p| !p.is_empty()).map(PathBuf::from).collect();
                if self.compare.is_some() {
                    self.stop_compare();
                }
                self.open_panel(None);
                self.begin(list);
                unsafe {
                    if self.iconic() {
                        let _ = PostMessageW(Some(self.hwnd), WM_SYSCOMMAND, WPARAM(SC_RESTORE as usize), LPARAM(0));
                    }
                    let _ = SetForegroundWindow(self.hwnd);
                }
                Some(LRESULT(1))
            }
            WM_CLOSE => {
                self.go(Go::Close);
                done
            }
            // Saindo do Windows: não dá tempo de perguntar, mas a original nunca foi tocada.
            WM_QUERYENDSESSION => Some(LRESULT(1)),
            _ => None,
        }
    }

    fn typed_char(&mut self, code: u32) {
        let Some(f) = self.typing else { return };
        // Letras fora do conjunto básico (emoji) chegam em duas metades.
        thread_local!(static HIGH: std::cell::Cell<u16> = const { std::cell::Cell::new(0) });
        let u = code as u16;
        if (0xD800..0xDC00).contains(&u) {
            return HIGH.set(u);
        }
        let high = HIGH.take();
        let ch = char::decode_utf16(if (0xDC00..0xE000).contains(&u) { vec![high, u] } else { vec![u] }).next().and_then(Result::ok);
        let Some(ch) = ch else { return };
        let ok = match f {
            Field::Text => self.words.char(ch),
            _ if !ch.is_ascii_digit() => false,
            Field::Wide => self.wide.char(ch),
            Field::Tall => self.tall.char(ch),
        };
        if ok {
            self.typed_text();
            self.dirty = true;
        }
    }

    /// Uma foto solta aqui abre; duas ficam lado a lado.
    fn dropped(&mut self, d: HDROP) {
        let mut list = Vec::new();
        unsafe {
            for i in 0..DragQueryFileW(d, u32::MAX, None) {
                let mut b = vec![0u16; DragQueryFileW(d, i, None) as usize + 1];
                let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
                list.push(PathBuf::from(String::from_utf16_lossy(&b[..n])));
            }
            DragFinish(d);
        }
        // Uma pasta: a primeira foto dela.
        if let [dir] = &list[..] {
            if dir.is_dir() {
                list = work::pictures(dir, self.prefs.order).into_iter().take(1).collect();
            }
        }
        list.retain(|p| photo::can_open(p));
        // Soltar a própria foto aqui não faz nada.
        if list.len() == 1 && self.path() == list.first() {
            return;
        }
        match list.len() {
            0 => self.say(tr("Isto não é uma imagem que o Vitral abra."), None),
            2 if !self.dirty_edit() => {
                let b = list.remove(1);
                self.show(0, list.remove(0), 0);
                self.start_compare(b);
            }
            _ => self.go(Go::Photo(list.remove(0))),
        }
    }

    // ---------- demonstração ----------

    /// Deixa a janela num estado, para fotos de tela e medições.
    fn play_demo(&mut self) {
        let Some(d) = self.demo.clone() else { return };
        let u = self.unit();
        let Some((w, h)) = self.photo_size() else { return };
        match d.trim_end_matches("-claro") {
            "luz" => {
                self.open_panel(Some(Tab::Light));
                self.edit.tone = Tone { light: 0.12, contrast: 0.25, warmth: 0.3, saturation: 0.35, vignette: 0.4, ..Tone::default() };
            }
            "cortar" => {
                self.open_panel(Some(Tab::Crop));
                self.edit.straighten(4.0, w, h);
                self.set_aspect(6);
            }
            "desenhar" => {
                self.open_panel(Some(Tab::Draw));
                let m = |tool, pts: &[Pt], c: usize, size: f32, fill, text: &str| Mark { tool, pts: pts.iter().map(|p| (p.0 * w, p.1 * h)).collect(), color: COLORS[c], size: size * u, fill, text: text.into() };
                let all = [
                    m(Tool::Arrow, &[(0.20, 0.72), (0.38, 0.52)], 0, 10.0, false, ""),
                    m(Tool::Oval, &[(0.38, 0.32), (0.58, 0.60)], 2, 8.0, false, ""),
                    m(Tool::Mosaic, &[(0.66, 0.55), (0.86, 0.80)], 0, 8.0, false, ""),
                    m(Tool::Marker, &[(0.10, 0.20), (0.30, 0.21)], 2, 10.0, false, ""),
                    m(Tool::Number, &[(0.64, 0.30)], 4, 12.0, false, "1"),
                    m(Tool::Text, &[(0.08, 0.76)], 6, 60.0, true, &tr("Texto")),
                ];
                self.edit.marks = std::sync::Arc::new(all.to_vec());
                self.picked = Some(1);
                self.tool = None;
            }
            "tamanho" => self.open_panel(Some(Tab::Size)),
            "dados" => {
                self.show_info = true;
                if let Some(p) = self.path().cloned() {
                    work::info(p);
                }
                self.fit(false);
            }
            "comparar" | "cortina" if self.compare.is_none() && self.files.len() > 1 => {
                self.act(Hit::Compare);
                if let Some(k) = &mut self.compare {
                    k.slider = d.starts_with("cortina");
                }
                self.fit(false);
            }
            "comparar" | "cortina" => return,
            "zoom" => self.zoom_at(1.0, None),
            "ajuda" => self.help = true,
            "girar" => self.act(Hit::TurnRight),
            "sair" => {
                self.edit.tone.light = 0.2;
                self.leave = Some(Go::Close);
            }
            "tela" => self.after.push(After::Full(true)),
            _ => {}
        }
        // Uma vez só (e as configurações continuam sem ser gravadas).
        self.demo = Some(String::new());
        self.size_fields();
        self.dirty = true;
    }

    // ---------- menu ----------

    fn command(&mut self, id: usize) {
        self.dirty = true;
        match id {
            M_OPEN => self.after.push(After::OpenDialog(0)),
            M_COPY => self.save(What::Clipboard, Some(SaveAs::Png)),
            M_COPY_FILE => self.copy_file(),
            M_PASTE => self.paste(),
            M_SAVE => self.save_copy(),
            M_SAVE_AS => self.after.push(After::SaveAs),
            M_OVER => self.save(What::Over, None),
            M_PRINT => self.hand_out(Then::Print),
            M_CONVERT => {
                if let Some(p) = self.path().cloned() {
                    if !crate::send_convert(&[p]) {
                        self.say(tr("Abra o Vitral para usar a conversão."), None);
                    }
                }
            }
            M_WITH => {
                if let Some(p) = self.path().cloned() {
                    self.after.push(After::OpenWith(p));
                }
            }
            M_FOLDER => {
                if let Some(p) = self.path() {
                    crate::explorer::show_in_windows(p, true);
                }
            }
            M_PROPS => {
                if let Some(p) = self.path() {
                    crate::explorer::properties(p);
                }
            }
            M_TRASH => self.trash(),
            M_COMPARE => self.act(Hit::Compare),
            M_SLIDES => self.act(Hit::Slides),
            M_FULL => self.toggle_full(),
            M_STRIP => self.toggle_strip(),
            M_HELP => self.help = true,
            M_DEFAULT => {
                if assoc::register() {
                    assoc::open_settings();
                    self.say(tr("Na tela que abriu, escolha o Vitral em \"Visualizador de fotos\"."), None);
                } else {
                    self.say(tr("O Windows não deixou registrar o Vitral."), None);
                }
            }
            M_WHEEL => {
                self.prefs.wheel_turns = !self.prefs.wheel_turns;
                let on = self.prefs.wheel_turns;
                self.keep("roda_troca", if on { "sim" } else { "nao" });
            }
            M_NEW_WINDOW => {
                self.prefs.new_window = !self.prefs.new_window;
                let on = self.prefs.new_window;
                self.keep("janela_nova", if on { "sim" } else { "nao" });
            }
            M_KEEP_DATA => {
                self.prefs.keep_data = !self.prefs.keep_data;
                let on = self.prefs.keep_data;
                self.keep("manter_dados", if on { "sim" } else { "nao" });
            }
            M_BACK..M_BACK_END => {
                self.prefs.back = Back::ALL[id - M_BACK];
                let k = self.prefs.back.key();
                self.keep("fundo", k);
            }
            M_ORDER..M_ORDER_END => {
                self.prefs.order = Order::ALL[id - M_ORDER];
                let k = self.prefs.order.key();
                self.keep("ordem", k);
                self.list_folder();
            }
            M_SECS..M_SECS_END => {
                self.prefs.secs = SECS[id - M_SECS];
                let v = self.prefs.secs.to_string();
                self.keep("segundos", &v);
            }
            M_QUALITY..M_QUALITY_END => {
                self.prefs.quality = QUALITY[id - M_QUALITY].0 / 100.0;
                self.keep("qualidade", &format!("{}", QUALITY[id - M_QUALITY].0));
            }
            M_WALL..M_WALL_END => self.hand_out(Then::Wallpaper((id - M_WALL) as u8)),
            M_SPAN => self.hand_out(Then::Wallpaper(255)),
            _ => {}
        }
    }
}

pub(super) const WM_APP_NO_PRINT: u32 = WM_APP + 76;

const SECS: [u32; 5] = [2, 4, 6, 10, 20];
const QUALITY: [(f32, &str); 4] = [(100.0, "Máxima"), (92.0, "Alta"), (80.0, "Média"), (65.0, "Arquivo menor")];

const M_OPEN: usize = 1;
const M_COPY: usize = 2;
const M_COPY_FILE: usize = 3;
const M_PASTE: usize = 4;
const M_SAVE: usize = 5;
const M_SAVE_AS: usize = 6;
const M_OVER: usize = 7;
const M_PRINT: usize = 8;
const M_CONVERT: usize = 9;
const M_WITH: usize = 10;
const M_FOLDER: usize = 11;
const M_PROPS: usize = 12;
const M_TRASH: usize = 13;
const M_COMPARE: usize = 14;
const M_SLIDES: usize = 15;
const M_FULL: usize = 16;
const M_STRIP: usize = 17;
const M_HELP: usize = 18;
const M_DEFAULT: usize = 19;
const M_WHEEL: usize = 20;
const M_NEW_WINDOW: usize = 21;
const M_KEEP_DATA: usize = 22;
const M_SPAN: usize = 23;
const M_BACK: usize = 100;
const M_BACK_END: usize = M_BACK + 4;
const M_ORDER: usize = 110;
const M_ORDER_END: usize = M_ORDER + 3;
const M_SECS: usize = 120;
const M_SECS_END: usize = M_SECS + 5;
const M_QUALITY: usize = 130;
const M_QUALITY_END: usize = M_QUALITY + 4;
/// 0 = todos os monitores, 1.. = um só.
const M_WALL: usize = 200;
const M_WALL_END: usize = M_WALL + 17;

struct Menu(HMENU);

impl Menu {
    fn new() -> Option<Self> {
        unsafe { CreatePopupMenu().ok().map(Menu) }
    }
    fn item(&self, id: usize, glyph: char, text: &str, keys: &str, on: bool, checked: bool) {
        let t = tr(text).replace('&', "&&");
        let t = if keys.is_empty() { t } else { format!("{t}\t{keys}") };
        let f = if on { MF_STRING } else { MF_STRING | MF_GRAYED } | if checked { MF_CHECKED } else { MF_UNCHECKED };
        unsafe {
            let _ = AppendMenuW(self.0, f, id, &HSTRING::from(t));
        }
        if glyph != ' ' {
            crate::menu::set_icon(self.0, id, glyph);
        }
    }
    fn line(&self) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_SEPARATOR, 0, PCWSTR::null());
        }
    }
    /// O submenu passa a ser deste menu, que o destrói junto.
    fn sub(&self, text: &str, m: Menu) {
        unsafe {
            let _ = AppendMenuW(self.0, MF_POPUP, m.0.0 as usize, &tw(text));
        }
        std::mem::forget(m);
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub(super) fn context_menu(hwnd: HWND, at: POINT) {
    let Some(m) = Menu::new() else { return };
    let ok = with(|v| {
        let has = v.meta().is_some();
        let some = v.path().is_some();
        m.item(M_OPEN, '\u{E8E5}', "Abrir foto…", "Ctrl+O", true, false);
        if some {
            m.item(M_COPY, '\u{E8C8}', "Copiar imagem", "Ctrl+C", has, false);
            m.item(M_COPY_FILE, ' ', "Copiar arquivo", "Ctrl+Shift+C", true, false);
        }
        m.item(M_PASTE, '\u{E77F}', "Colar", "Ctrl+V", true, false);
        if some {
            m.line();
            m.item(M_SAVE, '\u{E74E}', "Salvar cópia", "Ctrl+S", has, false);
            m.item(M_SAVE_AS, ' ', "Salvar como…", "Ctrl+Shift+S", has, false);
            m.item(M_CONVERT, '\u{E8AB}', "Converter…", "", true, false);
            m.item(M_PRINT, '\u{E749}', "Imprimir…", "Ctrl+P", has, false);
            if let Some(w) = Menu::new().filter(|_| has) {
                let n = crate::sys::monitors().len();
                w.item(M_WALL, ' ', if n > 1 { "Todos os monitores" } else { "Usar esta foto" }, "", true, false);
                if n > 1 {
                    for i in 1..=n.min(16) {
                        w.item(M_WALL + i, ' ', &trf("Monitor {}", &i.to_string()), "", true, false);
                    }
                    w.item(M_SPAN, ' ', "Uma foto atravessando todos", "", true, false);
                }
                m.sub("Papel de parede", w);
            }
            m.line();
            m.item(M_COMPARE, '\u{E89A}', "Comparar duas fotos", "", has && v.files.len() > 1, v.compare.is_some());
            m.item(M_SLIDES, '\u{E786}', "Apresentação", "F5", v.files.len() > 1, false);
            m.item(M_FULL, '\u{E740}', "Tela cheia", "F11", true, v.full.is_some());
            m.line();
            m.item(M_WITH, '\u{E7AC}', "Abrir com…", "", true, false);
            m.item(M_FOLDER, '\u{E8B7}', "Mostrar na pasta", "", true, false);
            m.item(M_PROPS, '\u{E946}', "Propriedades", "", true, false);
        }
        m.line();
        if let Some(p) = Menu::new() {
            p.item(M_STRIP, ' ', "Miniaturas", "T", true, v.strip);
            p.item(M_WHEEL, ' ', "A roda do mouse troca de foto", "", true, v.prefs.wheel_turns);
            p.item(M_NEW_WINDOW, ' ', "Cada foto em uma janela nova", "", true, v.prefs.new_window);
            p.item(M_KEEP_DATA, ' ', "Manter os dados da câmera ao salvar", "", true, v.prefs.keep_data);
            p.line();
            if let Some(b) = Menu::new() {
                for (i, k) in Back::ALL.iter().enumerate() {
                    b.item(M_BACK + i, ' ', k.name(), "", true, v.prefs.back == *k);
                }
                p.sub("Fundo", b);
            }
            if let Some(b) = Menu::new() {
                for (i, k) in Order::ALL.iter().enumerate() {
                    b.item(M_ORDER + i, ' ', k.name(), "", true, v.prefs.order == *k);
                }
                p.sub("Ordem das fotos", b);
            }
            if let Some(b) = Menu::new() {
                for (i, k) in SECS.iter().enumerate() {
                    b.item(M_SECS + i, ' ', &trf("{} segundos", &k.to_string()), "", true, v.prefs.secs == *k);
                }
                p.sub("Tempo de cada foto na apresentação", b);
            }
            if let Some(b) = Menu::new() {
                for (i, k) in QUALITY.iter().enumerate() {
                    b.item(M_QUALITY + i, ' ', k.1, "", true, (v.prefs.quality * 100.0 - k.0).abs() < 0.5);
                }
                p.sub("Qualidade do JPG", b);
            }
            m.sub("Preferências", p);
        }
        m.item(M_DEFAULT, '\u{E930}', "Usar o Vitral para abrir fotos…", "", true, false);
        m.item(M_HELP, '\u{E765}', "Atalhos", "F1", true, false);
        if some {
            m.line();
            m.item(M_TRASH, '\u{E74D}', "Mandar para a lixeira", "Del", true, false);
        }
    });
    if ok.is_none() {
        return;
    }
    let id = crate::menu::track(m.0, TPM_LEFTALIGN, at.x, at.y, hwnd);
    with(|v| {
        v.command(id);
        v.last_move = Instant::now();
    });
}

pub(super) fn save_menu(hwnd: HWND, at: POINT) {
    let Some(m) = Menu::new() else { return };
    let ok = with(|v| {
        m.item(M_SAVE, '\u{E74E}', "Salvar cópia", "Ctrl+S", true, false);
        m.item(M_SAVE_AS, ' ', "Salvar como…", "Ctrl+Shift+S", true, false);
        m.item(M_OVER, ' ', "Salvar na foto (a original vai para a lixeira)", "", v.can_overwrite(), false);
        m.line();
        m.item(M_COPY, '\u{E8C8}', "Copiar imagem", "Ctrl+C", true, false);
    });
    if ok.is_none() {
        return;
    }
    let id = crate::menu::track(m.0, TPM_LEFTALIGN | TPM_BOTTOMALIGN, at.x, at.y, hwnd);
    with(|v| v.command(id));
}

/// Janela "Abrir" do Windows com todos os tipos que sabemos abrir.
pub(super) fn choose(owner: HWND) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let spec: Vec<String> = photo::extensions().map(|e| format!("*.{e}")).collect();
        let (name, spec, all) = (tw("Imagens"), HSTRING::from(spec.join(";")), tw("Todos os arquivos"));
        d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(spec.as_ptr()) }, COMDLG_FILTERSPEC { pszName: PCWSTR(all.as_ptr()), pszSpec: windows_core::w!("*.*") }]).ok()?;
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_FILEMUSTEXIST);
        d.Show(Some(owner)).ok()?;
        let n = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = n.to_string().ok();
        CoTaskMemFree(Some(n.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// Janela "Salvar como": o tipo escolhido manda na extensão.
pub(super) fn choose_save(owner: HWND, start: &Path, fmt: SaveAs) -> Option<(PathBuf, SaveAs)> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{FOS_OVERWRITEPROMPT, FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    unsafe {
        let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let texts: Vec<(HSTRING, HSTRING)> = SaveAs::ALL.iter().map(|f| (HSTRING::from(format!("{} (*.{})", f.ext().to_uppercase(), f.ext())), HSTRING::from(format!("*.{}", f.ext())))).collect();
        let specs: Vec<COMDLG_FILTERSPEC> = texts.iter().map(|(a, b)| COMDLG_FILTERSPEC { pszName: PCWSTR(a.as_ptr()), pszSpec: PCWSTR(b.as_ptr()) }).collect();
        d.SetFileTypes(&specs).ok()?;
        let _ = d.SetFileTypeIndex(SaveAs::ALL.iter().position(|f| *f == fmt).unwrap_or(0) as u32 + 1);
        let _ = d.SetDefaultExtension(&HSTRING::from(fmt.ext()));
        let _ = d.SetFileName(&HSTRING::from(start.file_stem().unwrap_or_default()));
        if let Some(dir) = start.parent() {
            if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(dir.as_os_str()), None) {
                let _ = d.SetFolder(&i);
            }
        }
        let options = d.GetOptions().ok()?;
        let _ = d.SetOptions(options | FOS_OVERWRITEPROMPT);
        d.Show(Some(owner)).ok()?;
        let n = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = n.to_string().ok();
        CoTaskMemFree(Some(n.0 as *const _));
        let path = PathBuf::from(path?);
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let kind = SaveAs::from_ext(&ext).or_else(|| d.GetFileTypeIndex().ok().and_then(|i| SaveAs::ALL.get(i.max(1) as usize - 1).copied())).unwrap_or(fmt);
        Some((path, kind))
    }
}

/// Como imagem para qualquer programa (DIB, com fundo branco no lugar do transparente) e como PNG
/// para os que preferem.
fn put_on_clipboard(hwnd: HWND, im: photo::Image, png: Option<&Path>) -> bool {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    let mut dib = Vec::with_capacity(40 + im.bgra.len());
    let header = BITMAPINFOHEADER { biSize: 40, biWidth: im.w as i32, biHeight: im.h as i32, biPlanes: 1, biBitCount: 32, biSizeImage: im.bgra.len() as u32, ..Default::default() };
    dib.extend_from_slice(unsafe { std::slice::from_raw_parts(&header as *const _ as *const u8, 40) });
    for row in im.bgra.chunks_exact(im.w as usize * 4).rev() {
        for p in row.chunks_exact(4) {
            let a = p[3] as u32;
            let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            dib.extend_from_slice(&[mix(p[0]), mix(p[1]), mix(p[2]), 255]);
        }
    }
    let png = png.and_then(|p| {
        let b = std::fs::read(p).ok();
        let _ = std::fs::remove_file(p);
        b
    });
    unsafe {
        let put = |fmt: u32, data: &[u8]| -> bool {
            let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else { return false };
            let p = GlobalLock(g) as *mut u8;
            if p.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
            let _ = GlobalUnlock(g);
            SetClipboardData(fmt, Some(HANDLE(g.0))).is_ok()
        };
        if !(0..5).any(|i| {
            std::thread::sleep(Duration::from_millis(i * 15));
            OpenClipboard(Some(hwnd)).is_ok()
        }) {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = put(8 /* CF_DIB */, &dib);
        if let Some(png) = png {
            let _ = put(RegisterClipboardFormatW(windows_core::w!("PNG")), &png);
        }
        let _ = CloseClipboard();
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_handles_keep_the_other_side() {
        let s = Rc { x: 100.0, y: 100.0, w: 200.0, h: 100.0 };
        // Puxar o canto de cima à esquerda deixa o de baixo à direita parado.
        let r = drag_crop(s, (-1, -1), 20.0, 10.0, 0.0);
        assert_eq!((r.x, r.y, r.x + r.w, r.y + r.h), (120.0, 110.0, 300.0, 200.0));
        // Com proporção, ela vale e o canto oposto continua parado.
        let r = drag_crop(s, (1, 1), 100.0, 0.0, 2.0);
        assert_eq!((r.x, r.y, r.w, r.h), (100.0, 100.0, 300.0, 150.0));
        // Borda com proporção: cresce igual para os dois lados.
        let r = drag_crop(s, (1, 0), 100.0, 0.0, 2.0);
        assert_eq!((r.x, r.y, r.w, r.h), (100.0, 75.0, 300.0, 150.0));
        // Nunca vira do avesso.
        let r = drag_crop(s, (1, 1), -900.0, -900.0, 0.0);
        assert!(r.w >= 16.0 && r.h >= 16.0 && (r.x, r.y) == (100.0, 100.0));
        assert_eq!(drag_crop(s, (0, 0), 5.0, -5.0, 1.0), Rc { x: 105.0, y: 95.0, ..s });
    }

    #[test]
    fn shift_makes_it_straight() {
        let near = |a: Pt, b: Pt| (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01;
        assert!(near(straight(Tool::Line, (0.0, 0.0), (10.0, 1.0)), (101f32.sqrt(), 0.0)));
        assert!(near(straight(Tool::Box, (0.0, 0.0), (-10.0, 4.0)), (-10.0, 10.0)));
    }

    #[test]
    fn a_turn_and_its_undo_cancel_out() {
        for (t, f) in (0..4).flat_map(|t| [(t, false), (t, true)]) {
            let e = Edit { turns: t, flip: f, ..Edit::default() }.as_exif();
            let m = |x: u16| {
                let e = (0..4).flat_map(|t| [(t, false), (t, true)]).map(|(t, f)| Edit { turns: t, flip: f, ..Edit::default() }).find(|e| e.as_exif() == x).unwrap();
                e.matrix(1.0, 1.0)
            };
            let r = m(e).then(&m(unturn(e)));
            let p = r.at((0.25, 0.75));
            assert!((p.0 - 0.25).abs() < 1e-5 && (p.1 - 0.75).abs() < 1e-5, "{e}: {p:?}");
        }
    }
}
