pub fn product(code: &str) -> bool {
    code.len() == 38
        && code.bytes().enumerate().all(|(i, b)| match i {
            0 => b == 123,
            37 => b == 125,
            9 | 14 | 19 | 24 => b == 45,
            _ => b.is_ascii_hexdigit(),
        })
}
pub const RETENTION: u64 = 30 * 86400;
pub fn expired(created: u64, now: u64) -> bool {
    now.saturating_sub(created) >= RETENTION
}
pub fn protected(s: &str) -> bool {
    s.to_lowercase().split(['\\', '/']).any(|p| {
        p.ends_with(['.', ' '])
            || p.contains("credential")
            || p.contains("password")
            || matches!(
                p,
                "." | ".."
                    | "common files"
                    | "shared"
                    | "common"
                    | "secrets"
                    | "vault"
                    | "wallet"
                    | "cookies"
                    | "user data"
                    | "profiles"
                    | "microsoft"
                    | "windows"
                    | "winapril"
                    | "winapril-rid"
            )
    })
}
#[derive(Debug, PartialEq)]
pub enum Status {
    Cancelled,
    Reboot,
    Failed,
    StillInstalled,
    Removed,
}
pub fn result(code: u32, cancel: bool, present: bool) -> Status {
    if cancel || matches!(code, 1602 | 1223) {
        Status::Cancelled
    } else if matches!(code, 1641 | 3010) {
        Status::Reboot
    } else if code != 0 {
        Status::Failed
    } else if present {
        Status::StillInstalled
    } else {
        Status::Removed
    }
}
pub fn run_key(key: &str) -> bool {
    key.eq_ignore_ascii_case(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run")
        || key.eq_ignore_ascii_case(r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce")
}
pub fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let a = items.next()?;
    items.next().is_none().then_some(a)
}

#[derive(Debug, PartialEq)]
pub enum Route {
    Package,
    Machine,
    User,
}
pub fn route(id: &str) -> Option<Route> {
    let (source, rest) = id.split_once(':')?;
    if source == "APPX" && !rest.is_empty() {
        return Some(Route::Package);
    }
    let (view, key) = rest.split_once(':')?;
    if !matches!(view, "32" | "64") || key.is_empty() || key.contains('\\') {
        return None;
    }
    match source {
        "HKLM" => Some(Route::Machine),
        "HKCU" => Some(Route::User),
        _ => None,
    }
}
pub fn interactive(args: &str) -> bool {
    !args.split_whitespace().any(|a| {
        matches!(
            a.trim_matches('"').to_ascii_lowercase().as_str(),
            "/s" | "/silent"
                | "/verysilent"
                | "/quiet"
                | "/qn"
                | "--silent"
                | "--quiet"
                | "-silent"
                | "-s"
                | "/passive"
        )
    })
}
