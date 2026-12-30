//! A edição de uma foto: só a lista do que fazer. A foto original nunca é tocada; o resultado é
//! calculado na placa de vídeo para ver e aqui, pixel a pixel, para salvar.
//!
//! "Quadro" é a foto já girada e espelhada (e endireitada em volta do centro); o corte e os
//! desenhos ficam em pixels do quadro.

use std::sync::Arc;

use vitral_convert::photo::Image;

pub type Pt = (f32, f32);

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rc {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rc {
    pub fn center(&self) -> Pt {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn has(&self, p: Pt, pad: f32) -> bool {
        p.0 >= self.x - pad && p.0 <= self.x + self.w + pad && p.1 >= self.y - pad && p.1 <= self.y + self.h + pad
    }
}

/// Transformação de pontos: x' = a·x + c·y + e, y' = b·x + d·y + f.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Mat {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Mat {
    pub const ID: Mat = Mat { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    pub fn at(&self, p: Pt) -> Pt {
        (self.a * p.0 + self.c * p.1 + self.e, self.b * p.0 + self.d * p.1 + self.f)
    }
    /// Primeiro esta, depois `n`.
    pub fn then(&self, n: &Mat) -> Mat {
        Mat {
            a: self.a * n.a + self.b * n.c,
            b: self.a * n.b + self.b * n.d,
            c: self.c * n.a + self.d * n.c,
            d: self.c * n.b + self.d * n.d,
            e: self.e * n.a + self.f * n.c + n.e,
            f: self.e * n.b + self.f * n.d + n.f,
        }
    }
    pub fn moved(x: f32, y: f32) -> Mat {
        Mat { e: x, f: y, ..Mat::ID }
    }
    pub fn scaled(k: f32) -> Mat {
        Mat { a: k, d: k, ..Mat::ID }
    }
    pub fn back(&self) -> Mat {
        let k = 1.0 / (self.a * self.d - self.b * self.c);
        let (a, b, c, d) = (self.d * k, -self.b * k, -self.c * k, self.a * k);
        Mat { a, b, c, d, e: -(self.e * a + self.f * c), f: -(self.e * b + self.f * d) }
    }
}

// ---------- luz e cor ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    None,
    Vivid,
    Warm,
    Cool,
    Faded,
    Mono,
    Noir,
    Sepia,
}

impl Filter {
    pub const ALL: [Filter; 8] = [Filter::None, Filter::Vivid, Filter::Warm, Filter::Cool, Filter::Faded, Filter::Mono, Filter::Noir, Filter::Sepia];

    pub fn name(self) -> &'static str {
        match self {
            Filter::None => "Original",
            Filter::Vivid => "Vívido",
            Filter::Warm => "Quente",
            Filter::Cool => "Frio",
            Filter::Faded => "Desbotado",
            Filter::Mono => "Preto e branco",
            Filter::Noir => "Noir",
            Filter::Sepia => "Sépia",
        }
    }
}

/// Ajustes de −1 a 1 (0 = como está); nitidez e vinheta de 0 a 1.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tone {
    pub light: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub warmth: f32,
    pub tint: f32,
    pub saturation: f32,
    pub sharp: f32,
    pub vignette: f32,
    pub filter: Filter,
}

/// Peso de cada cor no brilho.
const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];

impl Tone {
    /// Muda a cor de algum pixel (fora nitidez e vinheta).
    pub fn recolors(&self) -> bool {
        Tone { sharp: 0.0, vignette: 0.0, ..*self } != Tone::default()
    }

    /// Os ajustes com o filtro já somado, e quanto do preto vira cinza ("desbotado").
    fn mixed(&self) -> (Tone, f32) {
        let mut t = *self;
        let mut fade = 0.0;
        match self.filter {
            Filter::Vivid => {
                t.saturation += 0.35;
                t.contrast += 0.18;
            }
            Filter::Warm => {
                t.warmth += 0.45;
                t.saturation += 0.06;
            }
            Filter::Cool => {
                t.warmth -= 0.45;
                t.contrast += 0.05;
            }
            Filter::Faded => {
                t.saturation -= 0.25;
                t.contrast -= 0.18;
                fade = 0.09;
            }
            Filter::Noir => t.contrast += 0.55,
            _ => {}
        }
        (t, fade)
    }

    /// Curva de cada cor (vermelho, verde, azul): 256 valores de 0 a 1.
    pub fn curves(&self) -> [[f32; 256]; 3] {
        let (t, fade) = self.mixed();
        let gain = [1.0 + 0.20 * t.warmth + 0.05 * t.tint, 1.0 - 0.12 * t.tint, 1.0 - 0.20 * t.warmth + 0.05 * t.tint];
        let gamma = (2.0f32).powf(-t.light * 1.1);
        let (black, white) = (-t.blacks * 0.18, 1.0 - t.whites * 0.25);
        gain.map(|g| {
            std::array::from_fn(|i| {
                let v = i as f32 / 255.0 * g;
                let v = ((v - black) / (white - black)).clamp(0.0, 1.0).powf(gamma);
                let v = v + t.shadows * 1.7 * v * (1.0 - v).powi(3) + t.highlights * 1.7 * v.powi(3) * (1.0 - v);
                let v = v.clamp(0.0, 1.0);
                let v = if t.contrast >= 0.0 { v + t.contrast.min(1.6) * 0.95 * (v * v * (3.0 - 2.0 * v) - v) } else { 0.5 + (v - 0.5) * (1.0 + 0.6 * t.contrast.max(-1.4)) };
                (fade + v * (1.0 - fade)).clamp(0.0, 1.0)
            })
        })
    }

    /// Mistura das cores: linha = cor que sai (vermelho, verde, azul), coluna = cor que entra.
    pub fn matrix(&self) -> [[f32; 3]; 3] {
        let (t, _) = self.mixed();
        match self.filter {
            Filter::Mono | Filter::Noir => return [LUMA; 3],
            Filter::Sepia => return [[0.393, 0.769, 0.189], [0.349, 0.686, 0.168], [0.272, 0.534, 0.131]],
            _ => {}
        }
        let s = if t.saturation >= 0.0 { 1.0 + t.saturation * 1.2 } else { (1.0 + t.saturation).max(0.0) };
        std::array::from_fn(|o| std::array::from_fn(|i| LUMA[i] * (1.0 - s) + if o == i { s } else { 0.0 }))
    }

    /// Força da nitidez no filtro 3×3.
    pub fn sharp_gain(&self) -> f32 {
        self.sharp * 1.8
    }

    /// Quanto escurece a esta distância do centro (0 no meio, 1 no canto).
    pub fn shade(&self, d: f32) -> f32 {
        let x = ((d - 0.35) / 0.65).clamp(0.0, 1.0);
        self.vignette * 0.85 * x * x * (3.0 - 2.0 * x)
    }

    /// Escolhe branco, preto e luz pela distribuição de brilho da foto (256 faixas).
    pub fn auto(&self, hist: &[u32; 256]) -> Tone {
        let total: u64 = hist.iter().map(|v| *v as u64).sum();
        if total == 0 {
            return *self;
        }
        // Onde ficam o meio por cento mais escuro e o mais claro.
        let find = |share: f64| {
            let (mut sum, want) = (0u64, (total as f64 * share) as u64);
            hist.iter().position(|v| {
                sum += *v as u64;
                sum > want
            })
            .unwrap_or(255) as f32
                / 255.0
        };
        let (low, mid, high) = (find(0.005), find(0.5), find(0.995));
        let mut t = Tone { filter: self.filter, sharp: self.sharp, vignette: self.vignette, warmth: self.warmth, tint: self.tint, ..Tone::default() };
        t.blacks = -(low / 0.18).clamp(0.0, 1.0) * 0.9;
        t.whites = ((1.0 - high) / 0.25).clamp(0.0, 1.0) * 0.9;
        let (b, w) = (-t.blacks * 0.18, 1.0 - t.whites * 0.25);
        let m = ((mid - b) / (w - b)).clamp(0.02, 0.98);
        // Leva o tom médio para perto do cinza, sem exagerar.
        let gamma = (0.46f32.ln() / m.ln()).clamp(0.6, 1.7);
        // Quanto mais escura a parte clara, mais o ajuste pode andar.
        t.light = (-gamma.log2() / 1.1 * (0.6 + 0.3 * (1.0 - high))).clamp(-0.6, 0.6);
        t.saturation = 0.08;
        t
    }
}

// ---------- desenhos ----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Marker,
    Line,
    Arrow,
    Box,
    Oval,
    Text,
    Number,
    /// Quadradinhos por cima (esconde rosto, placa…).
    Mosaic,
    /// Tarja lisa.
    Cover,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub tool: Tool,
    pub pts: Vec<Pt>,
    pub color: [f32; 3],
    /// Grossura do traço ou altura da letra (pixels do quadro).
    pub size: f32,
    pub fill: bool,
    pub text: String,
}

impl Mark {
    /// Feito de dois cantos (ou começo e fim).
    pub fn two_points(tool: Tool) -> bool {
        matches!(tool, Tool::Line | Tool::Arrow | Tool::Box | Tool::Oval | Tool::Mosaic | Tool::Cover)
    }

    pub fn bounds(&self) -> Rc {
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &self.pts {
            (x0, y0, x1, y1) = (x0.min(p.0), y0.min(p.1), x1.max(p.0), y1.max(p.1));
        }
        if self.pts.is_empty() {
            return Rc { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        }
        match self.tool {
            Tool::Text => {
                let lines = self.text.lines().count().max(1) as f32;
                let wide = self.text.lines().map(|l| l.chars().count()).max().unwrap_or(1).max(1) as f32;
                Rc { x: x0, y: y0, w: wide * self.size * 0.56, h: lines * self.size * 1.35 }
            }
            Tool::Number => {
                let r = self.number_radius();
                Rc { x: x0 - r, y: y0 - r, w: r * 2.0, h: r * 2.0 }
            }
            _ => Rc { x: x0, y: y0, w: x1 - x0, h: y1 - y0 },
        }
    }

    pub fn number_radius(&self) -> f32 {
        self.size * 2.6
    }

    /// O ponto toca este desenho? (`slack`: folga em pixels do quadro)
    pub fn touches(&self, p: Pt, slack: f32) -> bool {
        let b = self.bounds();
        let near = slack + self.size / 2.0;
        match self.tool {
            Tool::Pen | Tool::Marker | Tool::Line | Tool::Arrow => {
                let near = if self.tool == Tool::Marker { slack + self.size * 1.5 } else { near };
                self.pts.windows(2).any(|w| segment(p, w[0], w[1]) <= near) || self.pts.first().is_some_and(|a| (a.0 - p.0).hypot(a.1 - p.1) <= near)
            }
            Tool::Box | Tool::Oval if !self.fill => b.has(p, near) && !(b.w > near * 4.0 && b.h > near * 4.0 && Rc { x: b.x + near, y: b.y + near, w: b.w - near * 2.0, h: b.h - near * 2.0 }.has(p, 0.0)),
            _ => b.has(p, slack),
        }
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        self.pts.iter_mut().for_each(|p| *p = (p.0 + dx, p.1 + dy));
    }

    /// Lado de cada quadradinho.
    pub fn cell(&self) -> f32 {
        let b = self.bounds();
        (b.w.min(b.h) / 7.0).max(self.size * 1.5).max(6.0)
    }
}

fn segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l = dx * dx + dy * dy;
    let t = if l > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l).clamp(0.0, 1.0) } else { 0.0 };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

// ---------- a edição ----------

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Edit {
    /// Giros de 90° para a direita (0 a 3), e depois espelhado (esquerda ↔ direita).
    pub turns: u8,
    pub flip: bool,
    /// Endireitar, em graus (−45 a 45, para a direita).
    pub angle: f32,
    pub crop: Option<Rc>,
    pub tone: Tone,
    pub marks: Arc<Vec<Mark>>,
    /// Tamanho final pedido.
    pub size: Option<(u32, u32)>,
}

impl Edit {
    pub fn changed(&self) -> bool {
        *self != Edit::default()
    }

    /// Só girou ou espelhou (um JPEG guarda isso sem gravar a foto de novo).
    pub fn only_turned(&self) -> bool {
        self.changed() && Edit { turns: 0, flip: false, ..self.clone() } == Edit::default()
    }

    /// O giro no jeito do EXIF (1 a 8).
    pub fn as_exif(&self) -> u16 {
        match (self.turns % 4, self.flip) {
            (0, false) => 1,
            (1, false) => 6,
            (2, false) => 3,
            (3, false) => 8,
            (0, true) => 2,
            (1, true) => 5,
            (2, true) => 4,
            _ => 7,
        }
    }

    /// Tamanho do quadro para uma foto de `w` × `h`.
    pub fn frame(&self, w: f32, h: f32) -> (f32, f32) {
        if self.turns % 2 == 1 { (h, w) } else { (w, h) }
    }

    /// Da foto para o quadro.
    pub fn matrix(&self, w: f32, h: f32) -> Mat {
        let mut m = match self.turns % 4 {
            0 => Mat::ID,
            1 => Mat { a: 0.0, b: 1.0, c: -1.0, d: 0.0, e: h, f: 0.0 },
            2 => Mat { a: -1.0, b: 0.0, c: 0.0, d: -1.0, e: w, f: h },
            _ => Mat { a: 0.0, b: -1.0, c: 1.0, d: 0.0, e: 0.0, f: w },
        };
        let (fw, fh) = self.frame(w, h);
        if self.flip {
            m = m.then(&Mat { a: -1.0, e: fw, ..Mat::ID });
        }
        if self.angle != 0.0 {
            let (s, c) = self.angle.to_radians().sin_cos();
            m = m.then(&Mat::moved(-fw / 2.0, -fh / 2.0)).then(&Mat { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 }).then(&Mat::moved(fw / 2.0, fh / 2.0));
        }
        m
    }

    /// O corte em vigor: o escolhido ou, endireitando, o maior que cabe sem cantos vazios.
    pub fn view(&self, w: f32, h: f32) -> Rc {
        let (fw, fh) = self.frame(w, h);
        match self.crop {
            Some(c) => c,
            None if self.angle != 0.0 => largest(fw, fh, self.angle, fw / fh),
            None => Rc { x: 0.0, y: 0.0, w: fw, h: fh },
        }
    }

    /// Tamanho da foto pronta.
    pub fn output(&self, w: u32, h: u32) -> (u32, u32) {
        self.size.unwrap_or_else(|| self.natural(w, h))
    }

    /// Tamanho depois do corte, antes de mudar o tamanho.
    pub fn natural(&self, w: u32, h: u32) -> (u32, u32) {
        let v = self.view(w as f32, h as f32);
        ((v.w.round() as u32).max(1), (v.h.round() as u32).max(1))
    }

    /// Gira 90° para a direita o que já está feito (corte e desenhos giram junto).
    pub fn turn_right(&mut self, w: f32, h: f32) {
        let (_, fh) = self.frame(w, h);
        self.carry(|p| (fh - p.1, p.0));
        self.turns = if self.flip { (self.turns + 3) % 4 } else { (self.turns + 1) % 4 };
        self.size = self.size.map(|(a, b)| (b, a));
    }

    pub fn turn_left(&mut self, w: f32, h: f32) {
        for _ in 0..3 {
            self.turn_right(w, h);
        }
    }

    /// Espelha: esquerda ↔ direita.
    pub fn mirror(&mut self, w: f32, h: f32) {
        let (fw, _) = self.frame(w, h);
        self.carry(|p| (fw - p.0, p.1));
        self.flip = !self.flip;
        self.angle = -self.angle;
    }

    /// Espelha: cima ↔ baixo.
    pub fn mirror_down(&mut self, w: f32, h: f32) {
        self.mirror(w, h);
        self.turn_right(w, h);
        self.turn_right(w, h);
    }

    fn carry(&mut self, f: impl Fn(Pt) -> Pt) {
        if let Some(c) = &mut self.crop {
            let (a, b) = (f((c.x, c.y)), f((c.x + c.w, c.y + c.h)));
            *c = Rc { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() };
        }
        if self.marks.is_empty() {
            return;
        }
        let mut marks = (*self.marks).clone();
        for m in &mut marks {
            // O texto continua em pé: o que gira é o lugar do meio dele.
            if m.tool == Tool::Text {
                let b = m.bounds();
                let c = f(b.center());
                m.pts[0] = (c.0 - b.w / 2.0, c.1 - b.h / 2.0);
            } else {
                m.pts.iter_mut().for_each(|p| *p = f(*p));
            }
        }
        self.marks = Arc::new(marks);
    }

    /// Endireita; um corte que ficaria com canto vazio é puxado para dentro.
    pub fn straighten(&mut self, angle: f32, w: f32, h: f32) {
        self.angle = if angle.abs() < 0.05 { 0.0 } else { angle.clamp(-45.0, 45.0) };
        let (fw, fh) = self.frame(w, h);
        if let Some(c) = self.crop {
            self.crop = Some(pull_in(c, fw, fh, self.angle));
        }
    }
}

/// O retângulo está todo dentro da foto endireitada?
pub fn inside(r: Rc, fw: f32, fh: f32, angle: f32) -> bool {
    let (s, c) = (-angle).to_radians().sin_cos();
    let e = 0.6;
    [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)].iter().all(|p| {
        let (x, y) = (p.0 - fw / 2.0, p.1 - fh / 2.0);
        let (u, v) = (x * c - y * s, x * s + y * c);
        u.abs() <= fw / 2.0 + e && v.abs() <= fh / 2.0 + e
    })
}

/// O maior retângulo com esta proporção, no centro.
pub fn largest(fw: f32, fh: f32, angle: f32, aspect: f32) -> Rc {
    let (s, c) = angle.to_radians().sin_cos();
    let (s, c) = (s.abs(), c.abs());
    // Metade da altura: cabe na largura e na altura da foto girada.
    let hh = (fw / 2.0 / (aspect * c + s)).min(fh / 2.0 / (aspect * s + c));
    let (h, w) = (hh * 2.0, hh * 2.0 * aspect);
    Rc { x: (fw - w) / 2.0, y: (fh - h) / 2.0, w, h }
}

/// Leva para dentro: primeiro só mexe o lugar; se nem no centro cabe, diminui.
pub fn pull_in(r: Rc, fw: f32, fh: f32, angle: f32) -> Rc {
    if inside(r, fw, fh, angle) {
        return r;
    }
    let mid = Rc { x: (fw - r.w) / 2.0, y: (fh - r.h) / 2.0, ..r };
    let goal = if inside(mid, fw, fh, angle) { mid } else { largest(fw, fh, angle, r.w / r.h) };
    between(goal, r, fw, fh, angle)
}

/// O mais perto de `want` partindo de `good` (que cabe).
pub fn between(good: Rc, want: Rc, fw: f32, fh: f32, angle: f32) -> Rc {
    if inside(want, fw, fh, angle) {
        return want;
    }
    let mix = |t: f32| Rc { x: good.x + (want.x - good.x) * t, y: good.y + (want.y - good.y) * t, w: good.w + (want.w - good.w) * t, h: good.h + (want.h - good.h) * t };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..18 {
        let m = (lo + hi) / 2.0;
        if inside(mix(m), fw, fh, angle) { lo = m } else { hi = m }
    }
    mix(lo)
}

// ---------- fazer de verdade ----------

/// Divide as linhas entre os núcleos (no máximo 8).
fn rows(out: &mut [u8], stride: usize, work: impl Fn(usize, &mut [u8]) + Sync) {
    let h = out.len() / stride.max(1);
    let n = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8).min(h.max(1));
    let part = h.div_ceil(n).max(1);
    std::thread::scope(|s| {
        for (k, chunk) in out.chunks_mut(part * stride).enumerate() {
            let work = &work;
            s.spawn(move || chunk.chunks_mut(stride).enumerate().for_each(|(i, r)| work(k * part + i, r)));
        }
    });
}

/// Pesos da curva de Catmull-Rom (nítida, sem serrilhado).
fn cubic(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
}

/// Gira, espelha, endireita e corta. Sem endireitar, cada pixel sai igualzinho.
pub fn reshape(src: Image, e: &Edit) -> Image {
    let (w, h) = (src.w as f32, src.h as f32);
    let v = e.view(w, h);
    let (ow, oh) = e.natural(src.w, src.h);
    let (vx, vy) = if e.angle == 0.0 { (v.x.round(), v.y.round()) } else { (v.x, v.y) };
    if e.turns % 4 == 0 && !e.flip && e.angle == 0.0 && (ow, oh, vx, vy) == (src.w, src.h, 0.0, 0.0) {
        return src;
    }
    let back = e.matrix(w, h).back();
    let mut out = vec![0u8; ow as usize * oh as usize * 4];
    let (sw, sh) = (src.w as i32, src.h as i32);
    let px = &src.bgra;
    let get = |x: i32, y: i32| -> &[u8] {
        let i = (y.clamp(0, sh - 1) as usize * sw as usize + x.clamp(0, sw - 1) as usize) * 4;
        &px[i..i + 4]
    };
    rows(&mut out, ow as usize * 4, |y, row| {
        for (x, d) in row.chunks_exact_mut(4).enumerate() {
            // Meio do pixel que sai → lugar na foto.
            let (sx, sy) = back.at((vx + x as f32 + 0.5, vy + y as f32 + 0.5));
            if e.angle == 0.0 {
                d.copy_from_slice(get(sx.floor() as i32, sy.floor() as i32));
                continue;
            }
            let (sx, sy) = (sx - 0.5, sy - 0.5);
            let (ix, iy) = (sx.floor(), sy.floor());
            let (cx, cy) = (cubic(sx - ix), cubic(sy - iy));
            // Com a transparência multiplicada, a borda não puxa cor de pixel invisível.
            let mut acc = [0f32; 4];
            for (j, wy) in cy.iter().enumerate() {
                for (i, wx) in cx.iter().enumerate() {
                    let p = get(ix as i32 + i as i32 - 1, iy as i32 + j as i32 - 1);
                    let k = wx * wy;
                    let a = p[3] as f32 / 255.0;
                    acc[0] += p[0] as f32 * a * k;
                    acc[1] += p[1] as f32 * a * k;
                    acc[2] += p[2] as f32 * a * k;
                    acc[3] += a * k;
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            for c in 0..3 {
                d[c] = if a > 0.0 { (acc[c] / acc[3] + 0.5).clamp(0.0, 255.0) as u8 } else { 0 };
            }
            d[3] = (a * 255.0 + 0.5) as u8;
        }
    });
    Image { w: ow, h: oh, bgra: out }
}

/// Aplica luz, cor, nitidez e vinheta.
pub fn paint_tone(im: &mut Image, t: &Tone) {
    let stride = im.w as usize * 4;
    if t.recolors() {
        let (c, m) = (t.curves(), t.matrix());
        rows(&mut im.bgra, stride, |_, row| {
            for p in row.chunks_exact_mut(4) {
                let v = [c[0][p[2] as usize], c[1][p[1] as usize], c[2][p[0] as usize]];
                for (o, slot) in [(0, 2), (1, 1), (2, 0)] {
                    p[slot] = ((m[o][0] * v[0] + m[o][1] * v[1] + m[o][2] * v[2]) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
    }
    let k = t.sharp_gain();
    if k > 0.0 && im.w > 2 && im.h > 2 {
        let src = std::mem::take(&mut im.bgra);
        let mut out = src.clone();
        let (w, h) = (im.w as usize, im.h as usize);
        rows(&mut out, stride, |y, row| {
            let at = |x: usize, y: usize, c: usize| src[(y * w + x) * 4 + c] as f32;
            let (y0, y1) = (y.saturating_sub(1), (y + 1).min(h - 1));
            for x in 0..w {
                let (x0, x1) = (x.saturating_sub(1), (x + 1).min(w - 1));
                for c in 0..3 {
                    let v = at(x, y, c);
                    let blur = (at(x0, y0, c) + at(x1, y0, c) + at(x0, y1, c) + at(x1, y1, c) + 2.0 * (at(x, y0, c) + at(x, y1, c) + at(x0, y, c) + at(x1, y, c)) + 4.0 * v) / 16.0;
                    row[x * 4 + c] = (v + k * (v - blur) + 0.5).clamp(0.0, 255.0) as u8;
                }
            }
        });
        im.bgra = out;
    }
    if t.vignette > 0.0 {
        let (w, h) = (im.w as f32, im.h as f32);
        rows(&mut im.bgra, stride, |y, row| {
            let dy = (y as f32 + 0.5) / h * 2.0 - 1.0;
            for (x, p) in row.chunks_exact_mut(4).enumerate() {
                let dx = (x as f32 + 0.5) / w * 2.0 - 1.0;
                let k = 1.0 - t.shade((dx * dx + dy * dy).sqrt() * std::f32::consts::FRAC_1_SQRT_2);
                p[..3].iter_mut().for_each(|v| *v = (*v as f32 * k + 0.5) as u8);
            }
        });
    }
}

/// Troca o pedaço por quadradinhos da cor média. O que estava embaixo não fica no arquivo.
pub fn mosaic(im: &mut Image, r: Rc, cell: f32) {
    let (w, h) = (im.w as f32, im.h as f32);
    let (x0, y0) = (r.x.max(0.0).floor() as usize, r.y.max(0.0).floor() as usize);
    let (x1, y1) = ((r.x + r.w).min(w).max(0.0).ceil() as usize, (r.y + r.h).min(h).max(0.0).ceil() as usize);
    let step = (cell.round() as usize).max(2);
    let stride = im.w as usize * 4;
    for by in (y0..y1).step_by(step) {
        for bx in (x0..x1).step_by(step) {
            let (ex, ey) = ((bx + step).min(x1), (by + step).min(y1));
            let mut sum = [0u64; 4];
            for y in by..ey {
                for p in im.bgra[y * stride + bx * 4..y * stride + ex * 4].chunks_exact(4) {
                    p.iter().zip(&mut sum).for_each(|(v, s)| *s += *v as u64);
                }
            }
            let n = ((ex - bx) * (ey - by)) as u64;
            let mean = sum.map(|s| (s / n) as u8);
            for y in by..ey {
                im.bgra[y * stride + bx * 4..y * stride + ex * 4].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&mean));
            }
        }
    }
}

/// A foto pronta, sem os desenhos (que entram por cima, com letras e traços nítidos).
/// Devolve também a matriz do quadro para a foto pronta.
pub fn bake(src: Image, e: &Edit) -> (Image, Mat) {
    let (w, h) = (src.w, src.h);
    let v = e.view(w as f32, h as f32);
    let (ow, oh) = e.output(w, h);
    let mut im = reshape(src, e);
    if (im.w, im.h) != (ow, oh) {
        im = vitral_convert::photo::resize(im, ow, oh);
    }
    paint_tone(&mut im, &e.tone);
    let k = im.w as f32 / v.w;
    let m = Mat::moved(-v.x, -v.y).then(&Mat { a: k, d: im.h as f32 / v.h, ..Mat::ID });
    for mark in e.marks.iter().filter(|m| m.tool == Tool::Mosaic) {
        let b = mark.bounds();
        let (p, q) = (m.at((b.x, b.y)), m.at((b.x + b.w, b.y + b.h)));
        mosaic(&mut im, Rc { x: p.0, y: p.1, w: q.0 - p.0, h: q.1 - p.1 }, mark.cell() * k);
    }
    (im, m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(w: u32, h: u32) -> Image {
        Image { w, h, bgra: (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 9, 255]).collect() }
    }

    fn at(im: &Image, x: u32, y: u32) -> [u8; 2] {
        let i = ((y * im.w + x) * 4) as usize;
        [im.bgra[i], im.bgra[i + 1]]
    }

    #[test]
    fn turns_and_mirrors_are_exact() {
        let (w, h) = (7.0, 4.0);
        let mut e = Edit::default();
        e.turn_right(w, h);
        let r = reshape(map(7, 4), &e);
        // Girando para a direita, o canto de baixo à esquerda vai para cima à esquerda.
        assert_eq!((r.w, r.h, at(&r, 0, 0), at(&r, 3, 6)), (4, 7, [0, 3], [6, 0]));
        e.mirror(w, h);
        let r = reshape(map(7, 4), &e);
        assert_eq!((at(&r, 0, 0), at(&r, 3, 0)), ([0, 0], [0, 3]));
        // Qualquer mistura: girar 4 vezes e espelhar 2 volta ao começo.
        for start in 0..16 {
            let mut e = Edit { crop: Some(Rc { x: 1.0, y: 1.0, w: 3.0, h: 2.0 }), ..Edit::default() };
            for i in 0..4 {
                if start >> i & 1 == 1 { e.mirror(w, h) } else { e.turn_right(w, h) }
            }
            let was = e.clone();
            (0..4).for_each(|_| e.turn_right(w, h));
            assert_eq!(e, was);
            e.mirror(w, h);
            e.mirror(w, h);
            assert_eq!(e, was);
            e.turn_left(w, h);
            e.turn_right(w, h);
            assert_eq!(e, was);
            e.mirror_down(w, h);
            e.mirror_down(w, h);
            assert_eq!(e, was);
        }
        // Espelhar para baixo troca só as linhas.
        let mut e = Edit::default();
        e.mirror_down(w, h);
        let r = reshape(map(7, 4), &e);
        assert_eq!((at(&r, 0, 0), at(&r, 6, 3)), ([0, 3], [6, 0]));
    }

    #[test]
    fn what_is_cropped_stays_cropped_after_a_turn() {
        // O mesmo pedaço da foto, antes e depois de girar.
        let mut e = Edit { crop: Some(Rc { x: 2.0, y: 1.0, w: 3.0, h: 2.0 }), ..Edit::default() };
        let a = reshape(map(9, 6), &e);
        assert_eq!((a.w, a.h, at(&a, 0, 0), at(&a, 2, 1)), (3, 2, [2, 1], [4, 2]));
        e.turn_right(9.0, 6.0);
        let b = reshape(map(9, 6), &e);
        assert_eq!((b.w, b.h, at(&b, 0, 0), at(&b, 1, 2)), (2, 3, [2, 2], [4, 1]));
    }

    #[test]
    fn exif_numbers_match_the_turns() {
        // Conferido com o leitor de fotos: girar na mão tem de dar a mesma imagem.
        let corner = |e: &Edit| at(&reshape(map(7, 4), e), 0, 0);
        for t in 0..4u8 {
            for flip in [false, true] {
                let e = Edit { turns: t, flip, ..Edit::default() };
                let want = match e.as_exif() {
                    1 | 5 => [0, 0],
                    2 | 8 => [6, 0],
                    3 | 7 => [6, 3],
                    _ => [0, 3],
                };
                assert_eq!(corner(&e), want, "{t} {flip}");
                assert_eq!(e.only_turned(), e.changed());
            }
        }
    }

    #[test]
    fn straightening_never_leaves_empty_corners() {
        for angle in [-45.0, -12.5, 0.4, 3.0, 30.0f32] {
            for (w, h) in [(400.0, 300.0), (300.0, 900.0f32)] {
                for aspect in [w / h, 1.0, 16.0 / 9.0, 9.0 / 16.0] {
                    let r = largest(w, h, angle, aspect);
                    assert!(inside(r, w, h, angle) && (r.w / r.h - aspect).abs() < 0.01, "{angle} {w}×{h} {aspect}");
                    // Um pouco maior já não cabe.
                    let g = Rc { x: r.x - r.w * 0.02, y: r.y - r.h * 0.02, w: r.w * 1.04, h: r.h * 1.04 };
                    assert!(!inside(g, w, h, angle), "{angle} {w}×{h} {aspect}");
                }
                let p = pull_in(Rc { x: 0.0, y: 0.0, w: w / 3.0, h: h / 3.0 }, w, h, angle);
                assert!(inside(p, w, h, angle) && p.w > w / 4.0);
            }
        }
        // A foto toda branca continua toda branca (sem fundo aparecendo).
        let mut e = Edit::default();
        e.straighten(7.0, 60.0, 40.0);
        let r = reshape(Image { w: 60, h: 40, bgra: vec![255; 60 * 40 * 4] }, &e);
        assert!(r.w < 60 && r.bgra.iter().all(|v| *v == 255));
        let mut same = Edit::default();
        same.straighten(0.01, 60.0, 40.0);
        assert!(!same.changed());
    }

    #[test]
    fn matrices_go_there_and_back() {
        let mut e = Edit { angle: 12.0, ..Edit::default() };
        e.turn_right(50.0, 30.0);
        e.mirror(50.0, 30.0);
        let m = e.matrix(50.0, 30.0);
        let p = m.back().at(m.at((13.0, 7.0)));
        assert!((p.0 - 13.0).abs() < 0.001 && (p.1 - 7.0).abs() < 0.001);
    }

    #[test]
    fn no_adjustment_changes_nothing() {
        let t = Tone::default();
        assert!(!t.recolors());
        let c = t.curves();
        for i in 0..256 {
            assert!((c[0][i] - i as f32 / 255.0).abs() < 0.002);
        }
        let m = t.matrix();
        assert!((m[0][0] - 1.0).abs() < 1e-5 && m[0][1].abs() < 1e-5);
        let mut im = map(6, 6);
        let before = im.bgra.clone();
        paint_tone(&mut im, &t);
        assert_eq!(im.bgra, before);
    }

    #[test]
    fn each_adjustment_goes_the_right_way() {
        let run = |t: Tone, p: [u8; 4]| {
            let mut im = Image { w: 3, h: 3, bgra: p.repeat(9) };
            paint_tone(&mut im, &t);
            im.bgra[16..20].to_vec()
        };
        let gray = [100, 100, 100, 200];
        assert!(run(Tone { light: 0.5, ..Default::default() }, gray)[0] > 110);
        assert!(run(Tone { light: -0.5, ..Default::default() }, gray)[0] < 90);
        assert!(run(Tone { contrast: 0.8, ..Default::default() }, [60, 60, 60, 255])[0] < 60);
        assert!(run(Tone { contrast: 0.8, ..Default::default() }, [200, 200, 200, 255])[0] > 200);
        assert!(run(Tone { shadows: 0.8, ..Default::default() }, [40, 40, 40, 255])[0] > 55);
        assert!(run(Tone { highlights: -0.8, ..Default::default() }, [220, 220, 220, 255])[0] < 205);
        let warm = run(Tone { warmth: 0.8, ..Default::default() }, gray);
        assert!(warm[2] > warm[0]);
        // Sem cor: as três iguais. A transparência nunca muda.
        let mono = run(Tone { filter: Filter::Mono, ..Default::default() }, [10, 120, 240, 200]);
        assert!(mono[0] == mono[1] && mono[1] == mono[2] && mono[3] == 200, "{mono:?}");
        let flat = run(Tone { saturation: -1.0, ..Default::default() }, [10, 120, 240, 200]);
        assert_eq!(flat, mono);
        // Curvas nunca voltam para trás (senão aparecem manchas).
        for f in Filter::ALL {
            for s in [-1.0, 1.0] {
                let t = Tone { light: s, contrast: s, highlights: s * 0.5, shadows: s * 0.5, whites: s, blacks: s, filter: f, ..Default::default() };
                assert!(t.curves()[1].windows(2).all(|w| w[1] >= w[0] - 0.02), "{f:?} {s}");
            }
        }
    }

    #[test]
    fn automatic_light_fixes_a_dark_flat_photo() {
        let mut hist = [0u32; 256];
        hist[30..110].fill(100);
        let t = Tone::default().auto(&hist);
        assert!(t.whites > 0.5 && t.blacks < 0.0, "{t:?}");
        let c = t.curves();
        assert!(c[1][110] > 0.6 && c[1][30] < 0.12, "{} {}", c[1][110], c[1][30]);
        // Já boa: quase nada muda.
        let good = Tone::default().auto(&[10; 256]);
        assert!(good.light.abs() < 0.15 && good.whites < 0.05, "{good:?}");
        assert_eq!(Tone::default().auto(&[0; 256]), Tone::default());
    }

    #[test]
    fn corners_get_darker_and_the_middle_stays() {
        let mut im = Image { w: 41, h: 21, bgra: vec![200; 41 * 21 * 4] };
        paint_tone(&mut im, &Tone { vignette: 1.0, ..Default::default() });
        assert_eq!(at(&im, 20, 10)[0], 200);
        assert!(at(&im, 0, 0)[0] < 50 && at(&im, 0, 0) == at(&im, 40, 20));
    }

    #[test]
    fn the_mosaic_really_hides() {
        let mut im = map(40, 40);
        let r = Rc { x: 8.0, y: 8.0, w: 16.0, h: 16.0 };
        mosaic(&mut im, r, 8.0);
        assert_eq!(at(&im, 8, 8), at(&im, 15, 15));
        assert_ne!(at(&im, 8, 8), at(&im, 16, 8));
        assert_eq!((at(&im, 7, 8), at(&im, 24, 24)), ([7, 8], [24, 24]));
        // Fora da foto ou pela metade: sem problema.
        mosaic(&mut im, Rc { x: -10.0, y: 30.0, w: 200.0, h: 200.0 }, 9.0);
        mosaic(&mut im, Rc { x: 500.0, y: 500.0, w: 10.0, h: 10.0 }, 9.0);
    }

    #[test]
    fn marks_are_found_where_they_are() {
        let m = |tool, pts: &[Pt], fill| Mark { tool, pts: pts.to_vec(), color: [1.0; 3], size: 4.0, fill, text: "oi".into() };
        assert!(m(Tool::Arrow, &[(0.0, 0.0), (100.0, 0.0)], false).touches((50.0, 4.0), 3.0));
        assert!(!m(Tool::Arrow, &[(0.0, 0.0), (100.0, 0.0)], false).touches((50.0, 20.0), 3.0));
        let b = [(0.0, 0.0), (100.0, 100.0)];
        assert!(m(Tool::Box, &b, false).touches((1.0, 50.0), 3.0) && !m(Tool::Box, &b, false).touches((50.0, 50.0), 3.0));
        assert!(m(Tool::Box, &b, true).touches((50.0, 50.0), 3.0) && m(Tool::Mosaic, &b, false).touches((50.0, 50.0), 3.0));
        assert!(m(Tool::Number, &[(50.0, 50.0)], false).touches((55.0, 55.0), 0.0));
        // Girando a foto, o texto continua por cima do mesmo lugar.
        let mut e = Edit { marks: Arc::new(vec![m(Tool::Text, &[(10.0, 10.0)], false)]), ..Edit::default() };
        let c = e.marks[0].bounds().center();
        e.turn_right(200.0, 100.0);
        let d = e.marks[0].bounds().center();
        assert!((d.0 - (100.0 - c.1)).abs() < 0.01 && (d.1 - c.0).abs() < 0.01);
    }

    #[test]
    fn the_finished_size_is_the_one_asked() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let e = Edit { crop: Some(Rc { x: 10.0, y: 0.0, w: 40.0, h: 20.0 }), size: Some((20, 10)), ..Edit::default() };
        let (im, m) = bake(map(60, 40), &e);
        assert_eq!((im.w, im.h), (20, 10));
        assert_eq!((m.at((10.0, 0.0)), m.at((50.0, 20.0))), ((0.0, 0.0), (20.0, 10.0)));
        assert!(at(&im, 0, 0)[0].abs_diff(10) < 3 && at(&im, 19, 9)[0].abs_diff(49) < 3);
    }
}
