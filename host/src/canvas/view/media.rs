//! Music, volume and photos.

use super::{Act, Align, Data, Pen, Shape, Widget, pen::length};
use crate::text::Lang;
use std::path::PathBuf;

/// Bars of the sound wave.
pub const BARS: usize = 32;

/// Previous, play or pause, next, centred on `x`,`y`.
fn controls(pen: &mut Pen, x: f32, y: f32, playing: bool) {
    let colors = pen.palette;
    for (dx, radius, act) in [(-56.0, 20.0, Act::Previous), (0.0, 26.0, Act::PlayPause), (56.0, 20.0, Act::Next)] {
        let cx = x + dx;
        let (back, ink) = if act == Act::PlayPause { (pen.accent, colors.bg) } else { (colors.line, colors.text) };
        pen.fill(cx - radius, y - radius, radius * 2.0, radius * 2.0, radius, back, 255);
        let mut shape = |points: &[(f32, f32)]| pen.polygon(points, ink, 255);
        match act {
            Act::Previous => {
                shape(&[(cx - 8.0, y - 7.0), (cx - 5.0, y - 7.0), (cx - 5.0, y + 7.0), (cx - 8.0, y + 7.0)]);
                shape(&[(cx + 7.0, y - 7.0), (cx + 7.0, y + 7.0), (cx - 4.0, y)]);
            }
            Act::Next => {
                shape(&[(cx + 5.0, y - 7.0), (cx + 8.0, y - 7.0), (cx + 8.0, y + 7.0), (cx + 5.0, y + 7.0)]);
                shape(&[(cx - 7.0, y - 7.0), (cx + 4.0, y), (cx - 7.0, y + 7.0)]);
            }
            _ if playing => {
                for bar in [-7.0, 2.0] {
                    let l = cx + bar;
                    shape(&[(l, y - 9.0), (l + 5.0, y - 9.0), (l + 5.0, y + 9.0), (l, y + 9.0)]);
                }
            }
            _ => shape(&[(cx - 6.0, y - 10.0), (cx + 10.0, y), (cx - 6.0, y + 10.0)]),
        }
        pen.hit(cx - radius, y - radius, radius * 2.0, radius * 2.0, act);
    }
}

fn progress(pen: &mut Pen, y: f32, width: f32, position: u32, duration: u32) {
    if duration == 0 {
        return;
    }
    let muted = pen.palette.muted;
    let position = position.min(duration);
    pen.mono((14.0, y, 54.0, 20.0), length(u64::from(position)), 11.5, false, Align::Left, muted);
    let percent = (u64::from(position) * 100 / u64::from(duration)) as u8;
    pen.segments(72.0, y + 6.0, width - 144.0, percent, pen.accent);
    pen.mono((width - 68.0, y, 54.0, 20.0), length(u64::from(duration)), 11.5, false, Align::Right, muted);
}

fn picture(pen: &mut Pen, x: f32, y: f32, w: f32, h: f32, path: PathBuf) {
    let rect = pen.rect(x, y, w, h);
    let radius = (6.0 * pen.scale).round() as i32;
    pen.out.shapes.push(Shape::Picture { rect, path, radius });
}

fn art(pen: &mut Pen, x: f32, y: f32, side: f32, art: Option<&PathBuf>) {
    pen.fill(x, y, side, side, 6.0, pen.palette.bg, 255);
    match art {
        Some(path) => picture(pen, x, y, side, side, path.clone()),
        None => pen.write((x, y, side, side), "♪", side * 0.45, false, Align::Center, pen.accent),
    }
}

fn mixer(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    pen.header(t("Âm lượng", "Volume"), "", 300.0);
    if let Some(muted) = data.mic_muted {
        let (text, fill) = if muted { (t("Mic tắt", "Mic off"), (colors.accents[5], 255)) } else { (t("Mic bật", "Mic on"), (colors.line, 200)) };
        pen.button((204.0, 8.0, 82.0, 24.0), text, fill, if muted { colors.bg } else { colors.text }, Act::Mic);
    }
    if data.levels.is_empty() {
        pen.text(16.0, 52.0, 268.0, 13.0, t("Không có thiết bị phát âm thanh", "No playback device"), colors.muted);
    }
    for (i, level) in data.levels.iter().take(5).enumerate() {
        let y = 41.0 + 31.0 * i as f32;
        let color = if level.muted { colors.muted } else { colors.text };
        pen.text(16.0, y, 98.0, 13.0, level.name.as_str(), color);
        pen.hit(16.0, y, 98.0, 22.0, Act::Mute(i));
        pen.segments(120.0, y + 7.0, 124.0, level.volume, if level.muted { colors.muted } else { pen.accent });
        let knob = 120.0 + 124.0 * f32::from(level.volume.min(100)) / 100.0;
        pen.fill(knob - 3.0, y + 3.0, 6.0, 15.0, 2.0, color, 255);
        pen.hit(120.0, y - 2.0, 124.0, 26.0, Act::Volume(i));
        let value = if level.muted { t("tắt", "off").into() } else { level.volume.to_string() };
        pen.mono((246.0, y, 40.0, 21.0), value, 12.0, false, Align::Right, color);
    }
}

fn wave(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let title = data.media.as_ref().map_or("", |m| m.title.as_str());
    pen.header(lang.pick("Sóng âm", "Sound wave"), title, 504.0);
    let first = BARS.saturating_sub(data.wave.len());
    for i in 0..BARS {
        let value = i.checked_sub(first).and_then(|i| data.wave.get(i + data.wave.len().saturating_sub(BARS))).copied().unwrap_or(0);
        let h = 3.0 + f32::from(value.min(100)) * 1.07;
        let color = if value > 0 { pen.accent } else { colors.line };
        pen.fill(17.0 + 14.75 * i as f32, 92.0 - h / 2.0, 11.0, h, 2.0, color, 255);
    }
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (width, height) = widget.size();
    match widget {
        Widget::Music | Widget::Album => {
            let nothing = t("Không có gì đang phát", "Nothing is playing");
            let Some(media) = &data.media else {
                pen.write((18.0, 0.0, width - 36.0, height), nothing, 15.0, false, Align::Center, colors.muted);
                return;
            };
            if widget == Widget::Music {
                art(pen, 16.0, 20.0, 104.0, media.art.as_ref());
                pen.write((132.0, 20.0, 232.0, 30.0), media.title.as_str(), 18.0, true, Align::Left, colors.text);
                pen.text(132.0, 50.0, 232.0, 13.0, media.artist.as_str(), colors.muted);
                controls(pen, 248.0, 104.0, media.playing);
                progress(pen, 160.0, width, media.position, media.duration);
            } else {
                art(pen, 50.0, 16.0, 260.0, media.art.as_ref());
                pen.write((18.0, 284.0, 324.0, 34.0), media.title.as_str(), 22.0, true, Align::Left, colors.text);
                pen.text(18.0, 318.0, 324.0, 14.0, media.artist.as_str(), colors.muted);
                progress(pen, 340.0, width, media.position, media.duration);
                controls(pen, 180.0, 390.0, media.playing);
            }
        }
        Widget::Wave => wave(pen, data, lang),
        Widget::Mixer => mixer(pen, data, lang),
        Widget::Photo => match &data.photo {
            Some(path) => {
                picture(pen, 8.0, 8.0, 304.0, 204.0, path.clone());
                pen.hit(8.0, 8.0, 304.0, 204.0, Act::NextPhoto);
                pen.fill(276.0, 14.0, 30.0, 22.0, 4.0, colors.bg, 170);
                pen.write((276.0, 12.0, 30.0, 22.0), "…", 13.0, true, Align::Center, colors.text);
                pen.hit(276.0, 14.0, 30.0, 22.0, Act::PickPhotos);
            }
            None => {
                let text = if data.photos {
                    t("Thư mục này không có ảnh", "No picture in this folder")
                } else {
                    t("Chọn thư mục chứa ảnh của bạn", "Choose a folder of your pictures")
                };
                pen.write((14.0, 64.0, 292.0, 24.0), text, 13.0, false, Align::Center, colors.muted);
                pen.choice((90.0, 104.0, 140.0, 32.0), t("Chọn thư mục", "Choose folder"), true, Act::PickPhotos);
            }
        },
        _ => {}
    }
}
