//! Acha o endereço da chamada de vídeo num compromisso (local, descrição ou campos próprios).

/// Serviços conhecidos: (domínio, começo do caminho). Só entram endereços https do próprio
/// domínio ou de um subdomínio dele; o convite pode ter vindo de qualquer pessoa.
const SERVICES: [(&str, &[&str]); 19] = [
    ("meet.google.com", &["/"]),
    ("teams.microsoft.com", &["/l/meetup-join", "/meet/", "/l/meeting"]),
    ("teams.live.com", &["/meet/"]),
    ("teams.cloud.microsoft", &["/l/meetup-join", "/meet/"]),
    ("zoom.us", &["/j/", "/my/", "/w/", "/s/", "/wc/"]),
    ("zoom.com", &["/j/", "/my/", "/w/"]),
    ("zoomgov.com", &["/j/", "/my/"]),
    ("webex.com", &["/"]),
    ("whereby.com", &["/"]),
    ("meet.jit.si", &["/"]),
    ("8x8.vc", &["/"]),
    ("meet.goto.com", &["/"]),
    ("gotomeet.me", &["/"]),
    ("gotomeeting.com", &["/join/"]),
    ("chime.aws", &["/"]),
    ("join.skype.com", &["/"]),
    ("app.slack.com", &["/huddle/"]),
    ("meet.proton.me", &["/"]),
    ("meeting.zoho.com", &["/"]),
];

/// O primeiro endereço de reunião do texto.
pub fn find(text: &str) -> Option<String> {
    let mut rest = text;
    while let Some(i) = find_https(rest) {
        let tail = &rest[i..];
        let end = tail.find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '\\' | '|' | '`' | ',')).unwrap_or(tail.len());
        let url = tail[..end].trim_end_matches(['.', ';', ':', '!', '*', '_']).replace("&amp;", "&");
        if is_meeting(&url) {
            return Some(url);
        }
        rest = &tail[8.min(tail.len())..];
    }
    None
}

fn find_https(t: &str) -> Option<usize> {
    t.as_bytes().windows(8).position(|w| w.eq_ignore_ascii_case(b"https://"))
}

pub fn is_meeting(url: &str) -> bool {
    if url.len() > 2000 || !url.is_ascii() || url.len() < 9 || !url[..8].eq_ignore_ascii_case("https://") {
        return false;
    }
    let after = &url[8..];
    let cut = after.find(['/', '?', '#']).unwrap_or(after.len());
    let host = after[..cut].to_ascii_lowercase();
    let path = &after[cut..];
    // "usuario@site" e "site:porta" servem para disfarçar o destino.
    if host.contains(['@', ':', '%']) || path.len() < 2 {
        return false;
    }
    SERVICES.iter().any(|(domain, starts)| {
        let own = host == *domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'));
        own && starts.iter().any(|s| path.starts_with(s))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_link_in_real_invites() {
        assert_eq!(find("Sala 3\nhttps://meet.google.com/abc-defg-hij.").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(find("Entre: <a href=\"https://empresa.zoom.us/j/123?pwd=a&amp;x=1\">aqui</a>").as_deref(), Some("https://empresa.zoom.us/j/123?pwd=a&x=1"));
        assert_eq!(
            find("Veja https://exemplo.com/pauta e depois <https://teams.microsoft.com/l/meetup-join/19%3ameeting/0?context=%7b%7d>").as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting/0?context=%7b%7d")
        );
        assert_eq!(find("Reunião na sala 2"), None);
        assert_eq!(find("https://"), None);
        assert_eq!(find("ação https://ção"), None);
    }

    #[test]
    fn refuses_lookalikes() {
        for bad in [
            "http://meet.google.com/abc",
            "https://meet.google.com.golpe.com/abc",
            "https://notzoom.us/j/1",
            "https://zoom.us@golpe.com/j/1",
            "https://golpe.com/https://zoom.us/j/1",
            "https://zoom.us/download",
            "https://meet.google.com",
            "https://meet.google.com/",
        ] {
            assert!(!is_meeting(bad), "{bad}");
        }
    }
}
