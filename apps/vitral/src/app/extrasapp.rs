//! Docks extras, efeito gênio, visão das janelas, neve no dock e avisos com a ilha escondida:
//! a parte do app que liga esses módulos ao laço principal.

use super::*;

impl App {
    // ---------- Configurações ----------

    /// Opções e botões "Mostrar" destes módulos. Devolve se a ação era daqui.
    pub(super) fn extras_preference(&mut self, action: crate::preferences::Action) -> bool {
        use crate::preferences::Action::*;
        use vitral_core::i18n::tr;
        match action {
            MagnifyStyle => {
                let place = self.settings.get("dock_ampliacao_estilo") == Some("lugar");
                self.settings.set("dock_ampliacao_estilo", if place { "onda" } else { "lugar" });
                for d in self.dock.iter_mut().chain(&mut self.extra_docks) {
                    d.apply_preferences(&self.settings);
                }
            }
            DockAll => {
                self.toggle_all_docks();
                return true;
            }
            DockFall => {
                use crate::dockweather::{KEY, Mode};
                let now = Mode::from_key(self.settings.get(KEY));
                let i = Mode::ALL.iter().position(|m| *m == now).unwrap_or(0);
                self.settings.set(KEY, Mode::ALL[(i + 1) % Mode::ALL.len()].key());
            }
            Genie => {
                self.toggle_preference("efeito_genio", true);
                crate::genie::set_enabled(self.settings.get_bool("efeito_genio", true) && !self.safe_mode);
            }
            Overview => {
                self.toggle_preference("visao_janelas", true);
                self.apply_overview_key();
            }
            IslandShow => {
                self.toggle_hidden();
                return true;
            }
            DockNotices => self.toggle_preference("avisos_no_dock", true),
            GlassEngine => {
                let light = crate::lightglass::on();
                self.settings.set(crate::lightglass::KEY, if light { "captura" } else { "leve" });
                crate::appearance::refresh_look(&self.settings);
                log::info!("motor do vidro: {}", if light { "captura" } else { "leve" });
                self.update_capture();
                self.redraw_everything();
            }
            DemoGenie => self.genie_demo_start(),
            DemoOverview => self.toggle_overview(),
            DemoNotice => self.cmd_popup(tr("Aviso de exemplo").into_owned(), tr("É assim que os avisos aparecem").into_owned()),
            DemoSnow => {
                if self.fall_spots().is_empty() {
                    self.cmd_popup(tr("Neve no dock").into_owned(), tr("Deixe o dock à mostra e tente de novo.").into_owned());
                } else {
                    self.fall_demo = Some(Instant::now() + Duration::from_secs(10));
                }
            }
            DemoSearch => self.toggle_launcher(crate::launcher::Mode::Search),
            DemoControl => self.toggle_control(),
            _ => return false,
        }
        self.save_settings();
        self.sync_preferences();
        true
    }

    /// Central de controle (fica na barra superior).
    pub(super) fn toggle_control(&mut self) {
        use vitral_core::i18n::tr;
        match (&mut self.topbar, &self.gfx) {
            (Some(b), Some(g)) => b.toggle_control(&g.gpu),
            _ => self.cmd_popup(tr("Central de controle").into_owned(), tr("Ligue a barra superior para usar.").into_owned()),
        }
    }

    // ---------- um dock em cada monitor ----------

    /// Cria ou fecha os docks dos outros monitores, conforme a opção e as telas ligadas.
    pub(super) fn sync_extra_docks(&mut self) {
        let want = self.settings.get_bool("dock_todos_monitores", false) && !self.safe_mode;
        let home = self.dock.as_ref().filter(|_| want).map(|d| d.home());
        let list: Vec<(usize, HMONITOR)> = match home {
            Some(home) => sys::monitors().into_iter().enumerate().map(|(i, m)| (i + 1, m)).filter(|(i, m)| *m != home && !dock::slot_off(&self.settings, *i)).collect(),
            None => Vec::new(),
        };
        let before = self.extra_docks.len();
        self.extra_docks.retain_mut(|d| {
            let keep = list.contains(&(d.slot, d.home()));
            if !keep {
                d.destroy();
            }
            keep
        });
        let mut changed = before != self.extra_docks.len();
        // Antes de criar: o principal já não visita nem responde por estes monitores.
        dock::set_extra_monitors(&list.iter().map(|x| x.1).collect::<Vec<_>>());
        let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
        for (slot, mon) in list {
            if self.extra_docks.iter().any(|d| d.slot == slot) {
                continue;
            }
            let made = Dock::create(hinst, mon, slot, &self.settings, self.print_visible, self.taskbar_hidden).and_then(|mut d| {
                if let Some(g) = &self.gfx {
                    if let Err(e) = d.init_graphics(&g.gpu) {
                        d.destroy();
                        return Err(e);
                    }
                }
                Ok(d)
            });
            match made {
                Ok(mut d) => {
                    d.alt_keys = self.dock_keys;
                    self.extra_docks.push(d);
                    changed = true;
                }
                Err(e) => log::warn!("não deu para criar o dock do monitor {slot}: {e}"),
            }
        }
        if changed {
            if let Some(d) = &mut self.dock {
                d.refresh_edges();
            }
            self.sync_regions();
        }
    }

    /// Liga ou desliga "um dock em cada monitor". Ligar de novo traz de volta os desligados num
    /// monitor só e deixa todos com as opções do principal.
    pub(super) fn toggle_all_docks(&mut self) {
        let on = !self.settings.get_bool("dock_todos_monitores", false);
        self.settings.set_bool("dock_todos_monitores", on);
        if on {
            dock::reset_slots(&mut self.settings);
        }
        self.save_settings();
        self.sync_extra_docks();
        self.sync_preferences();
    }

    /// Fixados, ícones e pacotes valem para todos os docks: depois de mexer num, os outros seguem.
    pub(super) fn sync_dock_pins(&mut self) {
        if self.extra_docks.is_empty() || self.dock.iter().chain(&self.extra_docks).any(|d| d.is_busy()) {
            return;
        }
        for d in self.dock.iter_mut().chain(&mut self.extra_docks) {
            d.sync_pins(&self.settings);
            d.sync_icons(&self.settings);
        }
    }

    /// Quando cada dock extra precisa acordar (e quais já estão na hora).
    pub(super) fn extra_wakes(&mut self, now: Instant, min: Duration, live: bool) -> Vec<Option<Instant>> {
        if self.extra_docks.is_empty() || self.gfx.is_none() {
            self.extra_due.clear();
            return Vec::new();
        }
        // A captura é do monitor da ilha: só um dock que esteja nele usa o vidro ao vivo.
        let screen = sys::monitor_info(self.hmon).rcMonitor;
        let v: Vec<Option<Instant>> = self
            .extra_docks
            .iter_mut()
            .map(|d| {
                let covered = live && sys::monitor_info(d.hmon).rcMonitor == screen;
                d.next_wake(now, min, covered)
            })
            .collect();
        self.extra_due = v.iter().map(|t| t.is_some_and(|t| t <= now)).collect();
        v
    }

    pub(super) fn extra_dock_frames(&mut self) {
        let due = std::mem::take(&mut self.extra_due);
        let mut failed = None;
        if let Some(g) = &self.gfx {
            let live = self.capture.is_some() && crate::appearance::live_glass(crate::appearance::Surface::Dock);
            let env = dock::Env { gpu: &g.gpu, capture: self.capture.as_ref(), live, quality: self.quality };
            for (d, _) in self.extra_docks.iter_mut().zip(due).filter(|x| x.1) {
                if let Some(h) = d.waitable() {
                    unsafe {
                        let _ = WaitForSingleObjectEx(h, 100, true);
                    }
                }
                if let Err(e) = d.frame(&env) {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = failed {
            if self.on_draw_error("dock extra", &e) {
                return;
            }
        }
        self.sync_regions();
    }

    // ---------- avisos com a ilha escondida ----------

    /// Ilha escondida: nada é desenhado nela, mas os avisos continuam andando e aparecem num
    /// cartão em cima do dock.
    pub(super) fn hidden_island_action(&mut self, now: Instant) -> Action {
        self.finish_timers(now);
        self.island.update(now);
        self.island.settle();
        self.dirty = false;
        let card = self.settings.get_bool("avisos_no_dock", true);
        let popup = self.island.popup.as_ref().map(|(p, _)| p.clone()).filter(|_| card);
        if popup.is_some() || crate::dockcard::hwnd().is_some() {
            let (at, scale) = self.card_place();
            if let Some(g) = &self.gfx {
                if let Err(e) = crate::dockcard::sync(&g.gpu, popup.as_ref(), at, scale, self.print_visible) {
                    log::warn!("aviso em cima do dock: {e}");
                    crate::dockcard::drop_now();
                    self.island.popup = None;
                }
            }
        }
        let pomo = self.pomo_timer.then(|| self.prod.as_ref().and_then(|p| p.pomo.left(now))).flatten().map(|d| now + d);
        match [self.island.next_deadline(), pomo].into_iter().flatten().min() {
            Some(t) => Action::WaitMs(t.saturating_duration_since(now).as_millis().clamp(20, 60_000) as u32),
            None => Action::Idle,
        }
    }

    /// Meio e topo do dock (já com os ícones ampliados) na tela, e a escala de lá.
    fn card_place(&self) -> (POINT, f32) {
        let mon = self.dock.as_ref().map_or(self.hmon, |d| d.hmon);
        let scale = sys::monitor_scale(mon);
        let work = sys::monitor_info(mon).rcWork;
        match self.dock.as_ref().and_then(|d| d.resting_place()) {
            Some((r, dock::Edge::Bottom)) => (POINT { x: (r.left + r.right) / 2, y: r.top - (30.0 * scale) as i32 }, scale),
            _ => (POINT { x: (work.left + work.right) / 2, y: work.bottom - (16.0 * scale) as i32 }, scale),
        }
    }

    pub(super) fn card_frame(&mut self) {
        let Some(g) = &self.gfx else { return };
        if let Err(e) = crate::dockcard::frame(&g.gpu, self.capture.as_ref(), self.quality) {
            crate::dockcard::drop_now();
            self.on_draw_error("aviso do dock", &e);
        }
    }

    /// Clique no cartão: abre o que o aviso oferecer e fecha.
    pub(super) fn card_clicked(&mut self) {
        if let Some((Popup::Flow { path: Some(p), .. } | Popup::Offer { path: p, .. }, _)) = &self.island.popup {
            crate::apps::launch(&p.to_string_lossy());
        }
        self.island.popup = None;
        crate::dockcard::close();
    }

    // ---------- efeito gênio e visão das janelas ----------

    pub(super) fn genie_frame(&mut self) {
        let Some(g) = &self.gfx else { return };
        if let Err(e) = crate::genie::frame(&g.gpu) {
            self.on_draw_error("efeito gênio", &e);
        }
    }

    /// "Mostrar": minimiza a janela mais recente e a traz de volta em seguida.
    pub(super) fn genie_demo_start(&mut self) {
        let h = crate::switcher::windows_now().into_iter().find(|h| unsafe { !IsIconic(*h).as_bool() });
        let (Some(h), Some(_)) = (h, &self.dock) else {
            use vitral_core::i18n::tr;
            self.cmd_popup(tr("Efeito gênio").into_owned(), tr("Abra uma janela qualquer e tente de novo.").into_owned());
            return;
        };
        if self.genie_demo.is_none() {
            self.dock_for(h, |d| d.minimize(h));
            self.genie_demo = Some(h);
            unsafe {
                let _ = SetTimer(Some(self.hwnd), TIMER_GENIE_BACK, 1100, None);
            }
        }
    }

    pub(super) fn genie_demo_back(&mut self) {
        if let Some(h) = self.genie_demo.take() {
            if unsafe { IsWindow(Some(h)).as_bool() && IsIconic(h).as_bool() } {
                self.dock_for(h, |d| d.bring(h));
            }
        }
    }

    /// O dock do monitor desta janela (o extra de lá, ou o principal).
    fn dock_for(&self, h: HWND, f: impl FnOnce(&Dock)) {
        let mon = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        if let Some(d) = self.extra_docks.iter().find(|d| d.home() == mon).or(self.dock.as_ref()) {
            f(d);
        }
    }

    pub(super) fn toggle_overview(&mut self) {
        let Some(g) = &self.gfx else { return };
        if self.switcher.is_some() || self.hidden_fullscreen {
            return;
        }
        if let Err(e) = crate::overview::toggle(&g.gpu, self.print_visible) {
            log::warn!("visão das janelas: {e}");
            crate::overview::close();
        }
    }

    pub(super) fn overview_frame(&mut self) {
        let Some(g) = &self.gfx else { return };
        if let Err(e) = crate::overview::frame(&g.gpu) {
            self.on_draw_error("visão das janelas", &e);
        } else if !crate::overview::is_open() {
            // Janelas do tamanho da tela: o driver devolve a memória delas já.
            g.gpu.trim();
        }
    }

    /// Ctrl+Alt+J abre a visão das janelas (se outro programa já usa, o log avisa).
    pub(super) fn apply_overview_key(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HK_OVERVIEW);
            if self.settings.get_bool("visao_janelas", true) {
                if let Err(e) = RegisterHotKey(Some(self.hwnd), HK_OVERVIEW, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'J' as u32) {
                    log::warn!("atalho Ctrl+Alt+J indisponível: {e}");
                }
            }
        }
    }

    // ---------- neve ou chuva no dock ----------

    /// Quando desenhar o próximo quadro (`None` = nada caindo, nada gasto).
    pub(super) fn fall_wake(&mut self, now: Instant) -> Option<Instant> {
        use crate::dockweather::{self as dw, Mode};
        if self.fall_demo.is_some_and(|t| now >= t) {
            self.fall_demo = None;
        }
        let mode = Mode::from_key(self.settings.get(dw::KEY));
        if mode == Mode::Off && self.fall_demo.is_none() && !dw::is_open() {
            return None;
        }
        let code = if mode == Mode::Follow { self.prod.as_ref().and_then(|p| p.weather_code()) } else { None };
        let fall = mode.now(code).or(self.fall_demo.map(|_| dw::Fall::Snow));
        let calm = self.battery_saver || self.flow_fx.eco || self.game_mode || self.hidden_fullscreen || self.gfx_calm() || self.gfx.is_none() || crate::appearance::reduced_motion();
        self.fall = fall.filter(|_| !calm && !self.fall_spots().is_empty());
        if self.fall.is_none() {
            dw::close();
            return self.fall_demo;
        }
        Some(if dw::is_open() { dw::next() } else { now })
    }

    /// Docks à mostra (no topo da tela não há céu em cima deles).
    fn fall_spots(&self) -> Vec<crate::dockweather::Spot> {
        self.dock
            .iter()
            .chain(&self.extra_docks)
            .filter_map(|d| d.resting_place().filter(|(_, e)| *e != dock::Edge::Top).map(|(body, _)| crate::dockweather::Spot { body, scale: d.scale }))
            .collect()
    }

    pub(super) fn fall_frame(&mut self) {
        let spots = self.fall_spots();
        let (Some(fall), Some(g)) = (self.fall, &self.gfx) else { return };
        if let Err(e) = crate::dockweather::frame(&g.gpu, &spots, fall, self.print_visible) {
            crate::dockweather::close();
            self.on_draw_error("neve do dock", &e);
        }
    }
}
