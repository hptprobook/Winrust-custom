//! The WinApril theme's video wallpaper behind the WinRust panels. WinApril's host decodes it into shared
//! memory (host `src/win/frames.rs`, already washed with the theme's background); a program that calls
//! `enable` paints the newest frame instead of the picture or the tint. Layout: magic u32 @0, sequence u32 @4
//! (odd while writing), width u32 @8, height u32 @12, heartbeat u64 @16, BGRX pixels @32, top row first.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering, fence},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, RECT},
    Graphics::Gdi::*,
    System::{Memory::*, SystemInformation::GetTickCount64},
};

const MAGIC: u32 = 0x3146_4744;
const HEADER: usize = 32;
const MAX_W: u32 = 640;
const MAX_H: u32 = 360;
/// A writer that stopped beating this long ago is gone.
const STALE_MS: u64 = 3000;
/// How often a missing writer is looked for.
const RETRY_MS: u64 = 1000;

static ENABLED: AtomicBool = AtomicBool::new(false);

struct Reader {
    /// Which video: 0 is the shared one, a display with its own has `.n` after the name.
    index: u32,
    mapping: usize,
    view: usize,
    tried: u64,
    /// The sequence number `pixels` was copied at; 0 = no frame.
    seq: u32,
    size: (i32, i32),
    pixels: Vec<u8>,
}

static READERS: Mutex<Vec<Reader>> = Mutex::new(Vec::new());

fn reader(readers: &mut Vec<Reader>, index: u32) -> &mut Reader {
    let at = readers.iter().position(|r| r.index == index).unwrap_or_else(|| {
        readers.push(Reader { index, mapping: 0, view: 0, tried: 0, seq: 0, size: (0, 0), pixels: Vec::new() });
        readers.len() - 1
    });
    &mut readers[at]
}

pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

/// The part of a `w` x `h` picture that covers a `dw` x `dh` area without stretching it out of shape.
fn cover(w: i32, h: i32, dw: i32, dh: i32) -> (i32, i32, i32, i32) {
    let scale = (dw as f32 / w as f32).max(dh as f32 / h as f32);
    let (sw, sh) = (((dw as f32 / scale).round() as i32).clamp(1, w), ((dh as f32 / scale).round() as i32).clamp(1, h));
    ((w - sw) / 2, (h - sh) / 2, sw, sh)
}

impl Reader {
    fn close(&mut self) {
        if self.view != 0 {
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view as *mut _ });
                CloseHandle(self.mapping as HANDLE);
            }
        }
        (self.mapping, self.view, self.seq) = (0, 0, 0);
        self.pixels = Vec::new();
    }

    fn open(&mut self, now: u64) {
        if self.view != 0 || (self.tried != 0 && now.saturating_sub(self.tried) < RETRY_MS) {
            return;
        }
        self.tried = now;
        let suffix = if self.index == 0 { String::new() } else { format!(".{}", self.index) };
        let name: Vec<u16> = format!("Local\\WinAprilFrame{suffix}\0").encode_utf16().collect();
        unsafe {
            let mapping = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
            if mapping.is_null() {
                return;
            }
            let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, HEADER + (MAX_W * MAX_H * 4) as usize).Value;
            if view.is_null() {
                CloseHandle(mapping);
                return;
            }
            (self.mapping, self.view) = (mapping as usize, view as usize);
        }
    }

    /// Takes over the newest frame. False when nothing is playing.
    fn refresh(&mut self) -> bool {
        let now = unsafe { GetTickCount64() };
        self.open(now);
        if self.view == 0 {
            return false;
        }
        let base = self.view as *const u8;
        unsafe {
            let word = |at: usize| &*base.add(at).cast::<AtomicU32>();
            let beat = std::ptr::read_volatile(base.add(16).cast::<u64>());
            if word(0).load(Ordering::Acquire) != MAGIC || GetTickCount64().saturating_sub(beat) > STALE_MS {
                self.close(); // stopped, or left over from a host that died
                return false;
            }
            let seq = word(4).load(Ordering::Acquire);
            if seq & 1 == 0 && seq != self.seq {
                let (w, h) = (word(8).load(Ordering::Relaxed), word(12).load(Ordering::Relaxed));
                if (1..=MAX_W).contains(&w) && (1..=MAX_H).contains(&h) {
                    self.pixels.resize((w * h * 4) as usize, 0);
                    std::ptr::copy_nonoverlapping(base.add(HEADER), self.pixels.as_mut_ptr(), self.pixels.len());
                    fence(Ordering::Acquire);
                    // a frame written over meanwhile is taken on the next call
                    self.seq = if word(4).load(Ordering::Relaxed) == seq { seq } else { 0 };
                    self.size = (w as i32, h as i32);
                }
            }
        }
        !self.pixels.is_empty()
    }
}

/// Changes with every new frame of any video; None while none plays.
pub fn seq() -> Option<u32> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let theme = super::winapril::current()?;
    let own = theme.own.iter().filter_map(|(_, own)| match own {
        super::winapril::Own::Frames(index) => Some(*index),
        _ => None,
    });
    let mut readers = READERS.lock().unwrap_or_else(|e| e.into_inner());
    std::iter::once(0).chain(own).fold(None, |mixed: Option<u32>, index| {
        let reader = reader(&mut readers, index);
        match reader.refresh() {
            true => Some(mixed.unwrap_or(0).wrapping_mul(31).wrapping_add(reader.seq)),
            false => mixed,
        }
    })
}

/// Paints the newest frame of video `index` over `r`. False when it does not play.
///
/// # Safety
/// `dc` must be a valid device context for the whole call.
pub(super) unsafe fn paint(dc: HDC, r: RECT, index: u32) -> bool {
    if !ENABLED.load(Ordering::Relaxed) {
        return false;
    }
    let mut readers = READERS.lock().unwrap_or_else(|e| e.into_inner());
    let reader = reader(&mut readers, index);
    if !reader.refresh() {
        return false;
    }
    let (w, h) = reader.size;
    let (rw, rh) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    let (x, y, sw, sh) = cover(w, h, rw, rh);
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
        let old = SetStretchBltMode(dc, HALFTONE);
        SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
        let lines = StretchDIBits(dc, r.left, r.top, rw, rh, x, y, sw, sh, reader.pixels.as_ptr().cast(), &info, DIB_RGB_COLORS, SRCCOPY);
        SetStretchBltMode(dc, old);
        lines > 0
    }
}

#[cfg(test)]
mod tests {
    use super::cover;

    #[test]
    fn a_frame_covers_the_area_from_its_middle() {
        assert_eq!(cover(640, 360, 1920, 1080), (0, 0, 640, 360));
        assert_eq!(cover(640, 360, 1920, 48), (0, 172, 640, 16));
        assert_eq!(cover(640, 360, 500, 1000), (230, 0, 180, 360));
    }
}
