//! Clock, calendar and timers.

use super::{Act, Align, Data, Pen, Widget, pen::length};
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

fn date(data: &Data, lang: Lang) -> String {
    let (vi, en) = DAYS[usize::from(data.weekday % 7)];
    format!("{}, {:02}/{:02}/{}", lang.pick(vi, en), data.day, data.month, data.year)
}

fn today(data: &Data) -> i64 {
    clock::days(i32::from(data.year), u32::from(data.month.clamp(1, 12)), u32::from(data.day.max(1)))
}

fn calendar(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (year, month) = (i32::from(data.year), u32::from(data.month.clamp(1, 12)));
    let name = format!("{} {month}", t("Tháng", "Month"));
    pen.header(&name, year.to_string(), 320.0);
    let week = [("T2", "Mo"), ("T3", "Tu"), ("T4", "We"), ("T5", "Th"), ("T6", "Fr"), ("T7", "Sa"), ("CN", "Su")];
    for (i, (vi, en)) in week.into_iter().enumerate() {
        let color = if i == 6 { colors.accents[5] } else { colors.muted };
        pen.mono((13.0 + 42.0 * i as f32, 38.0, 42.0, 18.0), t(vi, en), 11.0, true, Align::Center, color);
    }
    // columns start on Monday
    let first = (clock::weekday(clock::days(year, month, 1)) + 6) % 7;
    for day in 1..=clock::month_length(year, month) {
        let cell = first + day - 1;
        let (x, y) = (13.0 + 42.0 * (cell % 7) as f32, 60.0 + 30.0 * (cell / 7) as f32);
        let now = day == u32::from(data.day);
        if now {
            pen.fill(x + 6.0, y + 2.0, 30.0, 26.0, 6.0, pen.accent, 255);
        }
        let color = if now { colors.bg } else if cell % 7 == 6 { colors.accents[5] } else { colors.text };
        pen.mono((x, y, 42.0, 30.0), day.to_string(), 13.0, now, Align::Center, color);
    }
}

fn world(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    pen.header(t("Giờ thế giới", "World clock"), "", 320.0);
    let here = today(data);
    for (i, city) in clock::CITIES.into_iter().enumerate() {
        let y = 38.0 + 28.0 * i as f32;
        let there = data.utc + clock::city_offset(i, data.utc);
        let (day, second) = (there.div_euclid(86_400), there.rem_euclid(86_400));
        pen.text(16.0, y + 2.0, 130.0, 14.0, city, colors.text);
        let other = match day - here {
            1.. => t("mai", "tomorrow"),
            0 => "",
            _ => t("hôm qua", "yesterday"),
        };
        pen.write((150.0, y + 2.0, 82.0, 22.0), other, 11.0, false, Align::Right, colors.muted);
        let time = format!("{:02}:{:02}", second / 3600, second / 60 % 60);
        pen.mono((232.0, y, 74.0, 26.0), time, 18.0, true, Align::Right, pen.accent);
    }
}

fn progress(pen: &mut Pen, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (year, month, day) = (i32::from(data.year), u32::from(data.month.clamp(1, 12)), u32::from(data.day.max(1)));
    let done = clock::progress(year, month, day, u32::from(data.hour), u32::from(data.minute));
    let names = [t("Ngày", "Day"), t("Tuần", "Week"), t("Thg", "Mon"), t("Năm", "Year")];
    for (i, (name, percent)) in names.into_iter().zip(done).enumerate() {
        let (x, y) = (14.0 + 152.0 * (i % 2) as f32, 20.0 + 34.0 * (i / 2) as f32);
        pen.mono((x, y, 40.0, 20.0), name, 11.0, false, Align::Left, colors.muted);
        pen.segments(x + 42.0, y + 7.0, 58.0, percent, pen.accent);
        pen.mono((x + 102.0, y, 40.0, 20.0), format!("{percent}%"), 11.0, true, Align::Right, colors.text);
    }
}

pub fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let colors = pen.palette;
    let (width, _) = widget.size();
    let clock = format!("{:02}:{:02}", data.hour, data.minute);
    match widget {
        Widget::Clock => {
            pen.mono((10.0, 8.0, 246.0, 100.0), clock, 72.0, true, Align::Left, colors.text);
            pen.mono((252.0, 58.0, 56.0, 32.0), format!("{:02}", data.second), 24.0, false, Align::Left, pen.accent);
            pen.text(18.0, 112.0, 290.0, 15.0, date(data, lang), colors.muted);
        }
        Widget::BigClock => {
            pen.mono((0.0, 0.0, width, 196.0), clock, 140.0, false, Align::Center, colors.text);
            pen.write((0.0, 198.0, width, 34.0), date(data, lang), 22.0, false, Align::Center, colors.text);
        }
        Widget::Calendar => calendar(pen, data, lang),
        Widget::World => world(pen, data, lang),
        Widget::Progress => progress(pen, data, lang),
        Widget::Countdown => {
            pen.header(t("Đếm ngược", "Countdown"), "", width);
            pen.hit(0.0, 0.0, width, 150.0, Act::OpenCountdown);
            let (left, label) = clock::countdown(&data.countdown, today(data), lang);
            pen.mono((14.0, 34.0, 190.0, 74.0), left.to_string(), 52.0, true, Align::Left, pen.accent);
            pen.write((198.0, 66.0, 68.0, 26.0), t("ngày", "days"), 15.0, false, Align::Left, colors.muted);
            let to = format!("{} {label}", t("đến", "until"));
            pen.text(18.0, 114.0, 250.0, 14.0, to, colors.text);
        }
        Widget::Stopwatch => {
            pen.header(t("Bấm giờ", "Stopwatch"), "", width);
            pen.mono((0.0, 34.0, width, 60.0), length(data.stopwatch), 42.0, true, Align::Center, colors.text);
            let start = if data.stopwatch_running { t("Dừng", "Stop") } else { t("Bắt đầu", "Start") };
            pen.choice((34.0, 104.0, 100.0, 30.0), start, data.stopwatch_running, Act::Stopwatch);
            pen.choice((146.0, 104.0, 100.0, 30.0), t("Đặt lại", "Reset"), false, Act::StopwatchReset);
        }
        _ => {}
    }
}
