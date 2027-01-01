//! A fixed toolbar above a virtual grid; a chosen wallpaper opens in a large view over it.
use super::*;
use crate::library::{Action::*, key, media, path};

/// Tile sizes in menu order, as `Grid::density` values.
pub const DENSITIES: [usize; 3] = [2, 0, 1];

pub fn filter_name(filter: usize, lang: Lang) -> &'static str {
    match filter {
        1 => lang.pick("Ảnh", "Images"),
        2 => "Video",
        _ => lang.pick("Tất cả", "All"),
    }
}

pub fn density_name(density: usize, lang: Lang) -> &'static str {
    match density {
        1 => lang.pick("Lưới nhỏ", "Small grid"),
        2 => lang.pick("Lưới lớn", "Large grid"),
        _ => lang.pick("Lưới vừa", "Medium grid"),
    }
}

pub(super) fn page(b: &mut Builder, v: &View) {
    grid(b, v);
    if path(&v.library.preview).is_empty() {
        b.label(
            LEFT + 285,
            661,
            BODY - 285,
            Kind::Warning,
            v.library.notice.clone(),
        );
    } else {
        // what lies under the large view is seen but cannot be used
        for item in &mut b.items {
            item.cmd = None;
        }
        detail(b, v);
    }
}

fn grid(b: &mut Builder, v: &View) {
    let lib = &v.library;
    let g = &lib.grid;
    let s = &v.settings;
    let lang = s.language;

    let add = format!("+ {}", b.t("Thêm…", "Add…"));
    b.button(LEFT, 145, 102, add, true, Cmd::Library(Add));
    let items = b.t("mục", "items");
    let count = if lib.count == lib.total {
        format!("{} {items}", lib.total)
    } else {
        format!("{} / {}", lib.count, lib.total)
    };
    b.label(LEFT + 112, 155, 94, Kind::Text, count);
    let query = if g.editing {
        format!("{}│", g.query)
    } else if g.query.is_empty() {
        b.t("Tìm hình nền…", "Find wallpaper…")
    } else {
        g.query.clone()
    };
    let clear = !g.query.is_empty();
    b.push(
        LEFT + 212,
        145,
        if clear { 205 } else { 250 },
        41,
        Kind::Finder {
            typed: clear,
            editing: g.editing,
        },
        query,
        String::new(),
        Some(Cmd::Library(Search)),
    );
    if clear {
        b.button(LEFT + 421, 145, 41, "×".into(), false, Cmd::Library(Clear));
    }
    for (x, w, text, action) in [
        (470, 112, filter_name(g.filter, lang), Filters),
        (590, 130, density_name(g.density, lang), Densities),
    ] {
        b.push(
            LEFT + x,
            145,
            w,
            41,
            Kind::Dropdown,
            text.into(),
            String::new(),
            Some(Cmd::Library(action)),
        );
    }

    let cols = g.columns() as i32;
    let w = (BODY + 10) / cols - 10;
    let h = (430 / g.rows() as i32) - 10;
    let chosen = v.wall.chosen(s);
    for (k, (i, p, missing, ready)) in lib.cards.iter().enumerate() {
        let x = LEFT + k as i32 % cols * (w + 10);
        let y = 200 + k as i32 / cols * (h + 10);
        let mut tags = Vec::new();
        if *missing {
            tags.push(b.t("Thiếu tệp", "Missing"))
        } else if matches!(media(p), Some(Background::Live(_))) {
            tags.push("▶ Video".into())
        }
        if key(p) == key(path(&chosen.windows)) {
            tags.push("Windows".into())
        }
        if key(p) == key(path(&chosen.winapril)) {
            tags.push("WinApril".into())
        }
        b.push(
            x,
            y,
            w,
            h,
            Kind::Card { ready: *ready },
            tags.join(" · "),
            p.clone(),
            Some(Cmd::Library(Select(*i))),
        );
    }
    if lib.cards.is_empty() {
        let text = if lib.total == 0 {
            b.t(
                "Thư viện trống. Bấm Thêm… để chọn ảnh hoặc video.",
                "The library is empty. Choose Add… to pick pictures or videos.",
            )
        } else {
            b.t("Không tìm thấy hình nền.", "No wallpapers found.")
        };
        b.label(LEFT, 225, BODY, Kind::Text, text);
    }
    if g.last > 0 {
        b.push(
            LEFT + BODY + 6,
            200,
            20,
            420,
            Kind::LibraryScroll {
                row: g.row,
                last: g.last,
            },
            String::new(),
            String::new(),
            Some(Cmd::Library(Seek(g.row))),
        );
    }
    wallpaper::targets(b, v, LEFT, 627);
}

/// The large view: a box over the dimmed window.
fn detail(b: &mut Builder, v: &View) {
    const X: i32 = 112;
    const Y: i32 = 84;
    const W: i32 = 800;
    let lib = &v.library;
    let wall = &v.wall;
    for (x, y, w, h, kind) in [
        (0, 0, WIDTH, HEIGHT, Kind::Scrim),
        (X, Y, W, 552, Kind::Popup),
    ] {
        b.push(x, y, w, h, kind, String::new(), String::new(), None);
    }
    let name = file_name(&lib.preview, v.settings.language);
    b.push(
        X + 20,
        Y + 20,
        580,
        26,
        Kind::Heading,
        name,
        String::new(),
        None,
    );
    if !lib.draft {
        let position = format!("{} / {}", lib.grid.position + 1, lib.count);
        b.label(X + 640, Y + 22, 92, Kind::Text, position);
    }
    b.button(
        X + W - 60,
        Y + 12,
        40,
        "×".into(),
        false,
        Cmd::Library(Back),
    );

    // the video player is a window of its own over the picture: the arrows stay beside it
    if lib.missing {
        b.push(
            X + 68,
            Y + 68,
            664,
            374,
            Kind::Panel,
            String::new(),
            String::new(),
            None,
        );
        let text = b.t("Không tìm thấy tệp", "File not found");
        b.label(X + 330, Y + 244, 200, Kind::Warning, text);
    } else {
        b.push(
            X + 68,
            Y + 68,
            664,
            374,
            Kind::Preview,
            String::new(),
            String::new(),
            None,
        );
    }
    if !lib.draft {
        for (x, label, d) in [(18, "‹", -1), (W - 58, "›", 1)] {
            b.button(
                X + x,
                Y + 234,
                40,
                label.into(),
                false,
                Cmd::Library(Browse(d)),
            );
        }
    }

    let row = Y + 460;
    let mut x = X + 20;
    if wall.monitors.len() > 1 && wall.layout == crate::displays::Layout::Each {
        let text = b.t("Màn hình", "Display");
        b.label(x, row + 10, 66, Kind::Text, text);
        for (i, tile) in wall.monitors.iter().take(4).enumerate() {
            let number = tile.number.to_string();
            let on = i == wall.selected;
            b.button(x + 68 + i as i32 * 46, row, 41, number, on, Cmd::Screen(i));
        }
        x += 254;
    }
    let mut action = |x, w, vi, en, primary, a| {
        let text = b.t(vi, en);
        b.button(x, row, w, text, primary, Cmd::Library(a));
    };
    let remove = X + W - 190;
    if lib.draft {
        action(x, 200, "Lưu vào thư viện", "Save to library", true, Save);
        action(x + 208, 150, "Hủy", "Cancel", false, Cancel);
    } else {
        if lib.missing {
            action(x, 220, "Chọn lại tệp", "Locate file", true, Locate);
        } else {
            let windows = Apply(Target::Windows);
            let winapril = Apply(Target::WinApril);
            action(x, 160, "Dùng cho Windows", "Use for Windows", true, windows);
            action(
                x + 168,
                150,
                "Dùng cho WinApril",
                "Use for WinApril",
                false,
                winapril,
            );
        }
        action(
            remove,
            170,
            "Gỡ khỏi thư viện",
            "Remove from library",
            false,
            Remove,
        );
    }
    if !lib.notice.is_empty() {
        b.label(
            X + 20,
            Y + 514,
            W - 40,
            Kind::Warning,
            lib.notice.clone(),
        );
    } else {
        let hint = if lib.draft {
            b.t("Nhấn Esc để hủy.", "Press Esc to cancel.")
        } else {
            b.t(
                "Dùng ← → để xem hình khác, Esc để đóng.",
                "Use ← → for other wallpapers, Esc to close.",
            )
        };
        b.label(X + 20, Y + 514, W - 40, Kind::Text, hint);
    }
}
