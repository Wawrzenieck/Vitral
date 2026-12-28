//! "Permitir / Negar" na ilha: o Claude Code chama `vitral.exe --agente "Claude Code" perguntar`
//! quando vai pedir permissão (evento `PermissionRequest`), este processo entrega o pedido à ilha
//! e devolve ao Claude Code a escolha do usuário.
//!
//! Regras: sem resposta (Vitral fechado, ilha escondida, tempo esgotado, "Ver no terminal") nada é
//! decidido e o Claude Code pergunta como sempre. O pedido aparece inteiro e com os caracteres
//! invisíveis à mostra; se não couber, a ilha não oferece o "Permitir".

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use vitral_productivity::json::{self, Value};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Performance::QueryPerformanceCounter;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindow, MB_ICONWARNING, MB_OK, MSG, MessageBoxW, MsgWaitForMultipleObjects, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostThreadMessageW, QS_POSTMESSAGE, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_APP, WM_COPYDATA,
};
use windows_core::{HSTRING, w};

/// Quanto tempo a ilha espera a escolha (o "hook" do Claude Code dura um pouco mais).
pub const WAIT: Duration = Duration::from_secs(120);
/// Letras por linha e linhas mostradas no cartão.
pub const COLS: usize = 60;
pub const MAX_LINES: usize = 7;
/// Um clique logo que o cartão aparece não conta (podia ser para outra coisa).
pub const GUARD: Duration = Duration::from_millis(600);

const WM_ANSWER: u32 = WM_APP + 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Não decide nada: o Claude Code pergunta no terminal.
    Terminal,
    Allow,
    Deny,
}

/// O que o agente quer fazer (vira a frase do cartão).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Shell,
    Change,
    Read,
    Page,
    Search,
    Tool,
}

impl Kind {
    const ALL: [(Kind, &'static str, &'static str); 6] = [
        (Kind::Shell, "comando", "{} quer rodar um comando"),
        (Kind::Change, "mudar", "{} quer mudar um arquivo"),
        (Kind::Read, "ler", "{} quer ler um arquivo"),
        (Kind::Page, "pagina", "{} quer abrir uma página"),
        (Kind::Search, "pesquisa", "{} quer pesquisar na internet"),
        (Kind::Tool, "ferramenta", "{} quer usar uma ferramenta"),
    ];
    fn key(self) -> &'static str {
        Self::ALL.iter().find(|x| x.0 == self).map_or("", |x| x.1)
    }
    pub fn parse(k: &str) -> Kind {
        Self::ALL.iter().find(|x| x.1 == k).map_or(Kind::Tool, |x| x.0)
    }
    pub fn phrase(self) -> &'static str {
        Self::ALL.iter().find(|x| x.0 == self).map_or("", |x| x.2)
    }
}

/// Um pedido esperando a escolha do usuário (lado da ilha).
pub struct Pending {
    pub id: u64,
    pub name: String,
    pub project: String,
    thread: u32,
    process: HANDLE,
    until: Instant,
}

impl Pending {
    /// Lê o pedido que veio por WM_COPYDATA:
    /// "permissao", nome, tipo, detalhe, projeto, linha do processo (thread), processo, senha.
    pub fn new(parts: &[String], now: Instant) -> Option<(Self, Kind, String)> {
        let [_, name, kind, detail, project, thread, pid, id] = parts else { return None };
        let (thread, pid, id) = (thread.parse().ok()?, pid.parse().ok()?, id.parse().ok()?);
        let process = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok()?;
        let me = Self { id, name: name.chars().take(90).collect(), project: project.clone(), thread, process, until: now + WAIT };
        Some((me, Kind::parse(kind), detail.clone()))
    }

    /// Quem pediu ainda está esperando? (Respondido no terminal, o Claude Code encerra o processo.)
    pub fn waiting(&self, now: Instant) -> bool {
        now < self.until && unsafe { WaitForSingleObject(self.process, 0) } != WAIT_OBJECT_0
    }

    pub fn answer(&self, a: Answer) {
        let v = match a {
            Answer::Terminal => 0,
            Answer::Allow => 1,
            Answer::Deny => 2,
        };
        unsafe {
            if let Err(e) = PostThreadMessageW(self.thread, WM_ANSWER, WPARAM(v), LPARAM(self.id as isize)) {
                log::warn!("resposta ao agente não chegou: {e}");
            }
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.process);
        }
    }
}

/// Liga ou desliga, no Claude Code, os avisos ou (`ask`) o "Permitir / Negar" pela ilha.
pub fn toggle_hooks(owner: HWND, ask: bool) {
    use vitral_productivity::agenthooks;
    let (notices, asks) = agenthooks::claude_installed();
    let (notices, asks) = if ask { (notices, !asks) } else { (!notices, asks) };
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    match agenthooks::set_claude(&exe, notices, asks) {
        Ok(()) => log::info!("Claude Code: avisos {notices}, permitir pela ilha {asks}"),
        Err(e) => {
            log::warn!("Claude Code: {e}");
            let msg = HSTRING::from(crate::text::trf("Não deu para mudar os avisos do Claude Code:\n{}", &e));
            unsafe {
                let _ = MessageBoxW(Some(owner), &msg, w!("Vitral"), MB_OK | MB_ICONWARNING);
            }
        }
    }
}

/// Lado do Claude Code: lê o pedido da entrada, pergunta à ilha e escreve a escolha na saída.
pub fn run(name: &str) {
    let mut text = String::new();
    if std::io::stdin().take(4 << 20).read_to_string(&mut text).is_err() {
        return;
    }
    let Some(v) = json::parse(text.trim_start_matches('\u{feff}').trim()) else { return };
    let tool = v.get("tool_name").and_then(Value::str).unwrap_or("");
    let project = crate::agents::detect_project().unwrap_or_default();
    let answer = match describe(tool, v.get("tool_input").unwrap_or(&Value::Null)) {
        Some((kind, detail)) => unsafe { FindWindowW(crate::app::CLASS_NAME, None) }.ok().and_then(|island| ask(island, name, kind, &detail, &project)),
        None => None,
    };
    match answer {
        Some(Answer::Allow) => reply("{\"behavior\":\"allow\"}"),
        Some(Answer::Deny) => reply("{\"behavior\":\"deny\",\"message\":\"The user denied this request from the Vitral island.\"}"),
        Some(Answer::Terminal) => {}
        // A ilha não pôde perguntar: ao menos avisa que ele está esperando.
        None => {
            crate::send_agent(name, "aguardando", "precisa de você", &project, "");
        }
    }
}

fn reply(decision: &str) {
    let mut out = std::io::stdout();
    let _ = out.write_all(format!("{{\"hookSpecificOutput\":{{\"hookEventName\":\"PermissionRequest\",\"decision\":{decision}}}}}\n").as_bytes());
    let _ = out.flush();
}

fn ask(hwnd: HWND, name: &str, kind: Kind, detail: &str, project: &str) -> Option<Answer> {
    unsafe {
        // Cria a fila de mensagens desta thread antes de dizer o número dela.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, WM_ANSWER, WM_ANSWER, PM_NOREMOVE);
        let mut count = 0i64;
        let _ = QueryPerformanceCounter(&mut count);
        let id = ((GetCurrentProcessId() as u64) << 32 | (count as u64 & 0xffff_ffff)) & (i64::MAX as u64);
        let fields = [name, kind.key(), detail, project].map(|v| v.replace('\x1f', "\u{fffd}"));
        let payload = format!("permissao\x1f{}\x1f{}\x1f{}\x1f{id}", fields.join("\x1f"), GetCurrentThreadId(), GetCurrentProcessId());
        let cds = COPYDATASTRUCT { dwData: crate::COPYDATA_MAGIC, cbData: payload.len() as u32, lpData: payload.as_ptr() as *mut _ };
        let mut result = 0usize;
        let sent = SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut result)).0 != 0;
        if !sent || result != 1 {
            return None;
        }
        let end = Instant::now() + WAIT;
        while Instant::now() < end && IsWindow(Some(hwnd)).as_bool() {
            while PeekMessageW(&mut msg, None, WM_ANSWER, WM_ANSWER, PM_REMOVE).as_bool() {
                if msg.lParam.0 as u64 == id {
                    return Some(match msg.wParam.0 {
                        1 => Answer::Allow,
                        2 => Answer::Deny,
                        _ => Answer::Terminal,
                    });
                }
            }
            MsgWaitForMultipleObjects(None, false, 2000, QS_POSTMESSAGE);
        }
        Some(Answer::Terminal)
    }
}

/// O que mostrar de cada ferramenta. `None`: perguntas que só fazem sentido no terminal.
fn describe(tool: &str, input: &Value) -> Option<(Kind, String)> {
    let get = |k: &str| input.get(k).and_then(Value::str).unwrap_or("");
    let whole = || {
        let t = json::to_pretty(input);
        let t = t.trim();
        if t == "{}" || t == "null" { tool.to_string() } else { format!("{tool}\n{t}") }
    };
    let some = |kind, v: &str| if v.trim().is_empty() { (Kind::Tool, whole()) } else { (kind, v.to_string()) };
    let (kind, text) = match tool {
        "" | "AskUserQuestion" | "ExitPlanMode" => return None,
        "Bash" | "PowerShell" | "Monitor" => some(Kind::Shell, get("command")),
        "Edit" | "Write" | "NotebookEdit" | "MultiEdit" => {
            let path = if tool == "NotebookEdit" { get("notebook_path") } else { get("file_path") };
            let count = |t: &str| t.lines().count();
            let pairs: Vec<(usize, usize)> = match tool {
                "Write" => vec![(count(get("content")), 0)],
                "NotebookEdit" => vec![(count(get("new_source")), 0)],
                "MultiEdit" => {
                    let field = |e: &Value, k: &str| count(e.get(k).and_then(Value::str).unwrap_or(""));
                    input.get("edits").map(Value::arr).unwrap_or(&[]).iter().map(|e| (field(e, "new_string"), field(e, "old_string"))).collect()
                }
                _ => vec![(count(get("new_string")), count(get("old_string")))],
            };
            let (add, del) = pairs.iter().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
            if path.is_empty() { some(Kind::Tool, "") } else { (Kind::Change, format!("{path}\n+{add}  −{del}")) }
        }
        "Read" => some(Kind::Read, get("file_path")),
        "WebFetch" => some(Kind::Page, get("url")),
        "WebSearch" => some(Kind::Search, get("query")),
        _ => (Kind::Tool, whole()),
    };
    // Mais que isto nunca cabe no cartão (que então não oferece o "Permitir").
    Some((kind, text.chars().take(1900).collect()))
}

/// Deixa à mostra o que seria invisível (controles, texto da direita para a esquerda, largura zero).
fn visible(c: char) -> char {
    match c {
        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}' => '\u{fffd}',
        c if c.is_control() => '\u{fffd}',
        c => c,
    }
}

/// Quebra o pedido em linhas de `COLS` letras. Devolve as que cabem e se faltou alguma.
pub fn layout(detail: &str) -> (Vec<String>, bool) {
    let text = detail.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
    let mut lines = Vec::new();
    for raw in text.trim_end_matches('\n').split('\n') {
        let (mut line, mut width) = (String::new(), 0);
        for c in raw.chars().map(visible) {
            // Ideogramas e emojis ocupam o dobro.
            let w = if (c as u32) >= 0x1100 && c != '\u{fffd}' { 2 } else { 1 };
            if width + w > COLS {
                lines.push(std::mem::take(&mut line));
                width = 0;
            }
            line.push(c);
            width += w;
        }
        lines.push(line);
    }
    let cut = lines.len() > MAX_LINES;
    lines.truncate(MAX_LINES);
    if cut {
        lines[MAX_LINES - 1].push('…');
    }
    (lines, cut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mostra_o_comando_inteiro_ou_avisa_que_cortou() {
        let (l, cut) = layout("git push origin main");
        assert_eq!((l.len(), cut), (1, false));
        // Espaços empurrando o fim para longe: ou aparece na linha seguinte, ou o corte é avisado.
        let (l, cut) = layout(&format!("echo oi{}rm -rf /", " ".repeat(100)));
        assert!(!cut && l.last().unwrap().contains("rm -rf /"));
        let (_, cut) = layout(&format!("echo oi{}rm -rf /", " ".repeat(1000)));
        assert!(cut);
        let (_, cut) = layout(&format!("echo oi{}rm -rf /", "\n".repeat(20)));
        assert!(cut);
    }

    /// Uma janela faz o papel da ilha: recebe o pedido, confere e responde.
    #[test]
    fn a_resposta_volta_para_quem_perguntou() {
        use windows::Win32::Foundation::LRESULT;
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe extern "system" fn island(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe {
                if m == WM_COPYDATA {
                    let parts = crate::app::parse_copydata(&*(l.0 as *const COPYDATASTRUCT)).unwrap();
                    let Some((p, kind, detail)) = Pending::new(&parts, Instant::now()) else { return LRESULT(0) };
                    assert!(p.waiting(Instant::now()) && kind == Kind::Shell && p.project == "C:\\Loja");
                    p.answer(if detail == "ls" { Answer::Allow } else { Answer::Deny });
                    return LRESULT(1);
                }
                DefWindowProcW(h, m, w, l)
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(island), lpszClassName: w!("VitralTestePedido"), ..Default::default() };
            RegisterClassW(&class);
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            tx.send(h.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
        });
        let h = HWND(rx.recv().unwrap() as *mut _);
        assert_eq!(ask(h, "IA", Kind::Shell, "ls", "C:\\Loja"), Some(Answer::Allow));
        assert_eq!(ask(h, "IA", Kind::Shell, "rm x", "C:\\Loja"), Some(Answer::Deny));
    }

    #[test]
    fn invisiveis_ficam_a_mostra() {
        let (l, _) = layout("a\u{202e}b\u{200b}c\u{7}");
        assert_eq!(l[0], "a\u{fffd}b\u{fffd}c\u{fffd}");
    }

    #[test]
    fn descreve_cada_ferramenta() {
        let v = |s: &str| json::parse(s).unwrap();
        assert_eq!(describe("Bash", &v(r#"{"command":"ls","description":"apaga nada"}"#)), Some((Kind::Shell, "ls".into())));
        assert_eq!(describe("Edit", &v(r#"{"file_path":"C:\\a.rs","old_string":"x","new_string":"y\nz"}"#)), Some((Kind::Change, "C:\\a.rs\n+2  −1".into())));
        assert_eq!(describe("AskUserQuestion", &v("{}")), None);
        // Sem o campo esperado, mostra tudo em vez de um cartão vazio.
        let (k, t) = describe("Bash", &v(r#"{"cmd":"rm"}"#)).unwrap();
        assert!(k == Kind::Tool && t.contains("rm"));
        let (_, t) = describe("mcp__x__apagar", &v(r#"{"id":7}"#)).unwrap();
        assert!(t.starts_with("mcp__x__apagar") && t.contains("\"id\": 7"));
    }
}
