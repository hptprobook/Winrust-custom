//! Draws in design units inside one tile of `w` by `h`.

use super::{Act, Align, Picture, Shape};
use crate::{canvas::theme::Palette, ui::Rect};

pub struct Pen<'a> {
    pub out: &'a mut Picture,
    pub left: f32,
    pub top: f32,
    pub scale: f32,
    pub w: f32,
    pub h: f32,
    pub accent: u32,
    pub palette: &'static Palette,
}

/// Left, top, width, height.
pub type Place = (f32, f32, f32, f32);

/// Room at the sides of a tile.
pub const PAD: f32 = 18.0;

impl Pen<'_> {
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (left, top) = (self.left + x * self.scale, self.top + y * self.scale);
        let (l, t) = (left.round() as i32, top.round() as i32);
        Rect { x: l, y: t, w: (left + w * self.scale).round() as i32 - l, h: (top + h * self.scale).round() as i32 - t }
    }

    fn point(&self, (x, y): (f32, f32)) -> (i32, i32) {
        ((self.left + x * self.scale).round() as i32, (self.top + y * self.scale).round() as i32)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32, alpha: u8) {
        let rect = self.rect(x, y, w, h);
        self.out.shapes.push(Shape::Box { rect, radius: (radius * self.scale).round() as i32, color, alpha });
    }

    pub fn edge(&mut self, place: Place, radius: f32, color: u32, width: f32) {
        let rect = self.rect(place.0, place.1, place.2, place.3);
        let radius = (radius * self.scale).round() as i32;
        self.out.shapes.push(Shape::Edge { rect, radius, color, alpha: 255, width: width * self.scale });
    }

    pub fn write(&mut self, place: Place, text: impl Into<String>, size: f32, bold: bool, align: Align, color: u32) {
        let rect = self.rect(place.0, place.1, place.2, place.3);
        let size = size * self.scale;
        self.out.shapes.push(Shape::Text { rect, text: text.into(), size, bold, struck: false, align, color });
    }

    /// Crosses out the text drawn last.
    pub fn strike(&mut self) {
        if let Some(Shape::Text { struck, .. }) = self.out.shapes.last_mut() {
            *struck = true;
        }
    }

    /// The small name at the top of a tile, and a value at the right.
    pub fn label(&mut self, title: &str, value: impl Into<String>) {
        let (w, muted) = (self.w, self.palette.muted);
        let value = value.into();
        let room = if value.is_empty() { w - 36.0 } else { (w - 36.0) * 0.6 };
        self.write((PAD, 12.0, room, 20.0), title, 13.0, true, Align::Left, muted);
        if !value.is_empty() {
            self.write((PAD + room, 12.0, w - 36.0 - room, 20.0), value, 13.0, false, Align::Right, muted);
        }
    }

    /// A thin rounded bar filled up to `percent`.
    pub fn bar(&mut self, x: f32, y: f32, w: f32, percent: u8, color: u32) {
        self.fill(x, y, w, 6.0, 3.0, self.palette.line, 140);
        let full = w * f32::from(percent.min(100)) / 100.0;
        if full > 0.0 {
            self.fill(x, y, full.max(6.0), 6.0, 3.0, color, 255);
        }
    }

    /// One large value in the middle of the tile with a line under it.
    pub fn hero(&mut self, value: &str, note: &str, color: u32) {
        let (w, h) = (self.w, self.h);
        // digits of the light face are a little over half as wide as they are tall
        let fit = (w - 2.0 * PAD) / (value.chars().count().max(2) as f32 * 0.56);
        let size = fit.min((h - 62.0) * 0.78).max(20.0);
        let top = 34.0 + (h - 58.0 - size * 1.2).max(0.0) / 2.0;
        self.write((PAD, top, w - 2.0 * PAD, size * 1.2), value, size, false, Align::Center, color);
        self.write((PAD, h - 28.0, w - 2.0 * PAD, 18.0), note, 13.0, false, Align::Center, self.palette.muted);
    }

    pub fn polygon(&mut self, points: &[(f32, f32)], color: u32, alpha: u8) {
        let points = points.iter().map(|&p| self.point(p)).collect();
        self.out.shapes.push(Shape::Polygon { points, color, alpha });
    }

    pub fn line(&mut self, points: &[(f32, f32)], color: u32, width: f32) {
        let points = points.iter().map(|&p| self.point(p)).collect();
        self.out.shapes.push(Shape::Line { points, color, width: width * self.scale });
    }

    /// Part of a circle around `x`,`y`.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, x: f32, y: f32, radius: f32, start: f32, sweep: f32, color: u32, width: f32) {
        let rect = self.rect(x - radius, y - radius, radius * 2.0, radius * 2.0);
        self.out.shapes.push(Shape::Arc { rect, start, sweep, color, width: width * self.scale });
    }

    /// An area chart of `values` from 0 to 1, oldest first. `room` is how many fit the width.
    pub fn chart(&mut self, place: Place, values: &[f32], room: usize, color: u32) {
        let (x, y, w, h) = place;
        if values.len() < 2 || room < 2 {
            return;
        }
        let step = w / (room - 1) as f32;
        let first = room.saturating_sub(values.len());
        let mut points: Vec<(f32, f32)> = values
            .iter()
            .skip(values.len().saturating_sub(room))
            .enumerate()
            .map(|(i, v)| (x + step * (first + i) as f32, y + h * (1.0 - v.clamp(0.0, 1.0))))
            .collect();
        let line = points.clone();
        points.push((x + w, y + h));
        points.push((line[0].0, y + h));
        self.polygon(&points, color, 45);
        self.line(&line, color, 2.0);
    }

    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) {
        let rect = self.rect(x, y, w, h);
        self.out.hits.push((rect, act));
    }

    pub fn button(&mut self, place: Place, text: &str, fill: (u32, u8), color: u32, act: Act) {
        let (x, y, w, h) = place;
        self.fill(x, y, w, h, 12.0, fill.0, fill.1);
        self.write(place, text, 13.0, true, Align::Center, color);
        self.hit(x, y, w, h, act);
    }

    /// A button that is lit with the accent, or quiet.
    pub fn choice(&mut self, place: Place, text: &str, on: bool, act: Act) {
        let (fill, ink) = if on { ((self.accent, 255), self.palette.bg) } else { ((self.palette.line, 120), self.palette.text) };
        self.button(place, text, fill, ink, act);
    }
}

pub fn length(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

/// 1.4 GB, 230 MB, 12 KB.
pub fn bytes(value: u64) -> String {
    let value = value as f64;
    if value >= f64::from(1 << 30) {
        format!("{:.1} GB", value / f64::from(1 << 30))
    } else if value >= f64::from(1 << 20) {
        format!("{:.1} MB", value / f64::from(1 << 20))
    } else {
        format!("{:.0} KB", value / 1024.0)
    }
}

/// Words of `text` in lines of at most `most` letters. A longer word is cut.
pub fn wrap(text: &str, most: usize) -> Vec<String> {
    let most = most.max(1);
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word: Vec<char> = word.chars().collect();
            let used = line.chars().count();
            if used > 0 && used + 1 + word.len() > most {
                lines.push(std::mem::take(&mut line));
            }
            while word.len() > most {
                lines.push(word.drain(..most).collect());
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.extend(word);
        }
        lines.push(line);
    }
    lines
}
