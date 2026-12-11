//! Idiomas do Vitral: português do Brasil (o texto do código), inglês, espanhol, francês,
//! italiano, russo, japonês e chinês simplificado. Sem escolha na configuração, segue o
//! idioma do Windows.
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
    Fr = 4,
    It = 5,
    Ru = 6,
    Ja = 7,
}

impl Lang {
    /// Na ordem da lista das configurações.
    pub const ALL: [Lang; 8] = [Lang::Pt, Lang::En, Lang::Es, Lang::Fr, Lang::It, Lang::Ru, Lang::Ja, Lang::Zh];

    /// Código usado na configuração (`idioma = en`).
    pub fn code(self) -> &'static str {
        match self {
            Lang::Pt => "pt-BR",
            Lang::En => "en",
            Lang::Es => "es",
            Lang::Zh => "zh-CN",
            Lang::Fr => "fr",
            Lang::It => "it",
            Lang::Ru => "ru",
            Lang::Ja => "ja",
        }
    }

    /// Nome do idioma escrito nele mesmo (para a lista nas configurações).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::Pt => "Português (Brasil)",
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::Zh => "简体中文",
            Lang::Fr => "Français",
            Lang::It => "Italiano",
            Lang::Ru => "Русский",
            Lang::Ja => "日本語",
        }
    }

    pub fn from_code(code: &str) -> Option<Lang> {
        let c = code.trim().to_ascii_lowercase();
        Some(match c.split(['-', '_']).next()? {
            "pt" => Lang::Pt,
            "en" => Lang::En,
            "es" => Lang::Es,
            "zh" => Lang::Zh,
            "fr" => Lang::Fr,
            "it" => Lang::It,
            "ru" => Lang::Ru,
            "ja" => Lang::Ja,
            _ => return None,
        })
    }

    /// Idioma da interface do Windows (o que o Vitral não tiver vira inglês).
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
            0x0C => Lang::Fr,
            0x10 => Lang::It,
            0x19 => Lang::Ru,
            0x11 => Lang::Ja,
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
        4 => Lang::Fr,
        5 => Lang::It,
        6 => Lang::Ru,
        7 => Lang::Ja,
        _ => Lang::Pt,
    }
}

/// Escolhe o idioma pela configuração (`idioma`). Sem configuração (ou "auto"), segue o
/// idioma do Windows; quem quiser outro escolhe nas configurações.
pub fn apply_setting(value: Option<&str>) -> Lang {
    let lang = match value {
        Some(v) if !v.eq_ignore_ascii_case("auto") => Lang::from_code(v).unwrap_or_else(Lang::system),
        _ => Lang::system(),
    };
    set(lang);
    lang
}

fn table() -> &'static HashMap<&'static str, usize> {
    static T: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    T.get_or_init(|| TABLE.iter().enumerate().map(|(i, row)| (row.0, i)).collect())
}

/// Tabela extra (francês, italiano, russo, japonês); só é montada se um deles for usado.
fn more() -> &'static HashMap<&'static str, usize> {
    static T: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    T.get_or_init(|| MORE.iter().enumerate().map(|(i, row)| (row.0, i)).collect())
}

fn pick(i: usize, lang: Lang) -> &'static str {
    let row = &TABLE[i];
    let extra = |col: fn(&(&'static str, &'static str, &'static str, &'static str, &'static str)) -> &'static str| {
        // Sem tradução nesse idioma: inglês.
        more().get(row.0).map_or(row.1, |&j| col(&MORE[j]))
    };
    match lang {
        Lang::Pt => row.0,
        Lang::En => row.1,
        Lang::Es => row.2,
        Lang::Zh => row.3,
        Lang::Fr => extra(|r| r.1),
        Lang::It => extra(|r| r.2),
        Lang::Ru => extra(|r| r.3),
        Lang::Ja => extra(|r| r.4),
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
    const D: [[&str; 7]; 8] = [
        ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"],
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
        ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"],
        ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"],
        ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
        ["domenica", "lunedì", "martedì", "mercoledì", "giovedì", "venerdì", "sabato"],
        ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница", "суббота"],
        ["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"],
    ];
    D[current() as usize][i % 7]
}

pub fn weekday_short(i: usize) -> &'static str {
    const D: [[&str; 7]; 8] = [
        ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."],
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
        ["dom.", "lun.", "mar.", "mié.", "jue.", "vie.", "sáb."],
        ["周日", "周一", "周二", "周三", "周四", "周五", "周六"],
        ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
        ["dom", "lun", "mar", "mer", "gio", "ven", "sab"],
        ["вс", "пн", "вт", "ср", "чт", "пт", "сб"],
        ["日", "月", "火", "水", "木", "金", "土"],
    ];
    D[current() as usize][i % 7]
}

/// Iniciais dos dias para o calendário (domingo primeiro).
pub fn weekday_letter(i: usize) -> &'static str {
    const D: [[&str; 7]; 8] = [
        ["D", "S", "T", "Q", "Q", "S", "S"],
        ["S", "M", "T", "W", "T", "F", "S"],
        ["D", "L", "M", "X", "J", "V", "S"],
        ["日", "一", "二", "三", "四", "五", "六"],
        ["D", "L", "M", "M", "J", "V", "S"],
        ["D", "L", "M", "M", "G", "V", "S"],
        ["В", "П", "В", "С", "Ч", "П", "С"],
        ["日", "月", "火", "水", "木", "金", "土"],
    ];
    D[current() as usize][i % 7]
}

pub fn month(i: usize) -> &'static str {
    const M: [[&str; 12]; 8] = [
        ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"],
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        ["gennaio", "febbraio", "marzo", "aprile", "maggio", "giugno", "luglio", "agosto", "settembre", "ottobre", "novembre", "dicembre"],
        ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ];
    M[current() as usize][i % 12]
}

pub fn month_short(i: usize) -> &'static str {
    const M: [[&str; 12]; 8] = [
        ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"],
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
        ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
        ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
        ["янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек."],
        ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    ];
    M[current() as usize][i % 12]
}

/// Mês "de" uma data em russo (genitivo: "11 декабря").
fn month_ru_genitive(i: usize) -> &'static str {
    const M: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    M[i % 12]
}

/// "quinta-feira, 11 de dezembro" / "Thursday, December 11" / "jueves, 11 de diciembre" / "12月11日 星期四".
/// `wd`: 0 = domingo; `m`: 1 a 12.
pub fn long_date(wd: usize, day: u32, m: u32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt => format!("{}, {day} de {}", weekday(wd), month(mi)),
        Lang::En => format!("{}, {} {day}", weekday(wd), month(mi)),
        Lang::Es => format!("{}, {day} de {}", weekday(wd), month(mi)),
        Lang::Zh | Lang::Ja => format!("{}{day}日 {}", month(mi), weekday(wd)),
        Lang::Fr | Lang::It => format!("{} {day} {}", weekday(wd), month(mi)),
        Lang::Ru => format!("{}, {day} {}", weekday(wd), month_ru_genitive(mi)),
    }
}

/// Data curta para a barra: "qui. 11 de dez" / "Thu Dec 11" / "jue. 11 de dic" / "12月11日 周四".
pub fn short_date(wd: usize, day: u32, m: u32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt | Lang::Es => format!("{} {day} de {}", weekday_short(wd), month_short(mi)),
        Lang::En => format!("{} {} {day}", weekday_short(wd), month_short(mi)),
        Lang::Zh => format!("{}{day}日 {}", month(mi), weekday_short(wd)),
        Lang::Ja => format!("{}{day}日 ({})", month(mi), weekday_short(wd)),
        Lang::Fr | Lang::It => format!("{} {day} {}", weekday_short(wd), month_short(mi)),
        Lang::Ru => format!("{}, {day} {}", weekday_short(wd), month_short(mi)),
    }
}

/// Título do mês no calendário: "dezembro de 2026" / "December 2026" / "2026年12月".
pub fn month_year(m: u32, y: i32) -> String {
    let mi = (m as usize + 11) % 12;
    match current() {
        Lang::Pt | Lang::Es => format!("{} de {y}", month(mi)),
        Lang::En => format!("{} {y}", month(mi)),
        Lang::Zh | Lang::Ja => format!("{y}年{}", month(mi)),
        Lang::Fr | Lang::It | Lang::Ru => format!("{} {y}", month(mi)),
    }
}

include!("i18n_table.rs");
include!("i18n_more.rs");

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
    fn extra_table_matches_main_table() {
        assert_eq!(MORE.len(), TABLE.len(), "francês/italiano/russo/japonês: falta ou sobra texto");
        let main: std::collections::HashSet<_> = TABLE.iter().map(|r| r.0).collect();
        let mut seen = std::collections::HashSet::new();
        for row in MORE {
            assert!(main.contains(row.0), "não está na tabela principal: {}", row.0);
            assert!(seen.insert(row.0), "repetido: {}", row.0);
            let marks = |s: &str| (s.matches("{n}").count(), s.matches("{}").count(), s.matches('\t').count());
            for t in [row.1, row.2, row.3, row.4] {
                assert!(!t.is_empty(), "faltando tradução: {}", row.0);
                assert_eq!(marks(t), marks(row.0), "marcas diferentes: {} → {}", row.0, t);
            }
        }
    }

    /// Chamado por `numbers_are_kept` (o idioma é global: os dois não podem rodar juntos).
    fn new_languages() {
        set(Lang::Fr);
        assert_eq!(tr("Ligado"), "Activé");
        assert_eq!(tr("Fechar as 3 janelas"), "Fermer les 3 fenêtres");
        assert_eq!(long_date(4, 11, 12), "jeudi 11 décembre");
        set(Lang::Ru);
        assert_eq!(long_date(4, 11, 12), "четверг, 11 декабря");
        assert_eq!(month_year(12, 2026), "Декабрь 2026");
        set(Lang::Ja);
        assert_eq!(short_date(4, 11, 12), "12月11日 (木)");
        assert_eq!(tr("Configurações"), "設定");
        set(Lang::It);
        assert_eq!(tr_static("Cancelar"), "Annulla");
        assert_eq!(Lang::from_code("it-IT"), Some(Lang::It));
        set(Lang::Pt);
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
        new_languages();
        set(Lang::Pt);
        assert_eq!(tr("Ligado"), "Ligado");
        assert_eq!(long_date(4, 11, 12), "quinta-feira, 11 de dezembro");
    }
}
