//! Vigia do teclado para o Alt+Tab do Vitral, e para o Win+D enquanto a barra do Windows está
//! escondida (o "mostrar a área de trabalho" do Windows depende dela).
//!
//! Roda num thread próprio, que só olha as teclas e manda um recado para a janela principal:
//! nunca espera nada, então digitar continua instantâneo. É um gancho de teclado comum do
//! Windows (WH_KEYBOARD_LL), dentro do nosso processo: nada é injetado em outros programas.
//!
//! Segurança: se a janela principal parar de responder (sem "batimento" há 6 s), se um jogo
//! estiver em tela cheia, ou se o Vitral fechar, o Alt+Tab do Windows volta a funcionar sozinho.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Recado para a janela principal: wParam = um dos `CMD_*`.
pub const WM_APP_SWITCH: u32 = WM_APP + 46;
pub const CMD_NEXT: usize = 1;
pub const CMD_PREV: usize = 2;
pub const CMD_LEFT: usize = 3;
pub const CMD_RIGHT: usize = 4;
pub const CMD_UP: usize = 5;
pub const CMD_DOWN: usize = 6;
pub const CMD_COMMIT: usize = 7;
pub const CMD_CANCEL: usize = 8;
pub const CMD_CLOSE: usize = 9;
/// Caps Lock ou Num Lock foi apertado (a janela principal lê o estado novo).
pub const CMD_LOCK: usize = 10;
/// Alt apertado sozinho, solto, e outra tecla junto com o Alt (para mostrar os números do dock).
pub const CMD_ALT_DOWN: usize = 11;
pub const CMD_ALT_UP: usize = 12;
pub const CMD_ALT_OTHER: usize = 13;
/// Win+D: mostrar a área de trabalho, ou trazer as janelas de volta.
pub const CMD_DESKTOP: usize = 14;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static BEAT: AtomicU64 = AtomicU64::new(0);
static PAUSED: AtomicBool = AtomicBool::new(false);
static SWITCHING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static ALT_HELD: AtomicBool = AtomicBool::new(false);
static ALT_OTHER: AtomicBool = AtomicBool::new(false);
/// O Alt+Tab do Vitral está ligado nas configurações?
static ALT_TAB: AtomicBool = AtomicBool::new(false);
/// A barra do Windows está escondida por nós: o Win+D é nosso.
static DESKTOP: AtomicBool = AtomicBool::new(false);
/// Engolimos o D de um Win+D: a repetição e a soltura dele também são nossas.
static D_EATEN: AtomicBool = AtomicBool::new(false);

/// Tecla sem uso, mandada depois de engolir o Tab: assim o programa da frente não acha que o
/// Alt foi apertado sozinho (o que abriria o menu dele).
const VK_DUMMY: u16 = 0xE8;
/// Marca nas teclas que o próprio Vitral manda (para o vigia não reagir a elas).
pub const MARK: usize = 0x5649_5452;
const ALT_DOWN: u32 = 0x20; // LLKHF_ALTDOWN

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A janela principal está viva (chamar de tempos em tempos, pelo menos a cada 2 s).
pub fn beat() {
    BEAT.store(now_ms(), Ordering::Relaxed);
}

/// Jogo em tela cheia: deixa o Alt+Tab com o Windows.
pub fn set_paused(p: bool) {
    PAUSED.store(p, Ordering::Relaxed);
}

/// Alt+Tab ligado ou desligado nas configurações.
pub fn set_alt_tab(on: bool) {
    ALT_TAB.store(on, Ordering::Relaxed);
}

/// A barra do Windows foi escondida (o Win+D passa a ser do Vitral) ou devolvida.
pub fn set_desktop(on: bool) {
    DESKTOP.store(on, Ordering::Relaxed);
}

/// O seletor fechou por outro motivo (clique, erro): para de engolir teclas.
pub fn end_switching() {
    SWITCHING.store(false, Ordering::Relaxed);
}

pub fn start(target: HWND) {
    if THREAD.load(Ordering::Relaxed) != 0 {
        return;
    }
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    beat();
    let _ = std::thread::Builder::new().name("teclado".into()).stack_size(128 * 1024).spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let inst = GetModuleHandleW(None).ok();
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), inst.map(|h| h.into()), 0);
        match &hook {
            Ok(_) => log::info!("teclado: vigia ligado (Alt+Tab e Win+D)"),
            Err(e) => log::warn!("teclado: não deu para vigiar (Alt+Tab e Win+D ficam com o Windows): {e}"),
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = DispatchMessageW(&msg);
        }
        if let Ok(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
        SWITCHING.store(false, Ordering::Relaxed);
        THREAD.store(0, Ordering::Relaxed);
        log::info!("teclado: vigia desligado");
    });
}

pub fn stop() {
    let t = THREAD.load(Ordering::Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn post(cmd: usize) {
    let h = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        let _ = PostMessageW(Some(h), WM_APP_SWITCH, WPARAM(cmd), LPARAM(0));
    }
}

pub(crate) fn send_dummy() {
    let k = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(VK_DUMMY), dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, dwExtraInfo: MARK, ..Default::default() } },
    };
    unsafe {
        SendInput(&[k(false), k(true)], size_of::<INPUT>() as i32);
    }
}

/// O que fazer com a tecla D.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum KeyD {
    /// Não é com a gente.
    Pass,
    /// Repetição ou soltura de um D já engolido.
    Eat,
    /// Win+D: engole e mostra a área de trabalho.
    Show,
}

/// `win`: Win apertado; `other`: Ctrl, Alt ou Shift juntos (Ctrl+Win+D cria área de trabalho e é do
/// Windows); `ours`: barra escondida e a janela principal respondendo; `eaten`: já engolimos um D.
fn key_d(down: bool, win: bool, other: bool, ours: bool, eaten: bool) -> KeyD {
    match (down, eaten) {
        (false, true) => KeyD::Eat,
        (false, false) => KeyD::Pass,
        // Segurar Win+D não fica piscando as janelas. Sem o Win, a soltura se perdeu: D normal.
        (true, true) if win => KeyD::Eat,
        _ if win && !other && ours => KeyD::Show,
        _ => KeyD::Pass,
    }
}

fn alive() -> bool {
    now_ms().saturating_sub(BEAT.load(Ordering::Relaxed)) < 6000
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code != HC_ACTION as i32 {
            return CallNextHookEx(None, code, wp, lp);
        }
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        let down = wp.0 as u32 == WM_KEYDOWN || wp.0 as u32 == WM_SYSKEYDOWN;
        let vk = VIRTUAL_KEY(k.vkCode as u16);
        if k.dwExtraInfo == MARK {
            return CallNextHookEx(None, code, wp, lp);
        }
        if vk == VK_D {
            let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            let eaten = D_EATEN.load(Ordering::Relaxed);
            let act = key_d(down, held(VK_LWIN) || held(VK_RWIN), held(VK_CONTROL) || held(VK_MENU) || held(VK_SHIFT), DESKTOP.load(Ordering::Relaxed) && alive(), eaten);
            let keep = down && act != KeyD::Pass;
            if keep != eaten {
                D_EATEN.store(keep, Ordering::Relaxed);
            }
            if act == KeyD::Show {
                // Sem esta tecla no meio, soltar o Win abriria o menu Iniciar.
                send_dummy();
                post(CMD_DESKTOP);
            }
            if act != KeyD::Pass {
                return LRESULT(1);
            }
        }
        // Alt sozinho segurado: o dock mostra os números (Alt+1 a Alt+9). Só avisa nas mudanças.
        if matches!(vk, VK_LMENU | VK_RMENU | VK_MENU) {
            if down && !ALT_HELD.swap(true, Ordering::Relaxed) {
                ALT_OTHER.store(false, Ordering::Relaxed);
                post(CMD_ALT_DOWN);
            } else if !down && ALT_HELD.swap(false, Ordering::Relaxed) {
                post(CMD_ALT_UP);
            }
        } else if down && ALT_HELD.load(Ordering::Relaxed) && !(0x31..=0x39).contains(&k.vkCode) && !ALT_OTHER.swap(true, Ordering::Relaxed) {
            post(CMD_ALT_OTHER);
        }
        if !down && (vk == VK_CAPITAL || vk == VK_NUMLOCK) {
            post(CMD_LOCK);
            return CallNextHookEx(None, code, wp, lp);
        }
        let switching = SWITCHING.load(Ordering::Relaxed);
        if switching {
            match vk {
                VK_LMENU | VK_RMENU | VK_MENU if !down => {
                    SWITCHING.store(false, Ordering::Relaxed);
                    post(CMD_COMMIT);
                    return CallNextHookEx(None, code, wp, lp);
                }
                VK_TAB => {
                    if down {
                        let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
                        post(if shift { CMD_PREV } else { CMD_NEXT });
                    }
                    return LRESULT(1);
                }
                VK_ESCAPE => {
                    if down {
                        SWITCHING.store(false, Ordering::Relaxed);
                        post(CMD_CANCEL);
                    }
                    return LRESULT(1);
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_RETURN | VK_DELETE | VK_W => {
                    if down {
                        post(match vk {
                            VK_LEFT => CMD_LEFT,
                            VK_RIGHT => CMD_RIGHT,
                            VK_UP => CMD_UP,
                            VK_DOWN => CMD_DOWN,
                            VK_DELETE | VK_W => CMD_CLOSE,
                            _ => {
                                SWITCHING.store(false, Ordering::Relaxed);
                                CMD_COMMIT
                            }
                        });
                    }
                    return LRESULT(1);
                }
                _ => return CallNextHookEx(None, code, wp, lp),
            }
        }
        if vk == VK_TAB && down && k.flags.0 & ALT_DOWN != 0 && ALT_TAB.load(Ordering::Relaxed) {
            // Ctrl+Alt+Tab e Win+Alt+Tab ficam com o Windows.
            let other = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 || GetAsyncKeyState(VK_LWIN.0 as i32) < 0 || GetAsyncKeyState(VK_RWIN.0 as i32) < 0;
            if !other && alive() && !PAUSED.load(Ordering::Relaxed) {
                SWITCHING.store(true, Ordering::Relaxed);
                send_dummy();
                let shift = GetAsyncKeyState(VK_SHIFT.0 as i32) < 0;
                post(if shift { CMD_PREV } else { CMD_NEXT });
                return LRESULT(1);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_d_is_ours_only_with_the_taskbar_hidden() {
        assert_eq!(key_d(true, true, false, true, false), KeyD::Show);
        assert_eq!(key_d(true, true, false, false, false), KeyD::Pass, "barra à mostra: é do Windows");
        assert_eq!(key_d(true, true, true, true, false), KeyD::Pass, "Ctrl+Win+D é do Windows");
        assert_eq!(key_d(true, false, false, true, false), KeyD::Pass, "digitar D");
        assert_eq!(key_d(false, false, false, true, false), KeyD::Pass);
    }

    #[test]
    fn holding_win_d_does_not_repeat_and_never_eats_typing() {
        assert_eq!(key_d(true, true, false, true, true), KeyD::Eat, "repetição");
        assert_eq!(key_d(false, false, false, true, true), KeyD::Eat, "soltou depois do Win");
        // A soltura se perdeu (Win+L no meio): o próximo D digitado passa.
        assert_eq!(key_d(true, false, false, true, true), KeyD::Pass);
    }
}
