//! The per-user registration that lets Chrome and Edge start `WinAprilNative.exe`. The registry
//! itself is behind a trait, so these rules are tested without one. Nothing is written unless the
//! user presses a button (or ticks the installer's box).
use std::path::{Path, PathBuf};

pub const HOST: &str = "org.winapril.downloads";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Browser {
    Chrome,
    Edge,
}
pub const BROWSERS: [Browser; 2] = [Browser::Chrome, Browser::Edge];

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Browser::Chrome => "Google Chrome",
            Browser::Edge => "Microsoft Edge",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome",
            Browser::Edge => "edge",
        }
    }
    /// Under `HKEY_CURRENT_USER`.
    pub fn key(self) -> String {
        let vendor = match self {
            Browser::Chrome => r"Google\Chrome",
            Browser::Edge => r"Microsoft\Edge",
        };
        format!(r"Software\{vendor}\NativeMessagingHosts\{HOST}")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum State {
    #[default]
    Missing,
    /// Points to this copy and the files are there.
    Connected,
    /// Points to another copy of WinApril that still exists.
    Elsewhere,
    /// Points to a file that is gone, or this copy is incomplete.
    Broken,
}

pub trait Registry {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str) -> bool;
    fn delete(&self, key: &str) -> bool;
}

pub fn manifest(app: &Path) -> PathBuf {
    app.join("native.json")
}

/// The host program and its manifest are both there, with the expected extension ID.
pub fn complete(app: &Path) -> bool {
    let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).ok();
    let shipped = read(include_str!("../../../browser/native.json"));
    app.join("WinAprilNative.exe").is_file()
        && std::fs::read_to_string(manifest(app))
            .ok()
            .and_then(|t| read(&t))
            .is_some_and(|v| {
                shipped.is_some_and(|s| {
                    v["name"] == s["name"] && v["allowed_origins"] == s["allowed_origins"]
                })
            })
}

fn same(a: &str, b: &Path) -> bool {
    a.eq_ignore_ascii_case(&b.to_string_lossy())
}

pub fn state(reg: &dyn Registry, browser: Browser, app: &Path) -> State {
    match reg.get(&browser.key()) {
        None => State::Missing,
        Some(v) if same(&v, &manifest(app)) => {
            if complete(app) {
                State::Connected
            } else {
                State::Broken
            }
        }
        Some(v) if Path::new(&v).is_file() => State::Elsewhere,
        Some(_) => State::Broken,
    }
}

/// Also "reconnect": points the browser at this copy.
pub fn connect(reg: &dyn Registry, browser: Browser, app: &Path) -> bool {
    complete(app) && reg.set(&browser.key(), &manifest(app).to_string_lossy())
}

/// Removes this copy's registration or a dead one; another working copy's is left alone.
pub fn disconnect(reg: &dyn Registry, browser: Browser, app: &Path) -> bool {
    match state(reg, browser, app) {
        State::Missing => true,
        State::Connected | State::Broken => reg.delete(&browser.key()),
        State::Elsewhere => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, fs};
    #[derive(Default)]
    struct Fake(RefCell<HashMap<String, String>>);
    impl Registry for Fake {
        fn get(&self, k: &str) -> Option<String> {
            self.0.borrow().get(k).cloned()
        }
        fn set(&self, k: &str, v: &str) -> bool {
            self.0.borrow_mut().insert(k.into(), v.into());
            true
        }
        fn delete(&self, k: &str) -> bool {
            self.0.borrow_mut().remove(k).is_some()
        }
    }
    fn install(dir: &Path) {
        fs::write(dir.join("WinAprilNative.exe"), "x").unwrap();
        fs::write(manifest(dir), include_str!("../../../browser/native.json")).unwrap();
    }
    #[test]
    fn connect_reconnect_disconnect_per_browser() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let reg = Fake::default();
        assert!(!connect(&reg, Browser::Chrome, a.path()), "incomplete copy");
        assert!(reg.0.borrow().is_empty());
        install(a.path());
        install(b.path());
        assert_eq!(state(&reg, Browser::Edge, a.path()), State::Missing);
        assert!(connect(&reg, Browser::Chrome, a.path()));
        assert_eq!(state(&reg, Browser::Chrome, a.path()), State::Connected);
        assert_eq!(state(&reg, Browser::Edge, a.path()), State::Missing);
        assert_eq!(state(&reg, Browser::Chrome, b.path()), State::Elsewhere);
        assert!(!disconnect(&reg, Browser::Chrome, b.path()));
        assert!(connect(&reg, Browser::Chrome, b.path()));
        assert_eq!(state(&reg, Browser::Chrome, a.path()), State::Elsewhere);
        fs::remove_file(manifest(b.path())).unwrap();
        assert_eq!(state(&reg, Browser::Chrome, a.path()), State::Broken);
        assert!(disconnect(&reg, Browser::Chrome, a.path()));
        assert!(reg.0.borrow().is_empty());
        fs::write(manifest(a.path()), "{}").unwrap();
        assert!(!complete(a.path()));
    }
}
