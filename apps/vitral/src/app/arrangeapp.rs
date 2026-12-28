//! Widgets soltos pela tela: onde cada um fica e o modo de arrumar.

use super::*;
use crate::arrange::{self, Out};
use vitral_desktop::{Free, Item, Place};

/// Os lugares guardados ("relogio::0.5,0.1:m:vidro;…"). Vazio: todos juntos no canto direito.
const KEY: &str = "widgets_lugares";

impl App {
    /// Tamanho e escala do monitor que recebe os widgets sem monitor escolhido.
    fn widget_home(&self) -> (HMONITOR, (i32, i32), f32) {
        let front = vitral_desktop::FRONT.load(std::sync::atomic::Ordering::Relaxed);
        let wide = |h: &HMONITOR| {
            let r = crate::sys::monitor_info(*h).rcMonitor;
            r.right - r.left > r.bottom - r.top
        };
        let main = crate::sys::primary_monitor();
        let h = if front { crate::sys::monitors().into_iter().find(|h| *h != main && wide(h)).unwrap_or(main) } else { main };
        let r = crate::sys::monitor_info(h).rcMonitor;
        (h, (r.right - r.left, r.bottom - r.top), crate::sys::monitor_scale(h))
    }

    /// Todos os widgets ligados com um lugar, a partir dos guardados.
    fn widget_spots(&self, stored: &[Place]) -> Vec<Place> {
        let (_, size, dpi) = self.widget_home();
        vitral_desktop::complete(stored, &self.desktop_config().items, size, dpi, self.widget_cities().len())
    }

    pub(super) fn desktop_free(&self) -> Free {
        let (r, g, b) = crate::appearance::accent();
        let open = arrange::places();
        let arranging = open.is_some();
        let places = open.unwrap_or_else(|| {
            let stored = vitral_desktop::load_places(self.settings.get(KEY).unwrap_or(""));
            if stored.is_empty() { Vec::new() } else { self.widget_spots(&stored) }
        });
        Free { places, accent: [r, g, b], arranging }
    }

    fn sync_free(&mut self) {
        let free = self.desktop_free();
        if let Some(d) = &mut self.desktop {
            d.set_free(free);
        }
    }

    /// Entra no modo de arrumar (ou sai, se já estiver nele).
    pub(super) fn toggle_arrange(&mut self) {
        if arrange::is_open() {
            self.finish_arrange();
            return;
        }
        if self.hidden_fullscreen || self.safe_mode {
            return;
        }
        crate::preferences::close();
        self.settings.set_bool("widgets_mesa", true);
        let places = self.widget_spots(&vitral_desktop::load_places(self.settings.get(KEY).unwrap_or("")));
        let demo = self.opts.demo.is_some();
        let home = self.widget_home().0;
        let Some(g) = &self.gfx else { return };
        if let Err(e) = arrange::open(&g.gpu, self.print_visible, home, places, self.widget_cities().len()) {
            log::warn!("widgets: não deu para arrumar ({e})");
            arrange::close();
            return;
        }
        if !demo {
            for h in crate::sys::monitors() {
                crate::sys::clear_desktop(h);
            }
        }
        self.sync_desktop();
        self.sync_free();
        arrange::show(!demo);
    }

    /// Guarda os lugares, fecha as molduras e devolve as janelas.
    pub(super) fn finish_arrange(&mut self) {
        let Some(places) = arrange::places() else { return };
        arrange::close();
        self.settings.set(KEY, &vitral_desktop::save_places(&places));
        self.save_settings();
        self.sync_desktop();
        self.sync_free();
        if self.opts.demo.is_none() {
            for h in crate::sys::monitors() {
                crate::sys::restore_desktop(h);
            }
        }
        if let Some(g) = &self.gfx {
            g.gpu.trim();
        }
    }

    pub(super) fn arrange_frame(&mut self) {
        let Some(g) = &self.gfx else { return };
        if let Err(e) = arrange::frame(&g.gpu, self.capture.as_ref(), self.quality) {
            self.on_draw_error("arrumar widgets", &e);
        }
    }

    /// Outro programa veio para a frente: terminou de arrumar.
    pub(super) fn arrange_foreground(&mut self) {
        if arrange::settled() && crate::apps::is_app_window(unsafe { GetForegroundWindow() }, std::process::id()) {
            self.finish_arrange();
        }
    }

    pub(super) fn on_arrange(&mut self, out: Out) {
        match out {
            Out::Changed => self.sync_free(),
            Out::Done => self.finish_arrange(),
            Out::Reset => {
                arrange::set_places_empty();
                self.finish_arrange();
            }
            Out::Remove(item) => {
                self.settings.set_bool(item.setting().0, false);
                self.arrange_items();
            }
            Out::Add => {
                let items = self.desktop_config().items;
                let missing: Vec<Item> = Item::ALL.into_iter().filter(|i| !items.contains(i)).collect();
                let pick = unsafe {
                    let Ok(menu) = CreatePopupMenu() else { return };
                    if missing.is_empty() {
                        let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, &crate::text::tw("Todos já estão na tela"));
                    }
                    for (i, item) in missing.iter().enumerate() {
                        let _ = AppendMenuW(menu, MF_STRING, 1 + i, &crate::text::tw(item.name()));
                    }
                    let mut p = POINT::default();
                    let _ = GetCursorPos(&mut p);
                    let _ = SetForegroundWindow(self.hwnd);
                    let cmd = crate::menu::track(menu, TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN, p.x, p.y, self.hwnd);
                    let _ = DestroyMenu(menu);
                    cmd
                };
                if let Some(item) = pick.checked_sub(1).and_then(|i| missing.get(i)) {
                    self.settings.set_bool(item.setting().0, true);
                    self.arrange_items();
                }
                arrange::show(true);
            }
        }
    }

    /// Um widget entrou ou saiu enquanto arruma.
    fn arrange_items(&mut self) {
        let Some(now) = arrange::places() else { return };
        let places = self.widget_spots(&now);
        if let Some(g) = &self.gfx {
            arrange::set_places(&g.gpu, self.print_visible, places, self.widget_cities().len());
        }
        self.save_settings();
        self.sync_desktop();
        self.sync_free();
    }
}
