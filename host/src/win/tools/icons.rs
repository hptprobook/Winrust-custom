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
fn replace(h: HWND, i: i32, ic: HICON) {
    let old = combo(h, i, STM_SETICON, ic as usize, 0);
    if old != 0 {
        unsafe {
            DestroyIcon(old as HICON);
        }
    }
}
pub(super) fn clear(h: HWND) {
    for i in 123..126 {
        replace(h, i, null_mut());
    }
}
pub(super) fn preview(h: HWND, d: &mut Dialog, path: Option<PathBuf>) -> bool {
    d.images.clear();
    clear(h);
    let theme = combo(h, 121, CB_GETCURSEL, 0, 0) as usize;
    let images = if let Some(p) = path {
        let Some(ic) = import(&p).and_then(store) else { return false };
        combo(h, 121, CB_SETCURSEL, usize::MAX, 0);
        vec![ic; 3]
    } else {
        if theme >= artwork::THEMES.len() {
            return false;
        }
        let Some(icons) = (0..3)
            .map(|r| artwork::convert(artwork::design(theme, r, d.colors.accent).as_bytes(), "svg").and_then(store))
            .collect::<Option<Vec<_>>>()
        else {
            return false;
        };
        icons
    };
    for (i, p) in images.iter().enumerate() {
        let px = unsafe { GetDpiForWindow(h) } as i32 * 32 / 96;
        let ic = unsafe { LoadImageW(null_mut(), wide(p).as_ptr(), IMAGE_ICON, px, px, LR_LOADFROMFILE) };
        if ic.is_null() {
            return false;
        }
        replace(h, 123 + i as i32, ic);
    }
    d.images = images;
    true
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
        128 => sys::pick_icon_targets(h, t("Thay biểu tượng các mục đã chọn", "Override selected items"), "Files|*.*").ok()?,
        129 | 132 => vec![sys::pick_folder(h, t("Chọn thư mục", "Select folder"))?],
        131 => vec![sys::shortcut(h, t("Chọn lối tắt", "Select shortcut"))?],
        _ => return None,
    };
    if selected.is_empty() || selected.len() > 100 || images.len() != 3 {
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
