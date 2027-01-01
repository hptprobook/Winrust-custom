//! What is not kept, and what a text is.

/// Password managers, left out until the user edits the list.
pub const DEFAULT_EXCLUDED: [&str; 4] = ["keepass.exe", "keepassxc.exe", "1password.exe", "bitwarden.exe"];

/// The file name of a program path, lower case: what the exclusion list holds.
pub fn program_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).trim().to_lowercase()
}

/// Is any of these programs (clipboard owner, window in front) on the list?
pub fn excluded<'a>(list: &[String], programs: impl IntoIterator<Item = &'a str>) -> bool {
    programs.into_iter().map(program_name).any(|p| !p.is_empty() && list.iter().any(|l| program_name(l) == p))
}

/// Token beginnings that are credentials, with the shortest length that is one.
const PREFIXES: [(&str, usize); 14] = [
    ("ghp_", 30),
    ("gho_", 30),
    ("ghs_", 30),
    ("github_pat_", 30),
    ("glpat-", 20),
    ("sk_live_", 20),
    ("rk_live_", 20),
    ("sk-", 24),
    ("xoxb-", 20),
    ("xoxp-", 20),
    ("xoxa-", 20),
    ("AIza", 35),
    ("AKIA", 20),
    ("ASIA", 20),
];

const NAMES: [&str; 9] = ["password", "passwd", "pwd", "secret", "api_key", "apikey", "access_token", "client_secret", "private_key"];

fn token_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '=' | '+' | '/')
}

/// A guess, on purpose narrow: private keys, well-known token forms, JWTs and `password=…` lines.
pub fn likely_secret(text: &str) -> bool {
    if text.contains("-----BEGIN") && text.contains("PRIVATE KEY") {
        return true;
    }
    let token = |word: &str| {
        PREFIXES.iter().any(|&(p, len)| word.len() >= len && word.starts_with(p))
            || (word.len() > 40 && word.starts_with("eyJ") && word.matches('.').count() == 2)
    };
    if text.split(|c: char| !token_char(c)).any(|w| token(w) || w.split('=').any(token)) {
        return true;
    }
    text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        if lower.trim_start().starts_with("authorization: bearer ") {
            return true;
        }
        let Some((name, value)) = lower.split_once(['=', ':']) else { return false };
        let name = name.trim().trim_matches(['"', '\'']);
        let value = value.trim().trim_end_matches([',', ';']).trim_matches(['"', '\'']);
        // one word of some length: "Password: see the mail" is prose
        NAMES.iter().any(|n| name.ends_with(n)) && value.len() >= 6 && !value.contains(char::is_whitespace)
    })
}

/// The text, when it is exactly one http or https address with a host.
pub fn single_url(text: &str) -> Option<&str> {
    let text = text.trim();
    if text.len() > 8192 || text.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let scheme = text.split_once("://")?;
    if !(scheme.0.eq_ignore_ascii_case("http") || scheme.0.eq_ignore_ascii_case("https")) {
        return None;
    }
    let authority = scheme.1.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => host.split(':').next()?,
    };
    (!host.is_empty()).then_some(text)
}
