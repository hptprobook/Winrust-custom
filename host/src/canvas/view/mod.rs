//! What Canvas draws, as plain shapes in window pixels, and where it can be clicked. The window only
//! paints the shapes and routes the clicks, so it repaints only when a picture differs from the last one.

mod chrome;
mod computer;
mod data;
mod media;
mod pen;
mod time;
mod tools;
mod work;

pub use data::{Data, Fps, FpsState, Level, Media};
pub use media::BARS;

use super::{Editor, Group, Item, Scene, Stage, Theme, Widget};
use crate::{text::Lang, ui::Rect};
use pen::Pen;
use std::path::PathBuf;

const GUIDE: u32 = 0x5ee7ff;
/// The grid behind the widgets while editing, and inside a card.
const GRID: f32 = 32.0;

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
    Text { rect: Rect, text: String, size: f32, bold: bool, struck: bool, mono: bool, align: Align, color: u32 },
    Polygon { points: Vec<(i32, i32)>, color: u32, alpha: u8 },
    Line { points: Vec<(i32, i32)>, color: u32, width: f32 },
    /// Part of the circle inside `rect`, in degrees clockwise from three o'clock.
    Arc { rect: Rect, start: f32, sweep: f32, color: u32, width: f32 },
    /// A file, cut to the shape of `rect` from its middle.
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
    OpenCountdown,
    Pomodoro,
    PomodoroReset,
    Stopwatch,
    StopwatchReset,
    Launch(usize),
    Downloads,
    /// A row of the clipboard widget.
    Clip(usize),
    PickPhotos,
    NextPhoto,
    WallpaperPause,
    Screenshot,
    OpenRecycle,
    EmptyRecycle,
    FpsReset,
    /// Copies the command that gives the permission to measure.
    FpsCopy,
    // The row at the top, the toolbar and the gallery.
    Scene(Scene),
    Theme(Theme),
    Auto,
    Lock,
    Undo,
    Redo,
    Tidy,
    Gallery,
    GalleryClose,
    GalleryAdd(Widget),
    /// A size of the toolbar in percent.
    Preset(u8),
    Color(u8),
    /// A slider.
    Opacity,
    Delete,
    /// Takes the click so nothing under it does.
    Ignore,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picture {
    pub shapes: Vec<Shape>,
    /// Later entries are on top.
    pub hits: Vec<(Rect, Act)>,
    /// From here on the hits belong to the row of buttons, the toolbar and the gallery.
    pub chrome: usize,
    /// Unlocked: every widget with its index, later entries on top.
    pub frames: Vec<(Rect, usize)>,
    /// Unlocked: the resize handle of the selected widget.
    pub handle: Option<Rect>,
}

impl Picture {
    pub fn act(&self, x: i32, y: i32) -> Option<(Rect, Act)> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).copied()
    }

    /// A button that works while the layout is being edited: it lies over the widgets.
    pub fn button(&self, x: i32, y: i32) -> Option<(Rect, Act)> {
        self.hits.get(self.chrome..)?.iter().rev().find(|(r, _)| r.contains(x, y)).copied()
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

fn body(pen: &mut Pen, widget: Widget, data: &Data, lang: Lang) {
    match widget.group() {
        Group::Time => time::body(pen, widget, data, lang),
        Group::Computer => computer::body(pen, widget, data, lang),
        Group::Work => work::body(pen, widget, data, lang),
        Group::Media => media::body(pen, widget, data, lang),
        Group::Tools => tools::body(pen, widget, data, lang),
    }
}

/// Thin lines every `step` pixels inside `rect`.
fn grid(out: &mut Picture, rect: Rect, step: f32, color: u32, alpha: u8) {
    let step = step.max(8.0);
    let mut line = |rect: Rect| out.shapes.push(Shape::Box { rect, radius: 0, color, alpha });
    for i in 1.. {
        let x = rect.x + (step * i as f32).round() as i32;
        if x >= rect.x + rect.w - 2 {
            break;
        }
        line(Rect { x, y: rect.y + 1, w: 1, h: rect.h - 2 });
    }
    for i in 1.. {
        let y = rect.y + (step * i as f32).round() as i32;
        if y >= rect.y + rect.h - 2 {
            break;
        }
        line(Rect { x: rect.x + 1, y, w: rect.w - 2, h: 1 });
    }
}

fn card(out: &mut Picture, item: &Item, index: usize, data: &Data, stage: &Stage, editor: &Editor, lang: Lang) {
    let (x, y) = stage.place(item);
    let scale = stage.scale * item.size;
    let (w, h) = item.widget.size();
    let palette = editor.layout.theme.palette();
    let accent = palette.accents[usize::from(item.color).min(palette.accents.len() - 1)];
    let mut pen = Pen { out, left: stage.left + x * stage.scale, top: stage.top + y * stage.scale, scale, accent, palette };
    let frame = pen.rect(0.0, 0.0, w, h);
    let radius = (f32::from(item.corner) * scale).round() as i32;
    let unlocked = !editor.layout.locked;
    let opacity = (u32::from(item.background) * 255 / 100) as u8;
    // A see-through card passes the mouse on; while editing it must still be grabbed.
    let alpha = opacity.max(u8::from(unlocked));
    if alpha > 0 {
        pen.out.shapes.push(Shape::Box { rect: frame, radius, color: palette.card, alpha });
        grid(pen.out, frame, GRID * scale, palette.line, (u32::from(opacity) * 35 / 100) as u8);
        pen.out.shapes.push(Shape::Edge { rect: frame, radius, color: palette.line, alpha: opacity, width: 1.0 });
        // corner brackets suit square cards only
        if item.corner <= 12 && opacity > 0 {
            for (x, y, w, h) in [(0.0, 0.0, 14.0, 2.0), (0.0, 0.0, 2.0, 14.0), (w - 14.0, h - 2.0, 14.0, 2.0), (w - 2.0, h - 14.0, 2.0, 14.0)] {
                pen.fill(x, y, w, h, 0.0, accent, 255);
            }
        }
    }
    body(&mut pen, item.widget, data, lang);
    if unlocked {
        out.frames.push((frame, index));
        if editor.selected == Some(index) {
            let gap = (3.0 * stage.scale).round() as i32;
            let around = Rect { x: frame.x - gap, y: frame.y - gap, w: frame.w + gap * 2, h: frame.h + gap * 2 };
            out.shapes.push(Shape::Edge { rect: around, radius: radius + gap, color: palette.text, alpha: 255, width: 2.0 * stage.scale });
            let side = (22.0 * stage.scale).round() as i32;
            let handle = Rect { x: frame.x + frame.w - side / 2, y: frame.y + frame.h - side / 2, w: side, h: side };
            out.shapes.push(Shape::Box { rect: handle, radius: side / 2, color: palette.text, alpha: 255 });
            out.shapes.push(Shape::Edge { rect: handle, radius: side / 2, color: accent, alpha: 255, width: 4.0 * stage.scale });
            out.handle = Some(handle);
        }
    }
}

/// Everything on the window for one state.
pub fn picture(editor: &Editor, data: &Data, stage: &Stage, lang: Lang) -> Picture {
    let mut out = Picture::default();
    let palette = editor.layout.theme.palette();
    if !editor.layout.locked {
        let all = Rect { x: 0, y: 0, w: stage.width, h: stage.height };
        grid(&mut out, all, GRID * stage.scale, palette.line, 90);
    }
    for (index, item) in editor.layout.items().iter().enumerate() {
        if !item.hidden {
            card(&mut out, item, index, data, stage, editor, lang);
        }
    }
    let line = (2.0 * stage.scale).round().max(2.0) as i32;
    if editor.guides.0 {
        let x = (stage.left + super::STAGE.0 / 2.0 * stage.scale).round() as i32 - line / 2;
        out.shapes.push(Shape::Box { rect: Rect { x, y: 0, w: line, h: stage.height }, radius: 0, color: GUIDE, alpha: 255 });
    }
    if editor.guides.1 {
        let y = (stage.top + super::STAGE.1 / 2.0 * stage.scale).round() as i32 - line / 2;
        out.shapes.push(Shape::Box { rect: Rect { x: 0, y, w: stage.width, h: line }, radius: 0, color: GUIDE, alpha: 255 });
    }
    out.chrome = out.hits.len();
    chrome::toolbar(&mut out, editor, stage, lang);
    chrome::bar(&mut out, editor, stage, lang);
    chrome::gallery(&mut out, editor, stage, lang);
    out
}
