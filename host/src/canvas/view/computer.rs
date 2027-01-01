//! How the computer is doing.

use super::{Act, Align, Data, FpsState, Pen, Widget, pen::bytes};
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

fn gauge(pen: &mut Pen, x: f32, name: &str, value: Option<u8>, color: u32) {
    let colors = pen.palette;
    pen.arc(x, 94.0, 42.0, 135.0, 270.0, colors.line, 9.0);
    if let Some(value) = value.filter(|&v| v > 0) {
        pen.arc(x, 94.0, 42.0, 135.0, 2.7 * f32::from(value.min(100)), color, 9.0);
    }
    pen.mono((x - 42.0, 80.0, 84.0, 30.0), percent(value), 18.0, true, Align::Center, colors.text);
    pen.mono((x - 42.0, 134.0, 84.0, 18.0), name, 11.0, false, Align::Center, colors.muted);
}

fn network(pen: &mut Pen, data: &Data, lang: Lang) {
    let colors = pen.palette;
    pen.header(lang.pick("Mạng", "Network"), "", 360.0);
    let (down, up) = (colors.accents[1], colors.accents[4]);
    let rate = |v: Option<u64>| v.map_or("–".into(), |v| format!("{}/s", bytes(v)));
    pen.mono((14.0, 34.0, 164.0, 24.0), format!("↓ {}", rate(data.network.map(|n| n.0))), 15.0, true, Align::Left, down);
    pen.mono((182.0, 34.0, 164.0, 24.0), format!("↑ {}", rate(data.network.map(|n| n.1))), 15.0, true, Align::Left, up);
    let top = data.network_history.iter().map(|n| n.0.max(n.1)).max().unwrap_or(0).max(QUIET) as f32;
    let scaled = |pick: fn(&(u64, u64)) -> u64| data.network_history.iter().map(|n| pick(n) as f32 / top).collect::<Vec<_>>();
    pen.chart((14.0, 66.0, 332.0, 80.0), &scaled(|n| n.0), ROOM, down);
    pen.chart((14.0, 66.0, 332.0, 80.0), &scaled(|n| n.1), ROOM, up);
}

fn fps(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    pen.header("FPS", data.fps.game.as_str(), 256.0);
    match data.fps.state {
        FpsState::Idle => {
            let text = t("Mở game toàn màn hình để đo", "Start a full-screen game to measure");
            pen.write((14.0, 84.0, 228.0, 24.0), text, 12.5, false, Align::Center, colors.muted);
        }
        FpsState::Failed => {
            let text = t("Không mở được bộ đo của Windows", "Windows' meter would not start");
            pen.write((14.0, 84.0, 228.0, 24.0), text, 12.5, false, Align::Center, colors.muted);
        }
        FpsState::Denied => {
            pen.text(14.0, 38.0, 228.0, 12.5, t("Cần quyền đo FPS (một lần):", "Permission needed, once:"), colors.text);
            pen.text(14.0, 62.0, 228.0, 11.5, t("1. Mở PowerShell (Admin), dán lệnh", "1. Paste into PowerShell (Admin)"), colors.muted);
            pen.mono((14.0, 82.0, 228.0, 16.0), "Add-LocalGroupMember -SID S-1-5-32-559", 9.0, false, Align::Left, pen.accent);
            pen.mono((14.0, 98.0, 228.0, 16.0), "-Member $env:USERNAME", 9.0, false, Align::Left, pen.accent);
            pen.text(14.0, 120.0, 228.0, 11.5, t("2. Đăng xuất rồi đăng nhập lại", "2. Sign out and in again"), colors.muted);
            pen.choice((64.0, 154.0, 128.0, 30.0), t("Chép lệnh", "Copy command"), false, Act::FpsCopy);
        }
        FpsState::Running(stats) => {
            let now = if stats.current > 0 { stats.current.to_string() } else { "–".into() };
            pen.mono((14.0, 32.0, 228.0, 62.0), now, 46.0, true, Align::Center, pen.accent);
            let columns = [(t("TB", "AVG"), stats.average), (t("CAO", "MAX"), stats.highest), (t("THẤP", "MIN"), stats.lowest)];
            for (i, (name, value)) in columns.into_iter().enumerate() {
                let x = 14.0 + 78.0 * i as f32;
                pen.fill(x, 98.0, 72.0, 44.0, 6.0, colors.bg, 150);
                pen.mono((x, 101.0, 72.0, 16.0), name, 10.0, false, Align::Center, colors.muted);
                let value = if value > 0 { value.to_string() } else { "–".into() };
                pen.mono((x, 117.0, 72.0, 22.0), value, 15.0, true, Align::Center, colors.text);
            }
            let top = data.fps.history.iter().copied().max().unwrap_or(0).max(1) as f32;
            let values: Vec<f32> = data.fps.history.iter().map(|&v| v as f32 / top).collect();
            pen.chart((14.0, 150.0, 150.0, 38.0), &values, ROOM, pen.accent);
            pen.choice((172.0, 156.0, 70.0, 28.0), t("Đo lại", "Restart"), false, Act::FpsReset);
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

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (width, _) = widget.size();
    match widget {
        Widget::System => {
            pen.header(t("Hệ thống", "System"), "", width);
            gauge(pen, 66.0, "CPU", data.cpu, colors.accents[0]);
            gauge(pen, 180.0, "RAM", share(data.ram), colors.accents[2]);
            gauge(pen, 294.0, "GPU", data.gpu, colors.accents[3]);
            if let Some((used, all)) = data.ram {
                let text = format!("RAM {} / {}", bytes(used), bytes(all));
                pen.mono((16.0, 166.0, 328.0, 20.0), text, 11.5, false, Align::Center, colors.muted);
            }
        }
        Widget::History => {
            pen.header("CPU · RAM", t("60 giây", "60 seconds"), width);
            let (cpu, ram) = (colors.accents[0], colors.accents[2]);
            pen.mono((16.0, 34.0, 120.0, 20.0), format!("CPU {}", percent(data.cpu)), 12.0, true, Align::Left, cpu);
            pen.mono((140.0, 34.0, 120.0, 20.0), format!("RAM {}", percent(share(data.ram))), 12.0, true, Align::Left, ram);
            for (history, color) in [(&data.ram_history, ram), (&data.cpu_history, cpu)] {
                let values: Vec<f32> = history.iter().map(|&v| f32::from(v) / 100.0).collect();
                pen.chart((16.0, 60.0, 488.0, 124.0), &values, ROOM, color);
            }
        }
        Widget::Network => network(pen, data, lang),
        Widget::Disks => {
            pen.header(t("Ổ đĩa", "Disks"), "", width);
            for (i, (name, used, all)) in data.disks.iter().take(4).enumerate() {
                let y = 38.0 + 39.0 * i as f32;
                let full = share(Some((*used, *all))).unwrap_or(0);
                pen.mono((14.0, y, 60.0, 18.0), name.as_str(), 12.0, true, Align::Left, colors.text);
                let free = format!("{} {}", t("còn", "free"), bytes(all.saturating_sub(*used)));
                pen.mono((76.0, y, 150.0, 18.0), free, 11.0, false, Align::Right, colors.muted);
                pen.segments(14.0, y + 22.0, 212.0, full, if full >= 90 { colors.accents[5] } else { pen.accent });
            }
        }
        Widget::Processes => {
            pen.header(t("Tiến trình", "Processes"), "CPU", width);
            for (i, (name, tenths)) in data.processes.iter().take(5).enumerate() {
                let y = 38.0 + 31.0 * i as f32;
                pen.text(14.0, y, 164.0, 13.0, name.as_str(), colors.text);
                let value = format!("{}.{}%", tenths / 10, tenths % 10);
                pen.mono((180.0, y, 70.0, 20.0), value, 12.0, true, Align::Right, pen.accent);
                pen.fill(14.0, y + 24.0, 236.0, 2.0, 0.0, colors.line, 255);
                let share = (*tenths).min(1000) as f32 / 1000.0;
                pen.fill(14.0, y + 24.0, 236.0 * share, 2.0, 0.0, pen.accent, 255);
            }
        }
        Widget::PcInfo => {
            pen.header(t("Máy này", "This computer"), "", width);
            let (w, h, hz) = data.screen;
            let screen = if w > 0 { format!("{w}×{h} · {hz} Hz") } else { "–".into() };
            let dash = |s: &str| if s.is_empty() { "–".to_string() } else { s.to_string() };
            let rows = [
                (t("Đã bật", "Up for"), uptime(data.uptime, lang)),
                ("Windows", dash(&data.windows)),
                (t("IP nội bộ", "Local IP"), dash(&data.ip)),
                (t("Màn phụ", "This display"), screen),
            ];
            for (i, (name, value)) in rows.into_iter().enumerate() {
                let y = 38.0 + 26.0 * i as f32;
                pen.text(16.0, y, 90.0, 12.5, name, colors.muted);
                pen.mono((108.0, y, 178.0, 20.0), value, 12.0, false, Align::Right, colors.text);
            }
        }
        Widget::Battery => {
            pen.header(t("Pin thiết bị", "Batteries"), "", width);
            if data.batteries.is_empty() {
                pen.text(16.0, 52.0, 250.0, 13.0, t("Không có thiết bị báo pin", "No device reports a battery"), colors.muted);
            }
            for (i, (name, value, charging)) in data.batteries.iter().take(4).enumerate() {
                let y = 38.0 + 27.0 * i as f32;
                let low = value.is_some_and(|p| p < 20 && !charging);
                pen.text(16.0, y, 104.0, 13.0, name.as_str(), colors.text);
                let color = if low { colors.accents[5] } else if *charging { colors.accents[3] } else { pen.accent };
                pen.segments(124.0, y + 7.0, 86.0, value.unwrap_or(0), color);
                let text = if low { colors.accents[5] } else { colors.text };
                pen.mono((212.0, y, 54.0, 20.0), percent(*value), 12.5, true, Align::Right, text);
            }
        }
        Widget::Fps => fps(pen, data, lang),
        _ => {}
    }
}
