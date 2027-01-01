//! File names and links that come from a server, a page or the clipboard. Nothing here is trusted.
use super::*;

/// Scripts, shortcuts and system files: WinApril never takes them from the browser. Installers
/// (exe, msi, appx, msix) are taken like any file, marked as from the Internet and never opened.
/// The extension keeps the same list (`browser/extension/rules.js`, compared by `browser/test.mjs`).
pub const DANGEROUS: &[&str] = &[
    "appinstaller", "application", "appref-ms", "bat", "chm", "cmd", "com",
    "cpl", "diagcab", "dll", "docm", "gadget", "hta", "inf", "jar", "js", "jse", "lnk",
    "msc", "msp", "pif", "pptm", "ps1", "psm1", "reg", "scf", "scr",
    "settingcontent-ms", "sys", "url", "vb", "vbe", "vbs", "wsf", "wsh", "xlsm",
];

pub fn file_extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or(String::new(), |(_, x)| x.to_ascii_lowercase())
}

pub fn dangerous(name: &str) -> bool {
    DANGEROUS.contains(&file_extension(name).as_str())
}

/// The folders finished files are sorted into, in the order the filter lists them.
pub const CATEGORIES: [&str; 7] = ["Video", "Nhạc", "Ảnh", "Tài liệu", "Tệp nén", "Chương trình", "Khác"];

/// Which of `CATEGORIES` a file belongs to, by its ending.
pub fn category(name: &str) -> usize {
    const KINDS: [&[&str]; 6] = [
        &["mp4", "mkv", "webm", "mov", "avi", "flv", "wmv", "m4v", "ts", "3gp", "mpg", "mpeg"],
        &["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "wma"],
        &["jpg", "jpeg", "png", "gif", "webp", "bmp", "svg", "heic", "avif", "tif", "tiff", "ico"],
        &["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "odt", "ods", "odp", "rtf", "epub", "md"],
        &["zip", "rar", "7z", "gz", "tgz", "tar", "bz2", "xz", "zst", "iso", "cab"],
        &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "apk", "dmg", "deb", "rpm", "appimage"],
    ];
    // a runnable name saved with `.bin` behind it is still a program
    let name = name.strip_suffix(".bin").filter(|stem| stem.contains('.')).unwrap_or(name);
    let ext = file_extension(name);
    KINDS.iter().position(|kind| kind.contains(&ext.as_str())).unwrap_or(CATEGORIES.len() - 1)
}

/// A plain Windows file name: no path, stream, device name or hidden direction marks.
pub fn sanitize(raw: &str) -> String {
    let leaf = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = leaf
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
        })
        .map(|c| if "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let clean = clean.trim_matches([' ', '.']);
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 16 && !e.contains(' ') => (s, Some(e)),
        _ => (clean, None),
    };
    let mut out = String::new();
    for c in stem.chars() {
        if out.encode_utf16().count() + c.len_utf16() > 120 {
            break;
        }
        out.push(c);
    }
    let mut out = out.trim_end_matches([' ', '.']).to_string();
    if out.is_empty() {
        out = "download".into();
    }
    let device = out.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = |p: &str| {
        device.strip_prefix(p).is_some_and(|n| {
            let mut c = n.chars();
            matches!(c.next(), Some('0'..='9' | '¹' | '²' | '³')) && c.next().is_none()
        })
    };
    if matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || numbered("COM")
        || numbered("LPT")
    {
        out.insert(0, '_');
    }
    if let Some(ext) = ext {
        out.push('.');
        out.push_str(ext);
    }
    out
}

/// `name.ext`, `name (1).ext`, ... for a name that is taken.
pub fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.into();
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem} ({n}).{ext}"),
        None => format!("{name} ({n})"),
    }
}

fn percent(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The last part of the link's path, as a file name hint.
pub fn from_url(u: &Url) -> String {
    let leaf = u.path().rsplit('/').next().unwrap_or("");
    percent(leaf).unwrap_or_else(|| leaf.into())
}

/// The file name of a `Content-Disposition` header.
pub fn disposition(header: &str) -> Option<String> {
    let parts: Vec<&str> = header.split(';').map(str::trim).collect();
    let value = |key: &str| {
        parts.iter().find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim().eq_ignore_ascii_case(key).then(|| v.trim())
        })
    };
    if let Some(v) = value("filename*")
        && let Some((charset, rest)) = v.split_once('\'')
        && charset.eq_ignore_ascii_case("utf-8")
        && let Some((_, name)) = rest.split_once('\'')
    {
        return percent(name).filter(|n| !n.is_empty());
    }
    value("filename")
        .map(|v| v.trim_matches('"').to_string())
        .filter(|n| !n.is_empty())
}

/// Every different HTTP(S) link in a pasted text, at most 100.
pub fn links(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Ok(u) = valid(word)
            && !out.iter().any(|x| x == u.as_str())
        {
            out.push(u.into());
            if out.len() == 100 {
                break;
            }
        }
    }
    out
}

/// A copied text that is exactly one link to a file: worth offering to download.
pub fn offered_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.split_whitespace().count() != 1 {
        return None;
    }
    let u = valid(text).ok()?;
    let ext = file_extension(&from_url(&u));
    let known = [
        "7z", "apk", "bz2", "csv", "deb", "dmg", "doc", "docx", "epub", "flac", "gz", "iso",
        "m3u8", "m4a", "mkv", "mov", "mp3", "mp4", "mpd", "pdf", "ppt", "pptx", "rar", "tar",
        "torrent", "webm", "xls", "xlsx", "xz", "zip",
    ];
    known.contains(&ext.as_str()).then(|| u.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hostile_names_become_plain_ones() {
        for (raw, want) in [
            ("../../etc/passwd", "passwd"),
            (r"C:\Windows\evil.dll", "evil.dll"),
            ("a:stream.txt", "a_stream.txt"),
            ("CON", "_CON"),
            ("com1.tar.gz", "_com1.tar.gz"),
            ("lpt¹.txt", "_lpt¹.txt"),
            ("name. . ", "name"),
            ("...", "download"),
            ("", "download"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("Báo cáo <quý 1>.pdf", "Báo cáo _quý 1_.pdf"),
        ] {
            assert_eq!(sanitize(raw), want, "{raw:?}");
            assert_eq!(sanitize(want), want, "idempotent {want:?}");
        }
        let long = sanitize(&format!("{}.mp4", "ă".repeat(400)));
        assert!(long.ends_with(".mp4") && long.encode_utf16().count() <= 125);
        assert!(dangerous("a.BAT") && !dangerous("a.zip") && !dangerous("a.exe"));
        assert_eq!(numbered("a.zip", 2), "a (2).zip");
    }
    #[test]
    fn disposition_and_links() {
        assert_eq!(
            disposition("attachment; filename=\"x.zip\"; filename*=UTF-8''B%C3%A1o.zip").unwrap(),
            "Báo.zip"
        );
        assert_eq!(disposition("attachment; filename=a.pdf").unwrap(), "a.pdf");
        assert!(disposition("inline").is_none());
        assert_eq!(
            links("see https://a.test/1 and https://a.test/1\nfile:///x http://b.test/2").len(),
            2
        );
        assert!(offered_link(" https://a.test/v.mp4?sig=1 ").is_some());
        for no in ["https://a.test/page", "https://a.test/a.exe", "x https://a.test/a.zip", "hello"] {
            assert!(offered_link(no).is_none(), "{no}");
        }
    }
}
