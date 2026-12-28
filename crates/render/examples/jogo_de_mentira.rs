//! Um "jogo" em tela cheia exclusiva (D3D11), para conferir o que derruba a tela cheia dele.
//!
//! `cargo run --release -p vitral-render --example jogo_de_mentira -- [monitor] [segundos parado]`
//! Com um terceiro número (vezes), não imita gestos: só entra e sai da tela cheia, como quem vai e
//! volta de um jogo, com o Vitral aberto naquele monitor.
//!
//! Espera o PC ficar parado, abre a tela cheia exclusiva e, de 3 em 3 segundos, uma janela comum
//! (sem tomar o foco) repete um gesto que o dock e a ilha fazem. No fim diz qual deles tirou o
//! jogo da tela cheia.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::SHQueryUserNotificationState;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, w};

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_ACTIVATEAPP => println!("    jogo: {}", if wp.0 != 0 { "ganhou o foco" } else { "PERDEU o foco" }),
            WM_SIZE if wp.0 == SIZE_MINIMIZED as usize => println!("    jogo: MINIMIZADO"),
            _ => {}
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

fn idle_secs() -> u32 {
    let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        let _ = GetLastInputInfo(&mut li);
        GetTickCount().wrapping_sub(li.dwTime) / 1000
    }
}

fn main() -> windows_core::Result<()> {
    let args: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let (monitor, quiet) = (args.first().copied().unwrap_or(0), args.get(1).copied().unwrap_or(60) as u32);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Todas as saídas de todas as placas.
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut outs = Vec::new();
        for a in 0.. {
            let Ok(ad) = factory.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(out) = ad.EnumOutputs(o) else { break };
                let (d, r) = (ad.GetDesc1()?, out.GetDesc()?);
                let name = |v: &[u16]| String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(v.len())]);
                println!("saída {}: {} em {} {:?}", outs.len(), name(&r.DeviceName), name(&d.Description), r.DesktopCoordinates);
                outs.push((ad.clone(), out, r.DesktopCoordinates));
            }
        }
        let Some((adapter, output, r)) = outs.get(monitor).cloned() else { return Ok(()) };
        let start = Instant::now();
        while idle_secs() < quiet {
            if start.elapsed() > Duration::from_secs(900) {
                println!("o PC não ficou parado; nada foi testado");
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let before = GetForegroundWindow();
        let inst = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("JogoDeMentira"), ..Default::default() });
        let (sw, sh) = (r.right - r.left, r.bottom - r.top);
        let game = CreateWindowExW(WS_EX_APPWINDOW, w!("JogoDeMentira"), w!("Jogo de mentira"), WS_POPUP | WS_VISIBLE, r.left, r.top, sw, sh, None, None, Some(inst.into()), None)?;
        let _ = SetForegroundWindow(game);
        let (mut dev, mut ctx, mut sc) = (None, None, None);
        let desc = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC { Width: sw as u32, Height: sh as u32, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 1,
            OutputWindow: game,
            Windowed: true.into(),
            // O modelo antigo: tela cheia exclusiva de verdade, sem as "otimizações" do Windows.
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            Flags: 0,
        };
        D3D11CreateDeviceAndSwapChain(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&desc), Some(&mut sc), Some(&mut dev), None, Some(&mut ctx))?;
        let (dev, ctx, sc): (ID3D11Device, ID3D11DeviceContext, IDXGISwapChain) = (dev.unwrap(), ctx.unwrap(), sc.unwrap());
        // A janela comum que imita o dock: por cima, sem foco.
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let bar = CreateWindowExW(ex, w!("Static"), w!("imita"), WS_POPUP, r.left + 200, r.top, 500, 60, None, None, Some(inst.into()), None)?;
        let pump = |secs: f32| -> Vec<String> {
            let mut notes = Vec::new();
            let t = Instant::now();
            let mut color = 0.0f32;
            let mut last = None;
            while t.elapsed().as_secs_f32() < secs {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if let Ok(back) = sc.GetBuffer::<ID3D11Texture2D>(0) {
                    let mut rtv = None;
                    let _ = dev.CreateRenderTargetView(&back, None, Some(&mut rtv));
                    color = (color + 0.01) % 0.4;
                    if let Some(v) = rtv {
                        ctx.ClearRenderTargetView(&v, &[0.05, color, 0.2, 1.0]);
                    }
                }
                let hr = sc.Present(1, DXGI_PRESENT(0));
                let (mut fs, mut out) = (BOOL(0), None);
                let _ = sc.GetFullscreenState(Some(&mut fs), Some(&mut out));
                let now = (fs.as_bool(), hr.0, IsIconic(game).as_bool());
                if last != Some(now) {
                    notes.push(format!("exclusiva {}, quadro 0x{:08X}, minimizado {}", now.0, now.1 as u32, now.2));
                    last = Some(now);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            notes
        };
        let enter = || {
            let _ = ShowWindow(game, SW_RESTORE);
            let _ = SetForegroundWindow(game);
            pump(0.4);
            let r = sc.SetFullscreenState(true, &output);
            println!("  tela cheia: {r:?}");
            let n = pump(3.0);
            println!("  parado: {n:?}  estado do Windows: {:?}", SHQueryUserNotificationState());
        };
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
        // Uma janela igual em outro monitor.
        let other = outs.iter().map(|o| o.2).find(|o| *o != r).unwrap_or(r);
        let far = CreateWindowExW(ex, w!("Static"), w!("imita longe"), WS_POPUP, other.left + 200, other.top, 300, 40, None, None, Some(inst.into()), None)?;
        let gestures: [(&str, &dyn Fn()); 7] = [
            ("nada (só esperar)", &|| {}),
            ("mostrar e pôr no alto uma janela em OUTRO monitor", &|| {
                let _ = ShowWindow(far, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(far, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }),
            ("pôr no alto uma janela escondida", &|| {
                let _ = SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }),
            ("mostrar sem ativar", &|| {
                let _ = ShowWindow(bar, SW_SHOWNOACTIVATE);
            }),
            ("pôr no alto de novo, já visível desde antes da tela cheia", &|| {
                let _ = SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            }),
            ("mover a janela visível", &|| {
                let _ = SetWindowPos(bar, Some(HWND_TOPMOST), r.left + 300, r.top, 500, 60, SWP_NOACTIVATE);
            }),
            ("esconder", &|| {
                let _ = ShowWindow(bar, SW_HIDE);
            }),
        ];
        if let Some(&times) = args.get(2) {
            let mut lost = 0;
            for i in 1..=times {
                println!("ida {i}");
                let _ = ShowWindow(game, SW_RESTORE);
                let _ = SetForegroundWindow(game);
                pump(0.3);
                let _ = sc.SetFullscreenState(true, &output);
                let notes = pump(6.0);
                println!("  {notes:?}");
                lost += notes.iter().filter(|n| n.starts_with("exclusiva false")).count().min(1);
                let _ = sc.SetFullscreenState(false, None);
                let _ = ShowWindow(game, SW_MINIMIZE);
                let _ = SetForegroundWindow(before);
                pump(2.5);
            }
            println!("RESULTADO: perdeu a tela cheia em {lost} de {times}");
            let _ = DestroyWindow(game);
            return Ok(());
        }
        enter();
        for (name, act) in gestures {
            println!("gesto: {name}");
            act();
            let notes = pump(2.5);
            println!("  depois: {notes:?}");
            let mut fs = BOOL(0);
            let _ = sc.GetFullscreenState(Some(&mut fs), None);
            if !fs.as_bool() {
                println!("  >>> ESTE GESTO TIROU O JOGO DA TELA CHEIA");
                enter();
            }
        }
        let _ = sc.SetFullscreenState(false, None);
        let _ = DestroyWindow(bar);
        let _ = DestroyWindow(far);
        let _ = DestroyWindow(game);
        let _ = SetForegroundWindow(before);
    }
    Ok(())
}
