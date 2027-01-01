//! WinApril's own files in `%APPDATA%\WinApril`.

use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA")).join("WinApril").join(name)
}

/// Replaces a JSON file whole: a crash leaves the old one or the new one.
pub fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec(value)?;
    fs::write(&tmp, bytes)?;
    fs::File::options().write(true).open(&tmp)?.sync_all()?;
    fs::rename(tmp, path)
}
