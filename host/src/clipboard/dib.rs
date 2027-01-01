//! The byte formats of the clipboard. DIB checks, the file drop block and the old pin file are ported
//! from WinRust's `hist` module (MIT OR Apache-2.0, see NOTICE.md).

use super::Thumb;

pub const THUMB_WIDTH: u32 = 96;
pub const THUMB_HEIGHT: u32 = 64;

fn word(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Size and where the pixels start, only when all pixels the header promises are there.
/// A negative height is a top-down picture.
fn layout(dib: &[u8]) -> Option<(u32, i32, u16, usize, u64)> {
    let header = word(dib, 0)? as usize;
    if dib.len() < 40 || header < 40 {
        return None;
    }
    let width = word(dib, 4)? as i32;
    let height = word(dib, 8)? as i32;
    let bpp = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = word(dib, 16)?;
    let colors = word(dib, 32)? as usize;
    if width <= 0 || height == 0 || height == i32::MIN || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) || !matches!(compression, 0 | 3) {
        return None;
    }
    let masks = if header == 40 && compression == 3 { 12 } else { 0 };
    let palette = match colors {
        0 if bpp <= 8 => (1usize << bpp) * 4,
        n => n.checked_mul(4)?,
    };
    let offset = header.checked_add(masks)?.checked_add(palette)?;
    let stride = (width as u64 * u64::from(bpp)).div_ceil(32) * 4;
    let size = stride.checked_mul(u64::from(height.unsigned_abs()))?;
    (offset < dib.len() && size <= (dib.len() - offset) as u64).then_some((width as u32, height, bpp, offset, stride))
}

pub fn dimensions(dib: &[u8]) -> Option<(u32, u32)> {
    layout(dib).map(|l| (l.0, l.1.unsigned_abs()))
}

/// A small BGRA copy for the list. Only 24 and 32 bit pictures get one.
pub fn thumbnail(dib: &[u8]) -> Thumb {
    let Some((width, height, bpp, offset, stride)) = layout(dib) else { return Thumb::default() };
    if !matches!(bpp, 24 | 32) {
        return Thumb::default();
    }
    let rows = height.unsigned_abs();
    let shrink = (width as f32 / THUMB_WIDTH as f32).max(rows as f32 / THUMB_HEIGHT as f32).max(1.0);
    let (w, h) = (((width as f32 / shrink) as u32).max(1), ((rows as f32 / shrink) as u32).max(1));
    let step = usize::from(bpp) / 8;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let line = (u64::from(y) * u64::from(rows) / u64::from(h)) as u32;
        // a bottom-up picture has its last line first
        let stored = if height > 0 { rows - 1 - line } else { line };
        let start = offset + (u64::from(stored) * stride) as usize;
        for x in 0..w {
            let at = start + (u64::from(x) * u64::from(width) / u64::from(w)) as usize * step;
            pixels.extend_from_slice(&dib[at..at + 3]);
            pixels.push(255);
        }
    }
    Thumb { width: w, height: h, pixels }
}

/// CF_HDROP: a DROPFILES header of 20 bytes, then the wide paths, each ended by a zero and the list by one more.
pub fn drop_block(files: &[String]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(20u32.to_le_bytes());
    b.extend([0u8; 12]);
    b.extend(1u32.to_le_bytes());
    for unit in files.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]) {
        b.extend(unit.to_le_bytes());
    }
    b
}

/// The pinned texts of WinRust's `clipboard-pins.bin`, after decryption: each behind its byte length.
/// `None` when the bytes are not whole.
pub fn old_pins(mut b: &[u8]) -> Option<Vec<String>> {
    let mut texts = Vec::new();
    while !b.is_empty() {
        let (len, rest) = b.split_first_chunk::<4>()?;
        let (text, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        texts.push(std::str::from_utf8(text).ok()?.to_string());
        b = rest;
    }
    Some(texts)
}
