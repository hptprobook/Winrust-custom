//! Switches, launcher, downloads and the recycle bin.

use super::{Act, Align, Data, Pen, Widget, pen::bytes};
use crate::{canvas::MAX_APPS, text::Lang};

fn switches(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let mic = data.mic_muted == Some(true);
    let sound = data.levels.first().is_some_and(|l| l.muted);
    let tiles = [
        ("MIC", if mic { t("Mic đã tắt", "Mic off") } else { t("Tắt mic", "Mute mic") }, mic, Act::Mic),
        ("VOL", if sound { t("Đã tắt", "Muted") } else { t("Tắt tiếng", "Mute") }, sound, Act::Mute(0)),
        ("II", t("Hình nền", "Wallpaper"), data.wallpaper_paused, Act::WallpaperPause),
        ("CAP", t("Chụp", "Capture"), false, Act::Screenshot),
    ];
    for (i, (mark, name, on, act)) in tiles.into_iter().enumerate() {
        let x = 10.0 + 76.0 * i as f32;
        let (back, alpha, ink) = if on { (pen.accent, 255, colors.bg) } else { (colors.bg, 160, colors.text) };
        pen.fill(x, 10.0, 70.0, 72.0, 7.0, back, alpha);
        pen.mono((x, 18.0, 70.0, 28.0), mark, 17.0, true, Align::Center, ink);
        pen.write((x, 52.0, 70.0, 20.0), name, 11.0, false, Align::Center, ink);
        pen.hit(x, 10.0, 70.0, 72.0, act);
    }
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (width, height) = widget.size();
    match widget {
        Widget::Switches => switches(pen, data, lang),
        Widget::Launcher => {
            for (i, app) in data.apps.iter().take(MAX_APPS).enumerate() {
                let x = 18.0 + 87.5 * i as f32;
                let letter: String = app.name.chars().take(1).flat_map(char::to_uppercase).collect();
                let tile = colors.accents[i % colors.accents.len()];
                pen.fill(x + 22.0, 13.0, 42.0, 42.0, 8.0, tile, 255);
                pen.mono((x + 22.0, 13.0, 42.0, 42.0), letter, 18.0, true, Align::Center, colors.bg);
                pen.write((x, 60.0, 86.0, 22.0), app.name.as_str(), 12.0, false, Align::Center, colors.text);
                pen.hit(x, 8.0, 86.0, 76.0, Act::Launch(i));
            }
        }
        Widget::Downloads => {
            pen.header(t("Đang tải", "Downloading"), "", width);
            pen.hit(0.0, 0.0, width, height, Act::Downloads);
            let Some((name, percent)) = data.downloads.first() else {
                pen.text(16.0, 56.0, 290.0, 13.0, t("Không có tệp nào đang tải", "Nothing is downloading"), colors.muted);
                return;
            };
            let speed = format!("{}/s", bytes(data.speed));
            pen.mono((190.0, 10.0, 116.0, 20.0), speed, 11.5, true, Align::Right, colors.text);
            pen.text(16.0, 44.0, 230.0, 14.0, name.as_str(), colors.text);
            pen.mono((252.0, 44.0, 54.0, 22.0), format!("{percent}%"), 13.0, true, Align::Right, colors.text);
            pen.segments(16.0, 76.0, 288.0, *percent, pen.accent);
            if data.downloads.len() > 1 {
                let more = format!("+{} {}", data.downloads.len() - 1, t("tệp khác", "more"));
                pen.text(16.0, 94.0, 288.0, 12.0, more, colors.muted);
            }
        }
        Widget::Recycle => {
            pen.header(t("Thùng rác", "Recycle bin"), "", width);
            let (size, count) = data.recycle.map_or(("–".into(), String::new()), |(size, items)| {
                (bytes(size), format!("{items} {}", t("mục", "items")))
            });
            pen.mono((14.0, 36.0, 140.0, 36.0), size, 21.0, true, Align::Left, colors.text);
            pen.mono((150.0, 44.0, 76.0, 22.0), count, 11.0, false, Align::Right, colors.muted);
            pen.choice((14.0, 86.0, 100.0, 30.0), t("Mở", "Open"), false, Act::OpenRecycle);
            pen.choice((126.0, 86.0, 100.0, 30.0), t("Dọn…", "Empty…"), data.recycle.is_some_and(|r| r.1 > 0), Act::EmptyRecycle);
        }
        _ => {}
    }
}
