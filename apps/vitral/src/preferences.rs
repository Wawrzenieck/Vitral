//! Configurações nativas. A janela manda comandos para o mesmo controlador dos menus.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("VitralConfiguracoes");
pub const WM_APP_PREFERENCE: u32 = WM_APP + 47;
const CATEGORY_BASE: usize = 100;
const ROW_BASE: usize = 200;
const MAX_ROWS: usize = 7;
const PREVIEW_TIMER: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Contrast,
    Motion,
    Quality,
    Autostart,
    Shape,
    IslandPos,
    Size,
    IslandOpen,
    Slim,
    Lyrics,
    Dock,
    Magnify,
    DockSize,
    DockHide,
    DockEdge,
    Mini,
    Taskbar,
    Google,
    Bar,
    Floating,
    Stats,
    Tray,
    SearchKey,
    AltTab,
    Tile,
    GameOverlay,
    Browser,
    AgentBoard,
    KeepAwake,
    AiUsage,
    Phone,
    PhonePair,
    PhoneKey,
    Wallpaper,
    WallpaperVideo,
    WallpaperBattery,
    Widgets,
    Notifications,
    NotifyOnly,
    Language,
    GlassDock,
    GlassBar,
    GlassIsland,
    GlassPanels,
    GlassWidgets,
    PrintVisible,
    Theme,
    Mode,
    Accent,
    Usage,
    Export,
    Import,
}

struct Row(Action, &'static str, &'static str);
struct Page(&'static str, &'static str, &'static [Row]);

const PAGES: [Page; 10] = [
    Page(
        "Aparência",
        "Vidro Líquido, contraste e movimento.",
        &[
            Row(
                Action::Contrast,
                "Contraste",
                "Reforça o fundo e as bordas para facilitar a leitura.",
            ),
            Row(Action::Motion, "Movimento", "Reduz ampliações, saltos e transições."),
            Row(
                Action::Quality,
                "Qualidade do vidro",
                "Ajusta a captura do fundo e o consumo.",
            ),
            Row(
                Action::Autostart,
                "Abrir com o Windows",
                "Inicia o Vitral ao entrar na sua conta.",
            ),
        ],
    ),
    Page(
        "Ilha",
        "Música, avisos e o que aparece no topo.",
        &[
            Row(Action::Size, "Tamanho", "Ajusta a escala da ilha em relação ao monitor."),
            Row(Action::Shape, "Formato", "Notch colado no topo (padrão) ou ilha flutuante."),
            Row(Action::IslandPos, "Posição da ilha", "No meio do topo, nos cantos ou nas laterais da tela."),
            Row(Action::IslandOpen, "Abrir a ilha", "Escolha entre passar o mouse e clicar."),
            Row(
                Action::Slim,
                "Ilha discreta",
                "Mostra uma linha quando não há nada acontecendo.",
            ),
            Row(
                Action::Lyrics,
                "Letras sincronizadas",
                "Consulta o LRCLIB para a música atual.",
            ),
            Row(
                Action::Notifications,
                "Notificações na ilha",
                "Mostra na ilha os avisos dos apps (o texto não sai do PC).",
            ),
            Row(
                Action::NotifyOnly,
                "Só na ilha",
                "Tira da tela os balões e o aviso de volume do Windows; continuam na central de notificações.",
            ),
        ],
    ),
    Page(
        "Dock",
        "Aplicativos, miniaturas e bordas da tela.",
        &[
            Row(
                Action::Dock,
                "Mostrar o dock",
                "Exibe seus aplicativos fixados e janelas abertas.",
            ),
            Row(
                Action::Magnify,
                "Ampliar os ícones",
                "Amplia suavemente os apps perto do ponteiro.",
            ),
            Row(
                Action::DockSize,
                "Tamanho dos ícones",
                "Controla o quanto o dock ocupa na tela.",
            ),
            Row(
                Action::DockHide,
                "Ocultar o dock",
                "A última linha da tela revela o dock oculto.",
            ),
            Row(
                Action::DockEdge,
                "Posição do dock",
                "Embaixo, nas laterais ou em cima; como dock ou barra inteira.",
            ),
            Row(
                Action::Mini,
                "Mini dock no topo",
                "Deixa os ícones pequenos visíveis em tela cheia compatível.",
            ),
            Row(
                Action::Google,
                "App do Google no centro",
                "Fixa o app do Google no meio da tela, acima do dock; o X volta à tela inicial. Sem ele, abre a página de download.",
            ),
            Row(
                Action::Taskbar,
                "Esconder a barra do Windows",
                "Ctrl+Alt+Shift+F12 devolve a barra do Windows.",
            ),
        ],
    ),
    Page(
        "Barra superior",
        "Controles flutuantes nas laterais da ilha.",
        &[
            Row(
                Action::Bar,
                "Mostrar a barra superior",
                "Acessa som, rede, calendário e produtividade.",
            ),
            Row(
                Action::Floating,
                "Grupos flutuantes",
                "Separa os ícones em cápsulas com espaço entre elas.",
            ),
            Row(
                Action::Stats,
                "Mostrar CPU e memória",
                "Adiciona os indicadores do sistema na barra.",
            ),
            Row(
                Action::Tray,
                "Ícones do Windows",
                "Inclui a área de notificação do sistema na barra.",
            ),
        ],
    ),
    Page(
        "Atalhos",
        "Ações que você usa sem tirar as mãos do teclado.",
        &[
            Row(
                Action::SearchKey,
                "Busca rápida",
                "Escolhe uma combinação disponível para o lançador.",
            ),
            Row(Action::AltTab, "Alt+Tab do Vitral", "Troca de janela com miniaturas ao vivo."),
            Row(
                Action::Tile,
                "Organizar janelas",
                "Usa Win+Alt com as setas para posicionar janelas.",
            ),
            Row(Action::GameOverlay, "Faixa de jogos", "Ctrl+Alt+Shift+F · FPS, CPU e GPU."),
            Row(
                Action::Browser,
                "Navegador rápido",
                "Ctrl+Alt+Shift+B · abre sobre a janela atual.",
            ),
        ],
    ),
    Page(
        "Vibe Coding",
        "Agentes, projetos e cotas de IA.",
        &[
            Row(
                Action::AgentBoard,
                "Sessões de agentes",
                "Vê quem está trabalhando, aguardando ou concluiu.",
            ),
            Row(
                Action::KeepAwake,
                "Manter o PC acordado",
                "Evita a suspensão automática enquanto há agentes trabalhando.",
            ),
            Row(
                Action::AiUsage,
                "Uso das IAs",
                "Mantém o painel de limites acessível pela barra superior.",
            ),
        ],
    ),
    Page(
        "Celular",
        "Controle remoto e arquivos pelo Wi-Fi, sem instalar nada.",
        &[
            Row(Action::Phone, "Conexão com o celular", "Desligada, a porta fica fechada e não gasta memória."),
            Row(Action::PhonePair, "QR Code para conectar", "Aponte a câmera do celular; tudo vai cifrado."),
            Row(Action::PhoneKey, "Trocar a chave", "Desconecta os celulares pareados antes."),
        ],
    ),
    Page(
        "Área de trabalho",
        "Papel de parede animado ou em vídeo e widgets atrás dos ícones.",
        &[
            Row(Action::Wallpaper, "Papel de parede", "Do Windows, Aurora (ondas de cor) ou um vídeo seu."),
            Row(Action::WallpaperVideo, "Vídeo do papel de parede", "Mudo e em repetição; pausa quando uma janela cobre a tela."),
            Row(Action::WallpaperBattery, "Pausar na bateria", "Fora da tomada, o vídeo e a Aurora ficam parados para poupar bateria."),
            Row(Action::Widgets, "Widgets na área de trabalho", "Relógio, data, clima, sistema e música atrás dos ícones."),
        ],
    ),
    Page(
        "Vidro",
        "Ligue ou desligue o vidro ao vivo em cada parte.",
        &[
            Row(Action::GlassDock, "Vidro ao vivo no dock", "Desligado: vidro fixo, sem ler o fundo da tela."),
            Row(Action::GlassBar, "Vidro ao vivo na barra superior", "Desligado: vidro fixo, sem ler o fundo da tela."),
            Row(Action::GlassIsland, "Vidro ao vivo na ilha", "Desligado: vidro fixo, sem ler o fundo da tela."),
            Row(Action::GlassPanels, "Vidro ao vivo nos painéis e menus", "Calendário, som, rede, menus, busca e Alt+Tab."),
            Row(Action::GlassWidgets, "Cartão de vidro nos widgets", "Desligado: só o texto sobre o papel de parede."),
            Row(Action::PrintVisible, "Aparecer nos prints", "Troca para o vidro fixo para sair em prints e gravações."),
        ],
    ),
    Page(
        "Geral",
        "Idioma, consumo e cópia das configurações.",
        &[
            Row(Action::Language, "Idioma", "Português, English, Español ou 简体中文."),
            Row(Action::Theme, "Tema", "Preto, Vidro, Vidro Líquido, Acrílico ou Suave."),
            Row(Action::Mode, "Modo claro ou escuro", "Segue o Windows ou fica fixo."),
            Row(Action::Accent, "Cor de destaque", "Tirada do papel de parede ou a do Windows."),
            Row(Action::Usage, "Consumo", "Memória e processador de cada parte do Vitral."),
            Row(Action::Export, "Exportar configurações", "Guarda uma cópia de tudo num arquivo."),
            Row(Action::Import, "Importar configurações", "Volta as configurações de uma cópia."),
        ],
    ),
];

impl Action {
    fn id(self) -> usize {
        self as usize
    }

    pub fn from_id(id: usize) -> Option<Self> {
        PAGES.iter().flat_map(|p| p.2).map(|r| r.0).find(|a| a.id() == id)
    }
}

pub struct Snapshot {
    pub values: Vec<(Action, String)>,
    pub scale: f32,
    pub contrast: bool,
    pub reduced: bool,
    pub notch: bool,
}

impl Snapshot {
    fn text(&self, action: Action) -> &str {
        self.values.iter().find(|(a, _)| *a == action).map_or("", |(_, value)| value)
    }
}

struct SettingsWindow {
    hwnd: HWND,
    owner: HWND,
    tabs: [HWND; PAGES.len()],
    rows: [HWND; MAX_ROWS],
    page: Cell<usize>,
    snapshot: RefCell<Snapshot>,
    preview_started: Cell<Option<Instant>>,
    preview_from: Cell<f32>,
}

thread_local! {
    static OPEN: RefCell<Option<Rc<SettingsWindow>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<SettingsWindow>> {
    OPEN.with(|slot| slot.borrow().clone())
}

pub fn open(owner: HWND, snapshot: Snapshot) -> windows_core::Result<()> {
    if let Some(window) = current() {
        unsafe {
            let _ = ShowWindow(window.hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(window.hwnd);
        }
        return Ok(());
    }
    let window = Rc::new(create(owner, snapshot)?);
    OPEN.with(|slot| *slot.borrow_mut() = Some(window.clone()));
    window.layout();
    unsafe {
        let _ = ShowWindow(window.hwnd, SW_SHOW);
        let _ = SetForegroundWindow(window.hwnd);
        let _ = SetFocus(Some(window.tabs[0]));
    }
    Ok(())
}

pub fn close() {
    if let Some(window) = OPEN.with(|slot| slot.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(window.hwnd);
        }
    }
}

pub fn handle_dialog(msg: &MSG) -> bool {
    current().is_some_and(|window| unsafe {
        if GetForegroundWindow() != window.hwnd {
            return false;
        }
        if msg.message == WM_KEYDOWN && msg.wParam.0 == 0x1b {
            close();
            return true;
        }
        IsDialogMessageW(window.hwnd, msg).as_bool()
    })
}

pub fn is_open() -> bool {
    current().is_some()
}

/// O idioma mudou: título e abas da janela aberta.
pub fn relabel() {
    if let Some(window) = current() {
        unsafe {
            let _ = SetWindowTextW(window.hwnd, &crate::text::tw("Configurações do Vitral"));
            for &tab in &window.tabs {
                let _ = InvalidateRect(Some(tab), None, false);
            }
            let _ = InvalidateRect(Some(window.hwnd), None, true);
        }
    }
}

pub fn sync(snapshot: Snapshot) {
    if let Some(window) = current() {
        let before = window.preview_size();
        let old = window.snapshot.replace(snapshot);
        let new = window.snapshot.borrow();
        if !new.reduced && (old.scale != new.scale || old.notch != new.notch || old.reduced) {
            window.preview_from.set(if old.reduced { before * 0.88 } else { before });
            window.preview_started.set(Some(Instant::now()));
            unsafe {
                let _ = SetTimer(Some(window.hwnd), PREVIEW_TIMER, 16, None);
            }
        } else if new.reduced {
            window.stop_preview();
        }
        drop(new);
        window.layout();
    }
}

fn create(owner: HWND, snapshot: Snapshot) -> windows_core::Result<SettingsWindow> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            // Ícone 1 do vitral.rc (o mesmo do exe).
            hIcon: LoadIconW(Some(instance), windows_core::PCWSTR(1 as _)).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        let monitor = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        let area = crate::sys::monitor_info(monitor).rcWork;
        let s = crate::sys::monitor_scale(monitor);
        let width = (850.0 * s) as i32;
        let height = (590.0 * s) as i32;
        let width = width.min((area.right - area.left - 24).max(1));
        let height = height.min((area.bottom - area.top - 24).max(1));
        let hwnd = CreateWindowExW(
            WS_EX_CONTROLPARENT | WS_EX_TOOLWINDOW,
            CLASS,
            &crate::text::tw("Configurações do Vitral"),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN,
            (area.left + area.right - width) / 2,
            (area.top + area.bottom - height) / 2,
            width,
            height,
            Some(owner),
            None,
            Some(instance),
            None,
        )?;
        let dark = windows_core::BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const windows_core::BOOL).cast(),
            std::mem::size_of_val(&dark) as u32,
        );
        let controls = (|| {
            let create_button = |id, title: &str| -> windows_core::Result<HWND> {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("BUTTON"),
                    &HSTRING::from(title),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                    0,
                    0,
                    0,
                    0,
                    Some(hwnd),
                    Some(HMENU(id as *mut _)),
                    Some(instance),
                    None,
                )
            };
            let mut tabs = [HWND::default(); PAGES.len()];
            for (i, page) in PAGES.iter().enumerate() {
                tabs[i] = create_button(CATEGORY_BASE + i, page.0)?;
            }
            let mut rows = [HWND::default(); MAX_ROWS];
            for (i, row) in rows.iter_mut().enumerate() {
                *row = create_button(ROW_BASE + i, "")?;
            }
            Ok(SettingsWindow {
                hwnd,
                owner,
                tabs,
                rows,
                page: Cell::new(0),
                snapshot: RefCell::new(snapshot),
                preview_started: Cell::new(None),
                preview_from: Cell::new(1.0),
            })
        })();
        if controls.is_err() {
            let _ = DestroyWindow(hwnd);
        }
        controls
    }
}

#[derive(Clone, Copy)]
struct Layout {
    s: f32,
    width: i32,
    height: i32,
}

impl Layout {
    fn new(hwnd: HWND) -> Self {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(hwnd, &mut r);
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32 / 96.0;
        let s = dpi.min(r.right as f32 / 690.0).min(r.bottom as f32 / 500.0).max(0.35);
        Self {
            s,
            width: r.right,
            height: r.bottom,
        }
    }

    fn px(self, v: f32) -> i32 {
        (v * self.s).round() as i32
    }
}

const BASE: COLORREF = COLORREF(0x001e_1914);
const SIDEBAR: COLORREF = COLORREF(0x0028_2119);
const CARD: COLORREF = COLORREF(0x0039_3026);
const SELECTED: COLORREF = COLORREF(0x0052_4030);
const TEXT: COLORREF = COLORREF(0x00fc_f6ee);
const MUTED: COLORREF = COLORREF(0x00ce_c2b6);
const BLUE: COLORREF = COLORREF(0x00ff_b873);

fn box_fill(dc: HDC, r: RECT, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &r, brush);
        let _ = DeleteObject(brush.into());
    }
}

fn rounded(dc: HDC, r: RECT, radius: i32, color: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let previous_brush = SelectObject(dc, brush.into());
        let previous_pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(dc, previous_pen);
        SelectObject(dc, previous_brush);
        let _ = DeleteObject(brush.into());
    }
}

fn label(dc: HDC, value: &str, mut r: RECT, size: i32, weight: FONT_WEIGHT, color: COLORREF, align: DRAW_TEXT_FORMAT) {
    unsafe {
        let font = CreateFontW(
            -size,
            0,
            0,
            0,
            weight.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        let previous = SelectObject(dc, font.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, color);
        let mut u: Vec<u16> = vitral_core::i18n::tr(value).encode_utf16().collect();
        DrawTextW(
            dc,
            &mut u,
            &mut r,
            align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(dc, previous);
        let _ = DeleteObject(font.into());
    }
}

impl SettingsWindow {
    fn layout(&self) {
        let l = Layout::new(self.hwnd);
        let px = |n| l.px(n);
        let page = &PAGES[self.page.get()];
        let values: Vec<_> = page
            .2
            .iter()
            .map(|row| {
                let v = self.snapshot.borrow().text(row.0).to_string();
                HSTRING::from(format!("{} · {}", vitral_core::i18n::tr(row.1), vitral_core::i18n::tr(&v)))
            })
            .collect();
        unsafe {
            for (i, &tab) in self.tabs.iter().enumerate() {
                let _ = MoveWindow(tab, px(12.0), px(69.0 + i as f32 * 40.0), px(158.0), px(37.0), true);
                let _ = InvalidateRect(Some(tab), None, false);
            }
            for (i, &button) in self.rows.iter().enumerate() {
                if let Some(value) = values.get(i) {
                    let _ = SetWindowTextW(button, value);
                    let _ = MoveWindow(
                        button,
                        px(199.0),
                        px(100.0 + i as f32 * 52.0),
                        (l.width - px(222.0)).max(1),
                        px(46.0),
                        true,
                    );
                    let _ = ShowWindow(button, SW_SHOWNOACTIVATE);
                    let _ = InvalidateRect(Some(button), None, false);
                } else {
                    let _ = ShowWindow(button, SW_HIDE);
                }
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn preview_size(&self) -> f32 {
        let target = self.snapshot.borrow().scale;
        self.preview_started.get().map_or(target, |start| {
            let t = (start.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0);
            self.preview_from.get() + (target - self.preview_from.get()) * (1.0 - (1.0 - t).powi(3))
        })
    }

    fn stop_preview(&self) {
        self.preview_started.set(None);
        unsafe {
            let _ = KillTimer(Some(self.hwnd), PREVIEW_TIMER);
        }
    }

    fn paint(&self, dc: HDC) {
        let l = Layout::new(self.hwnd);
        let px = |n| l.px(n);
        let page = &PAGES[self.page.get()];
        box_fill(
            dc,
            RECT {
                right: l.width,
                bottom: l.height,
                ..Default::default()
            },
            BASE,
        );
        box_fill(
            dc,
            RECT {
                right: px(182.0),
                bottom: l.height,
                ..Default::default()
            },
            SIDEBAR,
        );
        label(
            dc,
            "Vitral",
            RECT {
                left: px(21.0),
                top: px(19.0),
                right: px(166.0),
                bottom: px(54.0),
            },
            px(25.0),
            FW_SEMIBOLD,
            BLUE,
            DT_LEFT,
        );
        label(
            dc,
            page.0,
            RECT {
                left: px(201.0),
                top: px(13.0),
                right: l.width - px(20.0),
                bottom: px(59.0),
            },
            px(29.0),
            FW_SEMIBOLD,
            TEXT,
            DT_LEFT,
        );
        label(
            dc,
            page.1,
            RECT {
                left: px(202.0),
                top: px(60.0),
                right: l.width - px(20.0),
                bottom: px(83.0),
            },
            px(14.0),
            FW_NORMAL,
            MUTED,
            DT_LEFT,
        );
        if self.page.get() <= 1 {
            self.paint_preview(dc, l);
        }
    }

    fn paint_preview(&self, dc: HDC, l: Layout) {
        let px = |n| l.px(n);
        let start = px(200.0);
        let end = l.width - px(22.0);
        let top = px(367.0);
        let bottom = l.height - px(18.0);
        let center = (start + end) / 2;
        let size = self.preview_size();
        let w = px(172.0 * size);
        let h = px(32.0 * size);
        let v = self.snapshot.borrow();
        rounded(
            dc,
            RECT {
                left: start,
                top,
                right: end,
                bottom,
            },
            px(17.0),
            CARD,
        );
        let s = RECT {
            left: start + px(18.0),
            top: top + px(14.0),
            right: end - px(18.0),
            bottom: bottom - px(12.0),
        };
        rounded(dc, s, px(12.0), COLORREF(0x0067_5540));
        let landscape = RECT {
            left: s.left + px(17.0),
            top: s.top + px(14.0),
            right: s.right - px(17.0),
            bottom: s.bottom - px(14.0),
        };
        rounded(dc, landscape, px(15.0), COLORREF(0x0073_517a));
        let y = s.top + if v.notch { 0 } else { px(10.0) };
        let sample = RECT {
            left: center - w / 2,
            top: y,
            right: center + w / 2,
            bottom: y + h,
        };
        rounded(
            dc,
            sample,
            px(if v.notch { 11.0 } else { 24.0 }),
            if v.contrast {
                COLORREF(0x0006_0403)
            } else {
                COLORREF(0x003d_3440)
            },
        );
        label(dc, "Prévia da ilha", sample, px(13.0 * size), FW_SEMIBOLD, TEXT, DT_CENTER);
    }

    fn draw_button(&self, item: &DRAWITEMSTRUCT) {
        let id = item.CtlID as usize;
        let l = Layout::new(self.hwnd);
        let px = |n| l.px(n);
        let dc = item.hDC;
        let r = item.rcItem;
        let focus = item.itemState.0 & ODS_FOCUS.0 != 0 || unsafe { GetFocus() == item.hwndItem };
        let pressed = item.itemState.0 & ODS_SELECTED.0 != 0;
        let inset = |r: RECT, n: i32| RECT {
            left: r.left + n,
            top: r.top + n,
            right: r.right - n,
            bottom: r.bottom - n,
        };
        if let Some(page) = id.checked_sub(CATEGORY_BASE).and_then(|i| PAGES.get(i)) {
            box_fill(dc, r, SIDEBAR);
            let active = id == CATEGORY_BASE + self.page.get();
            if focus || active || pressed {
                rounded(dc, r, px(12.0), if focus { BLUE } else { SELECTED });
                rounded(
                    dc,
                    inset(r, px(2.0).max(1)),
                    px(10.0),
                    if active || pressed { SELECTED } else { SIDEBAR },
                );
            }
            label(
                dc,
                page.0,
                RECT {
                    left: r.left + px(12.0),
                    right: r.right - px(8.0),
                    ..r
                },
                px(14.0),
                FW_SEMIBOLD,
                if active { TEXT } else { MUTED },
                DT_LEFT,
            );
            return;
        }
        let page = &PAGES[self.page.get()];
        let Some(row) = id.checked_sub(ROW_BASE).and_then(|i| page.2.get(i)) else {
            return;
        };
        box_fill(dc, r, BASE);
        rounded(dc, r, px(12.0), if focus { BLUE } else { CARD });
        rounded(dc, inset(r, px(2.0).max(1)), px(10.0), if pressed { SELECTED } else { CARD });
        let v = self.snapshot.borrow();
        let right = r.right - px(176.0);
        label(
            dc,
            row.1,
            RECT {
                left: r.left + px(13.0),
                right,
                bottom: r.top + px(24.0),
                ..r
            },
            px(14.0),
            FW_SEMIBOLD,
            TEXT,
            DT_LEFT,
        );
        label(
            dc,
            row.2,
            RECT {
                left: r.left + px(13.0),
                top: r.top + px(21.0),
                right,
                bottom: r.bottom - px(3.0),
            },
            px(11.5),
            FW_NORMAL,
            MUTED,
            DT_LEFT,
        );
        let value = format!("{}  ›", vitral_core::i18n::tr(v.text(row.0)));
        label(
            dc,
            &value,
            RECT {
                left: right + px(7.0),
                right: r.right - px(13.0),
                ..r
            },
            px(13.0),
            FW_SEMIBOLD,
            BLUE,
            DT_RIGHT,
        );
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let Some(window) = current().filter(|w| w.hwnd == hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        match msg {
            WM_CLOSE => close(),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => window.layout(),
            WM_GETMINMAXINFO => {
                let limits = &mut *(lp.0 as *mut MINMAXINFO);
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let area = crate::sys::monitor_info(monitor).rcWork;
                let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                limits.ptMinTrackSize = POINT {
                    x: ((690.0 * scale) as i32).min((area.right - area.left - 20).max(1)),
                    y: ((530.0 * scale) as i32).min((area.bottom - area.top - 20).max(1)),
                };
            }
            WM_DPICHANGED => {
                let rect = &*(lp.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                window.layout();
            }
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                window.paint(dc);
                let _ = EndPaint(hwnd, &paint);
            }
            WM_TIMER if wp.0 == PREVIEW_TIMER => {
                if window.preview_started.get().is_some_and(|t| t.elapsed().as_millis() >= 190) {
                    window.stop_preview();
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            WM_DRAWITEM if lp.0 != 0 => {
                window.draw_button(&*(lp.0 as *const DRAWITEMSTRUCT));
                return LRESULT(1);
            }
            WM_COMMAND => {
                let id = wp.0 & 0xffff;
                if id == IDCANCEL.0 as usize {
                    close();
                } else if (CATEGORY_BASE..CATEGORY_BASE + PAGES.len()).contains(&id) {
                    window.page.set(id - CATEGORY_BASE);
                    window.layout();
                } else if let Some(row) = id.checked_sub(ROW_BASE).and_then(|i| PAGES[window.page.get()].2.get(i)) {
                    let _ = PostMessageW(Some(window.owner), WM_APP_PREFERENCE, WPARAM(row.0.id()), LPARAM(0));
                }
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
        LRESULT(0)
    }
}
