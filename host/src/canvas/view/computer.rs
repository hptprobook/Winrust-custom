//! How the computer is doing.

use super::{
    Act, Align, Data, FpsState, Pen, Widget,
    pen::{PAD, Place, bytes},
};
use crate::text::Lang;

/// Values the history charts hold.
const ROOM: usize = 60;
/// The network chart never scales below this many bytes a second.
const QUIET: u64 = 100 * 1024;

fn percent(value: Option<u8>) -> String {
    value.map_or("–".into(), |v| format!("{v}%"))
}

fn share(value: Option<(u64, u64)>) -> Option<u8> {
    value.filter(|v| v.1 > 0).map(|(used, all)| (used.min(all) * 100 / all) as u8)
}

/// A name, a large percentage and a bar, in a block of `w` by `h`.
fn load(pen: &mut Pen, (x, y, w, h): Place, name: &str, value: Option<u8>, detail: &str) {
    let colors = pen.palette;
    let color = if value.is_some_and(|v| v >= 90) { colors.accents[4] } else { pen.accent };
    pen.write((x, y, w * 0.4, 20.0), name, 13.0, true, Align::Left, colors.muted);
    pen.write((x + w * 0.4, y, w * 0.6, 20.0), detail, 12.0, false, Align::Right, colors.muted);
    let size = ((h - 34.0) * 0.86).min(w / 2.6).max(18.0);
    pen.write((x, y + 18.0, w, h - 30.0), percent(value), size, false, Align::Left, colors.text);
    pen.bar(x, y + h - 8.0, w, value.unwrap_or(0), color);
}

fn system(pen: &mut Pen, data: &Data, lang: Lang) {
    let (w, h) = (pen.w, pen.h);
    let memory = data.ram.map_or(String::new(), |(used, all)| format!("{} / {}", bytes(used), bytes(all)));
    let parts = [("CPU", data.cpu, ""), ("RAM", share(data.ram), memory.as_str()), ("GPU", data.gpu, "")];
    pen.label(lang.pick("Máy tính", "Computer"), "");
    let wide = w > h;
    for (i, (name, value, detail)) in parts.into_iter().enumerate() {
        let place = if wide {
            let each = (w - 2.0 * PAD - 2.0 * 24.0) / 3.0;
            (PAD + (each + 24.0) * i as f32, 42.0, each, h - 58.0)
        } else {
            let each = (h - 42.0 - 16.0 - 2.0 * 14.0) / 3.0;
            (PAD, 42.0 + (each + 14.0) * i as f32, w - 2.0 * PAD, each)
        };
        load(pen, place, name, value, detail);
    }
}

fn network(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    pen.label(lang.pick("Mạng", "Network"), "");
    let (down, up) = (pen.accent, colors.muted);
    let rate = |v: Option<u64>| v.map_or("–".into(), |v| format!("{}/s", bytes(v)));
    let half = (w - 2.0 * PAD) / 2.0;
    let now = data.network;
    for (i, (arrow, value, color)) in [("↓", now.map(|n| n.0), down), ("↑", now.map(|n| n.1), up)].into_iter().enumerate() {
        let x = PAD + half * i as f32;
        pen.write((x, 38.0, half, 36.0), format!("{arrow} {}", rate(value)), 22.0, false, Align::Left, color);
    }
    let top = data.network_history.iter().map(|n| n.0.max(n.1)).max().unwrap_or(0).max(QUIET) as f32;
    let scaled = |pick: fn(&(u64, u64)) -> u64| data.network_history.iter().map(|n| pick(n) as f32 / top).collect::<Vec<_>>();
    let place = (PAD, 82.0, w - 2.0 * PAD, h - 96.0);
    pen.chart(place, &scaled(|n| n.0), ROOM, down);
    pen.chart(place, &scaled(|n| n.1), ROOM, up);
}

fn fps(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let running = matches!(data.fps.state, FpsState::Running(_));
    // the button sits where the game's name would end
    let game = if running && w > 500.0 { "" } else { data.fps.game.as_str() };
    let title = if running && w > 500.0 && !data.fps.game.is_empty() { format!("FPS · {}", data.fps.game) } else { "FPS".into() };
    pen.label(&title, game);
    let middle = (PAD, h / 2.0 - 12.0, w - 2.0 * PAD, 24.0);
    match data.fps.state {
        FpsState::Idle => {
            let text = t("Mở game toàn màn hình để đo", "Start a full-screen game to measure");
            pen.write(middle, text, 14.0, false, Align::Center, colors.muted);
        }
        FpsState::Failed => {
            let text = t("Windows không mở được bộ đo", "Windows' meter would not start");
            pen.write(middle, text, 14.0, false, Align::Center, colors.muted);
        }
        FpsState::SignOut => {
            let text = t("Đã cấp quyền đo FPS", "Measuring is now allowed");
            pen.write((PAD, h / 2.0 - 22.0, w - 2.0 * PAD, 22.0), text, 15.0, false, Align::Center, colors.text);
            let after = t("Đăng xuất rồi đăng nhập lại để bắt đầu", "Sign out and in again to start");
            pen.write((PAD, h / 2.0 + 2.0, w - 2.0 * PAD, 20.0), after, 12.0, false, Align::Center, colors.muted);
        }
        FpsState::Denied => {
            let text = t("Chưa có quyền đo FPS", "No permission to measure");
            pen.write((PAD, h / 2.0 - 42.0, w - 2.0 * PAD, 22.0), text, 15.0, false, Align::Center, colors.text);
            let after = t("Windows sẽ hỏi quyền quản trị một lần", "Windows asks for an administrator once");
            pen.write((PAD, h / 2.0 - 18.0, w - 2.0 * PAD, 20.0), after, 12.0, false, Align::Center, colors.muted);
            pen.choice((w / 2.0 - 70.0, h / 2.0 + 12.0, 140.0, 34.0), t("Cấp quyền đo", "Allow measuring"), true, Act::FpsAllow);
        }
        FpsState::Running(stats) => {
            let shown = |v: u32| if v > 0 { v.to_string() } else { "–".into() };
            let columns = [(t("Trung bình", "Average"), stats.average), (t("Cao nhất", "Highest"), stats.highest), (t("Thấp nhất", "Lowest"), stats.lowest)];
            let top = data.fps.history.iter().copied().max().unwrap_or(0).max(1) as f32;
            let values: Vec<f32> = data.fps.history.iter().map(|&v| v as f32 / top).collect();
            if h < 200.0 {
                pen.write((PAD, 30.0, w - 2.0 * PAD, h - 66.0), shown(stats.current), 68.0, false, Align::Center, pen.accent);
                let text = format!("{} {} · {} {}", t("TB", "avg"), shown(stats.average), t("thấp", "low"), shown(stats.lowest));
                pen.write((PAD, h - 32.0, w - 2.0 * PAD, 18.0), text, 13.0, false, Align::Center, colors.muted);
                return;
            }
            let chart = (h * 0.32).floor();
            let upper = h - chart - 54.0;
            let wide = w > 500.0;
            let left = if wide { w - 2.0 * PAD - 220.0 } else { w - 2.0 * PAD };
            let size = (upper * 0.85).min(left / 1.8);
            let align = if wide { Align::Left } else { Align::Center };
            if wide {
                pen.write((PAD, 36.0, left, upper), shown(stats.current), size, false, align, pen.accent);
                for (i, (name, value)) in columns.into_iter().enumerate() {
                    let row = upper / 3.0;
                    let y = 38.0 + row * i as f32;
                    let low = i == 2 && value > 0 && value < stats.average / 2;
                    let color = if low { colors.accents[4] } else { colors.text };
                    pen.write((w - PAD - 210.0, y, 120.0, row), name, 13.0, false, Align::Left, colors.muted);
                    pen.write((w - PAD - 90.0, y, 90.0, row), shown(value), 24.0, false, Align::Right, color);
                }
                pen.choice((w - PAD - 80.0, 10.0, 80.0, 26.0), t("Đo lại", "Restart"), false, Act::FpsReset);
            } else {
                pen.write((PAD, 32.0, left, upper - 22.0), shown(stats.current), size, false, align, pen.accent);
                let text = format!("{} {} · {} {}", t("TB", "avg"), shown(stats.average), t("thấp", "low"), shown(stats.lowest));
                pen.write((PAD, 10.0 + upper, left, 18.0), text, 13.0, false, Align::Center, colors.muted);
            }
            pen.chart((PAD, h - chart - 12.0, w - 2.0 * PAD, chart), &values, ROOM, pen.accent);
        }
    }
}

fn uptime(seconds: u64, lang: Lang) -> String {
    let (days, hours, minutes) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} {}", lang.pick("phút", "min")),
        (0, _) => format!("{hours} {} {minutes} {}", lang.pick("giờ", "h"), lang.pick("phút", "min")),
        _ => format!("{days} {} {hours} {}", lang.pick("ngày", "d"), lang.pick("giờ", "h")),
    }
}

/// Rows of `height` that fit under the label of a tile `h` tall.
fn rows(h: f32, height: f32) -> usize {
    (((h - 46.0) / height).floor() as usize).max(1)
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    match widget {
        Widget::System => system(pen, data, lang),
        Widget::History => {
            let (cpu, ram) = (pen.accent, colors.muted);
            let value = format!("CPU {} · RAM {}", percent(data.cpu), percent(share(data.ram)));
            pen.label(t("60 giây", "60 seconds"), value);
            for (history, color) in [(&data.ram_history, ram), (&data.cpu_history, cpu)] {
                let values: Vec<f32> = history.iter().map(|&v| f32::from(v) / 100.0).collect();
                pen.chart((PAD, 40.0, room, h - 56.0), &values, ROOM, color);
            }
        }
        Widget::Network => network(pen, data, lang),
        Widget::Disks => {
            pen.label(t("Ổ đĩa", "Disks"), "");
            let shown = rows(h, 46.0).min(data.disks.len());
            for (i, (name, used, all)) in data.disks.iter().take(shown).enumerate() {
                let y = 40.0 + 46.0 * i as f32;
                let full = share(Some((*used, *all))).unwrap_or(0);
                pen.write((PAD, y, 60.0, 22.0), name.as_str(), 16.0, false, Align::Left, colors.text);
                let free = format!("{} {}", t("còn", "free"), bytes(all.saturating_sub(*used)));
                pen.write((PAD + 60.0, y, room - 60.0, 22.0), free, 13.0, false, Align::Right, colors.muted);
                pen.bar(PAD, y + 28.0, room, full, if full >= 90 { colors.accents[5] } else { pen.accent });
            }
        }
        Widget::Processes => {
            pen.label(t("Tiến trình nặng", "Top processes"), "CPU");
            for (i, (name, tenths)) in data.processes.iter().take(rows(h, 34.0)).enumerate() {
                let y = 42.0 + 34.0 * i as f32;
                pen.write((PAD, y, room - 70.0, 24.0), name.as_str(), 14.0, false, Align::Left, colors.text);
                let value = format!("{}.{}%", tenths / 10, tenths % 10);
                pen.write((w - PAD - 70.0, y, 70.0, 24.0), value, 15.0, false, Align::Right, pen.accent);
            }
        }
        Widget::PcInfo => {
            pen.label(t("Máy này", "This computer"), "");
            let (sw, sh, hz) = data.screen;
            let screen = if sw > 0 { format!("{sw}×{sh} · {hz} Hz") } else { "–".into() };
            let dash = |s: &str| if s.is_empty() { "–".to_string() } else { s.to_string() };
            let list = [
                (t("Đã bật", "Up for"), uptime(data.uptime, lang)),
                ("Windows", dash(&data.windows)),
                (t("IP nội bộ", "Local IP"), dash(&data.ip)),
                (t("Màn phụ", "This display"), screen),
            ];
            let row = ((h - 52.0) / 4.0).min(44.0);
            for (i, (name, value)) in list.into_iter().enumerate() {
                let y = 40.0 + row * i as f32;
                pen.write((PAD, y, 90.0, row), name, 13.0, false, Align::Left, colors.muted);
                pen.write((PAD + 90.0, y, room - 90.0, row), value, 14.0, false, Align::Right, colors.text);
            }
        }
        Widget::Battery => {
            pen.label(t("Pin thiết bị", "Batteries"), "");
            if data.batteries.is_empty() {
                let text = t("Không có thiết bị báo pin", "No device reports a battery");
                pen.write((PAD, h / 2.0 - 8.0, room, 22.0), text, 13.0, false, Align::Center, colors.muted);
            }
            for (i, (name, value, charging)) in data.batteries.iter().take(rows(h, 40.0)).enumerate() {
                let y = 40.0 + 40.0 * i as f32;
                let low = value.is_some_and(|p| p < 20 && !charging);
                let color = if low { colors.accents[5] } else if *charging { colors.accents[3] } else { pen.accent };
                pen.write((PAD, y, room - 56.0, 22.0), name.as_str(), 14.0, false, Align::Left, colors.text);
                let text = if low { colors.accents[5] } else { colors.text };
                pen.write((w - PAD - 56.0, y, 56.0, 22.0), percent(*value), 16.0, false, Align::Right, text);
                pen.bar(PAD, y + 26.0, room, value.unwrap_or(0), color);
            }
        }
        Widget::Fps => fps(pen, data, lang),
        _ => {}
    }
}
