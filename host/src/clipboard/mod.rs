//! Clipboard history: limits, the encrypted store and the rules of what is kept. Everything here is
//! plain Rust so it is tested on any OS; Windows (DPAPI, the clipboard, the popup) is in `win/clipboard`.

pub mod codec;
pub mod dib;
pub mod handoff;
pub mod popup;
pub mod rules;
pub mod store;
#[cfg(test)]
mod tests;

pub use store::{Error, Limits, Meta, Seal, Store};

pub const MAX_ENTRIES: usize = 500;
/// Unpinned entries not used for this long are removed.
pub const MAX_AGE: u64 = 30 * 24 * 60 * 60;
pub const MAX_BYTES: u64 = 200 << 20;
pub const MAX_PINS: usize = 100;
pub const MAX_PIN_BYTES: u64 = 50 << 20;
/// UTF-16 units, as Windows counts them.
pub const MAX_TEXT_UNITS: usize = 1 << 20;
pub const MAX_IMAGE_BYTES: usize = 24 << 20;
pub const MAX_RAW_IMAGE_BYTES: usize = 128 << 20;
pub const MAX_FILES: usize = 512;
/// Characters of each entry kept in the index: what the list shows and what search reads.
pub const SEARCHED_CHARS: usize = 4000;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Text,
    Image,
    Files,
}

/// A small picture of an image entry, top-down BGRA.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// One copy, as it comes from the clipboard or goes back to it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Clip {
    Text(String),
    /// `data` is the packed DIB; `digest` is of the unpacked one, so equal pictures are found.
    Image { data: Vec<u8>, raw_len: u64, width: u32, height: u32, digest: [u8; 32], thumb: Thumb },
    /// Paths only. No file is ever read or copied.
    Files(Vec<String>),
}
