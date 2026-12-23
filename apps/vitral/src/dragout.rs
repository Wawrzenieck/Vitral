//! Arrastar um arquivo nosso (captura, gravação) para dentro de outro app: chat, e-mail, pasta.
//! Usa o "pacote de dados" do próprio Explorer para o arquivo, então funciona igual a arrastar
//! da pasta.

use std::path::Path;

use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DoDragDrop, IDropSource, IDropSource_Impl};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
use windows_core::{BOOL, HRESULT, HSTRING, implement};

#[implement(IDropSource)]
struct Source;

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Arrasta vários arquivos de uma vez (podem estar em pastas diferentes). Quem recebe é que
/// copia ou move; nós nunca apagamos a origem.
pub fn drag_files(paths: &[std::path::PathBuf]) -> bool {
    use windows::Win32::UI::Shell::{Common::ITEMIDLIST, ILCreateFromPathW, ILFree, IShellItemArray, SHCreateShellItemArrayFromIDLists};
    unsafe {
        let ids: Vec<*const ITEMIDLIST> = paths.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())) as *const _).filter(|p: &*const ITEMIDLIST| !p.is_null()).collect();
        let list: windows_core::Result<IShellItemArray> = if ids.is_empty() { Err(windows::Win32::Foundation::E_INVALIDARG.into()) } else { SHCreateShellItemArrayFromIDLists(&ids) };
        for id in &ids {
            ILFree(Some(*id));
        }
        let Ok(data) = list.and_then(|l| l.BindToHandler::<_, IDataObject>(None, &BHID_DataObject)) else { return false };
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT::default();
        DoDragDrop(&data, &source, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect) == DRAGDROP_S_DROP
    }
}

/// Começa a arrastar o arquivo (chamar com o botão esquerdo apertado). Volta quando soltar.
pub fn drag_file(path: &Path) -> bool {
    unsafe {
        let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path.as_os_str()), None) else { return false };
        let Ok(data) = item.BindToHandler::<_, IDataObject>(None, &BHID_DataObject) else { return false };
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT::default();
        DoDragDrop(&data, &source, DROPEFFECT_COPY, &mut effect) == DRAGDROP_S_DROP
    }
}
