//! Draws in the units of one widget.

use super::{Act, Align, Picture, Shape};
use crate::{canvas::theme::Palette, ui::Rect};

pub struct Pen<'a> {
    pub out: &'a mut Picture,
    pub left: f32,
    pub top: f32,
    pub scale: f32,
    pub accent: u32,
    pub palette: &'static Palette,
}

/// Left, top, width, height.
pub type Place = (f32, f32, f32, f32);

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

    #[allow(clippy::too_many_arguments)]
    fn string(&mut self, place: Place, text: String, size: f32, bold: bool, mono: bool, align: Align, color: u32) {
        let rect = self.rect(place.0, place.1, place.2, place.3);
        let size = size * self.scale;
        self.out.shapes.push(Shape::Text { rect, text, size, bold, struck: false, mono, align, color });
    }

    pub fn write(&mut self, place: Place, text: impl Into<String>, size: f32, bold: bool, align: Align, color: u32) {
        self.string(place, text.into(), size, bold, false, align, color);
    }

    /// With letters of one width: numbers do not jump as they change.
    pub fn mono(&mut self, place: Place, text: impl Into<String>, size: f32, bold: bool, align: Align, color: u32) {
        self.string(place, text.into(), size, bold, true, align, color);
    }

    pub fn text(&mut self, x: f32, y: f32, w: f32, size: f32, text: impl Into<String>, color: u32) {
        self.write((x, y, w, size * 1.6), text, size, false, Align::Left, color);
    }

    /// Crosses out the text drawn last.
    pub fn strike(&mut self) {
        if let Some(Shape::Text { struck, .. }) = self.out.shapes.last_mut() {
            *struck = true;
        }
    }

    /// The top line of a card: a square of the accent, the name and a value at the right.
    pub fn header(&mut self, title: &str, value: impl Into<String>, width: f32) {
        self.fill(14.0, 16.0, 7.0, 7.0, 0.0, self.accent, 255);
        self.mono((26.0, 10.0, width - 40.0, 20.0), title.to_uppercase(), 11.5, true, Align::Left, self.palette.muted);
        let value = value.into();
        if !value.is_empty() {
            self.mono((width / 2.0 - 10.0, 10.0, width / 2.0 - 4.0, 20.0), value, 11.5, false, Align::Right, self.palette.text);
        }
    }

    /// A bar made of blocks, filled up to `percent`.
    pub fn segments(&mut self, x: f32, y: f32, w: f32, percent: u8, color: u32) {
        let count = ((w + 2.0) / 8.0).floor().max(1.0) as usize;
        let block = (w + 2.0) / count as f32;
        let full = (usize::from(percent.min(100)) * count + 50) / 100;
        for i in 0..count {
            let color = if i < full { color } else { self.palette.line };
            self.fill(x + block * i as f32, y, block - 2.0, 7.0, 0.0, color, 255);
        }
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
        self.fill(x, y, w, h, 6.0, fill.0, fill.1);
        self.write(place, text, 12.5, true, Align::Center, color);
        self.hit(x, y, w, h, act);
    }

    /// A button that is lit with the accent, or quiet.
    pub fn choice(&mut self, place: Place, text: &str, on: bool, act: Act) {
        let (fill, ink) = if on { ((self.accent, 255), self.palette.bg) } else { ((self.palette.line, 200), self.palette.text) };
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
