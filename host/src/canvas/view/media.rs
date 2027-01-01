//! Music, volume and photos.

use super::{
    Act, Align, Data, Pen, Shape, Widget,
    pen::{PAD, length},
};
use crate::text::Lang;
use std::path::PathBuf;

/// Bars of the sound wave.
pub const BARS: usize = 32;

/// Previous, play or pause, next, centred on `x`,`y`.
fn controls(pen: &mut Pen, x: f32, y: f32, playing: bool) {
    let colors = pen.palette;
    for (dx, radius, act) in [(-50.0, 18.0, Act::Previous), (0.0, 22.0, Act::PlayPause), (50.0, 18.0, Act::Next)] {
        let cx = x + dx;
        let (back, ink) = if act == Act::PlayPause { (pen.accent, colors.bg) } else { (colors.line, colors.text) };
        pen.fill(cx - radius, y - radius, radius * 2.0, radius * 2.0, radius, back, if act == Act::PlayPause { 255 } else { 120 });
        let mut shape = |points: &[(f32, f32)]| pen.polygon(points, ink, 255);
        match act {
            Act::Previous => {
                shape(&[(cx - 7.0, y - 6.0), (cx - 4.0, y - 6.0), (cx - 4.0, y + 6.0), (cx - 7.0, y + 6.0)]);
                shape(&[(cx + 6.0, y - 6.0), (cx + 6.0, y + 6.0), (cx - 3.0, y)]);
            }
            Act::Next => {
                shape(&[(cx + 4.0, y - 6.0), (cx + 7.0, y - 6.0), (cx + 7.0, y + 6.0), (cx + 4.0, y + 6.0)]);
                shape(&[(cx - 6.0, y - 6.0), (cx + 3.0, y), (cx - 6.0, y + 6.0)]);
            }
            _ if playing => {
                for bar in [-6.0, 2.0] {
                    let l = cx + bar;
                    shape(&[(l, y - 8.0), (l + 4.0, y - 8.0), (l + 4.0, y + 8.0), (l, y + 8.0)]);
                }
            }
            _ => shape(&[(cx - 5.0, y - 9.0), (cx + 9.0, y), (cx - 5.0, y + 9.0)]),
        }
        pen.hit(cx - radius, y - radius, radius * 2.0, radius * 2.0, act);
    }
}

fn progress(pen: &mut Pen, x: f32, y: f32, width: f32, position: u32, duration: u32) {
    if duration == 0 {
        return;
    }
    let muted = pen.palette.muted;
    let position = position.min(duration);
    pen.write((x, y - 10.0, 46.0, 20.0), length(u64::from(position)), 12.0, false, Align::Left, muted);
    let percent = (u64::from(position) * 100 / u64::from(duration)) as u8;
    pen.bar(x + 50.0, y - 3.0, width - 100.0, percent, pen.accent);
    pen.write((x + width - 46.0, y - 10.0, 46.0, 20.0), length(u64::from(duration)), 12.0, false, Align::Right, muted);
}

fn picture(pen: &mut Pen, (x, y, w, h): (f32, f32, f32, f32), radius: f32, path: PathBuf) {
    let rect = pen.rect(x, y, w, h);
    let radius = (radius * pen.scale).round() as i32;
    pen.out.shapes.push(Shape::Picture { rect, path, radius });
}

fn art(pen: &mut Pen, x: f32, y: f32, side: f32, art: Option<&PathBuf>) {
    pen.fill(x, y, side, side, 12.0, pen.palette.line, 120);
    match art {
        Some(path) => picture(pen, (x, y, side, side), 12.0, path.clone()),
        None => pen.write((x, y, side, side), "♪", side * 0.45, false, Align::Center, pen.accent),
    }
}

fn mixer(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    pen.label(t("Âm lượng", "Volume"), "");
    if let Some(muted) = data.mic_muted {
        let (text, fill) = if muted { (t("Mic tắt", "Mic off"), (colors.accents[5], 255)) } else { (t("Mic bật", "Mic on"), (colors.line, 120)) };
        pen.button((w - PAD - 78.0, 9.0, 78.0, 26.0), text, fill, if muted { colors.bg } else { colors.text }, Act::Mic);
    }
    if data.levels.is_empty() {
        let text = t("Không có thiết bị phát âm thanh", "No playback device");
        pen.write((PAD, h / 2.0 - 10.0, room, 22.0), text, 13.0, false, Align::Center, colors.muted);
    }
    let row = ((h - 46.0) / 5.0).min(54.0);
    for (i, level) in data.levels.iter().take(5).enumerate() {
        let y = 40.0 + row * i as f32 + (row - 36.0) / 2.0;
        let color = if level.muted { colors.muted } else { colors.text };
        pen.write((PAD, y, room - 48.0, 20.0), level.name.as_str(), 13.0, false, Align::Left, color);
        pen.hit(PAD, y, room - 48.0, 20.0, Act::Mute(i));
        let value = if level.muted { t("tắt", "off").into() } else { level.volume.to_string() };
        pen.write((w - PAD - 46.0, y, 46.0, 20.0), value, 13.0, false, Align::Right, color);
        pen.bar(PAD, y + 25.0, room, level.volume, if level.muted { colors.muted } else { pen.accent });
        let knob = PAD + room * f32::from(level.volume.min(100)) / 100.0;
        pen.fill(knob - 6.0, y + 22.0, 12.0, 12.0, 6.0, color, 255);
        pen.hit(PAD, y + 20.0, room, 16.0, Act::Volume(i));
    }
}

fn wave(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let title = data.media.as_ref().map_or("", |m| m.title.as_str());
    pen.label(lang.pick("Sóng âm", "Sound wave"), title);
    let first = BARS.saturating_sub(data.wave.len());
    let step = (w - 2.0 * PAD) / BARS as f32;
    let (middle, most) = (40.0 + (h - 56.0) / 2.0, h - 56.0);
    for i in 0..BARS {
        let value = i.checked_sub(first).and_then(|i| data.wave.get(i + data.wave.len().saturating_sub(BARS))).copied().unwrap_or(0);
        let tall = 4.0 + f32::from(value.min(100)) * (most - 4.0) / 100.0;
        let color = if value > 0 { pen.accent } else { colors.line };
        let width = step * 0.66;
        pen.fill(PAD + step * i as f32, middle - tall / 2.0, width, tall, (width / 2.0).min(4.0), color, 255);
    }
}

fn nothing(pen: &mut Pen, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let text = lang.pick("Không có gì đang phát", "Nothing is playing");
    pen.write((PAD, h / 2.0 + 4.0, w - 2.0 * PAD, 24.0), text, 14.0, false, Align::Center, colors.muted);
    pen.write((PAD, h / 2.0 - 40.0, w - 2.0 * PAD, 40.0), "♪", 32.0, false, Align::Center, colors.muted);
}

fn music(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let Some(media) = &data.media else { return nothing(pen, lang) };
    let side = h - 32.0;
    art(pen, 16.0, 16.0, side, media.art.as_ref());
    let x = 16.0 + side + 18.0;
    let room = w - x - PAD;
    pen.write((x, 14.0, room, 30.0), media.title.as_str(), 19.0, true, Align::Left, colors.text);
    pen.write((x, 44.0, room, 20.0), media.artist.as_str(), 13.0, false, Align::Left, colors.muted);
    controls(pen, x + room / 2.0, 64.0 + (h - 64.0 - 44.0) / 2.0 + 8.0, media.playing);
    progress(pen, x, h - 24.0, room, media.position, media.duration);
}

fn album(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let Some(media) = &data.media else { return nothing(pen, lang) };
    let room = w - 2.0 * PAD;
    let tall = h >= 300.0;
    let under = if tall { 146.0 } else { 110.0 };
    let side = room.min(h - under - 16.0);
    art(pen, (w - side) / 2.0, 16.0, side, media.art.as_ref());
    let y = 16.0 + side + 8.0;
    pen.write((PAD, y, room, 28.0), media.title.as_str(), 18.0, true, Align::Center, colors.text);
    pen.write((PAD, y + 28.0, room, 20.0), media.artist.as_str(), 13.0, false, Align::Center, colors.muted);
    if tall {
        progress(pen, PAD, h - 66.0, room, media.position, media.duration);
    }
    controls(pen, w / 2.0, h - 32.0, media.playing);
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    match widget {
        Widget::Music => music(pen, data, lang),
        Widget::Album => album(pen, data, lang),
        Widget::Wave => wave(pen, data, lang),
        Widget::Mixer => mixer(pen, data, lang),
        Widget::Photo => match &data.photo {
            Some(path) => {
                picture(pen, (0.0, 0.0, w, h), 20.0, path.clone());
                pen.hit(0.0, 0.0, w, h, Act::NextPhoto);
                pen.button((w - 48.0, 12.0, 36.0, 28.0), "…", (colors.bg, 170), colors.text, Act::PickPhotos);
            }
            None => {
                let text = if data.photos {
                    t("Thư mục này không có ảnh", "No picture in this folder")
                } else {
                    t("Chọn thư mục chứa ảnh của bạn", "Choose a folder of your pictures")
                };
                pen.write((PAD, h / 2.0 - 36.0, w - 2.0 * PAD, 24.0), text, 13.0, false, Align::Center, colors.muted);
                pen.choice((w / 2.0 - 70.0, h / 2.0 + 4.0, 140.0, 34.0), t("Chọn thư mục", "Choose folder"), true, Act::PickPhotos);
            }
        },
        _ => {}
    }
}
