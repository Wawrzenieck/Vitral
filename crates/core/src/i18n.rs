//! Idiomas do Vitral: português do Brasil (o texto do código), inglês, espanhol e chinês
//! simplificado.
//!
//! A tradução acontece onde o texto vira tela (desenho, menus, janelas de aviso): o código
//! continua escrito em português e cada texto é procurado numa tabela só. Textos com números
//! ("3 tarefas") são procurados com os números trocados por `{n}` ("{n} tarefas").

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Pt = 0,
    En = 1,
    Es = 2,
    Zh = 3,
}

impl Lang {
    pub const ALL: [Lang; 4] = [Lang::Pt, Lang::En, Lang::Es, Lang::Zh];

    /// Código usado na configuração (`idioma = en`).
    pub fn code(self) -> &'static str {
        match self {
            Lang::Pt => "pt-BR",
            Lang::En => "en",
            Lang::Es => "es",
            Lang::Zh => "zh-CN",
        }
    }

    /// Nome do idioma escrito nele mesmo (para a lista nas configurações).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Pt => "Português (Brasil)",
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::Zh => "简体中文",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        Some(match c.split(['-', '_']).next()? {
            "pt" => Lang::Pt,
            "en" => Lang::En,
            "es" => Lang::Es,
            "zh" => Lang::Zh,
            _ => return None,
        })
    }

    /// Idioma da interface do Windows (o que não for um dos quatro vira inglês).
    pub fn system() -> Lang {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        let id = unsafe { GetUserDefaultUILanguage() };
        match id & 0x3FF {
            0x16 => Lang::Pt,
            0x0A => Lang::Es,
            0x04 => Lang::Zh,
            _ => Lang::En,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::Es,
        3 => Lang::Zh,
        _ => Lang::Pt,
    }
}

/// Escolhe o idioma pela configuração (`idioma`). Sem configuração, português do Brasil;
/// "auto" segue o idioma do Windows.
pub fn apply_setting(value: Option<&str>) -> Lang {
    let lang = match value {
        Some(v) if v.eq_ignore_ascii_case("auto") => Lang::system(),
        Some(v) => Lang::from_code(v).unwrap_or(Lang::Pt),
        None => Lang::Pt,
    };
    set(lang);
    lang
}

fn table() -> &'static HashMap<&'static str, usize> {
    static T: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    T.get_or_init(|| TABLE.iter().enumerate().map(|(i, row)| (row.0, i)).collect())
}

fn pick(i: usize, lang: Lang) -> &'static str {
    let row = &TABLE[i];
    match lang {
        Lang::Pt => row.0,
        Lang::En => row.1,
        Lang::Es => row.2,
        Lang::Zh => row.3,
    }
}

/// Troca as sequências de dígitos por `{n}` e devolve os números achados.
fn template(text: &str) -> Option<(String, Vec<&str>)> {
    let mut out = String::with_capacity(text.len());
    let mut nums = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b',' || b[i] == b'.') && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
                i += 1;
            }
            nums.push(&text[start..i]);
            out.push_str("{n}");
        } else {
            let ch = text[i..].chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (!nums.is_empty()).then_some((out, nums))
}

/// Texto no idioma atual. O que não estiver na tabela fica como está.
pub fn tr(text: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let lang = current();
    if lang == Lang::Pt || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if let Some(&i) = table().get(text) {
        return Cow::Borrowed(pick(i, lang));
    }
    if let Some((key, nums)) = template(text) {
        if let Some(&i) = table().get(key.as_str()) {
            let mut out = String::new();
            let mut it = nums.into_iter();
            let mut rest = pick(i, lang);
            while let Some(p) = rest.find("{n}") {
                out.push_str(&rest[..p]);
                out.push_str(it.next().unwrap_or(""));
                rest = &rest[p + 3..];
            }
            out.push_str(rest);
            return Cow::Owned(out);
        }
    }
    Cow::Borrowed(text)
}

/// Para textos guardados como `&'static str` (tabelas, botões fixos).
pub fn tr_static(text: &'static str) -> &'static str {
    let lang = current();
    if lang == Lang::Pt {
        return text;
    }
    table().get(text).map_or(text, |&i| pick(i, lang))
}

/// Nomes de dias (0 = domingo) e meses (0 = janeiro) no idioma atual.
pub fn weekday(i: usize) -> &'static str {
    const D: [[&str; 7]; 4] = [
        ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"],
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
        ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
        ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"],
    ];
    D[current() as usize][i % 7]
}

pub fn weekday_short(i: usize) -> &'static str {
    const D: [[&str; 7]; 4] = [
        ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."],
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
        ["dom.", "lun.", "mar.", "mié.", "jue.", "vie.", "sáb."],
        ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
    ];
    D[current() as usize][i % 7]
}

/// Iniciais dos dias para o calendário (domingo primeiro).
pub fn weekday_letter(i: usize) -> &'static str {
    const D: [[&str; 7]; 4] = [
        ["D", "S", "T", "Q", "Q", "S", "S"],
        ["S", "M", "T", "W", "T", "F", "S"],
        ["D", "L", "M", "X", "J", "V", "S"],
        ["日", "一", "二", "三", "四", "五", "六"],
    ];
    D[current() as usize][i % 7]
}

pub fn month(i: usize) -> &'static str {
    const M: [[&str; 12]; 4] = [
        ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ];
    M[current() as usize][i % 12]
}

pub fn month_short(i: usize) -> &'static str {
    const M: [[&str; 12]; 4] = [
        ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
        ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ];
    M[current() as usize][i % 12]
}

/// "quinta-feira, 11 de dezembro" / "Thursday, December 11" / "jueves, 11 de diciembre" / "12月11日 星期四".
/// `wd`: 0 = domingo; `m`: 1 a 12.
pub fn long_date(wd: usize, day: u32, m: u32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt => format!("{}, {day} de {}", weekday(wd), month(mi)),
        Lang::En => format!("{}, {} {day}", weekday(wd), month(mi)),
        Lang::Es => format!("{}, {day} de {}", weekday(wd), month(mi)),
        Lang::Zh => format!("{}{day}日 {}", month(mi), weekday(wd)),
    }
}

/// Data curta para a barra: "qui. 11 de dez" / "Thu Dec 11" / "jue. 11 de dic" / "12月11日 周四".
pub fn short_date(wd: usize, day: u32, m: u32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt | Lang::Es => format!("{} {day} de {}", weekday_short(wd), month_short(mi)),
        Lang::En => format!("{} {} {day}", weekday_short(wd), month_short(mi)),
        Lang::Zh => format!("{}{day}日 {}", month(mi), weekday_short(wd)),
    }
}

/// Título do mês no calendário: "dezembro de 2026" / "December 2026" / "2026年12月".
pub fn month_year(m: u32, y: i32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt | Lang::Es => format!("{} de {y}", month(mi)),
        Lang::En => format!("{} {y}", month(mi)),
        Lang::Zh => format!("{y}年{}", month(mi)),
    }
}

include!("i18n_table.rs");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_no_duplicates_and_all_columns() {
        let mut seen = std::collections::HashSet::new();
        for row in TABLE {
            assert!(seen.insert(row.0), "repetido: {}", row.0);
            assert!(!row.1.is_empty() && !row.2.is_empty() && !row.3.is_empty(), "faltando tradução: {}", row.0);
            let n = row.0.matches("{n}").count();
            assert_eq!(n, row.1.matches("{n}").count(), "en {{n}}: {}", row.0);
            assert_eq!(n, row.2.matches("{n}").count(), "es {{n}}: {}", row.0);
            assert_eq!(n, row.3.matches("{n}").count(), "zh {{n}}: {}", row.0);
        }
    }

    #[test]
    fn numbers_are_kept() {
        assert_eq!(template("3 tarefas").unwrap().0, "{n} tarefas");
        assert_eq!(template("Processador 14%  ·  Memória 54%").unwrap().1, vec!["14", "54"]);
        assert!(template("sem números").is_none());
        set(Lang::En);
        assert_eq!(tr("Ligado"), "On");
        assert_eq!(tr("texto que não existe"), "texto que não existe");
        assert_eq!(tr("Fechar as 3 janelas"), "Close all 3 windows");
        assert_eq!(long_date(4, 11, 12), "Thursday, December 11");
        set(Lang::Zh);
        assert_eq!(long_date(4, 11, 12), "12月11日 星期四");
        set(Lang::Es);
        assert_eq!(month_year(12, 2026), "diciembre de 2026");
        set(Lang::Pt);
        assert_eq!(tr("Ligado"), "Ligado");
        assert_eq!(long_date(4, 11, 12), "quinta-feira, 11 de dezembro");
    }
}
