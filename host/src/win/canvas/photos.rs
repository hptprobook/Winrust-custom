//! The pictures of the photo frame: the files of the folder the user chose, one after another.

use std::path::PathBuf;

/// Seconds a picture stays.
const SHOWN: u64 = 30;
/// Seconds between looks into the folder.
const SCAN: u64 = 60;
const FILES: usize = 500;

#[derive(Default)]
pub struct Photos {
    folder: String,
    files: Vec<PathBuf>,
    index: usize,
    shown_at: u64,
    scanned_at: u64,
}

impl Photos {
    /// The picture to show now; `now` is in seconds.
    pub fn step(&mut self, folder: &str, now: u64) -> Option<PathBuf> {
        if folder != self.folder || now >= self.scanned_at + SCAN {
            if folder != self.folder {
                (self.index, self.shown_at) = (0, now);
            }
            self.folder = folder.to_string();
            self.files = scan(folder);
            self.scanned_at = now;
        }
        if now >= self.shown_at + SHOWN {
            self.next(now);
        }
        self.files.get(self.index % self.files.len().max(1)).cloned()
    }

    pub fn next(&mut self, now: u64) {
        self.index = (self.index + 1) % self.files.len().max(1);
        self.shown_at = now;
    }
}

fn scan(folder: &str) -> Vec<PathBuf> {
    if folder.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "gif"].contains(&e.to_ascii_lowercase().as_str())))
        .take(FILES)
        .collect();
    files.sort();
    files
}
