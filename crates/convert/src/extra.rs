//! Imagens que o Windows não abre sozinho: WebP, PSD/PSB (a imagem já juntada que o Photoshop
//! guarda no arquivo), TGA, PNM (PBM/PGM/PPM/PAM), QOI e cursores.
//!
//! Escrito a partir das descrições públicas de cada formato; o WebP é lido pela biblioteca
//! `image-webp`. Todo tamanho que vem do arquivo é conferido antes de reservar memória: um
//! arquivo estragado dá erro, nunca derruba o programa.

use std::io::{BufReader, Cursor, Read};
use std::path::Path;

use crate::image::Pixels;
use crate::{Error, Result};

/// Maior imagem aceita (pixels): 400 milhões já são 1,6 GB.
pub(crate) const MAX_PIXELS: u64 = 400_000_000;

fn bad(detail: impl std::fmt::Display) -> Error {
    Error::new("Este arquivo está estragado ou incompleto.", detail)
}

fn odd(detail: impl std::fmt::Display) -> Error {
    Error::new("Este tipo de imagem ainda não abre no Vitral.", detail)
}

/// Confere o tamanho e reserva os pixels.
fn canvas(w: u32, h: u32) -> Result<Vec<u8>> {
    let n = w as u64 * h as u64;
    if w == 0 || h == 0 || n > MAX_PIXELS {
        return Err(bad(format!("tamanho {w}×{h}")));
    }
    let mut v = Vec::new();
    v.try_reserve_exact(n as usize * 4).map_err(|e| Error::new("Não há memória livre para abrir esta imagem.", e))?;
    v.resize(n as usize * 4, 0);
    Ok(v)
}

/// Abre pelo conteúdo (o nome pode estar trocado: WebP salvo como .jpg é comum).
pub(crate) fn sniff(head: &[u8], ext: &str) -> Option<&'static str> {
    if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        return Some("webp");
    }
    if head.starts_with(b"8BPS") {
        return Some("psd");
    }
    if head.starts_with(b"qoif") {
        return Some("qoi");
    }
    if head.len() > 2 && head[0] == b'P' && (b'1'..=b'7').contains(&head[1]) && head[2].is_ascii_whitespace() {
        return Some("pnm");
    }
    if head.starts_with(&[0, 0, 2, 0]) && ext == "cur" {
        return Some("cur");
    }
    // O TGA não tem assinatura no começo: só pelo nome.
    matches!(ext, "tga" | "vda").then_some("tga")
}

pub(crate) fn load(path: &Path, kind: &str) -> Result<Pixels> {
    let open = || std::fs::File::open(path).map_err(|e| Error::new("Não deu para abrir este arquivo.", e));
    match kind {
        "webp" => webp(BufReader::new(open()?)),
        "psd" => psd(BufReader::with_capacity(256 * 1024, open()?)),
        _ => {
            let f = open()?;
            if f.metadata().is_ok_and(|m| m.len() > MAX_PIXELS * 8) {
                return Err(bad("arquivo grande demais"));
            }
            let mut b = Vec::new();
            BufReader::new(f).read_to_end(&mut b).map_err(|e| Error::new("Não deu para abrir este arquivo.", e))?;
            match kind {
                "qoi" => qoi(&b),
                "pnm" => pnm(&b),
                "cur" => cursor(b),
                _ => tga(&b),
            }
        }
    }
}

// ---------- WebP ----------

pub(crate) type WebpFile = image_webp::WebPDecoder<BufReader<std::fs::File>>;

pub(crate) fn webp_open(path: &Path) -> Result<WebpFile> {
    let f = std::fs::File::open(path).map_err(|e| Error::new("Não deu para abrir este arquivo.", e))?;
    image_webp::WebPDecoder::new(BufReader::new(f)).map_err(bad)
}

/// RGB ou RGBA do leitor de WebP → BGRA.
pub(crate) fn rgb_to_bgra(src: &[u8], alpha: bool, out: &mut [u8]) {
    let n = if alpha { 4 } else { 3 };
    for (s, d) in src.chunks_exact(n).zip(out.chunks_exact_mut(4)) {
        d.copy_from_slice(&[s[2], s[1], s[0], if alpha { s[3] } else { 255 }]);
    }
}

fn webp<R: std::io::BufRead + std::io::Seek>(r: R) -> Result<Pixels> {
    let mut d = image_webp::WebPDecoder::new(r).map_err(bad)?;
    let (w, h) = d.dimensions();
    let mut bgra = canvas(w, h)?;
    let alpha = d.has_alpha();
    let mut raw = vec![0u8; d.output_buffer_size().ok_or_else(|| bad("tamanho"))?];
    if d.is_animated() { d.read_frame(&mut raw).map(|_| ()) } else { d.read_image(&mut raw) }.map_err(bad)?;
    rgb_to_bgra(&raw, alpha, &mut bgra);
    Ok(Pixels { w, h, bgra })
}

// ---------- PSD ----------

struct Big<R>(R);

impl<R: Read> Big<R> {
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut b = [0u8; N];
        self.0.read_exact(&mut b).map_err(bad)?;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.bytes()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.bytes()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.bytes()?))
    }
    fn skip(&mut self, n: u64) -> Result<()> {
        let got = std::io::copy(&mut (&mut self.0).take(n), &mut std::io::sink()).map_err(bad)?;
        if got < n { Err(bad("acabou antes da hora")) } else { Ok(()) }
    }
    fn take(&mut self, n: usize) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        (&mut self.0).take(n as u64).read_to_end(&mut v).map_err(bad)?;
        if v.len() < n { Err(bad("acabou antes da hora")) } else { Ok(v) }
    }
}

/// PackBits: byte de controle seguido de repetição ou de cópia.
fn unpack_bits(src: &[u8], out: &mut [u8]) {
    let (mut i, mut o) = (0, 0);
    while i < src.len() && o < out.len() {
        let n = src[i] as i8 as i32;
        i += 1;
        if n >= 0 {
            let n = (n as usize + 1).min(src.len() - i).min(out.len() - o);
            out[o..o + n].copy_from_slice(&src[i..i + n]);
            i += n;
            o += n;
        } else if n != -128 {
            let Some(v) = src.get(i) else { break };
            let n = ((1 - n) as usize).min(out.len() - o);
            out[o..o + n].fill(*v);
            i += 1;
            o += n;
        }
    }
}

/// Lab do Photoshop (0..255 por canal) → sRGB.
fn lab(l: u8, a: u8, b: u8) -> [u8; 3] {
    let l = l as f32 / 255.0 * 100.0;
    let (a, b) = (a as f32 - 128.0, b as f32 - 128.0);
    let fy = (l + 16.0) / 116.0;
    let f = |t: f32| if t > 6.0 / 29.0 { t * t * t } else { 3.0 * (6.0f32 / 29.0).powi(2) * (t - 4.0 / 29.0) };
    // Branco D50, levado para sRGB (D65) por Bradford.
    let (x, y, z) = (0.9642 * f(fy + a / 500.0), f(fy), 0.8249 * f(fy - b / 200.0));
    let r = 3.1339 * x - 1.6169 * y - 0.4906 * z;
    let g = -0.9788 * x + 1.9161 * y + 0.0335 * z;
    let bl = 0.0719 * x - 0.2290 * y + 1.4052 * z;
    [r, g, bl].map(|v| {
        let v = v.clamp(0.0, 1.0);
        ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8
    })
}

fn psd<R: Read>(r: R) -> Result<Pixels> {
    let mut r = Big(r);
    if &r.bytes::<4>()? != b"8BPS" {
        return Err(bad("assinatura"));
    }
    let big = match r.u16()? {
        1 => false,
        2 => true,
        v => return Err(odd(format!("versão {v}"))),
    };
    r.skip(6)?;
    let channels = r.u16()? as usize;
    let (h, w) = (r.u32()?, r.u32()?);
    let depth = r.u16()? as usize;
    let mode = r.u16()?;
    if channels == 0 || channels > 56 || !matches!(depth, 1 | 8 | 16 | 32) {
        return Err(odd(format!("{channels} canais, {depth} bits")));
    }
    let n = r.u32()? as usize;
    let palette = if mode == 2 && n >= 768 { r.take(n)? } else { r.skip(n as u64)?; Vec::new() };
    let n = r.u32()?;
    r.skip(n as u64)?;
    // As camadas: só interessa se a imagem juntada tem transparência (contagem negativa).
    let n = if big { r.u64()? } else { r.u32()? as u64 };
    let mut merged_alpha = false;
    let mut left = n;
    if n >= if big { 10 } else { 6 } {
        let info = if big { r.u64()? } else { r.u32()? as u64 };
        left -= if big { 8 } else { 4 };
        if info >= 2 {
            merged_alpha = (r.u16()? as i16) < 0;
            left -= 2;
        }
    }
    r.skip(left)?;
    let mut bgra = canvas(w, h)?;
    let packed = match r.u16()? {
        0 => false,
        1 => true,
        c => return Err(odd(format!("compressão {c}"))),
    };
    // Quantos canais formam a cor.
    let colors = match mode {
        0 | 1 | 2 | 8 => 1,
        3 | 9 => 3,
        4 => 4,
        _ => return Err(odd(format!("modo {mode}"))),
    };
    if channels < colors {
        return Err(bad("faltam canais"));
    }
    let used = if channels > colors && merged_alpha { colors + 1 } else { colors };
    let (wu, hu) = (w as usize, h as usize);
    let row = if depth == 1 { wu.div_ceil(8) } else { wu * depth / 8 };
    let sizes: Vec<u32> = if packed {
        let b = r.take(channels * hu * if big { 4 } else { 2 })?;
        if big { b.chunks_exact(4).map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]])).collect() } else { b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as u32).collect() }
    } else {
        Vec::new()
    };
    // CMYK usa os quatro lugares do pixel; a transparência dele fica à parte.
    let mut extra = if colors == 4 && used == 5 { vec![255u8; wu * hu] } else { Vec::new() };
    for p in bgra.chunks_exact_mut(4) {
        p[3] = 255;
    }
    let mut line = vec![0u8; row];
    for c in 0..used {
        for y in 0..hu {
            if packed {
                let n = sizes[c * hu + y] as usize;
                if n > row * 2 + 256 {
                    return Err(bad("linha grande demais"));
                }
                let b = r.take(n)?;
                line.fill(0);
                unpack_bits(&b, &mut line);
            } else {
                r.0.read_exact(&mut line).map_err(bad)?;
            }
            let at = |x: usize| -> u8 {
                match depth {
                    1 => if line[x / 8] >> (7 - x % 8) & 1 == 1 { 0 } else { 255 },
                    8 => line[x],
                    16 => line[x * 2],
                    _ => {
                        let v = f32::from_be_bytes([line[x * 4], line[x * 4 + 1], line[x * 4 + 2], line[x * 4 + 3]]).clamp(0.0, 1.0);
                        // 32 bits é luz linear.
                        ((if c < colors && v > 0.0031308 { 1.055 * v.powf(1.0 / 2.4) - 0.055 } else if c < colors { v * 12.92 } else { v }) * 255.0 + 0.5) as u8
                    }
                }
            };
            if c == 4 {
                (0..wu).for_each(|x| extra[y * wu + x] = at(x));
                continue;
            }
            // Vermelho no lugar 2, verde no 1, azul no 0; o quarto canal no lugar da transparência.
            let slot = if colors == 1 { if c == 0 { 0 } else { 3 } } else { [2, 1, 0, 3][c] };
            let out = &mut bgra[y * wu * 4..(y + 1) * wu * 4];
            for (x, p) in out.chunks_exact_mut(4).enumerate() {
                p[slot] = at(x);
            }
        }
    }
    for (i, p) in bgra.chunks_exact_mut(4).enumerate() {
        match mode {
            2 if palette.len() >= 768 => {
                let k = p[0] as usize;
                (p[2], p[1], p[0]) = (palette[k], palette[256 + k], palette[512 + k]);
            }
            0 | 1 | 2 | 8 => (p[1], p[2]) = (p[0], p[0]),
            4 => {
                // O Photoshop guarda CMYK invertido (255 = sem tinta).
                let k = p[3] as u32;
                for v in &mut p[..3] {
                    *v = (*v as u32 * k / 255) as u8;
                }
                p[3] = extra.get(i).copied().unwrap_or(255);
            }
            9 => {
                let [r, g, b] = lab(p[2], p[1], p[0]);
                (p[2], p[1], p[0]) = (r, g, b);
            }
            _ => {}
        }
    }
    Ok(Pixels { w, h, bgra })
}

// ---------- TGA ----------

fn tga(b: &[u8]) -> Result<Pixels> {
    if b.len() < 18 {
        return Err(bad("cabeçalho"));
    }
    let le = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let (id, has_map, kind) = (b[0] as usize, b[1], b[2]);
    let (map_first, map_len, map_bits) = (le(3), le(5), b[7] as usize);
    let (w, h, bits, flags) = (le(12), le(14), b[16] as usize, b[17]);
    let rle = kind & 8 != 0;
    let base = kind & 7;
    if !matches!(base, 1..=3) || !matches!(bits, 8 | 15 | 16 | 24 | 32) || (base == 1 && (has_map != 1 || bits != 8)) {
        return Err(odd(format!("tipo {kind}, {bits} bits")));
    }
    let alpha_bits = flags & 15;
    let color = |p: &[u8], bits: usize, alpha: bool| -> [u8; 4] {
        match bits {
            8 => [p[0], p[0], p[0], 255],
            15 | 16 => {
                let v = u16::from_le_bytes([p[0], p[1]]);
                let k = |s: u32| ((v >> s & 31) as u32 * 255 / 31) as u8;
                [k(0), k(5), k(10), if alpha && bits == 16 && v & 0x8000 == 0 { 0 } else { 255 }]
            }
            24 => [p[0], p[1], p[2], 255],
            _ => [p[0], p[1], p[2], if alpha { p[3] } else { 255 }],
        }
    };
    let mut at = 18 + id;
    let mut map = Vec::new();
    if has_map == 1 {
        if !matches!(map_bits, 15 | 16 | 24 | 32) {
            return Err(odd(format!("paleta de {map_bits} bits")));
        }
        let n = map_bits.div_ceil(8);
        let raw = b.get(at..at + n * map_len).ok_or_else(|| bad("paleta"))?;
        map = raw.chunks_exact(n).map(|p| color(p, map_bits, true)).collect();
        at += n * map_len;
    }
    let mut bgra = canvas(w as u32, h as u32)?;
    let n = bits.div_ceil(8);
    let data = b.get(at..).unwrap_or_default();
    let pixel = |p: &[u8]| -> [u8; 4] {
        if base == 1 { map.get((p[0] as usize).wrapping_sub(map_first)).copied().unwrap_or([0, 0, 0, 255]) } else { color(p, bits, alpha_bits > 0) }
    };
    let total = w * h;
    let (mut i, mut o) = (0, 0);
    // De baixo para cima e da direita para a esquerda também existem.
    let mut put = |o: usize, c: [u8; 4]| {
        let (x, y) = (o % w, o / w);
        let x = if flags & 0x10 != 0 { w - 1 - x } else { x };
        let y = if flags & 0x20 != 0 { y } else { h - 1 - y };
        let d = (y * w + x) * 4;
        bgra[d..d + 4].copy_from_slice(&c);
    };
    while o < total {
        if !rle {
            let Some(p) = data.get(i..i + n) else { break };
            put(o, pixel(p));
            (i, o) = (i + n, o + 1);
            continue;
        }
        let Some(&c) = data.get(i) else { break };
        i += 1;
        let run = (c & 127) as usize + 1;
        if c & 128 != 0 {
            let Some(p) = data.get(i..i + n) else { break };
            let c = pixel(p);
            for _ in 0..run.min(total - o) {
                put(o, c);
                o += 1;
            }
            i += n;
        } else {
            for _ in 0..run.min(total - o) {
                let Some(p) = data.get(i..i + n) else { return Err(bad("acabou antes da hora")) };
                put(o, pixel(p));
                (i, o) = (i + n, o + 1);
            }
        }
    }
    if o == 0 {
        return Err(bad("sem pixels"));
    }
    Ok(Pixels { w: w as u32, h: h as u32, bgra })
}

// ---------- PNM ----------

fn pnm(b: &[u8]) -> Result<Pixels> {
    let kind = b[1];
    let mut i = 2;
    // Próxima palavra do cabeçalho (pula comentários).
    let word = |i: &mut usize| -> Option<String> {
        loop {
            while b.get(*i)?.is_ascii_whitespace() {
                *i += 1;
            }
            if b[*i] != b'#' {
                break;
            }
            while *b.get(*i)? != b'\n' {
                *i += 1;
            }
        }
        let s = *i;
        while b.get(*i).is_some_and(|c| !c.is_ascii_whitespace()) {
            *i += 1;
        }
        Some(String::from_utf8_lossy(&b[s..*i]).into_owned())
    };
    let (mut w, mut h, mut max, mut n) = (0u32, 0u32, 1u32, if matches!(kind, b'3' | b'6') { 3usize } else { 1 });
    if kind == b'7' {
        loop {
            let k = word(&mut i).ok_or_else(|| bad("cabeçalho"))?;
            if k == "ENDHDR" {
                break;
            }
            let v = word(&mut i).ok_or_else(|| bad("cabeçalho"))?;
            let num = v.parse::<u32>().unwrap_or(0);
            match k.as_str() {
                "WIDTH" => w = num,
                "HEIGHT" => h = num,
                "DEPTH" => n = num as usize,
                "MAXVAL" => max = num,
                _ => {}
            }
        }
    } else {
        let mut num = || word(&mut i).and_then(|s| s.parse::<u32>().ok()).ok_or_else(|| bad("cabeçalho"));
        w = num()?;
        h = num()?;
        if !matches!(kind, b'1' | b'4') {
            max = num()?;
        }
    }
    if max == 0 || max > 65535 || !(1..=4).contains(&n) {
        return Err(odd(format!("máximo {max}, {n} canais")));
    }
    let mut bgra = canvas(w, h)?;
    let (wu, text) = (w as usize, matches!(kind, b'1'..=b'3'));
    if !text {
        i += 1;
    }
    let scale = |v: u32| (v.min(max) * 255 / max) as u8;
    let row = wu.div_ceil(8);
    let wide = if max > 255 { 2 } else { 1 };
    let mut read = |x: usize, y: usize, c: usize| -> Option<u8> {
        match kind {
            // Preto e branco: 1 é preto; os dígitos podem vir grudados.
            b'1' => loop {
                let d = *b.get(i)?;
                i += 1;
                match d {
                    b'0' => return Some(255),
                    b'1' => return Some(0),
                    _ => {}
                }
            },
            b'4' => Some(if b.get(i + y * row + x / 8)? >> (7 - x % 8) & 1 == 1 { 0 } else { 255 }),
            b'2' | b'3' => word(&mut i)?.parse().ok().map(scale),
            _ => {
                let at = i + ((y * wu + x) * n + c) * wide;
                Some(scale(if wide == 2 { u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as u32 } else { *b.get(at)? as u32 }))
            }
        }
    };
    'all: for (k, p) in bgra.chunks_exact_mut(4).enumerate() {
        let (x, y) = (k % wu, k / wu);
        let mut v = [0u8; 4];
        for (c, v) in v.iter_mut().enumerate().take(n) {
            match read(x, y, c) {
                Some(d) => *v = d,
                None if k == 0 => return Err(bad("sem pixels")),
                // Cortado no fim: mostra o que veio.
                None => break 'all,
            }
        }
        p.copy_from_slice(&match n {
            1 => [v[0], v[0], v[0], 255],
            2 => [v[0], v[0], v[0], v[1]],
            3 => [v[2], v[1], v[0], 255],
            _ => [v[2], v[1], v[0], v[3]],
        });
    }
    Ok(Pixels { w, h, bgra })
}

// ---------- QOI ----------

fn qoi(b: &[u8]) -> Result<Pixels> {
    if b.len() < 14 {
        return Err(bad("cabeçalho"));
    }
    let be = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let (w, h) = (be(4), be(8));
    let mut bgra = canvas(w, h)?;
    let mut seen = [[0u8; 4]; 64];
    let mut p = [0u8, 0, 0, 255];
    let (mut i, mut run) = (14usize, 0u32);
    for (k, out) in bgra.chunks_exact_mut(4).enumerate() {
        if run > 0 {
            run -= 1;
        } else {
            let Some(&t) = b.get(i) else { if k == 0 { return Err(bad("sem pixels")) } else { break } };
            i += 1;
            let get = |n: usize| b.get(i + n).copied().unwrap_or(0);
            match t {
                0xFE => {
                    p = [get(0), get(1), get(2), p[3]];
                    i += 3;
                }
                0xFF => {
                    p = [get(0), get(1), get(2), get(3)];
                    i += 4;
                }
                _ => match t >> 6 {
                    0 => p = seen[t as usize & 63],
                    1 => {
                        for (c, s) in [(0, 4), (1, 2), (2, 0)] {
                            p[c] = p[c].wrapping_add(t >> s & 3).wrapping_sub(2);
                        }
                    }
                    2 => {
                        let (dg, d) = ((t & 63).wrapping_sub(32), get(0));
                        i += 1;
                        p[0] = p[0].wrapping_add(dg).wrapping_add(d >> 4).wrapping_sub(8);
                        p[1] = p[1].wrapping_add(dg);
                        p[2] = p[2].wrapping_add(dg).wrapping_add(d & 15).wrapping_sub(8);
                    }
                    _ => run = (t & 63) as u32,
                },
            }
            seen[(p[0] as usize * 3 + p[1] as usize * 5 + p[2] as usize * 7 + p[3] as usize * 11) % 64] = p;
        }
        out.copy_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    Ok(Pixels { w, h, bgra })
}

// ---------- cursor ----------

/// Um cursor é um ícone com outra marca (e o ponto do clique no lugar das cores).
fn cursor(mut b: Vec<u8>) -> Result<Pixels> {
    b[2] = 1;
    let n = b.get(4..6).map_or(0, |v| u16::from_le_bytes([v[0], v[1]]) as usize);
    for i in 0..n {
        if let Some(e) = b.get_mut(6 + i * 16 + 4..6 + i * 16 + 8) {
            e.copy_from_slice(&[1, 0, 32, 0]);
        }
    }
    crate::image::decode(&crate::image::factory()?, &b)
}

/// Só para os testes e para quem já tem os bytes.
#[allow(dead_code)]
pub(crate) fn from_bytes(b: &[u8], ext: &str) -> Result<Pixels> {
    match sniff(b, ext) {
        Some("webp") => webp(Cursor::new(b)),
        Some("psd") => psd(Cursor::new(b)),
        Some("qoi") => qoi(b),
        Some("pnm") => pnm(b),
        Some("tga") => tga(b),
        k => Err(odd(format!("{k:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(p: &Pixels, x: usize, y: usize) -> [u8; 4] {
        let i = (y * p.w as usize + x) * 4;
        p.bgra[i..i + 4].try_into().unwrap()
    }

    fn psd_file(mode: u16, channels: u16, depth: u16, rle: bool, planes: &[&[u8]], w: u32, h: u32) -> Vec<u8> {
        let mut f = b"8BPS".to_vec();
        f.extend(1u16.to_be_bytes());
        f.extend([0; 6]);
        f.extend(channels.to_be_bytes());
        f.extend(h.to_be_bytes());
        f.extend(w.to_be_bytes());
        f.extend(depth.to_be_bytes());
        f.extend(mode.to_be_bytes());
        f.extend(0u32.to_be_bytes());
        f.extend(0u32.to_be_bytes());
        // Uma seção de camadas com contagem negativa: a imagem juntada tem transparência.
        f.extend(8u32.to_be_bytes());
        f.extend(2u32.to_be_bytes());
        f.extend((-1i16).to_be_bytes());
        f.extend([0, 0]);
        f.extend((rle as u16).to_be_bytes());
        let row = w as usize * depth as usize / 8;
        if rle {
            let mut data = Vec::new();
            for p in planes {
                for l in p.chunks(row) {
                    f.extend(((l.len() + 1) as u16).to_be_bytes());
                    data.push((l.len() - 1) as u8);
                    data.extend(l);
                }
            }
            f.extend(data);
        } else {
            planes.iter().for_each(|p| f.extend(*p));
        }
        f
    }

    #[test]
    fn photoshop_files() {
        for rle in [false, true] {
            let f = psd_file(3, 4, 8, rle, &[&[10, 20, 30, 40], &[50, 60, 70, 80], &[90, 100, 110, 120], &[255, 128, 0, 255]], 2, 2);
            let p = from_bytes(&f, "psd").unwrap();
            assert_eq!((p.w, p.h), (2, 2));
            assert_eq!(px(&p, 1, 0), [100, 60, 20, 128], "compactado: {rle}");
            assert_eq!(px(&p, 0, 1), [110, 70, 30, 0]);
        }
        // 16 bits: vale o byte alto. Cinza: os três iguais.
        let p = from_bytes(&psd_file(1, 1, 16, false, &[&[200, 7, 5, 0]], 2, 1), "psd").unwrap();
        assert_eq!((px(&p, 0, 0), px(&p, 1, 0)), ([200, 200, 200, 255], [5, 5, 5, 255]));
        // CMYK sem tinta é branco; só preto é preto.
        let p = from_bytes(&psd_file(4, 4, 8, false, &[&[255, 255], &[255, 255], &[255, 255], &[255, 0]], 2, 1), "psd").unwrap();
        assert_eq!((px(&p, 0, 0), px(&p, 1, 0)), ([255; 4], [0, 0, 0, 255]));
        // Lab: branco e um cinza neutro.
        let p = from_bytes(&psd_file(9, 3, 8, false, &[&[255, 128], &[128, 128], &[128, 128]], 2, 1), "psd").unwrap();
        assert!(px(&p, 0, 0)[..3].iter().all(|v| *v > 250), "{:?}", px(&p, 0, 0));
        let g = px(&p, 1, 0);
        assert!(g[0].abs_diff(g[2]) < 5 && (100..140).contains(&g[1]), "{g:?}");
    }

    #[test]
    fn broken_files_only_give_an_error() {
        let good = psd_file(3, 3, 8, true, &[&[1; 64], &[2; 64], &[3; 64]], 8, 8);
        for n in 0..good.len() {
            let _ = from_bytes(&good[..n], "psd");
        }
        // Tamanho absurdo no cabeçalho não reserva memória.
        let mut huge = good.clone();
        huge[14..22].fill(0xFF);
        assert!(from_bytes(&huge, "psd").is_err());
        assert!(from_bytes(b"qoif\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\x04\x00", "qoi").is_err());
        assert!(from_bytes(b"P6 99999999 99999999 255 ", "ppm").is_err());
        assert!(from_bytes(b"RIFF\x10\0\0\0WEBPVP8 \0\0\0\0", "webp").is_err());
        // Lixo com nome de TGA.
        let mut seed = 7u32;
        for _ in 0..3000 {
            let b: Vec<u8> = (0..90)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed >> 24) as u8 & 0x3F
                })
                .collect();
            let _ = from_bytes(&b, "tga");
            let mut q = b"qoif\0\0\0\x05\0\0\0\x05\x04\0".to_vec();
            q.extend(b.iter().map(|v| v * 4));
            let _ = from_bytes(&q, "qoi");
            let mut p = b"P7 WIDTH 3 HEIGHT 3 DEPTH 4 MAXVAL 255 ENDHDR\n".to_vec();
            p.extend(&b[..(b[0] as usize).min(80)]);
            let _ = from_bytes(&p, "pam");
        }
    }

    #[test]
    fn targa_plain_and_packed() {
        let head = |kind: u8, bits: u8, flags: u8| vec![0u8, 0, kind, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 2, 0, bits, flags];
        // De baixo para cima, 24 bits.
        let mut f = head(2, 24, 0);
        f.extend([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
        let p = from_bytes(&f, "tga").unwrap();
        assert_eq!((px(&p, 0, 1), px(&p, 1, 0)), ([1, 2, 3, 255], [10, 11, 12, 255]));
        // Compactado, de cima para baixo, com transparência: três iguais e um diferente.
        let mut f = head(10, 32, 0x28);
        f.extend([0x82, 9, 8, 7, 128, 0x00, 1, 2, 3, 4]);
        let p = from_bytes(&f, "tga").unwrap();
        assert_eq!((px(&p, 0, 0), px(&p, 0, 1), px(&p, 1, 1)), ([9, 8, 7, 128], [9, 8, 7, 128], [1, 2, 3, 4]));
    }

    #[test]
    fn portable_maps() {
        let p = from_bytes(b"P3\n# foto\n2 1\n255\n255 0 0  0 0 255\n", "ppm").unwrap();
        assert_eq!((px(&p, 0, 0), px(&p, 1, 0)), ([0, 0, 255, 255], [255, 0, 0, 255]));
        let p = from_bytes(b"P5 2 1 255\n\x10\xF0", "pgm").unwrap();
        assert_eq!((px(&p, 0, 0), px(&p, 1, 0)), ([16, 16, 16, 255], [240, 240, 240, 255]));
        let p = from_bytes(b"P4 9 1\n\x80\x80", "pbm").unwrap();
        assert_eq!((px(&p, 0, 0)[0], px(&p, 1, 0)[0], px(&p, 8, 0)[0]), (0, 255, 0));
        let p = from_bytes(b"P1 3 1 101", "pbm").unwrap();
        assert_eq!((px(&p, 0, 0)[0], px(&p, 1, 0)[0]), (0, 255));
    }

    #[test]
    fn quite_ok_images() {
        let mut f = b"qoif\0\0\0\x04\0\0\0\x01\x04\0".to_vec();
        // Uma cor inteira, mais uma igual, diferença pequena e diferença de luz.
        f.extend([0xFE, 100, 100, 100, 0xC0, 0b01_11_10_01, 0b10_100101, 0x88]);
        let p = from_bytes(&f, "qoi").unwrap();
        assert_eq!(px(&p, 0, 0), [100, 100, 100, 255]);
        assert_eq!(px(&p, 1, 0), [100, 100, 100, 255]);
        assert_eq!(px(&p, 2, 0), [99, 100, 101, 255]);
        assert_eq!(px(&p, 3, 0), [104, 105, 106, 255]);
    }

    #[test]
    fn webp_by_content() {
        // 1×1 sem perda, o menor WebP que existe.
        let f = [0x52, 0x49, 0x46, 0x46, 0x1a, 0, 0, 0, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x4c, 0x0d, 0, 0, 0, 0x2f, 0, 0, 0, 0x10, 0x07, 0x10, 0x11, 0x11, 0x88, 0x88, 0xfe, 0x07, 0];
        assert_eq!(sniff(&f, "jpg"), Some("webp"));
        let p = from_bytes(&f, "jpg").unwrap();
        assert_eq!((p.w, p.h), (1, 1));
    }
}
