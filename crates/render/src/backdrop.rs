//! Vidro leve: o fundo desfocado é desenhado pelo próprio Windows (o mesmo dos menus dele),
//! atrás do nosso desenho. Nada da tela é copiado para o programa: o que se mexe atrás
//! continua se mexendo sem nenhum quadro nosso.
//!
//! Uma janela aceita dois alvos do compositor: o de cima (o nosso swapchain, em `Surface`) e
//! um de baixo, que é este. Sem suporte (ou com a transparência do Windows desligada), quem
//! chama continua no vidro estático.

use std::cell::RefCell;

use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionRoundedRectangleGeometry, Compositor, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::{DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, DispatcherQueueOptions};
use windows_core::{BOOL, HRESULT, Interface, h, s, w};
use windows_numerics::{Vector2, Vector3};

struct Shared {
    compositor: Compositor,
    /// O compositor precisa de uma fila nesta thread; ela vive tanto quanto ele.
    _queue: Option<DispatcherQueueController>,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

fn compositor() -> windows_core::Result<Compositor> {
    SHARED.with_borrow_mut(|s| {
        if let Some(s) = s {
            return Ok(s.compositor.clone());
        }
        let options = DispatcherQueueOptions { dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        // Falha se a thread já tem uma fila: aí a que existe serve.
        let queue = unsafe { create_queue(options) };
        let compositor = Compositor::new()?;
        *s = Some(Shared { compositor: compositor.clone(), _queue: queue });
        Ok(compositor)
    })
}

/// Cria a fila de mensagens do compositor. A função é buscada na hora: assim quem usa o vidro
/// com captura (o padrão) nem carrega a `coremessaging.dll`.
unsafe fn create_queue(options: DispatcherQueueOptions) -> Option<DispatcherQueueController> {
    type Create = unsafe extern "system" fn(DispatcherQueueOptions, *mut *mut std::ffi::c_void) -> HRESULT;
    unsafe {
        let lib = LoadLibraryExW(w!("coremessaging.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let f = GetProcAddress(lib, s!("CreateDispatcherQueueController"))?;
        let f: Create = std::mem::transmute(f);
        let mut raw = std::ptr::null_mut();
        f(options, &mut raw).ok().ok()?;
        (!raw.is_null()).then(|| DispatcherQueueController::from_raw(raw))
    }
}

/// Solta o compositor (o vidro leve foi desligado). Janelas que ainda o usam o seguram até
/// trocarem de vidro.
pub fn backdrop_release() {
    SHARED.with(|s| s.borrow_mut().take());
}

/// A pessoa deixou os efeitos de transparência ligados no Windows?
pub fn transparency_on() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as *mut _),
            Some(&mut n),
        )
    };
    r.is_err() || v != 0
}

/// Deixa a janela usar o fundo desfocado do Windows. No 11 há uma opção oficial; no 10, o
/// mesmo pedido vai por uma função que o `user32` tem desde sempre, mas não documenta.
fn allow(hwnd: HWND) -> bool {
    const DWMWA_USE_HOSTBACKDROPBRUSH: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(17);
    let on = BOOL(1);
    unsafe {
        if DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as *const _, 4).is_ok() {
            return true;
        }
        #[repr(C)]
        struct Accent {
            state: u32,
            flags: u32,
            color: u32,
            animation: u32,
        }
        #[repr(C)]
        struct Data {
            attrib: u32,
            data: *mut core::ffi::c_void,
            size: usize,
        }
        type SetAttr = unsafe extern "system" fn(HWND, *mut Data) -> BOOL;
        let Ok(user) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(user, s!("SetWindowCompositionAttribute")) else { return false };
        let f: SetAttr = std::mem::transmute(f);
        // 5 = ACCENT_ENABLE_HOSTBACKDROP; 19 = WCA_ACCENT_POLICY.
        let mut accent = Accent { state: 5, flags: 0, color: 0, animation: 0 };
        let mut data = Data { attrib: 19, data: &mut accent as *mut _ as *mut _, size: std::mem::size_of::<Accent>() };
        f(hwnd, &mut data).as_bool()
    }
}

/// Uma forma: posição, tamanho e raio dos cantos (pixels da janela).
pub type Shape = (f32, f32, f32, f32, f32);

struct Part {
    visual: SpriteVisual,
    geometry: CompositionRoundedRectangleGeometry,
    last: Option<Shape>,
}

/// O fundo desfocado de uma janela, recortado nas formas do vidro.
pub struct Backdrop {
    compositor: Compositor,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    parts: Vec<Part>,
}

impl Backdrop {
    pub fn new(hwnd: HWND) -> windows_core::Result<Self> {
        if !allow(hwnd) {
            return Err(windows_core::Error::from_hresult(windows::Win32::Foundation::E_NOTIMPL));
        }
        let compositor = compositor()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // `false`: fica embaixo do alvo do nosso desenho.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
        let root = compositor.CreateContainerVisual()?;
        target.SetRoot(&root)?;
        Ok(Self { compositor, _target: target, root, parts: Vec::new() })
    }

    fn part(&self) -> windows_core::Result<Part> {
        let c = &self.compositor;
        let visual = c.CreateSpriteVisual()?;
        visual.SetBrush(&c.CreateHostBackdropBrush()?)?;
        let geometry = c.CreateRoundedRectangleGeometry()?;
        visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
        self.root.Children()?.InsertAtTop(&visual)?;
        Ok(Part { visual, geometry, last: None })
    }

    /// Formas do vidro agora. Só fala com o compositor quando algo muda.
    pub fn set(&mut self, shapes: &[Shape]) -> windows_core::Result<()> {
        while self.parts.len() < shapes.len() {
            let p = self.part()?;
            self.parts.push(p);
        }
        while self.parts.len() > shapes.len() {
            if let Some(p) = self.parts.pop() {
                self.root.Children()?.Remove(&p.visual)?;
            }
        }
        for (p, shape) in self.parts.iter_mut().zip(shapes) {
            if p.last == Some(*shape) {
                continue;
            }
            p.last = Some(*shape);
            let (x, y, w, h, radius) = *shape;
            // Meio pixel para dentro: o desfoque nunca passa da borda suave do nosso vidro.
            let size = Vector2 { x: (w - 1.0).max(0.0), y: (h - 1.0).max(0.0) };
            let r = (radius - 0.5).min(size.x * 0.5).min(size.y * 0.5).max(0.0);
            p.visual.SetOffset(Vector3 { x: x + 0.5, y: y + 0.5, z: 0.0 })?;
            p.visual.SetSize(size)?;
            p.geometry.SetSize(size)?;
            p.geometry.SetCornerRadius(Vector2 { x: r, y: r })?;
        }
        Ok(())
    }

    /// Aparece (ou some) aos poucos, junto com a animação da janela. Quem anima é o Windows.
    pub fn fade(&self, from: f32, to: f32, secs: f32) -> windows_core::Result<()> {
        let a = self.compositor.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, from)?;
        a.InsertKeyFrame(1.0, to)?;
        a.SetDuration(windows::Foundation::TimeSpan { duration: (secs * 1.0e7) as i64 })?;
        self.root.StartAnimation(h!("Opacity"), &a)
    }
}
