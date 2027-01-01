//! What Canvas draws, as plain shapes in window pixels, and where it can be clicked. The window only
//! paints the shapes and routes the clicks, so it repaints only when a picture differs from the last one.

use super::{App, COLORS, Editor, Item, Pomodoro, STAGE, Scene, Stage, Widget};
use crate::{text::Lang, ui::Rect};
use std::path::PathBuf;

const TITLE: u32 = 0xc3c9e0;
const WHITE: u32 = 0xffffff;
const DIM: u32 = 0x9aa0bb;
const CARD: u32 = 0x0e101c;
const INK: u32 = 0x14101c;
const AMBER: u32 = 0xfbbf24;
const CHARGING: u32 = 0x4ade80;
const RED: u32 = 0xef4444;
const GUIDE: u32 = 0x5ee7ff;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Box { rect: Rect, radius: i32, color: u32, alpha: u8 },
    Edge { rect: Rect, radius: i32, color: u32, alpha: u8, width: f32 },
    Text { rect: Rect, text: String, size: f32, bold: bool, struck: bool, align: Align, color: u32 },
    Polygon { points: Vec<(i32, i32)>, color: u32 },
    Picture { rect: Rect, path: PathBuf, radius: i32 },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Previous,
    PlayPause,
    Next,
    /// The microphone.
    Mic,
    /// A row of the mixer: 0 is the speakers, then the programs.
    Mute(usize),
    Volume(usize),
    Todo(usize),
    OpenTodo,
    OpenNotes,
    Pomodoro,
    PomodoroReset,
    Launch(usize),
    Downloads,
    Scene(Scene),
    Lock,
    Undo,
    Redo,
    /// The Canvas page of the control panel.
    Panel,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Level {
    pub name: String,
    /// Percent.
    pub volume: u8,
    pub muted: bool,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Seconds; `duration` 0 when the player does not say.
    pub position: u32,
    pub duration: u32,
    pub art: Option<PathBuf>,
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Data {
    pub hour: u8,
    pub minute: u8,
    /// 0 is Sunday.
    pub weekday: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
    pub cpu: Option<u8>,
    /// Used and total bytes.
    pub ram: Option<(u64, u64)>,
    pub disk: Option<(u64, u64)>,
    /// Name, percent, charging.
    pub batteries: Vec<(String, Option<u8>, bool)>,
    pub levels: Vec<Level>,
    /// `None` without a microphone.
    pub mic_muted: Option<bool>,
    pub media: Option<Media>,
    pub todos: Vec<(bool, String)>,
    pub notes: Vec<String>,
    /// Name and percent of the running downloads.
    pub downloads: Vec<(String, u8)>,
    /// Bytes a second.
    pub speed: u64,
    pub pomodoro_left: u32,
    pub pomodoro_running: bool,
    pub apps: Vec<App>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picture {
    pub shapes: Vec<Shape>,
    /// Later entries are on top.
    pub hits: Vec<(Rect, Act)>,
    /// Unlocked: every widget with its index, later entries on top.
    pub frames: Vec<(Rect, usize)>,
    /// Unlocked: the resize handle of the selected widget.
    pub handle: Option<Rect>,
}

impl Picture {
    pub fn act(&self, x: i32, y: i32) -> Option<(Rect, Act)> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).copied()
    }

    /// Unlocked: the widget under the pointer, and whether it is on the resize handle.
    pub fn grab(&self, x: i32, y: i32, selected: Option<usize>) -> Option<(usize, bool)> {
        if let (Some(handle), Some(index)) = (self.handle, selected)
            && handle.contains(x, y)
        {
            return Some((index, true));
        }
        self.frames.iter().rev().find(|(r, _)| r.contains(x, y)).map(|&(_, i)| (i, false))
    }
}

/// Draws in the units of one widget.
struct Pen<'a> {
    out: &'a mut Picture,
    left: f32,
    top: f32,
    scale: f32,
    accent: u32,
}

impl Pen<'_> {
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let (left, top) = (self.left + x * self.scale, self.top + y * self.scale);
        let (l, t) = (left.round() as i32, top.round() as i32);
        Rect { x: l, y: t, w: (left + w * self.scale).round() as i32 - l, h: (top + h * self.scale).round() as i32 - t }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32, alpha: u8) {
        let rect = self.rect(x, y, w, h);
        self.out.shapes.push(Shape::Box { rect, radius: (radius * self.scale).round() as i32, color, alpha });
    }

    fn write(&mut self, place: (f32, f32, f32, f32), text: impl Into<String>, size: f32, bold: bool, align: Align, color: u32) {
        let rect = self.rect(place.0, place.1, place.2, place.3);
        self.out.shapes.push(Shape::Text { rect, text: text.into(), size: size * self.scale, bold, struck: false, align, color });
    }

    fn text(&mut self, x: f32, y: f32, w: f32, size: f32, text: impl Into<String>, color: u32) {
        self.write((x, y, w, size * 1.6), text, size, false, Align::Left, color);
    }

    fn title(&mut self, text: &str, width: f32) {
        self.write((18.0, 14.0, width, 22.0), text, 13.0, true, Align::Left, TITLE);
    }

    fn meter(&mut self, x: f32, y: f32, w: f32, percent: u8, color: u32) {
        self.fill(x, y, w, 7.0, 3.5, WHITE, 34);
        if percent > 0 {
            self.fill(x, y, (w * f32::from(percent.min(100)) / 100.0).max(7.0), 7.0, 3.5, color, 255);
        }
    }

    fn polygon(&mut self, points: &[(f32, f32)], color: u32) {
        let at = |&(x, y): &(f32, f32)| {
            ((self.left + x * self.scale).round() as i32, (self.top + y * self.scale).round() as i32)
        };
        let points = points.iter().map(at).collect();
        self.out.shapes.push(Shape::Polygon { points, color });
    }

    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, act: Act) {
        let rect = self.rect(x, y, w, h);
        self.out.hits.push((rect, act));
    }

    fn button(&mut self, place: (f32, f32, f32, f32), text: &str, fill: (u32, u8), color: u32, act: Act) {
        let (x, y, w, h) = place;
        self.fill(x, y, w, h, 10.0, fill.0, fill.1);
        self.write(place, text, 13.0, true, Align::Center, color);
        self.hit(x, y, w, h, act);
    }

    /// Previous, play or pause, next, centred on `x`,`y`.
    fn controls(&mut self, x: f32, y: f32, playing: bool) {
        for (dx, radius, act) in [(-56.0, 20.0, Act::Previous), (0.0, 26.0, Act::PlayPause), (56.0, 20.0, Act::Next)] {
            let cx = x + dx;
            let (back, alpha, ink) = if act == Act::PlayPause { (self.accent, 255, INK) } else { (WHITE, 31, WHITE) };
            self.fill(cx - radius, y - radius, radius * 2.0, radius * 2.0, radius, back, alpha);
            match act {
                Act::Previous => {
                    self.polygon(&[(cx - 8.0, y - 7.0), (cx - 5.0, y - 7.0), (cx - 5.0, y + 7.0), (cx - 8.0, y + 7.0)], ink);
                    self.polygon(&[(cx + 7.0, y - 7.0), (cx + 7.0, y + 7.0), (cx - 4.0, y)], ink);
                }
                Act::Next => {
                    self.polygon(&[(cx + 5.0, y - 7.0), (cx + 8.0, y - 7.0), (cx + 8.0, y + 7.0), (cx + 5.0, y + 7.0)], ink);
                    self.polygon(&[(cx - 7.0, y - 7.0), (cx + 4.0, y), (cx - 7.0, y + 7.0)], ink);
                }
                _ if playing => {
                    for bar in [-7.0, 2.0] {
                        let l = cx + bar;
                        self.polygon(&[(l, y - 9.0), (l + 5.0, y - 9.0), (l + 5.0, y + 9.0), (l, y + 9.0)], ink);
                    }
                }
                _ => self.polygon(&[(cx - 6.0, y - 10.0), (cx + 10.0, y), (cx - 6.0, y + 10.0)], ink),
            }
            self.hit(cx - radius, y - radius, radius * 2.0, radius * 2.0, act);
        }
    }

    fn progress(&mut self, y: f32, width: f32, position: u32, duration: u32) {
        if duration == 0 {
            return;
        }
        self.write((18.0, y, 52.0, 22.0), length(position), 12.0, false, Align::Left, TITLE);
        let percent = (u64::from(position.min(duration)) * 100 / u64::from(duration)) as u8;
        self.meter(74.0, y + 8.0, width - 148.0, percent, self.accent);
        self.write((width - 70.0, y, 52.0, 22.0), length(duration), 12.0, false, Align::Right, TITLE);
    }

    fn art(&mut self, x: f32, y: f32, side: f32, art: Option<&PathBuf>) {
        self.fill(x, y, side, side, 14.0, 0x3b1c52, 255);
        match art {
            Some(path) => {
                let rect = self.rect(x, y, side, side);
                let radius = (14.0 * self.scale).round() as i32;
                self.out.shapes.push(Shape::Picture { rect, path: path.clone(), radius });
            }
            None => self.write((x, y, side, side), "♪", side * 0.45, false, Align::Center, 0xffb257),
        }
    }
}

fn length(seconds: u32) -> String {
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

fn date(data: &Data, lang: Lang) -> String {
    let (vi, en) = [
        ("Chủ Nhật", "Sunday"),
        ("Thứ Hai", "Monday"),
        ("Thứ Ba", "Tuesday"),
        ("Thứ Tư", "Wednesday"),
        ("Thứ Năm", "Thursday"),
        ("Thứ Sáu", "Friday"),
        ("Thứ Bảy", "Saturday"),
    ][usize::from(data.weekday % 7)];
    format!("{}, {:02}/{:02}/{}", lang.pick(vi, en), data.day, data.month, data.year)
}

fn gigabytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 30)
}

fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let accent = pen.accent;
    let (width, height) = widget.size();
    let clock = format!("{:02}:{:02}", data.hour, data.minute);
    match widget {
        Widget::Clock => {
            pen.write((18.0, 8.0, 324.0, 114.0), clock, 84.0, true, Align::Left, WHITE);
            pen.text(20.0, 120.0, 322.0, 17.0, date(data, lang), TITLE);
        }
        Widget::BigClock => {
            pen.write((0.0, 0.0, width, 198.0), clock, 150.0, false, Align::Center, WHITE);
            pen.write((0.0, 198.0, width, 34.0), date(data, lang), 22.0, false, Align::Center, WHITE);
        }
        Widget::System => {
            pen.title(t("MÁY TÍNH", "COMPUTER"), 324.0);
            let share = |v: Option<(u64, u64)>| v.filter(|v| v.1 > 0).map(|(used, all)| (used * 100 / all) as u8);
            let rows = [("CPU", data.cpu), ("RAM", share(data.ram)), (t("Ổ C", "C:"), share(data.disk))];
            for (i, (name, value)) in rows.into_iter().enumerate() {
                let y = 48.0 + 40.0 * i as f32;
                pen.text(18.0, y, 52.0, 14.0, name, WHITE);
                pen.meter(76.0, y + 8.0, 200.0, value.unwrap_or(0), accent);
                let value = value.map_or("–".into(), |v| format!("{v}%"));
                pen.write((282.0, y, 60.0, 22.0), value, 14.0, true, Align::Right, WHITE);
            }
            if let Some((used, all)) = data.ram {
                let text = format!("RAM {:.1} / {:.1} GB", gigabytes(used), gigabytes(all));
                pen.text(18.0, 168.0, 324.0, 13.0, text, TITLE);
            }
            if let Some((used, all)) = data.disk {
                let free = gigabytes(all.saturating_sub(used));
                let text = format!("{} {free:.0} GB", t("Ổ C còn trống", "Free on C:"));
                pen.text(18.0, 190.0, 324.0, 13.0, text, TITLE);
            }
        }
        Widget::Battery => {
            pen.title(t("PIN THIẾT BỊ", "BATTERIES"), 244.0);
            if data.batteries.is_empty() {
                pen.text(18.0, 52.0, 244.0, 13.0, t("Không có thiết bị báo pin", "No device reports a battery"), DIM);
            }
            for (i, (name, percent, charging)) in data.batteries.iter().take(4).enumerate() {
                let y = 44.0 + 29.0 * i as f32;
                let low = percent.is_some_and(|p| p < 20 && !charging);
                pen.text(18.0, y, 100.0, 13.0, name.as_str(), WHITE);
                let color = if low { AMBER } else if *charging { CHARGING } else { accent };
                pen.meter(124.0, y + 7.0, 80.0, percent.unwrap_or(0), color);
                let value = percent.map_or("–".into(), |p| format!("{p}%"));
                pen.write((206.0, y, 58.0, 21.0), value, 13.0, true, Align::Right, if low { AMBER } else { WHITE });
            }
        }
        Widget::Mixer => {
            pen.title(t("ÂM LƯỢNG", "VOLUME"), 160.0);
            if let Some(muted) = data.mic_muted {
                let (text, fill) = if muted { (t("Mic tắt", "Mic off"), (RED, 255)) } else { (t("Mic bật", "Mic on"), (WHITE, 31)) };
                pen.button((196.0, 10.0, 86.0, 26.0), text, fill, WHITE, Act::Mic);
            }
            if data.levels.is_empty() {
                pen.text(18.0, 52.0, 264.0, 13.0, t("Không có thiết bị phát âm thanh", "No playback device"), DIM);
            }
            for (i, level) in data.levels.iter().take(5).enumerate() {
                let y = 46.0 + 33.0 * i as f32;
                let color = if level.muted { DIM } else { WHITE };
                pen.text(18.0, y, 96.0, 13.0, level.name.as_str(), color);
                pen.hit(18.0, y, 96.0, 22.0, Act::Mute(i));
                pen.meter(120.0, y + 7.0, 124.0, level.volume, if level.muted { DIM } else { accent });
                let knob = 120.0 + 124.0 * f32::from(level.volume.min(100)) / 100.0;
                pen.fill(knob - 7.0, y + 3.5, 14.0, 14.0, 7.0, color, 255);
                pen.hit(120.0, y - 2.0, 124.0, 26.0, Act::Volume(i));
                let value = if level.muted { t("tắt", "off").into() } else { format!("{}", level.volume) };
                pen.write((248.0, y, 36.0, 21.0), value, 13.0, false, Align::Right, color);
            }
        }
        Widget::Music | Widget::Album => {
            let nothing = t("Không có gì đang phát", "Nothing is playing");
            let Some(media) = &data.media else {
                pen.write((18.0, 0.0, width - 36.0, height), nothing, 15.0, false, Align::Center, DIM);
                return;
            };
            if widget == Widget::Music {
                pen.art(18.0, 18.0, 112.0, media.art.as_ref());
                pen.write((146.0, 18.0, 296.0, 30.0), media.title.as_str(), 20.0, true, Align::Left, WHITE);
                pen.text(146.0, 50.0, 296.0, 13.0, media.artist.as_str(), TITLE);
                pen.controls(294.0, 106.0, media.playing);
                pen.progress(158.0, width, media.position, media.duration);
            } else {
                pen.art(32.0, 18.0, 336.0, media.art.as_ref());
                pen.write((18.0, 362.0, 364.0, 40.0), media.title.as_str(), 28.0, true, Align::Left, WHITE);
                pen.text(18.0, 404.0, 364.0, 14.0, media.artist.as_str(), TITLE);
                pen.progress(434.0, width, media.position, media.duration);
                pen.controls(200.0, 494.0, media.playing);
            }
        }
        Widget::Todo => {
            pen.title(t("VIỆC HÔM NAY", "TODAY"), 220.0);
            pen.button((252.0, 10.0, 30.0, 26.0), "+", (WHITE, 31), WHITE, Act::OpenTodo);
            if data.todos.is_empty() {
                pen.text(18.0, 52.0, 264.0, 13.0, t("Bấm + để viết việc cần làm", "Press + to write tasks"), DIM);
            }
            for (i, (done, text)) in data.todos.iter().take(6).enumerate() {
                let y = 44.0 + 30.0 * i as f32;
                if *done {
                    pen.fill(18.0, y + 3.0, 18.0, 18.0, 4.0, accent, 255);
                    pen.polygon(&[(21.0, y + 12.0), (23.0, y + 10.0), (26.0, y + 13.0), (31.0, y + 7.0), (33.0, y + 9.0), (26.0, y + 17.0)], INK);
                } else {
                    pen.fill(18.0, y + 3.0, 18.0, 18.0, 4.0, WHITE, 60);
                }
                pen.text(46.0, y + 1.0, 236.0, 14.0, text.as_str(), if *done { DIM } else { WHITE });
                if *done && let Some(Shape::Text { struck, .. }) = pen.out.shapes.last_mut() {
                    *struck = true;
                }
                pen.hit(18.0, y, 264.0, 28.0, Act::Todo(i));
            }
            if data.todos.len() > 6 {
                pen.write((18.0, 220.0, 264.0, 18.0), format!("+{}", data.todos.len() - 6), 12.0, false, Align::Right, DIM);
            }
        }
        Widget::Pomodoro => {
            pen.title(t("TẬP TRUNG", "FOCUS"), 204.0);
            let color = if data.pomodoro_left == 0 { accent } else { WHITE };
            pen.write((0.0, 50.0, width, 72.0), length(data.pomodoro_left), 52.0, true, Align::Center, color);
            let start = if data.pomodoro_running { t("Tạm dừng", "Pause") } else { t("Bắt đầu", "Start") };
            pen.button((55.0, 136.0, 130.0, 38.0), start, (accent, 255), INK, Act::Pomodoro);
            pen.button((70.0, 182.0, 100.0, 26.0), t("Đặt lại", "Reset"), (WHITE, 20), TITLE, Act::PomodoroReset);
        }
        Widget::Notes => {
            pen.title(t("GHI CHÚ", "NOTES"), 244.0);
            pen.hit(0.0, 0.0, width, height, Act::OpenNotes);
            if data.notes.is_empty() {
                pen.text(18.0, 52.0, 244.0, 13.0, t("Bấm để viết ghi chú", "Click to write a note"), DIM);
            }
            for (i, line) in data.notes.iter().take(6).enumerate() {
                pen.text(18.0, 44.0 + 24.0 * i as f32, 244.0, 14.0, line.as_str(), WHITE);
            }
        }
        Widget::Downloads => {
            pen.title(t("ĐANG TẢI", "DOWNLOADING"), 180.0);
            pen.hit(0.0, 0.0, width, height, Act::Downloads);
            let Some((name, percent)) = data.downloads.first() else {
                pen.text(18.0, 56.0, 304.0, 13.0, t("Không có tệp nào đang tải", "Nothing is downloading"), DIM);
                return;
            };
            let speed = format!("{:.1} MB/s", data.speed as f64 / f64::from(1 << 20));
            pen.write((202.0, 14.0, 120.0, 22.0), speed, 13.0, true, Align::Right, TITLE);
            pen.text(18.0, 50.0, 250.0, 14.0, name.as_str(), WHITE);
            pen.write((270.0, 50.0, 52.0, 22.0), format!("{percent}%"), 14.0, true, Align::Right, WHITE);
            pen.meter(18.0, 84.0, 304.0, *percent, accent);
            if data.downloads.len() > 1 {
                let more = format!("+{} {}", data.downloads.len() - 1, t("tệp khác", "more"));
                pen.text(18.0, 104.0, 304.0, 13.0, more, DIM);
            }
        }
        Widget::Launcher => {
            for (i, app) in data.apps.iter().take(super::MAX_APPS).enumerate() {
                let x = 18.0 + 87.5 * i as f32;
                let letter: String = app.name.chars().take(1).flat_map(char::to_uppercase).collect();
                let tile = COLORS[(i + 4) % COLORS.len()];
                pen.fill(x + 21.0, 20.0, 44.0, 44.0, 12.0, tile, 255);
                pen.write((x + 21.0, 20.0, 44.0, 44.0), letter, 18.0, true, Align::Center, 0x0d0f1a);
                pen.write((x, 68.0, 86.0, 22.0), app.name.as_str(), 12.0, false, Align::Center, WHITE);
                pen.hit(x, 14.0, 86.0, 82.0, Act::Launch(i));
            }
        }
    }
}

fn card(out: &mut Picture, item: &Item, index: usize, data: &Data, stage: &Stage, editor: &Editor, lang: Lang) {
    let (x, y) = stage.place(item);
    let scale = stage.scale * item.size;
    let (w, h) = item.widget.size();
    let accent = COLORS[usize::from(item.color).min(COLORS.len() - 1)];
    let mut pen = Pen { out, left: stage.left + x * stage.scale, top: stage.top + y * stage.scale, scale, accent };
    let frame = pen.rect(0.0, 0.0, w, h);
    let radius = (f32::from(item.corner) * scale).round() as i32;
    let unlocked = !editor.layout.locked;
    // A see-through card passes the mouse on; while editing it must still be grabbed.
    let alpha = ((u32::from(item.background) * 255 / 100) as u8).max(u8::from(unlocked));
    if alpha > 0 {
        pen.out.shapes.push(Shape::Box { rect: frame, radius, color: CARD, alpha });
        let edge = (u32::from(item.background) * 56 / 100) as u8;
        pen.out.shapes.push(Shape::Edge { rect: frame, radius, color: WHITE, alpha: edge, width: 1.0 });
    }
    body(&mut pen, item.widget, data, lang);
    if unlocked {
        out.frames.push((frame, index));
        if editor.selected == Some(index) {
            let gap = (3.0 * stage.scale).round() as i32;
            let around = Rect { x: frame.x - gap, y: frame.y - gap, w: frame.w + gap * 2, h: frame.h + gap * 2 };
            out.shapes.push(Shape::Edge { rect: around, radius: radius + gap, color: WHITE, alpha: 255, width: 2.0 * stage.scale });
            let side = (22.0 * stage.scale).round() as i32;
            let handle = Rect { x: frame.x + frame.w - side / 2, y: frame.y + frame.h - side / 2, w: side, h: side };
            out.shapes.push(Shape::Box { rect: handle, radius: side / 2, color: WHITE, alpha: 255 });
            out.shapes.push(Shape::Edge { rect: handle, radius: side / 2, color: 0x4f6bed, alpha: 255, width: 4.0 * stage.scale });
            out.handle = Some(handle);
        }
    }
}

/// The row at the top middle: scenes and the lock, and undo and the control panel while editing.
fn bar(out: &mut Picture, editor: &Editor, stage: &Stage, lang: Lang) {
    let locked = editor.layout.locked;
    let scene = editor.layout.scene;
    let mut chips: Vec<(String, Act, bool)> =
        Scene::ALL.iter().map(|&s| (s.name(lang).to_string(), Act::Scene(s), s == scene)).collect();
    if locked {
        chips.push((lang.pick("Sửa bố cục", "Edit layout").into(), Act::Lock, false));
    } else {
        chips.push((lang.pick("Hoàn tác", "Undo").into(), Act::Undo, false));
        chips.push((lang.pick("Làm lại", "Redo").into(), Act::Redo, false));
        chips.push((lang.pick("Thêm widget…", "Add widget…").into(), Act::Panel, false));
        chips.push((lang.pick("Xong", "Done").into(), Act::Lock, true));
    }
    const CHIP: f32 = 108.0;
    let total = chips.len() as f32 * (CHIP + 6.0) - 6.0;
    let mut pen = Pen { out, left: stage.left, top: stage.top, scale: stage.scale, accent: COLORS[usize::from(scene.accent())] };
    for (i, (text, act, on)) in chips.into_iter().enumerate() {
        let x = (STAGE.0 - total) / 2.0 + i as f32 * (CHIP + 6.0);
        let fill = if on { (pen.accent, 220) } else { (CARD, if locked { 110 } else { 220 }) };
        let color = if on { INK } else { TITLE };
        pen.button((x, 4.0, CHIP, 24.0), &text, fill, color, act);
    }
}

/// Everything on the window for one state.
pub fn picture(editor: &Editor, data: &Data, stage: &Stage, lang: Lang) -> Picture {
    let mut out = Picture::default();
    for (index, item) in editor.layout.items().iter().enumerate() {
        if !item.hidden {
            card(&mut out, item, index, data, stage, editor, lang);
        }
    }
    let line = (2.0 * stage.scale).round().max(2.0) as i32;
    if editor.guides.0 {
        let x = (stage.left + STAGE.0 / 2.0 * stage.scale).round() as i32 - line / 2;
        out.shapes.push(Shape::Box { rect: Rect { x, y: 0, w: line, h: stage.height }, radius: 0, color: GUIDE, alpha: 255 });
    }
    if editor.guides.1 {
        let y = (stage.top + STAGE.1 / 2.0 * stage.scale).round() as i32 - line / 2;
        out.shapes.push(Shape::Box { rect: Rect { x: 0, y, w: stage.width, h: line }, radius: 0, color: GUIDE, alpha: 255 });
    }
    bar(&mut out, editor, stage, lang);
    out
}

impl Data {
    /// The Pomodoro fields for the clock `now`.
    pub fn timer(&mut self, pomodoro: &Pomodoro, now: u64) {
        self.pomodoro_left = pomodoro.left(now);
        self.pomodoro_running = pomodoro.running(now);
    }
}
