//! Clock, calendar and timers.

use super::{
    Act, Align, Data, Pen, Widget,
    pen::{PAD, length},
};
use crate::{canvas::clock, text::Lang};

const DAYS: [(&str, &str); 7] = [
    ("Chủ Nhật", "Sunday"),
    ("Thứ Hai", "Monday"),
    ("Thứ Ba", "Tuesday"),
    ("Thứ Tư", "Wednesday"),
    ("Thứ Năm", "Thursday"),
    ("Thứ Sáu", "Friday"),
    ("Thứ Bảy", "Saturday"),
];

fn weekday(data: &Data, lang: Lang) -> &'static str {
    let (vi, en) = DAYS[usize::from(data.weekday % 7)];
    lang.pick(vi, en)
}

fn date(data: &Data) -> String {
    format!("{:02}/{:02}/{}", data.day, data.month, data.year)
}

fn today(data: &Data) -> i64 {
    clock::days(i32::from(data.year), u32::from(data.month.clamp(1, 12)), u32::from(data.day.max(1)))
}

fn calendar(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let (year, month) = (i32::from(data.year), u32::from(data.month.clamp(1, 12)));
    let name = format!("{} {month}", t("Tháng", "Month"));
    pen.label(&name, year.to_string());
    let (column, row) = ((w - 24.0) / 7.0, ((h - 70.0) / 6.0).min(40.0));
    let week = [("T2", "Mo"), ("T3", "Tu"), ("T4", "We"), ("T5", "Th"), ("T6", "Fr"), ("T7", "Sa"), ("CN", "Su")];
    for (i, (vi, en)) in week.into_iter().enumerate() {
        let color = if i == 6 { colors.accents[5] } else { colors.muted };
        pen.write((12.0 + column * i as f32, 38.0, column, 18.0), t(vi, en), 11.0, true, Align::Center, color);
    }
    // columns start on Monday
    let first = (clock::weekday(clock::days(year, month, 1)) + 6) % 7;
    for day in 1..=clock::month_length(year, month) {
        let cell = first + day - 1;
        let (x, y) = (12.0 + column * (cell % 7) as f32, 60.0 + row * (cell / 7) as f32);
        let now = day == u32::from(data.day);
        if now {
            let side = row.min(column) - 2.0;
            pen.fill(x + (column - side) / 2.0, y + (row - side) / 2.0, side, side, side / 2.0, pen.accent, 255);
        }
        let color = if now { colors.bg } else if cell % 7 == 6 { colors.accents[5] } else { colors.text };
        pen.write((x, y, column, row), day.to_string(), 13.0, now, Align::Center, color);
    }
}

fn world(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    pen.label(t("Giờ thế giới", "World clock"), "");
    let here = today(data);
    let row = ((h - 48.0) / clock::CITIES.len() as f32).min(48.0);
    for (i, city) in clock::CITIES.into_iter().enumerate() {
        let y = 40.0 + row * i as f32;
        let there = data.utc + clock::city_offset(i, data.utc);
        let (day, second) = (there.div_euclid(86_400), there.rem_euclid(86_400));
        pen.write((PAD, y, w - 160.0, row), city, 14.0, false, Align::Left, colors.text);
        let other = match day - here {
            1.. => t("mai", "tomorrow"),
            0 => "",
            _ => t("hôm qua", "yesterday"),
        };
        pen.write((w - PAD - 150.0, y, 66.0, row), other, 11.0, false, Align::Right, colors.muted);
        let time = format!("{:02}:{:02}", second / 3600, second / 60 % 60);
        pen.write((w - PAD - 80.0, y, 80.0, row), time, 22.0, false, Align::Right, pen.accent);
    }
}

fn progress(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    pen.label(t("Tiến độ thời gian", "Time progress"), "");
    let (year, month, day) = (i32::from(data.year), u32::from(data.month.clamp(1, 12)), u32::from(data.day.max(1)));
    let done = clock::progress(year, month, day, u32::from(data.hour), u32::from(data.minute));
    let names = [t("Ngày", "Day"), t("Tuần", "Week"), t("Tháng", "Month"), t("Năm", "Year")];
    let row = (h - 46.0) / 4.0;
    for (i, (name, percent)) in names.into_iter().zip(done).enumerate() {
        let y = 38.0 + row * i as f32;
        pen.write((PAD, y, 60.0, row), name, 13.0, false, Align::Left, colors.muted);
        pen.bar(PAD + 62.0, y + row / 2.0 - 3.0, w - 2.0 * PAD - 62.0 - 52.0, percent, pen.accent);
        pen.write((w - PAD - 46.0, y, 46.0, row), format!("{percent}%"), 15.0, false, Align::Right, colors.text);
    }
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (w, h) = (pen.w, pen.h);
    let room = w - 2.0 * PAD;
    let clock = format!("{:02}:{:02}", data.hour, data.minute);
    match widget {
        Widget::Clock => {
            let size = (room / 2.5).min(h * 0.46).min(112.0);
            if h < 200.0 {
                pen.write((0.0, 16.0, w, size * 1.2), clock, size, false, Align::Center, colors.text);
                let line = format!("{}, {}", weekday(data, lang), date(data));
                pen.write((8.0, h - 40.0, w - 16.0, 20.0), line, 13.0, false, Align::Center, colors.muted);
            } else {
                let top = (h - size * 1.2 - 62.0) / 2.0;
                pen.write((0.0, top, w, size * 1.2), clock, size, false, Align::Center, colors.text);
                pen.write((8.0, top + size * 1.2 + 6.0, w - 16.0, 26.0), weekday(data, lang), 18.0, false, Align::Center, colors.text);
                pen.write((8.0, top + size * 1.2 + 34.0, w - 16.0, 22.0), date(data), 14.0, false, Align::Center, colors.muted);
            }
        }
        Widget::BigClock => {
            let size = (w / 3.0).min(h * 0.56);
            let top = (h - size * 1.2 - 44.0) / 2.0;
            pen.write((0.0, top, w, size * 1.2), clock, size, false, Align::Center, colors.text);
            let line = format!("{}, {}", weekday(data, lang), date(data));
            pen.write((0.0, top + size * 1.2 + 6.0, w, 34.0), line, 22.0, false, Align::Center, colors.muted);
        }
        Widget::Calendar => calendar(pen, data, lang),
        Widget::World => world(pen, data, lang),
        Widget::Progress => progress(pen, data, lang),
        Widget::Countdown => {
            let (left, label) = clock::countdown(&data.countdown, today(data), lang);
            pen.label(t("Đếm ngược", "Countdown"), "");
            pen.hero(&left.to_string(), &format!("{} {label}", t("ngày đến", "days until")), pen.accent);
            pen.hit(0.0, 0.0, w, h, Act::OpenCountdown);
        }
        Widget::Stopwatch => {
            pen.label(t("Bấm giờ", "Stopwatch"), "");
            let size = (room / 4.0).min((h - 96.0).max(36.0));
            pen.write((0.0, 32.0, w, h - 88.0), length(data.stopwatch), size, false, Align::Center, colors.text);
            let start = if data.stopwatch_running { t("Dừng", "Stop") } else { t("Bắt đầu", "Start") };
            let half = (room - 10.0) / 2.0;
            pen.choice((PAD, h - 50.0, half, 34.0), start, data.stopwatch_running, Act::Stopwatch);
            pen.choice((PAD + half + 10.0, h - 50.0, half, 34.0), t("Đặt lại", "Reset"), false, Act::StopwatchReset);
        }
        _ => {}
    }
}
