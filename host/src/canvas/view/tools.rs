//! Switches, launcher, downloads, the recycle bin and the widgets the user made.

use super::{
    Act, Align, Data, Pen, Shape, Widget,
    pen::{PAD, bytes, wrap},
};
use crate::{
    canvas::{Custom, CustomKind, MAX_APPS},
    text::Lang,
};

fn switches(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let mic = data.mic_muted == Some(true);
    let sound = data.levels.first().is_some_and(|l| l.muted);
    let tiles = [
        ("MIC", if mic { t("Mic đã tắt", "Mic off") } else { t("Tắt mic", "Mute mic") }, mic, Act::Mic),
        ("VOL", if sound { t("Đã tắt", "Muted") } else { t("Tắt tiếng", "Mute") }, sound, Act::Mute(0)),
        ("II", t("Hình nền", "Wallpaper"), data.wallpaper_paused, Act::WallpaperPause),
        ("CAP", t("Chụp", "Capture"), false, Act::Screenshot),
    ];
    let columns: usize = if h < 100.0 || w >= h * 1.5 { 4 } else { 2 };
    let rows = 4 / columns;
    let (pad, gap) = (if h < 100.0 { 10.0 } else { 14.0 }, 8.0);
    let width = (w - 2.0 * pad - gap * (columns as f32 - 1.0)) / columns as f32;
    let height = (h - 2.0 * pad - gap * (rows as f32 - 1.0)) / rows as f32;
    for (i, (mark, name, on, act)) in tiles.into_iter().enumerate() {
        let (x, y) = (pad + (width + gap) * (i % columns) as f32, pad + (height + gap) * (i / columns) as f32);
        let (back, alpha, ink) = if on { (pen.accent, 255, colors.bg) } else { (colors.line, 110, colors.text) };
        pen.fill(x, y, width, height, 14.0, back, alpha);
        pen.write((x, y + height / 2.0 - 22.0, width, 24.0), mark, 17.0, true, Align::Center, ink);
        pen.write((x, y + height / 2.0 + 4.0, width, 18.0), name, 11.0, false, Align::Center, ink);
        pen.hit(x, y, width, height, act);
    }
}

fn initial(name: &str) -> String {
    name.chars().take(1).flat_map(char::to_uppercase).collect()
}

fn launcher(pen: &mut Pen, data: &Data) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let columns: usize = if h < 100.0 { MAX_APPS } else if w < 250.0 { 2 } else { 3 };
    let rows = MAX_APPS.div_ceil(columns);
    let (pad, gap) = (if h < 100.0 { 6.0 } else { 14.0 }, if h < 100.0 { 4.0 } else { 10.0 });
    let width = (w - 2.0 * pad - gap * (columns as f32 - 1.0)) / columns as f32;
    let height = (h - 2.0 * pad - gap * (rows as f32 - 1.0)) / rows as f32;
    let side = (height - 28.0).clamp(24.0, 52.0);
    for (i, app) in data.apps.iter().take(MAX_APPS).enumerate() {
        let (x, y) = (pad + (width + gap) * (i % columns) as f32, pad + (height + gap) * (i / columns) as f32);
        pen.fill(x, y, width, height, 14.0, colors.line, 110);
        let top = y + (height - side - 20.0) / 2.0;
        pen.write((x, top, width, side), initial(&app.name), side * 0.52, false, Align::Center, pen.accent);
        pen.write((x + 2.0, top + side, width - 4.0, 18.0), app.name.as_str(), 12.0, false, Align::Center, colors.text);
        pen.hit(x, y, width, height, Act::Launch(i));
    }
}

/// A widget the user made.
pub fn custom(pen: &mut Pen, custom: &Custom, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    match custom.kind {
        CustomKind::Shortcut => {
            if h < 100.0 {
                pen.write((PAD, 0.0, 36.0, h), initial(&custom.name), 30.0, false, Align::Center, pen.accent);
                pen.write((PAD + 44.0, 0.0, room - 44.0, h), custom.name.as_str(), 15.0, true, Align::Left, colors.text);
            } else {
                let side = (h * 0.44).min(w * 0.44);
                let top = (h - side - 30.0) / 2.0;
                pen.fill((w - side) / 2.0, top, side, side, side * 0.28, pen.accent, 255);
                pen.write(((w - side) / 2.0, top, side, side), initial(&custom.name), side * 0.5, false, Align::Center, colors.bg);
                pen.write((8.0, top + side + 8.0, w - 16.0, 22.0), custom.name.as_str(), 14.0, true, Align::Center, colors.text);
            }
            pen.hit(0.0, 0.0, w, h, Act::Custom(custom.id));
        }
        CustomKind::Text => {
            // the largest size at which all the words fit
            let size = [40.0, 30.0, 22.0, 17.0, 14.0]
                .into_iter()
                .find(|size| wrap(&custom.value, (room / (size * 0.55)) as usize).len() as f32 * size * 1.4 <= h - 20.0)
                .unwrap_or(14.0);
            let mut lines = wrap(&custom.value, (room / (size * 0.55)) as usize);
            lines.truncate((((h - 20.0) / (size * 1.4)) as usize).max(1));
            let top = (h - lines.len() as f32 * size * 1.4) / 2.0;
            for (i, line) in lines.into_iter().enumerate() {
                let y = top + size * 1.4 * i as f32;
                pen.write((PAD, y, room, size * 1.4), line, size, false, Align::Center, colors.text);
            }
        }
        CustomKind::Image => {
            let rect = pen.rect(0.0, 0.0, w, h);
            let radius = (20.0 * pen.scale).round() as i32;
            pen.out.shapes.push(Shape::Picture { rect, path: custom.value.as_str().into(), radius });
        }
        CustomKind::Number => {
            let value = data.numbers.iter().find(|n| n.0 == custom.id).map_or("", |n| n.1.as_str());
            let missing = lang.pick("Không đọc được tệp", "The file cannot be read");
            let value = if value.is_empty() { "–" } else { value };
            if h < 100.0 {
                pen.write((PAD, 0.0, room / 2.0, h), custom.name.as_str(), 13.0, true, Align::Left, colors.muted);
                pen.write((w / 2.0, 0.0, w / 2.0 - PAD, h), value, 34.0, false, Align::Right, pen.accent);
            } else {
                pen.label(&custom.name, "");
                let note = if value == "–" { missing } else { "" };
                pen.hero(value, note, pen.accent);
            }
        }
    }
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    match widget {
        Widget::Switches => switches(pen, data, lang),
        Widget::Launcher => launcher(pen, data),
        Widget::Downloads => {
            let speed = if data.downloads.is_empty() { String::new() } else { format!("{}/s", bytes(data.speed)) };
            pen.label(t("Đang tải", "Downloading"), speed);
            pen.hit(0.0, 0.0, w, h, Act::Downloads);
            let Some((name, percent)) = data.downloads.first() else {
                let text = t("Không có tệp nào đang tải", "Nothing is downloading");
                pen.write((PAD, h / 2.0 - 4.0, room, 22.0), text, 13.0, false, Align::Center, colors.muted);
                return;
            };
            pen.write((PAD, 34.0, room, h - 94.0), format!("{percent}%"), (h - 100.0).clamp(30.0, 72.0), false, Align::Center, colors.text);
            pen.write((PAD, h - 58.0, room, 20.0), name.as_str(), 13.0, false, Align::Left, colors.text);
            if data.downloads.len() > 1 {
                let more = format!("+{} {}", data.downloads.len() - 1, t("tệp khác", "more"));
                pen.write((PAD, h - 40.0, room, 18.0), more, 12.0, false, Align::Right, colors.muted);
            }
            pen.bar(PAD, h - 18.0, room, *percent, pen.accent);
        }
        Widget::Recycle => {
            let count = data.recycle.map_or(String::new(), |(_, items)| format!("{items} {}", t("mục", "items")));
            pen.label(t("Thùng rác", "Recycle bin"), "");
            let size = data.recycle.map_or("–".into(), |(size, _)| bytes(size));
            pen.write((PAD, 32.0, room, h - 106.0), size, (h - 112.0).clamp(28.0, 60.0), false, Align::Center, colors.text);
            pen.write((PAD, h - 72.0, room, 18.0), count, 12.0, false, Align::Center, colors.muted);
            let half = (w - 24.0 - 8.0) / 2.0;
            pen.choice((12.0, h - 46.0, half, 34.0), t("Mở", "Open"), false, Act::OpenRecycle);
            let full = data.recycle.is_some_and(|r| r.1 > 0);
            pen.choice((20.0 + half, h - 46.0, half, 34.0), t("Dọn…", "Empty…"), full, Act::EmptyRecycle);
        }
        _ => {}
    }
}
