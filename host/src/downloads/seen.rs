//! When each browser's extension last reached the native host: the proof shown in WinApril.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq, Debug)]
pub struct Seen {
    pub at: u64,
    pub version: String,
}

pub fn read(dir: &Path) -> BTreeMap<String, Seen> {
    fs::read(dir.join("seen.json"))
        .ok()
        .filter(|d| d.len() < 4096)
        .and_then(|d| serde_json::from_slice(&d).ok())
        .unwrap_or_default()
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_secs())
}

pub(super) fn record(dir: &Path, browser: &str, version: &str) -> Result<()> {
    safe_dir(dir)?;
    regular(&dir.join("seen.json"))?;
    let mut all = read(dir);
    all.insert(
        browser.into(),
        Seen {
            at: now(),
            version: version.into(),
        },
    );
    atomic(&dir.join("seen.json"), &serde_json::to_vec(&all)?)
}
