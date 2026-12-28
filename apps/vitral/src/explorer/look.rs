//! A prévia ao lado da lista: a imagem (ou o começo do texto, ou o que há dentro) e os dados do
//! item escolhido, sem abrir nada. Desligada, não pede nem guarda nada.

use super::view::{Cmd, Font, Ink, date_text, has_thumb};
use super::work::Peek;
use super::*;
use crate::draw::rect;
use vitral_core::i18n::tr;

#[derive(Default)]
pub(super) struct Look {
    /// O item mostrado (e a data, para refazer se ele mudar).
    key: Option<(PathBuf, u64)>,
    got: Option<Peek>,
}

impl Look {
    pub(super) fn arrived(&mut self, path: &Path, peek: Peek) {
        if self.key.as_ref().is_some_and(|k| k.0 == path) {
            self.got = Some(peek);
        }
    }
}

impl Explorer {
    pub(super) fn frame_look(&mut self, out: &mut Vec<Cmd>) {
        let w = self.look_w();
        if w <= 0.0 {
            return;
        }
        let s = self.s();
        let (ww, hh) = self.win.size_px();
        let a = D2D_RECT_F { left: ww - w, top: (TABS_H + TOOLS_H) * s, right: ww, bottom: hh - STATUS_H * s };
        out.push(Cmd::Fill(rect(a.left, a.top, s.max(1.0), hh - a.top), 0.0, Ink::Text(0.07)));
        out.push(Cmd::Clip(a));
        let one = if self.sel.len() == 1 { self.sel.iter().next().copied().filter(|i| (*i as usize) < self.entries.len()) } else { None };
        let place = rect(a.left + 14.0 * s, a.top + 8.0 * s, w - 28.0 * s, a.bottom - a.top - 16.0 * s);
        match one {
            Some(i) => self.look_item(out, i, place),
            None => {
                self.set_look(None);
                self.look_summary(out, place);
            }
        }
        out.push(Cmd::Unclip);
    }

    /// Mudou o item: pede o novo e joga fora a imagem do anterior.
    fn set_look(&mut self, key: Option<(PathBuf, u64, bool)>) {
        let now = key.as_ref().map(|k| (k.0.clone(), k.1));
        if self.look.key == now {
            return;
        }
        self.look = Look { key: now, got: None };
        self.pics.retain(|k, _| !matches!(k, PicKey::Look(..)));
        if let Some((path, _, dir)) = key.filter(|_| !matches!(self.place(), Place::Zip(..))) {
            work::peek(path, dir);
        }
    }

    fn look_item(&mut self, out: &mut Vec<Cmd>, i: u32, a: D2D_RECT_F) {
        let s = self.s();
        let w = a.right - a.left;
        let e = self.entries[i as usize].clone();
        let path = e.full(self.dir());
        // Arquivo que está só na nuvem: ler baixaria tudo.
        if e.in_cloud() {
            self.look = Look { key: Some((path.clone(), e.time)), got: Some(Peek::default()) };
        } else {
            self.set_look(Some((path.clone(), e.time, e.dir)));
        }
        let got = self.look.got.clone().unwrap_or_default();
        let archive = !e.dir && model::is_archive(&e.name);

        // A imagem, ou o começo do texto numa folha.
        let text = got.text.as_deref();
        let bh = if text.is_some() { ((a.bottom - a.top) * 0.46).clamp(150.0 * s, 330.0 * s) } else { (w * 0.74).min((a.bottom - a.top) * 0.42) };
        let frame = rect(a.left, a.top, w, bh);
        out.push(Cmd::Fill(frame, 12.0 * s, Ink::Text(0.05)));
        if let Some(t) = text {
            let page = rect(frame.left + 11.0 * s, frame.top + 9.0 * s, w - 22.0 * s, bh - 18.0 * s);
            out.push(Cmd::Clip(page));
            self.put(out, t, Font::Mono, page, Ink::Text(0.78));
            out.push(Cmd::Unclip);
        } else {
            let thumb = has_thumb(e.ext()) && !e.in_cloud() && !matches!(self.place(), Place::Zip(..));
            let side = if thumb { w - 16.0 * s } else { 88.0 * s };
            let side_h = side.min(bh - 16.0 * s);
            let key = PicKey::Look(path.clone(), e.time);
            let tick = self.tick;
            let pic = self.pics.get_mut(&key).map(|p| {
                p.used = tick;
                p.bmp.clone()
            });
            if pic.is_none() {
                let job = self.pic_job(i, key, side.min(520.0) as u32, thumb);
                self.jobs.insert(0, job);
            }
            // Enquanto a grande não chega, a pequena da lista já aparece.
            let mut none = Vec::new();
            let pic = pic.flatten().or_else(|| self.picture(i, 1, false, &mut none));
            let c = ((frame.left + frame.right) / 2.0, (frame.top + frame.bottom) / 2.0);
            self.put_picture(out, i, pic, rect(c.0 - side / 2.0, c.1 - side_h / 2.0, side, side_h), false);
        }

        let mut y = frame.bottom + 12.0 * s;
        let h = self.tall(&e.name, w).min(60.0 * s);
        self.put(out, &e.name, Font::Wrap, rect(a.left, y, w, h), Ink::Text(0.96));
        y += h + 8.0 * s;

        let mut rows: Vec<(&str, String)> = vec![("Tipo", self.kind_text(&e))];
        if let Some(free) = e.free {
            rows = vec![("Livre", crate::filetools::human(free)), ("Tamanho", crate::filetools::human(e.size))];
        } else if !e.dir {
            rows.push(("Tamanho", crate::filetools::human(e.size)));
        }
        if let Some((pw, ph)) = got.size {
            rows.push(("Dimensões", format!("{pw} × {ph}")));
        }
        if let Some(t) = got.total {
            rows.push(("Extraído", crate::filetools::human(t)));
        }
        if let Some(n) = got.count {
            rows.push((if archive { "Arquivos" } else { "Itens" }, n.to_string()));
        }
        if e.time > 0 {
            rows.push(("Modificado", date_text(e.time)));
        }
        for (label, value) in rows {
            self.put(out, &tr(label), Font::Small, rect(a.left, y, 86.0 * s, 20.0 * s), Ink::Text(0.45));
            self.put(out, &value, Font::Small, rect(a.left + 88.0 * s, y, w - 88.0 * s, 20.0 * s), Ink::Text(0.82));
            y += 22.0 * s;
        }

        let button = if archive { 44.0 * s } else { 0.0 };
        if !got.items.is_empty() {
            y += 10.0 * s;
            out.push(Cmd::Fill(rect(a.left, y - 5.0 * s, w, 1.0), 0.0, Ink::Text(0.08)));
            for (name, dir) in &got.items {
                if y + 22.0 * s > a.bottom - button {
                    break;
                }
                out.push(Cmd::Glyph(if *dir { "\u{E8B7}" } else { "\u{E7C3}" }, true, rect(a.left, y, 18.0 * s, 22.0 * s), Ink::Text(0.5)));
                self.put(out, name, Font::Small, rect(a.left + 24.0 * s, y, w - 24.0 * s, 22.0 * s), Ink::Text(0.72));
                y += 23.0 * s;
            }
        }
        if archive && !matches!(self.place(), Place::Zip(..)) {
            self.pill(out, Hit::Extract, "Extrair aqui", rect(a.left, a.bottom - 32.0 * s, w, 32.0 * s));
        }
    }

    /// Nada ou vários escolhidos: a pasta, ou quantos são e quanto ocupam.
    fn look_summary(&mut self, out: &mut Vec<Cmd>, a: D2D_RECT_F) {
        let s = self.s();
        let w = a.right - a.left;
        let many = self.sel.len() > 1;
        let y = a.top + (a.bottom - a.top) * 0.30;
        let cx = (a.left + a.right) / 2.0;
        out.push(Cmd::Fill(rect(cx - 30.0 * s, y, 60.0 * s, 60.0 * s), 30.0 * s, Ink::Text(0.06)));
        out.push(Cmd::Glyph(if many { "\u{E8B3}" } else { "\u{E8B7}" }, false, rect(cx - 30.0 * s, y, 60.0 * s, 60.0 * s), Ink::Text(0.6)));
        let (title, sub) = if many {
            let v: Vec<&Entry> = self.sel.iter().filter_map(|i| self.entries.get(*i as usize)).collect();
            let size = if v.iter().all(|e| !e.dir) { crate::filetools::human(v.iter().map(|e| e.size).sum()) } else { String::new() };
            (crate::text::trf("{} selecionados", &v.len().to_string()), size)
        } else {
            (self.place().title(), tr("Escolha um arquivo para ver a prévia aqui.").into_owned())
        };
        self.put(out, &title, Font::Center, rect(a.left, y + 70.0 * s, w, 24.0 * s), Ink::Text(0.9));
        self.put(out, &sub, Font::Under, rect(a.left, y + 96.0 * s, w, 40.0 * s), Ink::Text(0.5));
    }
}
