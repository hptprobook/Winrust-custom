//! The history on disk: `index.bin` plus one `<id>.rec` per entry (and `<id>.thm` for pictures), each
//! sealed for the current user and written atomically. A damaged index is moved aside, never overwritten,
//! and nothing is ever written unsealed.

use super::{Clip, Kind, MAX_AGE, MAX_BYTES, MAX_ENTRIES, MAX_FILES, MAX_IMAGE_BYTES, MAX_PIN_BYTES, MAX_PINS, MAX_RAW_IMAGE_BYTES, MAX_TEXT_UNITS, SEARCHED_CHARS, Thumb};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

const INDEX: &str = "index.bin";
const VERSION: u32 = 1;
const DAMAGED: &str = "damaged-";

/// Encryption for the current user (DPAPI on Windows). `None` means it could not be done.
pub trait Seal {
    fn seal(&self, plain: &[u8]) -> Option<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Limits {
    pub entries: usize,
    pub bytes: u64,
    pub pins: usize,
    pub pin_bytes: u64,
    pub age: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { entries: MAX_ENTRIES, bytes: MAX_BYTES, pins: MAX_PINS, pin_bytes: MAX_PIN_BYTES, age: MAX_AGE }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub id: u64,
    pub kind: Kind,
    digest: [u8; 32],
    /// The first part of the text or the paths; empty for pictures.
    pub preview: String,
    pub width: u32,
    pub height: u32,
    pub thumb_width: u32,
    pub thumb_height: u32,
    raw_len: u64,
    /// Number of files, or characters of the text.
    pub count: u64,
    /// What this entry takes on disk.
    pub bytes: u64,
    /// Seconds since 1970 when it was last copied or used.
    pub used: u64,
    pub pinned: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Index {
    version: u32,
    next: u64,
    entries: Vec<Meta>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Error {
    /// Nothing worth keeping, or over a size limit of its kind.
    Rejected,
    /// The pins leave no room.
    Full,
    PinLimit,
    /// The entry is gone or its file is damaged.
    Missing,
    /// Encryption failed: nothing is written.
    Seal,
    Disk,
}

pub struct Store<S: Seal> {
    dir: PathBuf,
    seal: S,
    limits: Limits,
    next: u64,
    /// Newest first.
    entries: Vec<Meta>,
    /// Older data could not be read and was moved aside.
    pub set_aside: bool,
}

/// Writes beside the file and renames over it: a crash leaves the old file or the new one.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("tmp");
    let done = (|| {
        let mut file = fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

fn ours(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(id, ext)| matches!(ext, "rec" | "thm") && id.parse::<u64>().is_ok())
}

fn names(dir: &Path) -> io::Result<Vec<String>> {
    fs::read_dir(dir)?.map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned())).collect()
}

/// Moves the index and the records into a folder of their own.
fn set_aside(dir: &Path, now: u64) -> io::Result<()> {
    let mut target = dir.join(format!("{DAMAGED}{now}"));
    let mut n = 1;
    while target.exists() {
        target = dir.join(format!("{DAMAGED}{now}-{n}"));
        n += 1;
    }
    fs::create_dir(&target)?;
    for name in names(dir)? {
        if name == INDEX || ours(&name) {
            fs::rename(dir.join(&name), target.join(&name))?;
        }
    }
    Ok(())
}

fn digest_of(tag: u8, bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update([tag]);
    hash.update(bytes);
    hash.finalize().into()
}

fn head(text: &str) -> String {
    text.chars().take(SEARCHED_CHARS).collect()
}

impl<S: Seal> Store<S> {
    /// An unreadable disk is an error and nothing is touched; unreadable contents are moved aside.
    pub fn open(dir: &Path, seal: S, limits: Limits, now: u64) -> Result<Self, Error> {
        fs::create_dir_all(dir).map_err(|_| Error::Disk)?;
        let mut store = Store { dir: dir.into(), seal, limits, next: 1, entries: Vec::new(), set_aside: false };
        let sealed = match fs::read(dir.join(INDEX)) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return Err(Error::Disk),
        };
        let index = sealed.as_deref().map(|bytes| {
            store.seal.open(bytes).and_then(|plain| serde_json::from_slice::<Index>(&plain).ok()).filter(|i| i.version == VERSION)
        });
        let files = names(dir).map_err(|_| Error::Disk)?;
        match index {
            Some(Some(index)) => {
                store.next = index.next;
                store.entries = index.entries.into_iter().filter(|e| dir.join(format!("{}.rec", e.id)).is_file()).collect();
                // what a crash left between writing a file and the index
                for name in files {
                    let known = name.rsplit_once('.').and_then(|(id, _)| id.parse::<u64>().ok()).is_some_and(|id| store.entries.iter().any(|e| e.id == id));
                    if (ours(&name) && !known) || name.ends_with(".tmp") {
                        let _ = fs::remove_file(dir.join(name));
                    }
                }
            }
            None if !files.iter().any(|n| ours(n)) => {}
            _ => {
                set_aside(dir, now).map_err(|_| Error::Disk)?;
                store.set_aside = true;
            }
        }
        store.expire(now)?;
        Ok(store)
    }

    pub fn entries(&self) -> &[Meta] {
        &self.entries
    }

    pub fn get(&self, id: u64) -> Option<&Meta> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Bytes on disk: records, pictures and each entry's share of the index.
    pub fn used_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.bytes).sum()
    }

    fn record(&self, id: u64, ext: &str) -> PathBuf {
        self.dir.join(format!("{id}.{ext}"))
    }

    fn write_index(&self, entries: &[Meta]) -> Result<(), Error> {
        let index = Index { version: VERSION, next: self.next, entries: entries.to_vec() };
        let plain = serde_json::to_vec(&index).map_err(|_| Error::Disk)?;
        let sealed = self.seal.seal(&plain).ok_or(Error::Seal)?;
        write_atomic(&self.dir.join(INDEX), &sealed).map_err(|_| Error::Disk)
    }

    /// Saves the new list first and removes files after: a crash leaves orphans, not holes.
    fn commit(&mut self, entries: Vec<Meta>) -> Result<(), Error> {
        self.write_index(&entries)?;
        let old = std::mem::replace(&mut self.entries, entries);
        for gone in old.iter().filter(|o| self.get(o.id).is_none()) {
            let _ = fs::remove_file(self.record(gone.id, "rec"));
            let _ = fs::remove_file(self.record(gone.id, "thm"));
        }
        Ok(())
    }

    /// Drops the oldest unpinned entries until everything fits. `keep` is never dropped.
    fn trim(&self, entries: &mut Vec<Meta>, keep: u64) -> Result<(), Error> {
        loop {
            let total: u64 = entries.iter().map(|e| e.bytes).sum();
            if entries.len() <= self.limits.entries && total <= self.limits.bytes {
                return Ok(());
            }
            let oldest = entries.iter().rposition(|e| !e.pinned && e.id != keep).ok_or(Error::Full)?;
            entries.remove(oldest);
        }
    }

    /// A repeat of a kept entry only moves it to the top. Returns its id.
    pub fn add(&mut self, clip: &Clip, now: u64) -> Result<u64, Error> {
        let (kind, digest, preview, plain, thumb, raw_len, width, height, count) = match clip {
            Clip::Text(text) => {
                let units = text.encode_utf16().count();
                if text.trim().is_empty() || units > MAX_TEXT_UNITS {
                    return Err(Error::Rejected);
                }
                (Kind::Text, digest_of(1, text.as_bytes()), head(text), text.as_bytes().to_vec(), None, 0, 0, 0, text.chars().count())
            }
            Clip::Image { data, raw_len, width, height, digest, thumb } => {
                if data.is_empty() || data.len() > MAX_IMAGE_BYTES || *raw_len == 0 || *raw_len > MAX_RAW_IMAGE_BYTES as u64 || *width == 0 || *height == 0 {
                    return Err(Error::Rejected);
                }
                (Kind::Image, digest_of(2, digest), String::new(), data.clone(), Some(thumb), *raw_len, *width, *height, 1)
            }
            Clip::Files(files) => {
                if files.is_empty() || files.len() > MAX_FILES {
                    return Err(Error::Rejected);
                }
                let plain = serde_json::to_vec(files).map_err(|_| Error::Rejected)?;
                (Kind::Files, digest_of(3, &plain), head(&files.join("\n")), plain, None, 0, 0, 0, files.len())
            }
        };
        if let Some(id) = self.entries.iter().find(|e| e.digest == digest).map(|e| e.id) {
            self.touch(id, now)?;
            return Ok(id);
        }
        let sealed = self.seal.seal(&plain).ok_or(Error::Seal)?;
        let picture = match thumb.filter(|t| !t.pixels.is_empty()) {
            Some(t) => Some((t.width, t.height, self.seal.seal(&t.pixels).ok_or(Error::Seal)?)),
            None => None,
        };
        let id = self.next;
        let mut meta = Meta {
            id,
            kind,
            digest,
            preview,
            width,
            height,
            thumb_width: picture.as_ref().map_or(0, |p| p.0),
            thumb_height: picture.as_ref().map_or(0, |p| p.1),
            raw_len,
            count: count as u64,
            bytes: 0,
            used: now,
            pinned: false,
        };
        let listed = serde_json::to_vec(&meta).map_err(|_| Error::Disk)?.len();
        meta.bytes = (sealed.len() + picture.as_ref().map_or(0, |p| p.2.len()) + listed) as u64;
        let mut entries = self.entries.clone();
        entries.insert(0, meta);
        self.trim(&mut entries, id)?;
        let written = write_atomic(&self.record(id, "rec"), &sealed).and_then(|()| match &picture {
            Some(p) => write_atomic(&self.record(id, "thm"), &p.2),
            None => Ok(()),
        });
        self.next += 1;
        let done = written.map_err(|_| Error::Disk).and_then(|()| self.commit(entries));
        if done.is_err() {
            let _ = fs::remove_file(self.record(id, "rec"));
            let _ = fs::remove_file(self.record(id, "thm"));
        }
        done.map(|()| id)
    }

    fn read(&self, id: u64, ext: &str) -> Option<Vec<u8>> {
        self.seal.open(&fs::read(self.record(id, ext)).ok()?)
    }

    /// The whole entry. A damaged record is kept aside under another name and leaves the list.
    pub fn load(&mut self, id: u64) -> Result<Clip, Error> {
        let meta = self.get(id).ok_or(Error::Missing)?.clone();
        let clip = self.read(id, "rec").and_then(|plain| match meta.kind {
            Kind::Text => String::from_utf8(plain).ok().map(Clip::Text),
            Kind::Files => serde_json::from_slice(&plain).ok().map(Clip::Files),
            Kind::Image => Some(Clip::Image { data: plain, raw_len: meta.raw_len, width: meta.width, height: meta.height, digest: meta.digest, thumb: Thumb::default() }),
        });
        match clip {
            Some(clip) => Ok(clip),
            None => {
                let _ = fs::rename(self.record(id, "rec"), self.dir.join(format!("{id}.rec.damaged")));
                let _ = self.delete(id);
                Err(Error::Missing)
            }
        }
    }

    pub fn thumb(&self, id: u64) -> Option<Thumb> {
        let meta = self.get(id)?;
        let pixels = self.read(id, "thm")?;
        (pixels.len() == meta.thumb_width as usize * meta.thumb_height as usize * 4).then_some(Thumb { width: meta.thumb_width, height: meta.thumb_height, pixels })
    }

    /// Copied or used again: to the top, and its age starts over.
    pub fn touch(&mut self, id: u64, now: u64) -> Result<(), Error> {
        let mut entries = self.entries.clone();
        let at = entries.iter().position(|e| e.id == id).ok_or(Error::Missing)?;
        let mut meta = entries.remove(at);
        meta.used = now;
        entries.insert(0, meta);
        self.commit(entries)
    }

    pub fn set_pinned(&mut self, id: u64, pinned: bool, now: u64) -> Result<(), Error> {
        let mut entries = self.entries.clone();
        let at = entries.iter().position(|e| e.id == id).ok_or(Error::Missing)?;
        if entries[at].pinned == pinned {
            return Ok(());
        }
        if pinned {
            let (count, bytes) = entries.iter().filter(|e| e.pinned).fold((0, 0), |(n, b), e| (n + 1, b + e.bytes));
            if count >= self.limits.pins || bytes + entries[at].bytes > self.limits.pin_bytes {
                return Err(Error::PinLimit);
            }
        } else {
            // an old pin must not vanish the moment it is let go
            entries[at].used = now;
        }
        entries[at].pinned = pinned;
        self.commit(entries)
    }

    pub fn delete(&mut self, id: u64) -> Result<(), Error> {
        let mut entries = self.entries.clone();
        entries.retain(|e| e.id != id);
        self.commit(entries)
    }

    /// `all` removes pins and everything that was set aside as damaged too.
    pub fn clear(&mut self, all: bool) -> Result<(), Error> {
        let mut entries = self.entries.clone();
        entries.retain(|e| !all && e.pinned);
        self.commit(entries)?;
        if all {
            for name in names(&self.dir).map_err(|_| Error::Disk)? {
                let path = self.dir.join(&name);
                if name.starts_with(DAMAGED) {
                    fs::remove_dir_all(path).map_err(|_| Error::Disk)?;
                } else if name.ends_with(".damaged") {
                    fs::remove_file(path).map_err(|_| Error::Disk)?;
                }
            }
            self.set_aside = false;
        }
        Ok(())
    }

    /// Removes unpinned entries past their age. A time in the future (the clock was set back) counts
    /// from now, so a wrong clock cannot keep an entry for ever. True when the list changed.
    pub fn expire(&mut self, now: u64) -> Result<bool, Error> {
        let mut entries = self.entries.clone();
        for e in &mut entries {
            e.used = e.used.min(now);
        }
        entries.retain(|e| e.pinned || now - e.used < self.limits.age);
        if entries == self.entries {
            return Ok(false);
        }
        self.commit(entries)?;
        Ok(true)
    }
}
