//! One bounded request per sendNativeMessage invocation. Never echo URLs.
use super::*;
use std::io::Read;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: String,
    url: String,
}
pub fn serve(origin: &str, dir: &Path, mut input: impl Read, mut output: impl Write) -> Result<()> {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../browser/native.json"))?;
    if manifest["allowed_origins"][0].as_str() != Some(origin) {
        return Err(bad());
    }
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if !(1..=16384).contains(&n) {
        return Err(bad());
    }
    let mut buf = vec![0; n];
    input.read_exact(&mut buf)?;
    let Request { id, url } = serde_json::from_slice(&buf)?;
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let ok = valid(&url)
        .is_ok_and(|u| matches!(extension(&u).as_str(), "mp4" | "webm" | "mpd" | "m3u8"))
        && edit(dir, |q| q.add(&url, &id)).is_ok();
    let data = serde_json::to_vec(&serde_json::json!({"id":id,"ok":ok}))?;
    output.write_all(&(data.len() as u32).to_le_bytes())?;
    output.write_all(&data)?;
    output.flush()
}
