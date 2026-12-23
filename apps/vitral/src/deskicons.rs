//! Ícones da área de trabalho: ler e mudar a posição pela interface pública do Explorer
//! (`IShellWindows` → `IShellBrowser` → `IFolderView`), sem injetar nada no Explorer.
//!
//! Usado por: organizar por tipo, guardar e voltar o arranjo (por combinação de monitores),
//! esconder e mostrar os ícones e os grupos de vidro.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, w};

#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// Caminho completo (ou o nome de análise do Explorer, para "Este Computador" e afins).
    pub path: String,
    pub pos: POINT,
}

fn view() -> Option<IFolderView> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
        let root = VARIANT::default();
        let mut hwnd = 0i32;
        let disp = windows.FindWindowSW(&loc, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?;
        let sp: IServiceProvider = disp.cast().ok()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
        let view = browser.QueryActiveShellView().ok()?;
        view.cast().ok()
    }
}

fn name_of(folder: &IShellFolder, pidl: *const ITEMIDLIST) -> String {
    unsafe {
        let mut s = STRRET::default();
        if folder.GetDisplayNameOf(pidl, SHGDN_FORPARSING, &mut s).is_err() {
            return String::new();
        }
        let mut out = windows::core::PWSTR::null();
        if StrRetToStrW(&mut s, Some(pidl), &mut out).is_err() || out.is_null() {
            return String::new();
        }
        let text = out.to_string().unwrap_or_default();
        CoTaskMemFree(Some(out.0 as *const _));
        text
    }
}

/// Os ícones e onde estão (coordenadas da área de trabalho do Explorer, em pixels).
pub fn list() -> Vec<Icon> {
    let Some(v) = view() else { return Vec::new() };
    unsafe {
        let Ok(folder) = v.GetFolder::<IShellFolder>() else { return Vec::new() };
        let n = v.ItemCount(SVGIO_ALLVIEW).unwrap_or(0);
        let mut out = Vec::with_capacity(n.max(0) as usize);
        for i in 0..n {
            let Ok(pidl) = v.Item(i) else { continue };
            let pos = v.GetItemPosition(pidl).unwrap_or_default();
            out.push(Icon { path: name_of(&folder, pidl), pos });
            CoTaskMemFree(Some(pidl as *const _));
        }
        out
    }
}

/// Distância entre ícones (largura e altura de uma célula da grade).
pub fn spacing() -> (i32, i32) {
    let Some(v) = view() else { return (76, 100) };
    let mut p = POINT::default();
    unsafe {
        let _ = v.GetSpacing(&mut p);
    }
    if p.x <= 0 || p.y <= 0 { (76, 100) } else { (p.x, p.y) }
}

/// "Organizar automaticamente" do Explorer ligado? (Aí ele não deixa pôr os ícones onde queremos.)
pub fn auto_arrange() -> bool {
    let Some(v) = view() else { return false };
    unsafe {
        let Ok(fv2) = v.cast::<IFolderView2>() else { return false };
        fv2.GetCurrentFolderFlags().is_ok_and(|f| f & FWF_AUTOARRANGE.0 as u32 != 0)
    }
}

/// Põe cada ícone (pelo caminho) no ponto pedido. Devolve quantos foram movidos.
pub fn place(target: &[(String, POINT)]) -> usize {
    let Some(v) = view() else { return 0 };
    let mut moved = 0;
    unsafe {
        let Ok(folder) = v.GetFolder::<IShellFolder>() else { return 0 };
        let n = v.ItemCount(SVGIO_ALLVIEW).unwrap_or(0);
        for i in 0..n {
            let Ok(pidl) = v.Item(i) else { continue };
            let name = name_of(&folder, pidl);
            if let Some((_, pt)) = target.iter().find(|(p, _)| *p == name) {
                let list = [pidl as *const ITEMIDLIST];
                if v.SelectAndPositionItems(1, list.as_ptr(), Some(pt), SVSI_POSITIONITEM.0 as u32).is_ok() {
                    moved += 1;
                }
            }
            CoTaskMemFree(Some(pidl as *const _));
        }
    }
    moved
}

/// A lista de ícones do Explorer (a janela que desenha os ícones).
fn list_window() -> Option<HWND> {
    unsafe {
        let mut found = None;
        let progman = FindWindowW(w!("Progman"), None).ok();
        let mut candidates = vec![];
        if let Some(p) = progman {
            candidates.push(p);
        }
        let mut h = FindWindowExW(None, None, w!("WorkerW"), None).ok();
        while let Some(w) = h.filter(|w| !w.is_invalid()) {
            candidates.push(w);
            h = FindWindowExW(None, Some(w), w!("WorkerW"), None).ok();
        }
        for c in candidates {
            if let Ok(def) = FindWindowExW(Some(c), None, w!("SHELLDLL_DefView"), None) {
                if !def.is_invalid() {
                    found = FindWindowExW(Some(def), None, w!("SysListView32"), None).ok().filter(|l| !l.is_invalid());
                    break;
                }
            }
        }
        found
    }
}

/// O usuário está digitando o nome de um ícone (renomear do Explorer aberto)?
pub fn renaming() -> bool {
    list_window().is_some_and(|l| unsafe { FindWindowExW(Some(l), None, w!("Edit"), None).is_ok_and(|e| !e.is_invalid() && IsWindowVisible(e).as_bool()) })
}
/// Retângulo da tela (coordenadas de tela) nas coordenadas em que o Explorer posiciona os ícones.
pub fn to_icon_space(r: RECT) -> RECT {
    let Some(h) = list_window() else { return r };
    let mut a = POINT { x: r.left, y: r.top };
    let mut b = POINT { x: r.right, y: r.bottom };
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut a);
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut b);
    }
    RECT { left: a.x, top: a.y, right: b.x, bottom: b.y }
}

/// Organiza por tipo no monitor principal. Guarda antes o arranjo de agora (para "voltar").
/// Devolve (ícones movidos, grupos) ou o motivo de não ter dado.
pub fn organize() -> Result<(usize, Vec<(RECT, &'static str)>), &'static str> {
    if auto_arrange() {
        return Err("Desligue \"Organizar ícones automaticamente\" (botão direito na área de trabalho › Exibir) e tente de novo.");
    }
    let icons = list();
    if icons.is_empty() {
        return Err("Não achei os ícones da área de trabalho.");
    }
    save_layout();
    let mon = unsafe { windows::Win32::Graphics::Gdi::MonitorFromPoint(POINT::default(), windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY) };
    let work = crate::sys::monitor_info(mon).rcWork;
    let pad = 16;
    let area = to_icon_space(RECT { left: work.left + pad, top: work.top + pad, right: work.right - pad, bottom: work.bottom - pad });
    let (places, groups) = by_type(&icons, area, spacing(), 28);
    // Os grupos voltam para coordenadas de tela (para desenhar os painéis).
    let (dx, dy) = (work.left + pad - area.left, work.top + pad - area.top);
    let groups = groups.into_iter().map(|(r, t)| (RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }, t)).collect();
    Ok((place(&places), groups))
}

/// Os ícones estão à mostra?
pub fn icons_visible() -> bool {
    list_window().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() })
}

/// Mostra ou esconde todos os ícones (como "Exibir › Mostrar ícones da área de trabalho").
pub fn set_icons_visible(show: bool) -> bool {
    let Some(h) = list_window() else { return false };
    unsafe {
        if IsWindowVisible(h).as_bool() == show {
            return true;
        }
        // O mesmo comando do menu "Exibir › Mostrar ícones da área de trabalho" (mantém o menu
        // do Windows certo e a escolha guardada). Se não surtir efeito, esconde a lista direto.
        if let Ok(def) = GetParent(h) {
            let _ = SendMessageTimeoutW(def, WM_COMMAND, windows::Win32::Foundation::WPARAM(0x7402), windows::Win32::Foundation::LPARAM(0), SMTO_ABORTIFHUNG, 1000, None);
        }
        if IsWindowVisible(h).as_bool() != show {
            let _ = ShowWindow(h, if show { SW_SHOW } else { SW_HIDE });
        }
    }
    true
}

/// Categoria de um ícone pela extensão (texto já traduzível; a ordem é a das colunas).
pub fn category(path: &str) -> &'static str {
    let p = Path::new(path);
    if p.is_dir() {
        return "Pastas";
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "lnk" | "url" | "exe" | "appref-ms" => "Atalhos e programas",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "svg" | "ico" | "tif" | "tiff" | "psd" => "Imagens",
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" => "Documentos",
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" => "Vídeos",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" | "opus" => "Músicas",
        "zip" | "rar" | "7z" | "tar" | "gz" | "iso" => "Compactados",
        "" if !path.contains('\\') => "Sistema",
        _ => "Outros",
    }
}

pub const CATEGORIES: [&str; 9] = ["Sistema", "Pastas", "Atalhos e programas", "Documentos", "Imagens", "Vídeos", "Músicas", "Compactados", "Outros"];

/// Arranjo "por tipo": cada categoria vira uma coluna (ou mais, se não couber), da esquerda para a
/// direita dentro de `area`, com espaço para o título do grupo. Devolve as posições e os grupos
/// (retângulo e título) para desenhar o vidro atrás.
pub fn by_type(icons: &[Icon], area: RECT, cell: (i32, i32), title_h: i32) -> (Vec<(String, POINT)>, Vec<(RECT, &'static str)>) {
    let (cw, ch) = cell;
    let rows = ((area.bottom - area.top - title_h) / ch).max(1);
    let mut x = area.left;
    let mut places = Vec::new();
    let mut groups = Vec::new();
    for cat in CATEGORIES {
        let mut items: Vec<&Icon> = icons.iter().filter(|i| category(&i.path) == cat).collect();
        if items.is_empty() {
            continue;
        }
        items.sort_by_key(|i| file_name(&i.path).to_lowercase());
        let cols = (items.len() as i32 + rows - 1) / rows;
        for (k, ic) in items.iter().enumerate() {
            let (c, r) = (k as i32 / rows, k as i32 % rows);
            places.push((ic.path.clone(), POINT { x: x + c * cw, y: area.top + title_h + r * ch }));
        }
        let used_rows = rows.min(items.len() as i32);
        groups.push((RECT { left: x - 4, top: area.top, right: x + cols * cw + 4, bottom: area.top + title_h + used_rows * ch + 4 }, cat));
        x += cols * cw + cw / 3;
        if x + cw > area.right {
            break;
        }
    }
    (places, groups)
}

pub fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

// ---------- Arranjos guardados ----------

/// Assinatura da combinação de monitores (posição e tamanho de cada um).
pub fn monitors_key() -> String {
    let mut v: Vec<RECT> = crate::sys::monitors().into_iter().map(|h| crate::sys::monitor_info(h).rcMonitor).collect();
    v.sort_by_key(|r| (r.left, r.top));
    v.iter().map(|r| format!("{}_{}_{}x{}", r.left, r.top, r.right - r.left, r.bottom - r.top)).collect::<Vec<_>>().join("+").replace('-', "m")
}

fn layout_dir() -> PathBuf {
    vitral_core::paths::data_dir().join("area_de_trabalho")
}

fn layout_file(key: &str) -> PathBuf {
    layout_dir().join(format!("{key}.txt"))
}

pub fn to_text(icons: &[Icon]) -> String {
    icons.iter().map(|i| format!("{}\t{}\t{}\n", i.pos.x, i.pos.y, i.path)).collect()
}

pub fn from_text(t: &str) -> Vec<(String, POINT)> {
    t.lines()
        .filter_map(|l| {
            let mut it = l.splitn(3, '\t');
            let x = it.next()?.parse().ok()?;
            let y = it.next()?.parse().ok()?;
            let p = it.next()?.to_string();
            Some((p, POINT { x, y }))
        })
        .collect()
}

/// Guarda o arranjo de agora para esta combinação de monitores.
pub fn save_layout() -> usize {
    let icons = list();
    if icons.is_empty() {
        return 0;
    }
    let _ = std::fs::create_dir_all(layout_dir());
    let _ = vitral_core::safefile::write(&layout_file(&monitors_key()), to_text(&icons));
    icons.len()
}

/// Volta o arranjo guardado para esta combinação de monitores. None = nenhum guardado.
pub fn restore_layout() -> Option<usize> {
    let t = std::fs::read_to_string(layout_file(&monitors_key())).ok()?;
    Some(place(&from_text(&t)))
}

pub fn has_layout() -> bool {
    layout_file(&monitors_key()).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Só lê (não move nada): `cargo test -p vitral deskicons -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn reads_real_desktop() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let icons = list();
        println!("{} ícones, espaçamento {:?}, organizar automático: {}, visíveis: {}", icons.len(), spacing(), auto_arrange(), icons_visible());
        for c in CATEGORIES {
            println!("  {c}: {}", icons.iter().filter(|i| category(&i.path) == c).count());
        }
        println!("monitores: {}", monitors_key());
    }

    #[test]
    fn categories_and_text_round_trip() {
        assert_eq!(category("C:\\x\\foto.JPG"), "Imagens");
        assert_eq!(category("C:\\x\\Chrome.lnk"), "Atalhos e programas");
        assert_eq!(category("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"), "Sistema");
        let icons = vec![Icon { path: "C:\\a b\\c.txt".into(), pos: POINT { x: -10, y: 30 } }];
        assert_eq!(from_text(&to_text(&icons)), vec![("C:\\a b\\c.txt".to_string(), POINT { x: -10, y: 30 })]);
    }

    #[test]
    fn by_type_makes_columns_per_category() {
        let icons: Vec<Icon> = ["C:\\d\\a.png", "C:\\d\\b.png", "C:\\d\\c.pdf", "C:\\d\\z.lnk"]
            .iter()
            .map(|p| Icon { path: p.to_string(), pos: POINT::default() })
            .collect();
        let (places, groups) = by_type(&icons, RECT { left: 0, top: 0, right: 1000, bottom: 300 }, (80, 100), 30);
        assert_eq!(places.len(), 4);
        assert_eq!(groups.iter().map(|g| g.1).collect::<Vec<_>>(), ["Atalhos e programas", "Documentos", "Imagens"]);
        // Duas imagens na mesma coluna, uma embaixo da outra.
        let a = places.iter().find(|p| p.0.ends_with("a.png")).unwrap().1;
        let b = places.iter().find(|p| p.0.ends_with("b.png")).unwrap().1;
        assert_eq!((a.x, b.y - a.y), (b.x, 100));
    }
}
