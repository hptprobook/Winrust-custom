//! To-do, focus timer, notes and clipboard.

use super::{
    Act, Align, Data, Pen, Widget,
    pen::{PAD, length, wrap},
};
use crate::{canvas::Pomodoro, text::Lang};

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    let middle = (PAD, h / 2.0 - 4.0, room, 22.0);
    match widget {
        Widget::Todo => {
            let done = data.todos.iter().filter(|t| t.0).count();
            let count = if data.todos.is_empty() { String::new() } else { format!(" {done}/{}", data.todos.len()) };
            let name = format!("{}{count}", t("Việc hôm nay", "Today"));
            pen.label(&name, "");
            pen.choice((w - PAD - 30.0, 9.0, 30.0, 26.0), "+", false, Act::OpenTodo);
            if data.todos.is_empty() {
                pen.write(middle, t("Bấm + để viết việc cần làm", "Press + to write tasks"), 13.0, false, Align::Center, colors.muted);
            }
            let rows = (((h - 46.0) / 32.0) as usize).max(1);
            for (i, (done, text)) in data.todos.iter().take(rows).enumerate() {
                let y = 42.0 + 32.0 * i as f32;
                if *done {
                    pen.fill(PAD, y + 5.0, 18.0, 18.0, 6.0, pen.accent, 255);
                    pen.line(&[(PAD + 4.0, y + 14.0), (PAD + 8.0, y + 18.0), (PAD + 14.0, y + 10.0)], colors.bg, 2.0);
                } else {
                    pen.edge((PAD, y + 5.0, 18.0, 18.0), 6.0, colors.muted, 1.5);
                }
                let color = if *done { colors.muted } else { colors.text };
                pen.write((PAD + 28.0, y + 2.0, room - 28.0, 24.0), text.as_str(), 14.0, false, Align::Left, color);
                if *done {
                    pen.strike();
                }
                pen.hit(PAD, y, room, 30.0, Act::Todo(i));
            }
        }
        Widget::Pomodoro => {
            pen.label(t("Tập trung", "Focus"), "");
            let left = data.pomodoro_left.min(Pomodoro::LENGTH);
            let share = left as f32 / Pomodoro::LENGTH as f32;
            let color = if left == 0 { pen.accent } else { colors.text };
            let start = if data.pomodoro_running { t("Tạm dừng", "Pause") } else { t("Bắt đầu", "Start") };
            let time = length(u64::from(left));
            let half = (w - 24.0 - 8.0) / 2.0;
            if h >= 200.0 {
                let (x, y, r) = (w / 2.0, 34.0 + (h - 90.0) / 2.0, (h - 104.0) / 2.0);
                pen.arc(x, y, r, 0.0, 360.0, colors.line, 8.0);
                if left > 0 {
                    pen.arc(x, y, r, -90.0, 360.0 * share, pen.accent, 8.0);
                }
                pen.write((x - r, y - 22.0, r * 2.0, 44.0), time, r * 0.5, false, Align::Center, color);
            } else {
                pen.write((PAD, 32.0, room, h - 92.0), time, (h - 104.0).max(30.0), false, Align::Center, color);
                pen.bar(PAD, h - 60.0, room, (share * 100.0) as u8, pen.accent);
            }
            pen.choice((12.0, h - 46.0, half, 34.0), start, true, Act::Pomodoro);
            pen.choice((20.0 + half, h - 46.0, half, 34.0), t("Đặt lại", "Reset"), false, Act::PomodoroReset);
        }
        Widget::Notes => {
            pen.label(t("Ghi chú", "Notes"), "");
            pen.hit(0.0, 0.0, w, h, Act::OpenNotes);
            if data.notes.is_empty() {
                pen.write(middle, t("Bấm để viết ghi chú", "Click to write a note"), 13.0, false, Align::Center, colors.muted);
            }
            let lines = (((h - 48.0) / 23.0) as usize).max(1);
            let most = (room / 7.4) as usize;
            let text = data.notes.iter().flat_map(|line| wrap(line, most));
            for (i, line) in text.take(lines).enumerate() {
                pen.write((PAD, 40.0 + 23.0 * i as f32, room, 22.0), line, 14.0, false, Align::Left, colors.text);
            }
        }
        Widget::Clipboard => {
            pen.label(t("Bộ nhớ tạm", "Clipboard"), "");
            let Some(clips) = &data.clips else {
                let off = t("Lịch sử bộ nhớ tạm đang tắt", "Clipboard history is off");
                pen.write((PAD, h / 2.0 - 16.0, room, 22.0), off, 13.0, false, Align::Center, colors.muted);
                let on = t("Bật trong WinApril", "Turn it on in WinApril");
                pen.write((PAD, h / 2.0 + 6.0, room, 22.0), on, 13.0, false, Align::Center, colors.muted);
                return;
            };
            if clips.is_empty() {
                pen.write(middle, t("Chép một đoạn chữ để thấy ở đây", "Copy some text to see it here"), 13.0, false, Align::Center, colors.muted);
            }
            let rows = (((h - 46.0) / 36.0) as usize).max(1);
            for (i, text) in clips.iter().take(rows).enumerate() {
                let y = 40.0 + 36.0 * i as f32;
                pen.fill(12.0, y, w - 24.0, 31.0, 10.0, colors.line, 110);
                pen.write((18.0, y, w - 36.0, 31.0), text.as_str(), 13.0, false, Align::Left, colors.text);
                pen.hit(12.0, y, w - 24.0, 31.0, Act::Clip(i));
            }
        }
        _ => {}
    }
}
