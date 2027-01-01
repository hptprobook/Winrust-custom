use super::*;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Read, path::Path};
use winapril::files::{file, write};

fn store(ico: Vec<u8>) -> Option<PathBuf> {
    let path = file("art").join(format!("{:x}.ico", Sha256::digest(&ico)));
    fs::create_dir_all(path.parent()?).ok()?;
    if !path.exists() {
        let image = image::load_from_memory_with_format(&ico, image::ImageFormat::Ico).ok()?;
        image.save(path.with_extension("png")).ok()?;
        fs::write(&path, ico).ok()?;
    }
    Some(path)
}
fn import(path: &Path) -> Option<Vec<u8>> {
    if !matches!(path.components().next()?,std::path::Component::Prefix(p) if matches!(p.kind(),std::path::Prefix::Disk(_))) {
        return None;
    }
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW};
    let root = path.ancestors().last()?;
    if !path.is_absolute() || unsafe { GetDriveTypeW(wide(root).as_ptr()) } != 3 {
        return None;
    } // DRIVE_FIXED
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if fs::symlink_metadata(part).ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut data = vec![];
    fs::File::open(path).ok()?.take(4 * 1024 * 1024 + 1).read_to_end(&mut data).ok()?;
    artwork::convert(&data, &path.extension()?.to_str()?.to_ascii_lowercase())
}
/// An imported picture stands for all three roles.
pub(super) fn custom(path: &Path) -> Option<Vec<PathBuf>> {
    import(path).and_then(store).map(|ic| vec![ic; 3])
}
/// The built-in artwork of a theme: folder, text file, Start.
pub(super) fn preview(theme: usize, accent: u32) -> Option<Vec<PathBuf>> {
    (0..3).map(|r| artwork::convert(artwork::design(theme, r, accent).as_bytes(), "svg").and_then(store)).collect()
}

type Map = BTreeMap<String, String>;
pub(super) fn apply(h: HWND, id: i32, lang: Lang, images: &[PathBuf]) -> Option<usize> {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    if id == 133 {
        return shell::undo(h, lang);
    }
    let active = file("art/active.json");
    let undo = file("art/previous.json");
    let mut map: Map = if active.try_exists().ok()? { serde_json::from_slice(&fs::read(&active).ok()?).ok()? } else { Map::new() };
    let mut history: artwork::History =
        if undo.try_exists().ok()? { serde_json::from_slice(&fs::read(&undo).ok()?).ok()? } else { Default::default() };
    if id == 130 {
        let previous = history.undo(&map)?;
        write(&active, &previous).ok()?;
        write(&undo, &history).ok()?;
        return Some(previous.len());
    }
    let selected = match id {
        127 => artwork::ROLES.map(str::to_owned).to_vec(),
        128 => cancelled(sys::pick_icon_targets(h, t("Thay biểu tượng các mục đã chọn", "Override selected items"), "Files|*.*").ok())?,
        129 | 132 => vec![cancelled(sys::pick_folder(h, t("Chọn thư mục", "Select folder")))?],
        131 => vec![cancelled(sys::shortcut(h, t("Chọn lối tắt", "Select shortcut")))?],
        _ => return None,
    };
    if selected.is_empty() {
        CANCELLED.set(true);
        return None;
    }
    if selected.len() > 100 || images.len() != 3 {
        return None;
    }
    if id >= 131 {
        return shell::apply(h, lang, Path::new(&selected[0]), &images[if id == 131 { 2 } else { 0 }]);
    }
    let previous = map.clone();
    for (i, target) in selected.iter().enumerate() {
        let idx = match id {
            127 => i,
            129 => 0,
            _ => 2,
        };
        map.insert(target.to_lowercase(), images[idx].file_stem()?.to_str()?.to_owned());
    }
    history.push(previous, &map);
    write(&undo, &history).ok()?;
    write(&active, &map).ok()?;
    Some(selected.len())
}
