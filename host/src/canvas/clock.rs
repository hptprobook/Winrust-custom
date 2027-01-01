//! Dates and timers of the time widgets: calendar, other cities, progress, countdown and stopwatch.

use crate::text::Lang;

/// Days from 1970-01-01 to a date of the Gregorian calendar.
pub fn days(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let month = i64::from(month);
    let day_of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

pub fn year_of(days_since_1970: i64) -> i32 {
    let z = days_since_1970 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // January and February belong to the next year of the calendar
    (year_of_era + era * 400 + i64::from((5 * day_of_year + 2) / 153 >= 10)) as i32
}

/// 0 is Sunday.
pub fn weekday(days_since_1970: i64) -> u32 {
    (days_since_1970 + 4).rem_euclid(7) as u32
}

pub fn month_length(year: i32, month: u32) -> u32 {
    let next = if month >= 12 { days(year + 1, 1, 1) } else { days(year, month + 1, 1) };
    (next - days(year, month.clamp(1, 12), 1)) as u32
}

/// The cities of the world clock.
pub const CITIES: [&str; 4] = ["Hà Nội", "Tokyo", "London", "New York"];

/// The `n`th Sunday of a month, as days from 1970. `n` 0 is the last one.
fn sunday(year: i32, month: u32, n: u32) -> i64 {
    if n == 0 {
        let last = days(year, month, month_length(year, month));
        return last - i64::from(weekday(last));
    }
    let first = days(year, month, 1);
    first + i64::from((7 - weekday(first)) % 7 + 7 * (n - 1))
}

/// Seconds a city is ahead of UTC at `utc`. Summer time by the rules of the EU and the US.
pub fn city_offset(city: usize, utc: i64) -> i64 {
    const HOUR: i64 = 3600;
    let year = year_of(utc.div_euclid(86_400));
    let at = |day: i64, hour: i64| day * 86_400 + hour * HOUR;
    match city {
        0 => 7 * HOUR,
        1 => 9 * HOUR,
        2 => {
            let summer = utc >= at(sunday(year, 3, 0), 1) && utc < at(sunday(year, 10, 0), 1);
            i64::from(summer) * HOUR
        }
        _ => {
            let summer = utc >= at(sunday(year, 3, 2), 7) && utc < at(sunday(year, 11, 1), 6);
            (-5 + i64::from(summer)) * HOUR
        }
    }
}

/// Percent gone of today, of the week from Monday, of the month and of the year.
pub fn progress(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> [u8; 4] {
    let today = days(year, month, day);
    let part = f64::from(hour * 60 + minute) / 1440.0;
    let percent = |done: f64, all: f64| (done * 100.0 / all).clamp(0.0, 100.0) as u8;
    let week = f64::from((weekday(today) + 6) % 7);
    let start = days(year, 1, 1);
    [
        percent(part, 1.0),
        percent(week + part, 7.0),
        percent(f64::from(day.saturating_sub(1)) + part, f64::from(month_length(year, month))),
        percent((today - start) as f64 + part, (days(year + 1, 1, 1) - start) as f64),
    ]
}

/// A line `YYYY-MM-DD what`. Lines that start with `#` and lines that are not dates are skipped.
fn target(line: &str) -> Option<(i64, &str)> {
    let line = line.trim_start_matches('\u{feff}').trim();
    let (date, label) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let ok = parts.next().is_none() && (1970..=9999).contains(&year) && (1..=12).contains(&month);
    (ok && day >= 1 && day <= month_length(year, month)).then(|| (days(year, month, day), label.trim()))
}

/// Days left and to what: the first date of the countdown file that has not passed, else New Year.
pub fn countdown(text: &str, today: i64, lang: Lang) -> (i64, String) {
    let mine = text.lines().filter_map(target).find(|(day, _)| *day >= today);
    match mine {
        Some((day, label)) => (day - today, label.to_string()),
        None => (days(year_of(today) + 1, 1, 1) - today, lang.pick("Tết Dương lịch", "New Year").to_string()),
    }
}

/// Counts up. `now` is any clock in seconds that only moves forward.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stopwatch {
    held: u64,
    since: Option<u64>,
}

impl Stopwatch {
    pub fn seconds(&self, now: u64) -> u64 {
        self.held + self.since.map_or(0, |since| now.saturating_sub(since))
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    pub fn toggle(&mut self, now: u64) {
        *self = match self.since {
            Some(_) => Stopwatch { held: self.seconds(now), since: None },
            None => Stopwatch { held: self.held, since: Some(now) },
        };
    }

    pub fn reset(&mut self) {
        *self = Stopwatch::default();
    }
}
