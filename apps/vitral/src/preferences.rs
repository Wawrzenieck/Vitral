//! Configurações nativas, no mesmo vidro do resto do Vitral (janela de vidro + Direct2D).
//! A janela manda comandos para o mesmo controlador dos menus (`WM_APP_PREFERENCE`).
//! Teclado: setas escolhem, Enter/Espaço mudam, Tab troca entre a lista de páginas e as opções,
//! Ctrl+Tab/PgUp/PgDn trocam de página, Esc fecha.

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::{Ctx, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::text;

pub const WM_APP_PREFERENCE: u32 = WM_APP + 47;
/// `wparam` de `WM_APP_PREFERENCE` quando a janela fechou sozinha (Esc ou X).
pub const CLOSED: usize = usize::MAX;
const WM_MOUSE_LEAVE: u32 = 0x02A3;

// Medidas em DIP (multiplicadas pela escala do monitor).
const W: f32 = 880.0;
const H: f32 = 600.0;
const RADIUS: f32 = 24.0;
const SIDE: f32 = 214.0;
const CX: f32 = 236.0;
const ROWS_TOP: f32 = 104.0;
const ROW_H: f32 = 60.0;
const ROW_GAP: f32 = 8.0;
const PREVIEW_H: f32 = 150.0;
const TAB_TOP: f32 = 84.0;
const TAB_H: f32 = 36.0;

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
    IslandActivities,
    IslandPriority,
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
    Converter,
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
    Flow,
    FlowNew,
    FlowRecipes,
    ClipAge,
    ClipIgnored,
    ClipImages,
    RestoreSettings,
    DeskOrganize,
    DeskDoubleClick,
    DeskMonitors,
    DeskRules,
    WinMonitors,
    DeskTemp,
    DeskEditGroups,
    DeskVirtual,
    TweakRefraction,
    TweakOpacity,
    TweakEdge,
    TweakShine,
    TweakGrain,
    TweakShadow,
    TweakCorners,
    AnimSpeed,
    AnimBounce,
    TweakReset,
    NetMonitor,
    TextExpander,
    TextExpanderEdit,
    RestartPart,
}

/// Página do Vitral Flow (regras e editor vêm do app, não da lista fixa).
pub const FLOW_PAGE: usize = 7;
/// `wparam` de `WM_APP_PREFERENCE` para o Flow: abrir a regra i, ligar/desligar a regra i,
/// mexer no campo j do editor, e o texto do aviso (`lparam` = `Box<String>`).
pub const FLOW_RULE: usize = 1000;
pub const FLOW_SWITCH: usize = 2000;
pub const FLOW_FIELD: usize = 3000;
pub const FLOW_TEXT: usize = 3999;

/// Uma linha montada pelo app (regra na lista ou campo do editor).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlowRow {
    pub title: String,
    pub hint: String,
    /// "Ligado"/"Desligado" vira chave; outro texto vira etiqueta; vazio, só a seta.
    pub value: String,
    /// Caixa de texto (o valor é o texto atual).
    pub text: bool,
}

/// Linha pronta para desenhar (fixa ou do Flow).
struct RowView {
    post: usize,
    title: String,
    hint: String,
    value: String,
    switch: Option<usize>,
    text: bool,
}

struct Row(Action, &'static str, &'static str);
struct Page(&'static str, &'static str, &'static [Row]);

const PAGES: [Page; 12] = [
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
                Action::IslandActivities,
                "Atividades na ilha",
                "Cópias, instalações, downloads, pendrives e bateria dos periféricos.",
            ),
            Row(
                Action::IslandPriority,
                "Prioridade das atividades",
                "O que aparece primeiro. Shift + rodinha troca; botão do meio fixa.",
            ),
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
            Row(
                Action::Converter,
                "Conversor de arquivos",
                "Ctrl+Alt+C, botão direito do Explorer ou soltar na ilha.",
            ),
            Row(Action::ClipAge, "Apagar cópias antigas", "O histórico esquece sozinho o que não foi fixado."),
            Row(Action::ClipIgnored, "Apps ignorados no histórico", "Ctrl+I numa cópia ignora o app. Clique para limpar a lista."),
            Row(Action::ClipImages, "Guardar imagens copiadas", "Prints e imagens também entram no histórico."),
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
        "Vitral Flow",
        "Automações sem programação: Quando → Se → Então.",
        &[
            Row(Action::Flow, "Vitral Flow", "Desligado, nenhuma automação fica esperando avisos."),
            Row(Action::FlowNew, "Nova automação", "Escolha o Quando, o Se e até três ações."),
            Row(Action::FlowRecipes, "Restaurar as receitas prontas", "Traz de volta os exemplos da lista, desligados."),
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
            Row(Action::DeskOrganize, "Organizar os ícones por tipo", "Pastas, atalhos, documentos, imagens... em colunas. \"voltar ícones\" na busca desfaz."),
            Row(Action::DeskDoubleClick, "Clique duplo esconde os ícones", "Num espaço vazio da área de trabalho; outro clique duplo mostra de novo."),
            Row(Action::DeskMonitors, "Ícones no lugar ao reconectar monitores", "Guarda o arranjo de cada combinação de monitores e devolve quando ela volta."),
            Row(Action::WinMonitors, "Janelas no lugar ao reconectar monitores", "Quando um monitor volta, cada janela volta para onde estava nele."),
            Row(Action::DeskRules, "Arquivos novos vão para o grupo do tipo deles", "Um .pdf novo vai para Documentos, uma foto para Imagens. Precisa dos grupos (organizar)."),
            Row(Action::DeskTemp, "Área temporária", "Pasta na área de trabalho: o que ficar lá mais de 7 dias vai para a Lixeira."),
            Row(Action::DeskEditGroups, "Mover ou mudar o tamanho dos grupos", "Arraste os grupos e as bordas; os ícones de dentro vão junto. Esc termina."),
            Row(Action::DeskVirtual, "Novo grupo virtual", "Painel de atalhos para programas e pastas de qualquer lugar. Arraste para dentro."),
        ],
    ),
    Page(
        "Editor visual",
        "Mude e veja na hora no dock, na barra e na ilha. Vale por cima de qualquer tema.",
        &[
            Row(Action::TweakRefraction, "Refração", "Quanto o vidro entorta o fundo nas bordas."),
            Row(Action::TweakOpacity, "Transparência", "Quanto da cor do tema cobre o fundo."),
            Row(Action::TweakEdge, "Borda", "O brilho fino em volta do vidro."),
            Row(Action::TweakShine, "Reflexos", "As duas luzes e o reflexo que segue o mouse."),
            Row(Action::TweakGrain, "Granulação", "Textura de grão, como vidro jateado."),
            Row(Action::TweakShadow, "Sombras", "A sombra embaixo do dock, da barra e dos painéis."),
            Row(Action::TweakCorners, "Cantos", "Mais retos ou mais arredondados."),
            Row(Action::AnimSpeed, "Velocidade das animações", "Abrir, fechar, ampliar e deslizar."),
            Row(Action::AnimBounce, "Elasticidade", "Quanto as animações passam do ponto e voltam."),
            Row(Action::TweakReset, "Voltar ao padrão", "Desfaz todos os ajustes desta página."),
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
            Row(Action::Language, "Idioma", "Português, English, Español, Français, Italiano, Русский, 日本語 ou 简体中文."),
            Row(Action::Theme, "Tema", "Preto, Vidro, Vidro Líquido, Acrílico ou Suave."),
            Row(Action::Mode, "Modo claro ou escuro", "Segue o Windows ou fica fixo."),
            Row(Action::Accent, "Cor de destaque", "Tirada do papel de parede ou a do Windows."),
            Row(Action::NetMonitor, "Avisar quando a internet cair", "O Windows avisa quando a conexão cai ou volta; sem gastar dados."),
            Row(Action::TextExpander, "Expansor de texto", "Digite ;obg e vira \"Muito obrigado!\". Lê o teclado só enquanto ligado; nada é salvo."),
            Row(Action::TextExpanderEdit, "Editar abreviações", "Abre a lista no Bloco de Notas. Salve e ela vale na hora."),
            Row(Action::Usage, "Central de saúde", "Memória, CPU, histórico de 24 h, aberturas, erros, partes lentas e diagnóstico do vidro."),
            Row(Action::RestartPart, "Reiniciar uma parte", "Dock, barra, vidro, busca ou celular, sem fechar o resto."),
            Row(Action::Export, "Exportar configurações", "Guarda uma cópia de tudo num arquivo."),
            Row(Action::Import, "Importar configurações", "Volta as configurações de uma cópia."),
            Row(Action::RestoreSettings, "Configurações anteriores", "Volta para a cópia automática de um dia anterior (o Vitral guarda 7)."),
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
    /// Regras do Flow (lista) e, quando uma está aberta, os campos do editor.
    pub flow: Vec<FlowRow>,
    pub flow_editor: Option<Vec<FlowRow>>,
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


/// Ícone (Segoe MDL2) de cada página, na ordem de `PAGES`.
const PAGE_ICONS: [&str; 11] = ["\u{E790}", "\u{E8D6}", "\u{E8A9}", "\u{E7C4}", "\u{E765}", "\u{E943}", "\u{E8EA}", "\u{E945}", "\u{E7F4}", "\u{E81E}", "\u{E713}"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    Tab(usize),
    Row(usize),
    /// A chave de liga/desliga de uma regra do Flow.
    Switch(usize),
    /// A caixa de texto do editor do Flow.
    Text,
    Close,
}

struct Prefs {
    win: GlassWin,
    owner: HWND,
    dwrite: IDWriteFactory,
    h1: IDWriteTextFormat,
    brand: IDWriteTextFormat,
    page: usize,
    /// Opção escolhida pelo teclado (na página atual).
    row: usize,
    /// O teclado está na lista de páginas (e não nas opções).
    in_tabs: bool,
    /// Mostra o contorno de foco (só depois de usar o teclado).
    keys: bool,
    hover: Option<Hit>,
    press: Option<Hit>,
    mouse: Option<(f32, f32)>,
    hits: Vec<(Hit, D2D_RECT_F)>,
    scroll: f32,
    snapshot: Snapshot,
    preview_started: Option<Instant>,
    preview_from: f32,
    dirty: bool,
    tracking: bool,
    /// Texto do aviso personalizado (editor do Flow) e se está sendo digitado.
    edit: crate::textedit::TextEdit,
    editing: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Prefs>> = const { RefCell::new(None) };
}

fn fonts(dwrite: &IDWriteFactory, s: f32) -> windows_core::Result<(IDWriteTextFormat, IDWriteTextFormat)> {
    let ui = w!("Segoe UI");
    Ok((
        text::format(dwrite, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 26.0 * s, DWRITE_TEXT_ALIGNMENT_LEADING)?,
        text::format(dwrite, ui, DWRITE_FONT_WEIGHT_SEMI_BOLD, 21.0 * s, DWRITE_TEXT_ALIGNMENT_LEADING)?,
    ))
}

/// Largura do texto em pixels.
fn measure(dwrite: &IDWriteFactory, fmt: &IDWriteTextFormat, t: &str) -> f32 {
    let wide: Vec<u16> = t.encode_utf16().collect();
    unsafe {
        dwrite
            .CreateTextLayout(&wide, fmt, 10_000.0, 100.0)
            .and_then(|l| {
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
            })
            .unwrap_or(t.chars().count() as f32 * 7.0)
    }
}

/// Abre (ou traz para a frente) as Configurações no monitor do mouse.
pub fn open(gpu: &Gpu, owner: HWND, prints: bool, snapshot: Snapshot) -> windows_core::Result<()> {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOW);
            let _ = SetForegroundWindow(h);
        }
        return Ok(());
    }
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let area = crate::sys::monitor_info(hmon).rcWork;
    let s = crate::sys::monitor_scale(hmon);
    let w = ((W * s) as i32).min(area.right - area.left - 24);
    let h = ((H * s) as i32).min(area.bottom - area.top - 24);
    let left = (area.left + area.right - w) / 2;
    let top = (area.top + area.bottom - h) / 2;
    let mut params = panel_params(RADIUS);
    params.tint = [0.035, 0.04, 0.055, 0.8];
    params.cursor_radius = 140.0;
    params.cursor_intensity = 0.07;
    let mut win = GlassWin::new(gpu, RECT { left, top, right: left + w, bottom: top + h }, s, true, prints, params)?;
    win.set_topmost(false);
    let (h1, brand) = fonts(&gpu.dwrite, s)?;
    win.show(true);
    unsafe {
        let _ = SetForegroundWindow(win.hwnd);
        let _ = SetFocus(Some(win.hwnd));
    }
    let p = Prefs {
        win,
        owner,
        dwrite: gpu.dwrite.clone(),
        h1,
        brand,
        page: 0,
        row: 0,
        in_tabs: true,
        keys: false,
        hover: None,
        press: None,
        mouse: None,
        hits: Vec::new(),
        scroll: 0.0,
        snapshot,
        preview_started: None,
        preview_from: 1.0,
        dirty: true,
        tracking: false,
        edit: crate::textedit::TextEdit::new("Texto do aviso", false),
        editing: false,
    };
    OPEN.with(|o| *o.borrow_mut() = Some(p));
    Ok(())
}

/// Fecha (a janela some e a memória dela volta).
pub fn close() {
    // Tira primeiro: destruir a janela manda mensagens para ela mesma.
    let p = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.take()));
    drop(p);
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn hwnd() -> Option<HWND> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|p| p.win.hwnd)))
}

/// Retângulo na tela (a captura do fundo usa).
pub fn screen_rect() -> Option<RECT> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|p| p.win.rect)))
}

pub fn dirty() -> bool {
    OPEN.with(|o| o.try_borrow().ok().is_some_and(|g| g.as_ref().is_some_and(|p| p.dirty)))
}

pub fn invalidate() {
    with(|p| p.dirty = true);
}

/// O fundo atrás da janela mudou.
pub fn mark_bg_dirty() {
    with(|p| {
        p.win.bg_dirty = true;
        p.dirty = true;
    });
}

/// O idioma mudou: só redesenhar (os textos são traduzidos ao desenhar).
pub fn relabel() {
    invalidate();
}

fn with(f: impl FnOnce(&mut Prefs)) {
    OPEN.with(|o| {
        if let Ok(mut g) = o.try_borrow_mut() {
            if let Some(p) = g.as_mut() {
                f(p);
            }
        }
    });
}

pub fn sync(snapshot: Snapshot) {
    with(|p| {
        let before = p.preview_size();
        let old = std::mem::replace(&mut p.snapshot, snapshot);
        if old.flow_editor.is_some() != p.snapshot.flow_editor.is_some() {
            // Abriu ou fechou o editor: começa do alto.
            p.page = FLOW_PAGE;
            p.row = 0;
            p.scroll = 0.0;
            p.editing = false;
        }
        if !p.editing {
            let text = p.snapshot.flow_editor.as_ref().and_then(|e| e.iter().find(|r| r.text)).map(|r| r.value.clone());
            if let Some(text) = text {
                p.edit.set(&text);
            }
        }
        let new = &p.snapshot;
        if !new.reduced && (old.scale != new.scale || old.notch != new.notch || old.reduced) {
            p.preview_from = if old.reduced { before * 0.88 } else { before };
            p.preview_started = Some(Instant::now());
        } else if new.reduced {
            p.preview_started = None;
        }
        p.dirty = true;
    });
}

/// Desenha, se precisar. Erro: fecha a janela (o resto do Vitral segue).
pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality) {
    let failed = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return false };
        let Some(p) = g.as_mut() else { return false };
        if !p.dirty {
            return false;
        }
        match p.frame(gpu, capture, quality) {
            Ok(()) => false,
            Err(e) => {
                log::warn!("configurações: erro ao desenhar ({e})");
                true
            }
        }
    });
    if failed {
        close();
    }
}

/// Mensagens da janela. `None`: o Windows trata.
pub fn handle(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let mut want_close = false;
    let mut owner = None;
    let r = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return None };
        let p = g.as_mut()?;
        owner = Some(p.owner);
        let (r, close) = p.handle(msg, wp, lp);
        want_close = close;
        r
    });
    if want_close {
        close();
        if let Some(owner) = owner {
            unsafe {
                let _ = PostMessageW(Some(owner), WM_APP_PREFERENCE, WPARAM(CLOSED), LPARAM(0));
            }
        }
        return Some(LRESULT(0));
    }
    r
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Valor de liga/desliga (vira uma chave em vez de texto).
fn toggle_of(v: &str) -> Option<bool> {
    match v {
        "Ligado" => Some(true),
        "Desligado" => Some(false),
        _ => None,
    }
}

impl Prefs {
    fn s(&self) -> f32 {
        self.win.scale
    }

    fn rows(&self) -> Vec<RowView> {
        let editor = self.snapshot.flow_editor.as_ref().filter(|_| self.page == FLOW_PAGE);
        if let Some(ed) = editor {
            return ed
                .iter()
                .enumerate()
                .map(|(j, r)| RowView { post: FLOW_FIELD + j, title: r.title.clone(), hint: r.hint.clone(), value: r.value.clone(), switch: None, text: r.text })
                .collect();
        }
        let mut v: Vec<RowView> = PAGES[self.page]
            .2
            .iter()
            .map(|r| RowView { post: r.0.id(), title: r.1.to_string(), hint: r.2.to_string(), value: self.snapshot.text(r.0).to_string(), switch: None, text: false })
            .collect();
        if self.page == FLOW_PAGE {
            v.extend(self.snapshot.flow.iter().enumerate().map(|(i, r)| RowView {
                post: FLOW_RULE + i,
                title: r.title.clone(),
                hint: r.hint.clone(),
                value: r.value.clone(),
                switch: Some(FLOW_SWITCH + i),
                text: false,
            }));
        }
        v
    }

    fn post(&self, id: usize, lp: isize) {
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_APP_PREFERENCE, WPARAM(id), LPARAM(lp));
        }
    }

    /// Termina de digitar o aviso: manda o texto ao app.
    fn commit_text(&mut self) {
        if !self.editing {
            return;
        }
        self.editing = false;
        let b = Box::into_raw(Box::new(self.edit.text.clone()));
        unsafe {
            if PostMessageW(Some(self.owner), WM_APP_PREFERENCE, WPARAM(FLOW_TEXT), LPARAM(b as isize)).is_err() {
                drop(Box::from_raw(b));
            }
        }
        self.dirty = true;
    }

    fn has_preview(&self) -> bool {
        self.page <= 1
    }

    fn content_h(&self) -> f32 {
        let n = self.rows().len() as f32;
        let mut h = n * (ROW_H + ROW_GAP) - ROW_GAP;
        if self.has_preview() {
            h += ROW_GAP + PREVIEW_H;
        }
        h
    }

    fn view_h(&self) -> f32 {
        let (_, hp) = self.win.size_px();
        hp / self.s() - ROWS_TOP - 18.0
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h() - self.view_h()).max(0.0)
    }

    fn set_scroll(&mut self, v: f32) {
        let v = v.clamp(0.0, self.max_scroll());
        if (v - self.scroll).abs() > 0.1 {
            self.scroll = v;
            self.dirty = true;
        }
    }

    /// Rola até a opção escolhida ficar à mostra.
    fn ensure_visible(&mut self) {
        let top = self.row as f32 * (ROW_H + ROW_GAP);
        let bottom = top + ROW_H;
        let view = self.view_h();
        if top < self.scroll {
            self.set_scroll(top);
        } else if bottom > self.scroll + view {
            self.set_scroll(bottom - view);
        }
    }

    fn set_page(&mut self, page: usize) {
        if page != self.page {
            self.page = page;
            self.row = 0;
            self.scroll = 0.0;
            self.hover = None;
        }
        self.dirty = true;
    }

    fn activate(&mut self, row: usize) {
        if let Some(r) = self.rows().get(row) {
            self.row = row;
            if r.text {
                self.editing = true;
            } else {
                self.post(r.post, 0);
            }
            self.dirty = true;
        }
    }

    fn preview_size(&self) -> f32 {
        let target = self.snapshot.scale;
        self.preview_started.map_or(target, |start| {
            let t = (start.elapsed().as_secs_f32() / 0.18).clamp(0.0, 1.0);
            self.preview_from + (target - self.preview_from) * (1.0 - (1.0 - t).powi(3))
        })
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits.iter().rev().find(|(_, r)| inside(r, x, y)).map(|(h, _)| *h)
    }

    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> (Option<LRESULT>, bool) {
        let pt = || ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_ACTIVATE as isize)), false),
            WM_NCHITTEST => {
                // Arrastar pelo alto da janela (fora dos botões).
                let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
                unsafe {
                    let _ = ScreenToClient(self.win.hwnd, &mut p);
                }
                let (x, y) = (p.x as f32, p.y as f32);
                if y < 72.0 * self.s() && self.hit(x, y).is_none() {
                    return (Some(LRESULT(HTCAPTION as isize)), false);
                }
                (Some(LRESULT(HTCLIENT as isize)), false)
            }
            WM_MOVE => {
                let mut r = RECT::default();
                unsafe {
                    let _ = GetWindowRect(self.win.hwnd, &mut r);
                }
                if r != self.win.rect {
                    self.win.rect = r;
                    self.win.bg_dirty = true;
                    self.dirty = true;
                }
                (Some(LRESULT(0)), false)
            }
            WM_ACTIVATE => {
                self.dirty = true;
                (None, false)
            }
            WM_MOUSEMOVE => {
                let (x, y) = pt();
                if !self.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.win.hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                    self.tracking = true;
                }
                let h = self.hit(x, y);
                if h != self.hover {
                    self.hover = h;
                    self.dirty = true;
                }
                // O brilho do vidro segue o mouse.
                if self.mouse.is_none_or(|(mx, my)| (mx - x).abs() + (my - y).abs() > 6.0) {
                    self.mouse = Some((x, y));
                    self.dirty = true;
                }
                (Some(LRESULT(0)), false)
            }
            WM_MOUSE_LEAVE => {
                self.tracking = false;
                self.hover = None;
                self.mouse = None;
                self.press = None;
                self.dirty = true;
                (Some(LRESULT(0)), false)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pt();
                self.press = self.hit(x, y);
                if self.press != Some(Hit::Text) {
                    self.commit_text();
                }
                self.keys = false;
                self.dirty = true;
                (Some(LRESULT(0)), false)
            }
            WM_LBUTTONUP => {
                let (x, y) = pt();
                let h = self.hit(x, y);
                let pressed = self.press.take();
                self.dirty = true;
                if h.is_none() || h != pressed {
                    return (Some(LRESULT(0)), false);
                }
                match h {
                    Some(Hit::Close) => return (Some(LRESULT(0)), true),
                    Some(Hit::Tab(i)) => {
                        self.in_tabs = true;
                        self.set_page(i);
                    }
                    Some(Hit::Row(i)) => {
                        self.in_tabs = false;
                        self.activate(i);
                    }
                    Some(Hit::Switch(i)) => {
                        self.in_tabs = false;
                        self.row = i;
                        if let Some(id) = self.rows().get(i).and_then(|r| r.switch) {
                            self.post(id, 0);
                        }
                    }
                    Some(Hit::Text) => {
                        self.in_tabs = false;
                        self.editing = true;
                    }
                    None => {}
                }
                (Some(LRESULT(0)), false)
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
                let v = self.scroll - delta * 64.0;
                self.set_scroll(v);
                (Some(LRESULT(0)), false)
            }
            WM_KEYDOWN if self.editing => {
                self.dirty = true;
                match wp.0 {
                    0x0D | 0x1B => self.commit_text(),
                    vk => {
                        let _ = self.edit.key(vk as u16, self.win.hwnd);
                    }
                }
                (Some(LRESULT(0)), false)
            }
            WM_CHAR if self.editing => {
                if let Some(ch) = char::from_u32(wp.0 as u32) {
                    if self.edit.char(ch) {
                        self.dirty = true;
                    }
                }
                (Some(LRESULT(0)), false)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let n_pages = PAGES.len();
                let prev = (self.page + n_pages - 1) % n_pages;
                let next = (self.page + 1) % n_pages;
                self.keys = true;
                self.dirty = true;
                match wp.0 {
                    0x1B => return (Some(LRESULT(0)), true),
                    0x09 if ctrl => self.set_page(if shift { prev } else { next }),
                    0x09 => self.in_tabs = !self.in_tabs,
                    0x21 => self.set_page(prev),
                    0x22 => self.set_page(next),
                    0x26 | 0x28 => {
                        let up = wp.0 == 0x26;
                        if self.in_tabs {
                            self.set_page(if up { prev } else { next });
                        } else {
                            let n = self.rows().len();
                            if n > 0 {
                                self.row = if up { (self.row + n - 1) % n } else { (self.row + 1) % n };
                                self.ensure_visible();
                            }
                        }
                    }
                    0x25 => self.in_tabs = true,
                    0x27 => self.in_tabs = false,
                    0x0D | 0x20 => {
                        if self.in_tabs {
                            self.in_tabs = false;
                        } else {
                            let row = self.row;
                            self.activate(row);
                        }
                    }
                    _ => return (None, false),
                }
                (Some(LRESULT(0)), false)
            }
            WM_SETCURSOR => {
                unsafe {
                    if let Ok(c) = LoadCursorW(None, if self.hover.is_some() { IDC_HAND } else { IDC_ARROW }) {
                        SetCursor(Some(c));
                    }
                }
                (Some(LRESULT(1)), false)
            }
            WM_CLOSE => (Some(LRESULT(0)), true),
            _ => (None, false),
        }
    }

    fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let s = self.s();
        let (wp, hp) = self.win.size_px();
        let shape = ShapeRect { x: 0.0, y: 0.0, w: wp, h: hp };
        let animating = self.preview_started.is_some_and(|t| t.elapsed().as_millis() < 200);
        if !animating {
            self.preview_started = None;
        }
        // Tudo o que o desenho lê, separado da janela (que o vidro precisa mutável).
        let max = self.max_scroll();
        let view_h = self.view_h();
        let content_h = self.content_h();
        let psize = self.preview_size();
        let has_preview = self.has_preview();
        let (page_i, hover, press, keys, in_tabs, row_i, scroll) = (self.page, self.hover, self.press, self.keys, self.in_tabs, self.row, self.scroll);
        let active = unsafe { GetForegroundWindow() } == self.win.hwnd;
        let cursor = self.mouse;
        let snapshot = &self.snapshot;
        let rows = self.rows();
        let editing = self.editing;
        let edit = &mut self.edit;
        let (h1, brand, dwrite) = (&self.h1, &self.brand, &self.dwrite);
        let mut hits: Vec<(Hit, D2D_RECT_F)> = Vec::new();
        // Chaves das regras: por cima das linhas (o clique na chave não abre o editor).
        let mut switches: Vec<(Hit, D2D_RECT_F)> = Vec::new();
        let draw = |c: &Ctx| {
            let d2d = c.d2d;
            let stroke = |r: D2D_RECT_F, radius: f32, width: f32| unsafe {
                d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, c.brush, width, None);
            };
            let (ar, ag, ab) = crate::appearance::accent();
            let light = crate::appearance::light();
            // Destaque mais claro para texto sobre o vidro escuro (mais escuro no modo claro).
            let accent_text = |a: f32| {
                if light {
                    c.color(ar * 0.7, ag * 0.7, ab * 0.7, a);
                } else {
                    c.color(ar + (1.0 - ar) * 0.4, ag + (1.0 - ag) * 0.4, ab + (1.0 - ab) * 0.4, a);
                }
            };
            // Brilho fino na borda (luz batendo no vidro).
            c.white(0.12);
            stroke(rect(0.5 * s, 0.5 * s, wp - s, hp - s), RADIUS * s, 1.0 * s);

            // --- barra lateral ---
            let side = rect(10.0 * s, 10.0 * s, (SIDE - 10.0) * s, hp - 20.0 * s);
            c.white(0.045);
            c.fill_round(side, (RADIUS - 8.0) * s);
            c.white(0.07);
            stroke(side, (RADIUS - 8.0) * s, 1.0 * s);
            // Marca: engrenagem num círculo de destaque + nome.
            let badge = rect(24.0 * s, 26.0 * s, 34.0 * s, 34.0 * s);
            c.accent(0.9);
            c.fill_round(badge, 17.0 * s);
            c.color(1.0, 1.0, 1.0, 0.97);
            text::draw(d2d, &c.fonts.icon_big, c.brush, "\u{E713}", badge);
            c.white(0.95);
            text::draw(d2d, brand, c.brush, "Vitral", rect(68.0 * s, 22.0 * s, 130.0 * s, 26.0 * s));
            c.white(0.5);
            text::draw(d2d, &c.fonts.small, c.brush, "Configurações", rect(69.0 * s, 46.0 * s, 130.0 * s, 16.0 * s));
            for (i, page) in PAGES.iter().enumerate() {
                let r = rect(20.0 * s, (TAB_TOP + i as f32 * (TAB_H + 4.0)) * s, (SIDE - 30.0) * s, TAB_H * s);
                if r.bottom > hp - 34.0 * s {
                    break;
                }
                let sel = i == page_i;
                if sel {
                    c.white(0.13);
                    c.fill_round(r, 11.0 * s);
                    c.white(0.10);
                    stroke(r, 11.0 * s, 1.0 * s);
                    c.accent(1.0);
                    c.fill_round(rect(r.left + 6.0 * s, r.top + 10.0 * s, 3.0 * s, TAB_H * s - 20.0 * s), 1.5 * s);
                } else if hover == Some(Hit::Tab(i)) {
                    c.white(if press == Some(Hit::Tab(i)) { 0.10 } else { 0.06 });
                    c.fill_round(r, 11.0 * s);
                }
                if keys && in_tabs && sel && active {
                    c.accent(0.9);
                    stroke(r, 11.0 * s, 1.5 * s);
                }
                if sel {
                    accent_text(1.0);
                } else {
                    c.white(0.6);
                }
                text::draw(d2d, &c.fonts.icon, c.brush, PAGE_ICONS[i], rect(r.left + 14.0 * s, r.top, 20.0 * s, TAB_H * s));
                c.white(if sel { 0.97 } else { 0.72 });
                text::draw(d2d, if sel { &c.fonts.title } else { &c.fonts.body }, c.brush, page.0, rect(r.left + 42.0 * s, r.top, r.right - r.left - 48.0 * s, TAB_H * s));
                hits.push((Hit::Tab(i), r));
            }
            c.white(0.32);
            text::draw(d2d, &c.fonts.small, c.brush, concat!("Vitral ", env!("CARGO_PKG_VERSION")), rect(24.0 * s, hp - 34.0 * s, 160.0 * s, 16.0 * s));

            // --- cabeçalho ---
            let page = &PAGES[page_i];
            let right = wp - 22.0 * s;
            c.white(0.97);
            text::draw(d2d, h1, c.brush, page.0, rect(CX * s, 22.0 * s, right - CX * s - 50.0 * s, 36.0 * s));
            c.white(0.55);
            text::draw(d2d, &c.fonts.body, c.brush, page.1, rect(CX * s + 1.0, 60.0 * s, right - CX * s - 50.0 * s, 20.0 * s));
            // Fechar: círculo de vidro com X (vermelho ao passar o mouse).
            let close = rect(wp - 52.0 * s, 22.0 * s, 30.0 * s, 30.0 * s);
            if hover == Some(Hit::Close) {
                c.color(0.9, 0.25, 0.25, if press == Some(Hit::Close) { 0.95 } else { 0.8 });
                c.fill_round(close, 15.0 * s);
                c.color(1.0, 1.0, 1.0, 1.0);
            } else {
                c.white(0.08);
                c.fill_round(close, 15.0 * s);
                c.white(0.75);
            }
            text::draw(d2d, &c.fonts.small_icon, c.brush, "\u{E8BB}", close);
            hits.push((Hit::Close, close));

            // --- opções (rolam se não couberem) ---
            let view = rect(CX * s - 4.0 * s, ROWS_TOP * s - 6.0 * s, right - CX * s + 8.0 * s, hp - ROWS_TOP * s - 12.0 * s);
            unsafe { d2d.PushAxisAlignedClip(&view, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
            let mut y = ROWS_TOP * s - scroll * s;
            for (i, row) in rows.iter().enumerate() {
                let r = rect(CX * s, y, right - CX * s, ROW_H * s);
                y += (ROW_H + ROW_GAP) * s;
                if r.bottom < view.top || r.top > view.bottom {
                    continue;
                }
                let over = hover == Some(Hit::Row(i));
                c.white(if press == Some(Hit::Row(i)) { 0.14 } else if over { 0.10 } else { 0.06 });
                c.fill_round(r, 16.0 * s);
                c.white(if over { 0.15 } else { 0.08 });
                stroke(r, 16.0 * s, 1.0 * s);
                if keys && !in_tabs && row_i == i && active {
                    c.accent(0.95);
                    stroke(r, 16.0 * s, 2.0 * s);
                }
                let value = row.value.as_str();
                // Valor à direita: caixa de texto, chave (liga/desliga) ou etiqueta com seta.
                let toggle = if row.text { None } else { toggle_of(value) };
                let ctrl_w = match toggle {
                    _ if row.text => {
                        let fw = (300.0 * s).min((r.right - r.left) * 0.55);
                        let fr = rect(r.right - 16.0 * s - fw, r.top + 13.0 * s, fw, ROW_H * s - 26.0 * s);
                        edit.draw(c, dwrite, &c.fonts.body, fr, editing && active, hover == Some(Hit::Text));
                        if fr.bottom > view.top && fr.top < view.bottom {
                            hits.push((Hit::Text, fr));
                        }
                        fw + 16.0 * s
                    }
                    Some(on) => {
                        let (tw, th) = (44.0 * s, 24.0 * s);
                        let t = rect(r.right - 18.0 * s - tw, (r.top + r.bottom - th) * 0.5, tw, th);
                        if row.switch.is_some() && t.bottom > view.top && t.top < view.bottom {
                            switches.push((Hit::Switch(i), rect(t.left - 8.0 * s, t.top - 8.0 * s, tw + 16.0 * s, th + 16.0 * s)));
                        }
                        if on {
                            c.accent(0.95);
                            c.fill_round(t, th * 0.5);
                        } else {
                            c.white(0.14);
                            c.fill_round(t, th * 0.5);
                            c.white(0.2);
                            stroke(t, th * 0.5, 1.0 * s);
                        }
                        let k = th - 6.0 * s;
                        let kx = if on { t.right - 3.0 * s - k } else { t.left + 3.0 * s };
                        c.color(1.0, 1.0, 1.0, if on { 1.0 } else { 0.85 });
                        c.fill_round(rect(kx, t.top + 3.0 * s, k, k), k * 0.5);
                        tw + 18.0 * s
                    }
                    None => {
                        let label = vitral_core::i18n::tr(value).into_owned();
                        let lw = measure(dwrite, &c.fonts.button, &label).min(220.0 * s);
                        let ch = 26.0 * s;
                        let cw = lw + 40.0 * s;
                        let chip = rect(r.right - 16.0 * s - cw, (r.top + r.bottom - ch) * 0.5, cw, ch);
                        if !label.is_empty() {
                            c.accent(if over { 0.28 } else { 0.18 });
                            c.fill_round(chip, ch * 0.5);
                            accent_text(1.0);
                            text::draw(d2d, &c.fonts.button, c.brush, &label, rect(chip.left + 12.0 * s, chip.top, lw + 4.0 * s, ch));
                        }
                        accent_text(0.9);
                        text::draw(d2d, &c.fonts.small_icon, c.brush, "\u{E76C}", rect(chip.right - 24.0 * s, chip.top, 14.0 * s, ch));
                        cw + 16.0 * s
                    }
                };
                let tw = r.right - r.left - 36.0 * s - ctrl_w;
                c.white(0.96);
                text::draw(d2d, &c.fonts.title, c.brush, &row.title, rect(r.left + 18.0 * s, r.top + 9.0 * s, tw, 22.0 * s));
                c.white(0.56);
                text::draw(d2d, &c.fonts.small, c.brush, &row.hint, rect(r.left + 18.0 * s, r.top + 32.0 * s, tw, 18.0 * s));
                // Só a parte visível recebe clique.
                let clip = D2D_RECT_F { top: r.top.max(view.top), bottom: r.bottom.min(view.bottom), ..r };
                if clip.bottom > clip.top {
                    hits.push((Hit::Row(i), clip));
                }
            }
            // Prévia da ilha (Aparência e Ilha), no fim da lista.
            if has_preview {
                let card = rect(CX * s, y, right - CX * s, PREVIEW_H * s);
                if card.bottom > view.top && card.top < view.bottom {
                    draw_preview(c, card, snapshot, psize);
                }
            }
            unsafe { d2d.PopAxisAlignedClip() };
            // Barrinha de rolagem quando há mais do que cabe.
            if max > 0.5 {
                let track = view.bottom - view.top - 16.0 * s;
                let th = track * (view_h / content_h).clamp(0.1, 1.0);
                let ty = view.top + 8.0 * s + (track - th) * (scroll / max);
                c.white(0.25);
                c.fill_round(rect(right + 4.0 * s, ty, 3.0 * s, th), 1.5 * s);
            }
        };
        let result = self.win.draw(gpu, capture, quality, shape, cursor, draw);
        hits.extend(switches);
        self.hits = hits;
        self.dirty = animating;
        result
    }
}

/// Prévia da ilha: uma "tela" pequena com a ilha no tamanho e no formato escolhidos.
fn draw_preview(c: &Ctx, card: D2D_RECT_F, v: &Snapshot, size: f32) {
    let s = c.scale;
    let d2d = c.d2d;
    c.white(0.05);
    c.fill_round(card, 18.0 * s);
    c.white(0.08);
    unsafe {
        d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: card, radiusX: 18.0 * s, radiusY: 18.0 * s }, c.brush, 1.0 * s, None);
    }
    let screen = rect(card.left + 16.0 * s, card.top + 14.0 * s, card.right - card.left - 32.0 * s, card.bottom - card.top - 28.0 * s);
    c.accent(0.22);
    c.fill_round(screen, 12.0 * s);
    c.white(0.05);
    c.fill_round(rect(screen.left, screen.top + (screen.bottom - screen.top) * 0.55, screen.right - screen.left, (screen.bottom - screen.top) * 0.45), 12.0 * s);
    let (w, h) = (172.0 * size * s, 32.0 * size * s);
    let cx = (screen.left + screen.right) * 0.5;
    let y = screen.top + if v.notch { 0.0 } else { 10.0 * s };
    let pill = rect(cx - w * 0.5, y, w, h);
    c.color(0.02, 0.02, 0.03, if v.contrast { 0.98 } else { 0.86 });
    c.fill_round(pill, if v.notch { 11.0 * s } else { h * 0.5 });
    c.color(1.0, 1.0, 1.0, 0.9);
    text::draw(d2d, &c.fonts.button, c.brush, "Prévia da ilha", pill);
}
