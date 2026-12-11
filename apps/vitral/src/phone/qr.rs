//! Gerador de QR Code (ISO/IEC 18004), só o que o pareamento precisa: modo bytes, correção de
//! erros nível M, versões 1 a 10 (até 213 bytes, mais que o endereço com a chave).

/// (dados por bloco no grupo 1, blocos no grupo 1, blocos no grupo 2, correção por bloco)
/// para o nível M. O grupo 2 tem um byte de dados a mais por bloco.
const BLOCKS_M: [(usize, usize, usize, usize); 10] = [
    (16, 1, 0, 10),
    (28, 1, 0, 16),
    (44, 1, 0, 26),
    (32, 2, 0, 18),
    (43, 2, 0, 24),
    (27, 4, 0, 16),
    (31, 4, 0, 18),
    (38, 2, 2, 22),
    (36, 3, 2, 22),
    (43, 4, 1, 26),
];

const ALIGN: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

pub struct Qr {
    pub size: usize,
    dark: Vec<bool>,
}

impl Qr {
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    pub fn encode(text: &[u8]) -> Option<Self> {
        let version = (1..=10).find(|&v| capacity(v) >= text.len())?;
        let (d1, g1, g2, ec) = BLOCKS_M[version - 1];
        let data_len = d1 * g1 + (d1 + 1) * g2;

        // Fluxo de bits: modo bytes (0100), tamanho, os bytes, terminador e enchimento.
        let mut bits = Bits::default();
        bits.push(0b0100, 4);
        bits.push(text.len() as u32, if version < 10 { 8 } else { 16 });
        for &b in text {
            bits.push(b as u32, 8);
        }
        let cap = data_len * 8;
        bits.push(0, (cap - bits.len).min(4));
        bits.push(0, (8 - bits.len % 8) % 8);
        let mut data = bits.bytes;
        let mut pad = [0xEC, 0x11].into_iter().cycle();
        while data.len() < data_len {
            data.push(pad.next().unwrap());
        }

        // Blocos, correção de erros (Reed-Solomon) e intercalação.
        let mut blocks = Vec::new();
        let mut at = 0;
        for i in 0..g1 + g2 {
            let n = if i < g1 { d1 } else { d1 + 1 };
            blocks.push(data[at..at + n].to_vec());
            at += n;
        }
        let generator = rs_generator(ec);
        let ecs: Vec<Vec<u8>> = blocks.iter().map(|b| rs_remainder(b, &generator)).collect();
        let mut words = Vec::new();
        for i in 0..=d1 {
            for b in &blocks {
                if let Some(&w) = b.get(i) {
                    words.push(w);
                }
            }
        }
        for i in 0..ec {
            for e in &ecs {
                words.push(e[i]);
            }
        }

        let mut m = Matrix::new(version);
        m.functions();
        m.place(&words);
        let mask = (0..8).min_by_key(|&k| {
            let mut t = m.clone();
            t.apply_mask(k);
            t.format(k);
            t.penalty()
        })?;
        m.apply_mask(mask);
        m.format(mask);
        Some(Self { size: m.size, dark: m.dark })
    }
}

fn capacity(version: usize) -> usize {
    let (d1, g1, g2, _) = BLOCKS_M[version - 1];
    let bytes = d1 * g1 + (d1 + 1) * g2;
    // Cabeçalho: 4 bits do modo + 8 ou 16 do tamanho.
    bytes - if version < 10 { 2 } else { 3 }
}

#[derive(Default)]
struct Bits {
    bytes: Vec<u8>,
    len: usize,
}

impl Bits {
    fn push(&mut self, value: u32, n: usize) {
        for i in (0..n).rev() {
            if self.len % 8 == 0 {
                self.bytes.push(0);
            }
            if value >> i & 1 == 1 {
                *self.bytes.last_mut().unwrap() |= 0x80 >> (self.len % 8);
            }
            self.len += 1;
        }
    }
}

/// Multiplicação no corpo GF(256) com o polinômio 0x11D.
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut r = 0u8;
    while b != 0 {
        if b & 1 == 1 {
            r ^= a;
        }
        let carry = a & 0x80 != 0;
        a <<= 1;
        if carry {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    r
}

/// Coeficientes (sem o primeiro, que é 1) de (x - α⁰)(x - α¹)…(x - αⁿ⁻¹).
fn rs_generator(n: usize) -> Vec<u8> {
    let mut g = vec![0u8; n];
    g[n - 1] = 1;
    let mut root = 1u8;
    for _ in 0..n {
        for j in 0..n {
            g[j] = gf_mul(g[j], root);
            if j + 1 < n {
                g[j] ^= g[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    g
}

fn rs_remainder(data: &[u8], generator: &[u8]) -> Vec<u8> {
    let mut r = vec![0u8; generator.len()];
    for &b in data {
        let factor = b ^ r[0];
        r.rotate_left(1);
        *r.last_mut().unwrap() = 0;
        for (x, &g) in r.iter_mut().zip(generator) {
            *x ^= gf_mul(g, factor);
        }
    }
    r
}

#[derive(Clone)]
struct Matrix {
    version: usize,
    size: usize,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Matrix {
    fn new(version: usize) -> Self {
        let size = version * 4 + 17;
        Self { version, size, dark: vec![false; size * size], function: vec![false; size * size] }
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let i = y * self.size + x;
        self.dark[i] = dark;
        self.function[i] = true;
    }

    fn functions(&mut self) {
        let n = self.size;
        // Faixas de tempo.
        for i in 0..n {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        // Localizadores (com a borda clara em volta).
        for (cx, cy) in [(3, 3), (n - 4, 3), (3, n - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    if (0..n as i32).contains(&x) && (0..n as i32).contains(&y) {
                        let d = dx.abs().max(dy.abs());
                        self.set(x as usize, y as usize, d != 2 && d != 4);
                    }
                }
            }
        }
        // Alinhamento (menos onde cairia sobre um localizador).
        let pos = ALIGN[self.version - 1];
        for (i, &cy) in pos.iter().enumerate() {
            for (j, &cx) in pos.iter().enumerate() {
                let last = pos.len() - 1;
                if (i == 0 && j == 0) || (i == 0 && j == last) || (i == last && j == 0) {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        self.set((cx as i32 + dx) as usize, (cy as i32 + dy) as usize, dx.abs().max(dy.abs()) != 1);
                    }
                }
            }
        }
        // Reserva o formato (escrito de verdade depois da máscara) e a versão.
        self.format(0);
        if self.version >= 7 {
            let mut rem = self.version as u32;
            for _ in 0..12 {
                rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
            }
            let bits = (self.version as u32) << 12 | rem;
            for i in 0..18 {
                let bit = bits >> i & 1 == 1;
                let a = n - 11 + i % 3;
                let b = i / 3;
                self.set(a, b, bit);
                self.set(b, a, bit);
            }
        }
    }

    /// Informação de formato: nível M (00) e a máscara, com BCH(15,5).
    fn format(&mut self, mask: usize) {
        let data = mask as u32; // nível M = 00
        let mut rem = data;
        for _ in 0..10 {
            rem = (rem << 1) ^ ((rem >> 9) * 0x537);
        }
        let bits = (data << 10 | rem) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        let n = self.size;
        for i in 0..=5 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(n - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, n - 15 + i, bit(i));
        }
        self.set(8, n - 8, true); // módulo escuro fixo
    }

    /// Coloca os bytes em zigue-zague, de baixo para cima, duas colunas por vez.
    fn place(&mut self, words: &[u8]) {
        let n = self.size;
        let total = words.len() * 8;
        let mut i = 0;
        let mut right = n as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..n {
                for j in 0..2 {
                    let x = (right - j) as usize;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { n - 1 - vert } else { vert };
                    let k = y * n + x;
                    if !self.function[k] && i < total {
                        self.dark[k] = words[i >> 3] >> (7 - (i & 7)) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    fn apply_mask(&mut self, mask: usize) {
        let n = self.size;
        for y in 0..n {
            for x in 0..n {
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let k = y * n + x;
                if flip && !self.function[k] {
                    self.dark[k] = !self.dark[k];
                }
            }
        }
    }

    /// Pontuação de penalidade da norma (menor = mais fácil de ler).
    fn penalty(&self) -> usize {
        let n = self.size;
        let at = |x: usize, y: usize| self.dark[y * n + x];
        let mut p = 0;
        for transpose in [false, true] {
            for a in 0..n {
                let line: Vec<bool> = (0..n).map(|b| if transpose { at(a, b) } else { at(b, a) }).collect();
                let mut run = 1;
                for b in 1..=n {
                    if b < n && line[b] == line[b - 1] {
                        run += 1;
                    } else {
                        if run >= 5 {
                            p += 3 + run - 5;
                        }
                        run = 1;
                    }
                }
                let pat = [true, false, true, true, true, false, true];
                for b in 0..n.saturating_sub(6) {
                    if line[b..b + 7] == pat {
                        let before = b >= 4 && line[b - 4..b].iter().all(|d| !d);
                        let after = b + 11 <= n && line[b + 7..b + 11].iter().all(|d| !d);
                        if before || after {
                            p += 40;
                        }
                    }
                }
            }
        }
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let c = at(x, y);
                if at(x + 1, y) == c && at(x, y + 1) == c && at(x + 1, y + 1) == c {
                    p += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|d| **d).count();
        let total = n * n;
        let k = (dark * 20).abs_diff(total * 10) / total;
        p + k * 10
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reed_solomon_reference() {
        // Exemplo clássico "HELLO WORLD" 1-M: 16 bytes de dados → 10 de correção.
        let data = [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17];
        assert_eq!(rs_remainder(&data, &rs_generator(10)), vec![196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }

    #[test]
    fn format_bits_reference() {
        // Nível M, máscara 0 → 101010000010010 (tabela da norma).
        let mut m = Matrix::new(1);
        m.format(0);
        let read: Vec<bool> = (0..=5).map(|i| m.get(8, i)).collect();
        // Bits 0..5 em (8, 0..5): o padrão invertido do fim de 101010000010010.
        let expect = 0b101010000010010u32;
        let bits: Vec<bool> = (0..=5).map(|i| expect >> i & 1 == 1).collect();
        assert_eq!(read, bits);
    }

    impl Matrix {
        fn get(&self, x: usize, y: usize) -> bool {
            self.dark[y * self.size + x]
        }
    }

    #[test]
    fn sizes_and_fixed_parts() {
        let url = format!("http://192.168.100.200:47070/#{}", "A".repeat(43));
        let q = Qr::encode(url.as_bytes()).unwrap();
        assert_eq!(q.size, 37); // versão 5
        // Centro dos três localizadores é escuro, anel de distância 2 é claro.
        for (cx, cy) in [(3, 3), (q.size - 4, 3), (3, q.size - 4)] {
            assert!(q.get(cx, cy));
            assert!(!q.get(cx + 2, cy));
        }
        // Módulo escuro fixo.
        assert!(q.get(8, q.size - 8));
        assert!(Qr::encode(&[b'x'; 300]).is_none());
        assert_eq!(Qr::encode(&[b'x'; 213]).unwrap().size, 57);
    }
}
