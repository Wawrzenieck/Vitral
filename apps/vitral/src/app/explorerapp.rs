//! A ilha e o explorador de arquivos do Vitral: abrir, atalho, e o que ele pede de volta.

use super::*;
use crate::explorer::{self, Out};

pub(super) const HK_EXPLORER: i32 = 34;

impl App {
    /// Liga ou desliga: o atalho Ctrl+Alt+E e as pastas do dock e da busca abrirem aqui.
    pub(super) fn apply_explorer(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
        let on = self.settings.get_bool("explorador", true);
        crate::viewer::HERE.store(self.settings.get_bool("fotos_vitral", false), std::sync::atomic::Ordering::Relaxed);
        crate::apps::folders_here(if on { self.hwnd } else { HWND::default() });
        unsafe {
            let _ = UnregisterHotKey(Some(self.hwnd), HK_EXPLORER);
            if on {
                if let Err(e) = RegisterHotKey(Some(self.hwnd), HK_EXPLORER, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 'E' as u32) {
                    log::warn!("atalho Ctrl+Alt+E indisponível: {e}");
                }
            }
        }
    }

    pub(super) fn explorer_prefs(&self) -> explorer::Prefs {
        let s = &self.settings;
        explorer::Prefs {
            grid: s.get_bool("explorador_grade", false),
            by: s.get("explorador_ordem").unwrap_or("nome").to_string(),
            desc: s.get_bool("explorador_inverso", false),
            hidden: s.get_bool("explorador_ocultos", false),
            preview: s.get_bool("explorador_previa", false),
            group: s.get_bool("explorador_grupos", false),
            downloads: s.get("explorador_downloads").unwrap_or("data,sim,sim").to_string(),
            size: s.get("explorador_tamanho").and_then(|v| {
                let (a, b) = v.split_once(',')?;
                Some((a.parse().ok()?, b.parse().ok()?))
            }),
        }
    }

    /// Abre a pasta no explorador do Vitral; sem placa de vídeo no momento, no do Windows.
    pub(super) fn open_explorer(&mut self, path: Option<PathBuf>) {
        let prefs = self.explorer_prefs();
        let r = match &self.gfx {
            Some(g) => explorer::open(&g.gpu, prefs, path.clone()).map_err(|e| e.to_string()),
            None => Err("a parte gráfica não está pronta".into()),
        };
        if let Err(e) = r {
            log::warn!("explorador: não abriu ({e}); usando o do Windows");
            let args = path.map(|p| format!("\"{}\"", p.display())).unwrap_or_default();
            crate::apps::shell_async("open", "explorer.exe".into(), args, |_| {});
        }
    }

    pub(super) fn on_explorer(&mut self, o: Out) {
        match o {
            Out::QuickLook(files) => {
                if let Some(g) = &self.gfx {
                    if let Err(e) = crate::quicklook::open(&g.gpu, self.hwnd, self.print_visible, files) {
                        log::warn!("prévia rápida: não deu para abrir ({e})");
                    }
                }
            }
            Out::Convert(files, at) => self.open_converter(files, at, false, false),
            Out::Wallpaper(p) => self.use_wallpaper(&p),
            Out::Save(v) => {
                for (k, v) in v {
                    self.settings.set(k, &v);
                }
                self.save_settings();
            }
            Out::Notice(title, body) => self.cmd_popup(vitral_core::i18n::tr(title).into_owned(), body),
            Out::Changed => {
                if let Some(d) = &mut self.dock {
                    d.refresh_windows();
                }
            }
        }
        self.dirty = true;
    }

    /// Foto: o Windows guarda e desenha. Vídeo: papel de parede animado do Vitral.
    pub(super) fn use_wallpaper(&mut self, p: &std::path::Path) {
        let path = p.to_string_lossy().into_owned();
        let video = p.extension().is_some_and(|e| ["mp4", "mkv", "mov", "avi", "wmv", "webm", "m4v", "mpg", "mpeg", "3gp"].contains(&e.to_string_lossy().to_lowercase().as_str()));
        if video {
            self.settings.set("papel_video", &path);
            self.settings.set("papel_de_parede", "video");
        } else {
            if let Err(e) = crate::wallpapers::set_all(&path) {
                self.cmd_popup(vitral_core::i18n::tr("Papel de parede").into_owned(), vitral_core::i18n::tr(e).into_owned());
                return;
            }
            self.settings.set("papel_de_parede", "windows");
        }
        self.save_settings();
        self.sync_desktop();
        self.sync_preferences();
    }
}

// ---------- papel de parede animado ----------

impl App {
    /// Lista no mouse: do Windows, as cenas animadas ou um vídeo.
    pub(super) fn pick_wallpaper(&mut self) {
        use vitral_desktop::Scene;
        let now = self.settings.get("papel_de_parede").unwrap_or("windows").to_string();
        let video = self.settings.get("papel_video").filter(|p| std::path::Path::new(p).is_file()).map(str::to_string);
        let pick = unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            let flag = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, flag(now != "video" && Scene::from_key(&now).is_none()), 1, &crate::text::tw("Do Windows (parado)"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            for (i, s) in Scene::ALL.iter().enumerate() {
                let _ = AppendMenuW(menu, flag(s.info().0 == now), 10 + i, &crate::text::tw(s.info().1));
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            if let Some(v) = &video {
                let name = std::path::Path::new(v).file_name().map(|n| n.to_string_lossy().replace('&', "&&")).unwrap_or_default();
                let _ = AppendMenuW(menu, flag(now == "video"), 2, &windows_core::HSTRING::from(format!("{}: {name}", vitral_core::i18n::tr("Vídeo"))));
            }
            let _ = AppendMenuW(menu, MF_STRING, 3, &crate::text::tw("Escolher um vídeo…"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let owner = crate::preferences::hwnd().unwrap_or(self.hwnd);
            let _ = SetForegroundWindow(owner);
            let cmd = crate::menu::track(menu, TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN, p.x, p.y, owner);
            let _ = DestroyMenu(menu);
            cmd
        };
        let next = match pick {
            1 => "windows",
            2 => "video",
            3 => match crate::sys::choose_video(crate::preferences::hwnd().unwrap_or(self.hwnd)) {
                Some(p) => {
                    self.settings.set("papel_video", &p);
                    "video"
                }
                None => return,
            },
            n if n >= 10 => Scene::ALL.get(n - 10).map_or("windows", |s| s.info().0),
            _ => return,
        };
        self.settings.set("papel_de_parede", next);
        self.save_settings();
        self.sync_desktop();
        self.sync_preferences();
    }
}
