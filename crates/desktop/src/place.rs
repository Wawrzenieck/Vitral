//! Widgets soltos: onde cada um fica, o tamanho e o estilo. Sem nenhum lugar guardado, os
//! widgets continuam juntos no canto direito, como sempre foram.

use windows::Win32::Foundation::RECT;

use crate::Item;

/// Distância entre widgets encostados e até a borda da tela (DIP).
pub const GAP: f32 = 16.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Cartão de vidro: o papel de parede desfocado por trás.
    Glass,
    /// Só o conteúdo, com sombra.
    Clean,
    /// Cartão na cor de destaque.
    Color,
    /// Relógio de ponteiros (só no relógio).
    Hands,
}

impl Style {
    pub fn list(item: Item) -> &'static [Style] {
        if item == Item::Clock { &[Style::Glass, Style::Clean, Style::Color, Style::Hands] } else { &[Style::Glass, Style::Clean, Style::Color] }
    }

    pub fn next(self, item: Item) -> Style {
        let l = Self::list(item);
        l[(l.iter().position(|s| *s == self).unwrap_or(0) + 1) % l.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Style::Glass => "Vidro",
            Style::Clean => "Limpo",
            Style::Color => "Cor",
            Style::Hands => "Ponteiros",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Style::Glass => "vidro",
            Style::Clean => "limpo",
            Style::Color => "cor",
            Style::Hands => "ponteiros",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Small,
    Medium,
    Large,
}

impl Size {
    pub fn k(self) -> f32 {
        match self {
            Size::Small => 0.8,
            Size::Medium => 1.0,
            Size::Large => 1.35,
        }
    }

    pub fn next(self) -> Size {
        match self {
            Size::Small => Size::Medium,
            Size::Medium => Size::Large,
            Size::Large => Size::Small,
        }
    }

    pub fn letter(self) -> &'static str {
        match self {
            Size::Small => "P",
            Size::Medium => "M",
            Size::Large => "G",
        }
    }
}

/// Um widget num lugar escolhido pela pessoa.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub item: Item,
    /// Nome do monitor no Windows; vazio = o principal (seja qual for).
    pub monitor: String,
    /// Posição de 0 a 1 no espaço que sobra: 1 é encostado à direita (ou embaixo). Mudar a
    /// resolução mantém o widget no mesmo canto e sempre inteiro na tela.
    pub x: f32,
    pub y: f32,
    pub size: Size,
    pub style: Style,
}

impl Place {
    /// Tamanho em DIP, antes da escala da tela.
    pub fn dip(&self, cities: usize) -> (f32, f32) {
        let (w, h) = base(self.item, self.style, cities);
        (w * self.size.k(), h * self.size.k())
    }

    /// Retângulo em pixels dentro de um monitor deste tamanho.
    pub fn rect(&self, screen: (i32, i32), dpi: f32, cities: usize) -> RECT {
        let (w, h) = self.dip(cities);
        let (w, h) = (((w * dpi).round() as i32).clamp(1, screen.0.max(1)), ((h * dpi).round() as i32).clamp(1, screen.1.max(1)));
        let left = ((screen.0 - w) as f32 * self.x.clamp(0.0, 1.0)).round() as i32;
        let top = ((screen.1 - h) as f32 * self.y.clamp(0.0, 1.0)).round() as i32;
        RECT { left, top, right: left + w, bottom: top + h }
    }

    /// Guarda a posição (canto em pixels) como fração do espaço que sobra.
    pub fn set_corner(&mut self, left: i32, top: i32, screen: (i32, i32), dpi: f32, cities: usize) {
        let r = self.rect(screen, dpi, cities);
        let part = |v: i32, free: i32| if free <= 0 { 0.0 } else { (v as f32 / free as f32).clamp(0.0, 1.0) };
        self.x = part(left, screen.0 - (r.right - r.left));
        self.y = part(top, screen.1 - (r.bottom - r.top));
    }

    pub fn text(&self) -> String {
        let size = self.size.letter().to_lowercase();
        format!("{}:{}:{:.5},{:.5}:{size}:{}", key(self.item), self.monitor, self.x, self.y, self.style.key())
    }

    pub fn parse(s: &str) -> Option<Place> {
        let mut p = s.split(':');
        let name = p.next()?;
        let item = Item::ALL.into_iter().find(|i| key(*i) == name)?;
        let monitor = p.next()?.to_string();
        let (x, y) = p.next()?.split_once(',')?;
        let num = |v: &str| v.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
        let (x, y) = (num(x)?, num(y)?);
        let size = match p.next()? {
            "p" => Size::Small,
            "g" => Size::Large,
            _ => Size::Medium,
        };
        let style = p.next()?;
        let style = Style::list(item).iter().copied().find(|k| k.key() == style).unwrap_or(Style::Glass);
        Some(Place { item, monitor, x, y, size, style })
    }
}

fn key(i: Item) -> &'static str {
    i.setting().0.trim_start_matches("widget_")
}

pub fn save(places: &[Place]) -> String {
    places.iter().map(Place::text).collect::<Vec<_>>().join(";")
}

pub fn load(text: &str) -> Vec<Place> {
    let mut v: Vec<Place> = Vec::new();
    for p in text.split(';').filter_map(Place::parse) {
        if !v.iter().any(|o| o.item == p.item) {
            v.push(p);
        }
    }
    v
}

/// Tamanho de cada widget (DIP) no tamanho médio.
pub fn base(item: Item, style: Style, cities: usize) -> (f32, f32) {
    match item {
        Item::Clock if style == Style::Hands => (168.0, 168.0),
        Item::Clock => (264.0, 112.0),
        Item::Date => (168.0, 168.0),
        Item::Weather => (264.0, 124.0),
        Item::World => (264.0, 26.0 + 30.0 * cities.clamp(1, 4) as f32),
        Item::Reminder | Item::Music => (296.0, 84.0),
        Item::Tasks => (264.0, 158.0),
        Item::Timer => (224.0, 84.0),
        Item::Batteries => (264.0, 122.0),
        Item::System => (264.0, 92.0),
        Item::Photo => (344.0, 216.0),
    }
}

fn overlap(a: &RECT, b: &RECT, gap: i32) -> bool {
    a.left < b.right + gap && b.left < a.right + gap && a.top < b.bottom + gap && b.top < a.bottom + gap
}

/// Lugar livre para um widget novo no monitor principal: colunas da direita para a esquerda, de
/// cima para baixo, começando abaixo da barra. Sem nenhum lugar livre, o canto de baixo.
pub fn find_spot(item: Item, taken: &[RECT], screen: (i32, i32), dpi: f32, cities: usize) -> Place {
    let mut p = Place { item, monitor: String::new(), x: 1.0, y: 0.0, size: Size::Medium, style: Style::Glass };
    let r = p.rect(screen, dpi, cities);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let px = |v: f32| (v * dpi).round() as i32;
    let (gap, edge, top, foot) = (px(GAP), px(32.0), px(72.0), px(120.0));
    let step = px(8.0).max(1);
    let mut left = screen.0 - edge - w;
    while left >= edge {
        let mut y = top;
        while y + h <= screen.1 - foot {
            let r = RECT { left, top: y, right: left + w, bottom: y + h };
            match taken.iter().filter(|t| overlap(&r, t, gap - 1)).map(|t| t.bottom + gap).max() {
                Some(next) => y = next.max(y + step),
                None => {
                    p.set_corner(left, y, screen, dpi, cities);
                    return p;
                }
            }
        }
        left -= step;
    }
    p.set_corner(screen.0 - edge - w, screen.1 - foot - h, screen, dpi, cities);
    p
}

/// Todos os widgets ligados com um lugar: os guardados e, para os novos, um espaço livre.
pub fn complete(stored: &[Place], items: &[Item], screen: (i32, i32), dpi: f32, cities: usize) -> Vec<Place> {
    let mut out: Vec<Place> = stored.iter().filter(|p| items.contains(&p.item)).cloned().collect();
    for i in items {
        if !out.iter().any(|p| p.item == *i) {
            let taken: Vec<RECT> = out.iter().filter(|p| p.monitor.is_empty()).map(|p| p.rect(screen, dpi, cities)).collect();
            out.push(find_spot(*i, &taken, screen, dpi, cities));
        }
    }
    out
}

/// Encaixa o retângulo arrastado: bordas e meio da tela, bordas dos outros widgets e a distância
/// certa entre vizinhos. Devolve o canto e as linhas-guia (x, y) quando encaixou.
pub fn snap(r: RECT, others: &[RECT], screen: RECT, dpi: f32) -> (i32, i32, Option<i32>, Option<i32>) {
    let px = |v: f32| (v * dpi).round() as i32;
    let (near, gap, edge) = (px(9.0), px(GAP), px(32.0));
    // (canto resultante, linha-guia) de cada encaixe possível num eixo.
    let axis = |lo: i32, size: i32, slo: i32, shi: i32, o: &dyn Fn(&RECT) -> (i32, i32)| -> (i32, Option<i32>) {
        let mut c = vec![(slo + edge, slo + edge), (shi - edge - size, shi - edge), ((slo + shi - size) / 2, (slo + shi) / 2)];
        for r in others {
            let (a, b) = o(r);
            c.extend([(a, a), (b - size, b), (b + gap, b + gap), (a - gap - size, a - gap), ((a + b - size) / 2, (a + b) / 2)]);
        }
        match c.into_iter().filter(|(v, _)| (v - lo).abs() <= near).min_by_key(|(v, _)| (v - lo).abs()) {
            Some((v, g)) => (v, Some(g)),
            None => (lo, None),
        }
    };
    let (x, gx) = axis(r.left, r.right - r.left, screen.left, screen.right, &|r| (r.left, r.right));
    let (y, gy) = axis(r.top, r.bottom - r.top, screen.top, screen.bottom, &|r| (r.top, r.bottom));
    let x = x.clamp(screen.left, (screen.right - (r.right - r.left)).max(screen.left));
    let y = y.clamp(screen.top, (screen.bottom - (r.bottom - r.top)).max(screen.top));
    (x, y, gx, gy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_survive_the_settings_file() {
        let p = Place { item: Item::Clock, monitor: "DISPLAY2".into(), x: 0.25, y: 1.0, size: Size::Large, style: Style::Hands };
        let q = Place { item: Item::Music, monitor: String::new(), x: 0.5, y: 0.0, size: Size::Small, style: Style::Clean };
        assert_eq!(load(&save(&[p.clone(), q.clone()])), vec![p.clone(), q]);
        // Estragado, repetido ou de um widget que não existe: ignorado.
        assert_eq!(load(&format!("{};lixo;relogio::0.1,0.1:m:vidro;clima::NaN,0:m:vidro;x::0,0:m:cor", p.text())), vec![p]);
        // Ponteiros só existem no relógio.
        assert_eq!(load("data::0,0:m:ponteiros")[0].style, Style::Glass);
    }

    #[test]
    fn corner_follows_the_resolution() {
        let mut p = Place { item: Item::Clock, monitor: String::new(), x: 0.0, y: 0.0, size: Size::Medium, style: Style::Glass };
        p.set_corner(1920 - 264, 1080 - 112, (1920, 1080), 1.0, 0);
        let r = p.rect((2560, 1440), 1.5, 0);
        assert_eq!((r.right, r.bottom, r.right - r.left), (2560, 1440, 396));
        // Volta ao mesmo pixel.
        for (x, y) in [(0, 0), (137, 911), (1500, 40)] {
            p.set_corner(x, y, (1920, 1080), 1.0, 0);
            let r = p.rect((1920, 1080), 1.0, 0);
            assert_eq!((r.left, r.top), (x, y));
        }
    }

    #[test]
    fn new_widgets_find_a_free_spot() {
        for (screen, dpi) in [((1920, 1080), 1.0), ((1366, 768), 1.0), ((3840, 2160), 2.0), ((1080, 1920), 1.25)] {
            let v = complete(&[], &Item::ALL, screen, dpi, 3);
            assert_eq!(v.len(), Item::ALL.len());
            let rects: Vec<RECT> = v.iter().map(|p| p.rect(screen, dpi, 3)).collect();
            for (i, a) in rects.iter().enumerate() {
                assert!(a.left >= 0 && a.top >= 0 && a.right <= screen.0 && a.bottom <= screen.1);
                assert!(rects[i + 1..].iter().all(|b| !overlap(a, b, 0)), "{screen:?} {:?}", v[i].item);
            }
        }
        // O que a pessoa escolheu não muda, e o desligado não aparece.
        let mine = Place { item: Item::Date, monitor: "DISPLAY3".into(), x: 0.3, y: 0.3, size: Size::Small, style: Style::Color };
        let v = complete(&[mine.clone()], &[Item::Date, Item::Clock], (1920, 1080), 1.0, 0);
        assert_eq!((v.len(), &v[0]), (2, &mine));
        assert!(complete(&[mine], &[], (1920, 1080), 1.0, 0).is_empty());
    }

    #[test]
    fn dragging_snaps_to_neighbours_and_edges() {
        let screen = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let other = RECT { left: 1000, top: 200, right: 1264, bottom: 312 };
        let at = |x: i32, y: i32| RECT { left: x, top: y, right: x + 264, bottom: y + 112 };
        // Embaixo do outro, com a distância certa e alinhado.
        assert_eq!(snap(at(1004, 324), &[other], screen, 1.0), (1000, 328, Some(1000), Some(328)));
        // Longe de tudo: fica onde está.
        assert_eq!(snap(at(500, 700), &[other], screen, 1.0), (500, 700, None, None));
        // Margem da tela, e nunca para fora dela.
        assert_eq!(snap(at(30, 37), &[], screen, 1.0), (32, 32, Some(32), Some(32)));
        assert_eq!(snap(at(-300, 2000), &[], screen, 1.0), (0, 968, None, None));
    }
}
