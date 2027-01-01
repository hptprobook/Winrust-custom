//! To-do, focus timer, notes and clipboard.

use super::{Act, Align, Data, Pen, Widget, pen::length};
use crate::{canvas::Pomodoro, text::Lang};

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (width, height) = widget.size();
    match widget {
        Widget::Todo => {
            let done = data.todos.iter().filter(|t| t.0).count();
            let count = if data.todos.is_empty() { String::new() } else { format!("{done}/{}", data.todos.len()) };
            pen.header(t("Việc hôm nay", "Today"), "", width);
            pen.mono((200.0, 10.0, 72.0, 20.0), count, 11.5, false, Align::Right, colors.text);
            pen.choice((280.0, 7.0, 28.0, 24.0), "+", false, Act::OpenTodo);
            if data.todos.is_empty() {
                pen.text(16.0, 52.0, 290.0, 13.0, t("Bấm + để viết việc cần làm", "Press + to write tasks"), colors.muted);
            }
            for (i, (done, text)) in data.todos.iter().take(4).enumerate() {
                let y = 40.0 + 29.0 * i as f32;
                let mark = if *done { "[x]" } else { "[ ]" };
                pen.mono((14.0, y + 2.0, 34.0, 22.0), mark, 13.0, true, Align::Left, if *done { pen.accent } else { colors.muted });
                pen.text(50.0, y + 2.0, 254.0, 14.0, text.as_str(), if *done { colors.muted } else { colors.text });
                if *done {
                    pen.strike();
                }
                pen.hit(14.0, y, 292.0, 27.0, Act::Todo(i));
            }
        }
        Widget::Pomodoro => {
            pen.header(t("Tập trung", "Focus"), "", width);
            let left = data.pomodoro_left.min(Pomodoro::LENGTH);
            let share = left as f32 / Pomodoro::LENGTH as f32;
            pen.arc(120.0, 102.0, 60.0, 0.0, 360.0, colors.line, 8.0);
            if left > 0 {
                pen.arc(120.0, 102.0, 60.0, -90.0, 360.0 * share, pen.accent, 8.0);
            }
            let color = if left == 0 { pen.accent } else { colors.text };
            pen.mono((62.0, 82.0, 116.0, 40.0), length(u64::from(left)), 27.0, true, Align::Center, color);
            let start = if data.pomodoro_running { t("Tạm dừng", "Pause") } else { t("Bắt đầu", "Start") };
            pen.choice((24.0, 176.0, 104.0, 30.0), start, true, Act::Pomodoro);
            pen.choice((136.0, 176.0, 80.0, 30.0), t("Đặt lại", "Reset"), false, Act::PomodoroReset);
        }
        Widget::Notes => {
            pen.header(t("Ghi chú", "Notes"), "", width);
            pen.hit(0.0, 0.0, width, height, Act::OpenNotes);
            if data.notes.is_empty() {
                pen.text(16.0, 52.0, 250.0, 13.0, t("Bấm để viết ghi chú", "Click to write a note"), colors.muted);
            }
            for (i, line) in data.notes.iter().take(5).enumerate() {
                pen.text(16.0, 40.0 + 24.0 * i as f32, 250.0, 14.0, line.as_str(), colors.text);
            }
        }
        Widget::Clipboard => {
            pen.header(t("Bộ nhớ tạm", "Clipboard"), "", width);
            let Some(clips) = &data.clips else {
                let off = t("Lịch sử bộ nhớ tạm đang tắt", "Clipboard history is off");
                pen.text(16.0, 52.0, 270.0, 13.0, off, colors.muted);
                pen.text(16.0, 74.0, 270.0, 13.0, t("Bật trong bảng điều khiển WinApril", "Turn it on in WinApril"), colors.muted);
                return;
            };
            if clips.is_empty() {
                pen.text(16.0, 52.0, 270.0, 13.0, t("Chép một đoạn chữ để thấy ở đây", "Copy some text to see it here"), colors.muted);
            }
            for (i, text) in clips.iter().take(4).enumerate() {
                let y = 38.0 + 31.0 * i as f32;
                pen.fill(12.0, y, 276.0, 27.0, 5.0, colors.bg, 150);
                pen.mono((18.0, y + 3.0, 20.0, 22.0), (i + 1).to_string(), 11.0, true, Align::Center, pen.accent);
                pen.text(44.0, y + 4.0, 240.0, 12.5, text.as_str(), colors.text);
                pen.hit(12.0, y, 276.0, 27.0, Act::Clip(i));
            }
        }
        _ => {}
    }
}
