//! Pictures are kept deflated (zlib, with its checksum). The codec is part of the program, so it
//! works the same on every Windows and under Wine.

use super::MAX_RAW_IMAGE_BYTES;
use miniz_oxide::{deflate::compress_to_vec_zlib, inflate::decompress_to_vec_zlib_with_limit};

/// The fastest level: a screen capture shrinks well already, and copying must not feel slow.
const LEVEL: u8 = 1;

/// `None` for nothing, and for more than a picture may be.
pub fn compress(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.is_empty() || raw.len() > MAX_RAW_IMAGE_BYTES {
        return None;
    }
    let mut packed = compress_to_vec_zlib(raw, LEVEL);
    packed.shrink_to_fit();
    Some(packed)
}

/// Exactly `raw_len` bytes or `None`; never more than that is unpacked.
pub fn decompress(packed: &[u8], raw_len: u64) -> Option<Vec<u8>> {
    let raw_len = usize::try_from(raw_len).ok().filter(|n| (1..=MAX_RAW_IMAGE_BYTES).contains(n))?;
    decompress_to_vec_zlib_with_limit(packed, raw_len).ok().filter(|raw| raw.len() == raw_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Vec<u8> {
        (0..200_000u32).map(|i| (i / 777) as u8).collect()
    }

    #[test]
    fn round_trips_and_shrinks() {
        let raw = picture();
        let packed = compress(&raw).unwrap();
        assert!(packed.len() < raw.len() / 4);
        assert_eq!(decompress(&packed, raw.len() as u64).unwrap(), raw);
    }

    #[test]
    fn refuses_bad_and_cut_data() {
        let raw = picture();
        let packed = compress(&raw).unwrap();
        let len = raw.len() as u64;
        assert!(decompress(b"not a picture", len).is_none());
        assert!(decompress(&[], len).is_none());
        assert!(decompress(&packed[..packed.len() / 2], len).is_none());
        let mut changed = packed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(decompress(&changed, len).is_none(), "the checksum must be checked");
    }

    #[test]
    fn keeps_to_the_promised_size() {
        let raw = picture();
        let packed = compress(&raw).unwrap();
        let len = raw.len() as u64;
        for wrong in [0, 1, len - 1, len + 1, MAX_RAW_IMAGE_BYTES as u64 + 1, u64::MAX] {
            assert!(decompress(&packed, wrong).is_none(), "{wrong}");
        }
        assert!(compress(&[]).is_none());
        assert!(compress(&vec![0; MAX_RAW_IMAGE_BYTES + 1]).is_none());
    }
}
