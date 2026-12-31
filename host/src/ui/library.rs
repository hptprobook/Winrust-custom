//! "Thư viện hình nền": the saved files, a preview, and where to use one.

use super::*;

pub(super) fn page(b: &mut Builder, v: &View) {
    let y = 145;
    use crate::library::{Action::*, key, media, path};
    let lib = &v.library;
    let s = &v.settings;
    let t = |a: &str, b: &str| s.language.pick(a, b).to_string();
    b.button(LEFT, y, 144, t("Thêm…", "Add…"), true, Cmd::Library(Add));
    b.label(LEFT + 154, y + 10, 148, Kind::Text, format!("{} / {}    •    {}", lib.page + 1, lib.count.div_ceil(6).max(1), lib.count));
    if lib.page > 0 {
        b.button(LEFT + 312, y, 50, "‹".into(), false, Cmd::Library(Previous))
    }
    if (lib.page + 1) * 6 < lib.count {
        b.button(LEFT + 370, y, 50, "›".into(), false, Cmd::Library(Next))
    }
    for (k, (i, p, missing, ready)) in lib.cards.iter().enumerate() {
        let x = LEFT + (k % 2) as i32 * 214;
        let top = y + 52 + (k / 2) as i32 * 132;
        let mut tag = if *missing {
            t("Thiếu tệp", "Missing")
        } else if matches!(media(p), Some(Background::Live(_))) {
            "Video".into()
        } else {
            t("Ảnh", "Image")
        };
        let chosen = v.wall.chosen(s);
        if key(p) == key(path(&chosen.windows)) {
            tag.push_str(" • Windows")
        }
        if key(p) == key(path(&chosen.winapril)) {
            tag.push_str(" • WinApril")
        }
        b.push(
            x,
            top,
            206,
            112,
            Kind::Thumbnail { selected: lib.selected == Some(*i) && !lib.draft, ready: *ready },
            p.rsplit(['\\', '/']).next().unwrap_or(p).into(),
            p.clone(),
            Some(Cmd::Library(Select(*i))),
        );
        b.label(x, top + 114, 206, if *missing { Kind::Warning } else { Kind::Text }, tag);
    }
    let x = LEFT + 442;
    let w = BODY - 442;
    if path(&lib.preview).is_empty() {
        b.label(x, y + 56, w, Kind::Text, t("Chọn tệp để xem trước", "Select a file to preview"));
    } else {
        b.push(x, y, w, 164, Kind::Preview, file_name(&lib.preview, s.language), String::new(), None);
        b.label(x, y + 174, w, Kind::Text, file_name(&lib.preview, s.language));
        let mut button = |dy, name, on, a| b.button(x, y + dy, w, name, on, Cmd::Library(a));
        if lib.draft {
            button(210, t("Lưu vào thư viện", "Save to library"), true, Save);
            button(256, t("Hủy", "Cancel"), false, Cancel);
        } else {
            if lib.missing {
                button(210, t("Chọn lại tệp", "Locate file"), true, Locate)
            } else {
                button(210, t("Dùng cho Nền Windows", "Use for Windows"), true, Apply(Target::Windows));
                button(256, t("Dùng cho Nền WinApril", "Use for WinApril"), true, Apply(Target::WinApril));
            }
            button(320, t("Gỡ khỏi thư viện", "Remove from library"), false, Remove);
        }
    }
    wallpaper::targets(b, v, x, y + 392);
    b.label(LEFT, y + 470, BODY, Kind::Warning, lib.notice.clone());
    b.label(
        LEFT,
        y + 500,
        BODY,
        Kind::Text,
        t(
            "Thư viện dùng tệp gốc. Gỡ khỏi thư viện vẫn giữ tệp và hình nền đang dùng.",
            "The library references original files. Removal keeps files and active backgrounds.",
        ),
    );
}
