//! What Canvas draws, as plain shapes in window pixels, and where it can be clicked. The window only
//! paints the shapes and routes the clicks, so it repaints only when a picture differs from the last one.

mod computer;
mod data;
mod media;
mod pen;
mod time;
mod tools;
mod work;

pub use data::{Data, Fps, FpsState, Level, Media};
pub use media::BARS;

use super::{Custom, Editor, Group, Item, Stage, Widget, arrange};
use crate::{text::Lang, ui::Rect};
use pen::Pen;
use std::path::PathBuf;

/// Corner of a tile in design units.
const RADIUS: f32 = 20.0;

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
    /// Asks Windows for the right to measure frame rates.
    FpsAllow,
    /// A shortcut the user made, by its id.
    Custom(u32),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Picture {
    pub shapes: Vec<Shape>,
    /// What can be clicked on the display. Later entries are on top.
    pub hits: Vec<(Rect, Act)>,
    /// While editing: every tile with its index.
    pub frames: Vec<(Rect, usize)>,
    /// While editing: the resize handle of the selected tile.
    pub handle: Option<Rect>,
}

impl Picture {
    pub fn act(&self, x: i32, y: i32) -> Option<(Rect, Act)> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).copied()
    }

    /// While editing: the tile under the pointer, and whether it is on the resize handle.
    pub fn grab(&self, x: i32, y: i32, selected: Option<usize>) -> Option<(usize, bool)> {
        if let (Some(handle), Some(index)) = (self.handle, selected)
            && handle.contains(x, y)
        {
            return Some((index, true));
        }
        self.frames.iter().rev().find(|(r, _)| r.contains(x, y)).map(|&(_, i)| (i, false))
    }
}

fn body(pen: &mut Pen, item: &Item, data: &Data, custom: Option<&Custom>, lang: Lang) {
    match item.widget.group() {
        _ if item.widget == Widget::Custom => {
            if let Some(custom) = custom {
                tools::custom(pen, custom, data, lang);
            }
        }
        Group::Time => time::body(pen, item.widget, data, lang),
        Group::Computer => computer::body(pen, item.widget, data, lang),
        Group::Work => work::body(pen, item.widget, data, lang),
        Group::Media => media::body(pen, item.widget, data, lang),
        Group::Tools => tools::body(pen, item.widget, data, lang),
    }
}

fn tile(out: &mut Picture, editor: &Editor, item: &Item, data: &Data, stage: &Stage, lang: Lang) -> (Rect, i32) {
    let (x, y, w, h) = item.cells().place();
    let palette = editor.layout.theme.palette();
    let accent = palette.accents[usize::from(item.color).min(palette.accents.len() - 1)];
    let (left, top) = (stage.left + x * stage.scale, stage.top + y * stage.scale);
    let mut pen = Pen { out, left, top, scale: stage.scale, w, h, accent, palette };
    let frame = pen.rect(0.0, 0.0, w, h);
    let radius = (RADIUS * stage.scale).round() as i32;
    let alpha = (u32::from(item.background) * 255 / 100) as u8;
    if alpha > 0 {
        pen.out.shapes.push(Shape::Box { rect: frame, radius, color: palette.bg, alpha });
    }
    body(&mut pen, item, data, editor.layout.definition(item.custom), lang);
    (frame, radius)
}

/// The tiles of the current scene. `editing` is the preview in the control panel: tiles are picked and
/// moved there, and their own buttons do nothing.
pub fn picture(editor: &Editor, data: &Data, stage: &Stage, lang: Lang, editing: bool) -> Picture {
    let mut out = Picture::default();
    let palette = editor.layout.theme.palette();
    let place = |x: f32, y: f32, w: f32, h: f32| Rect {
        x: (stage.left + x * stage.scale).round() as i32,
        y: (stage.top + y * stage.scale).round() as i32,
        w: (w * stage.scale).round() as i32,
        h: (h * stage.scale).round() as i32,
    };
    // the cells show where a tile can go
    if editing && editor.dragging() {
        for row in 0..arrange::ROWS {
            for col in 0..arrange::COLS {
                let (x, y, w, h) = arrange::Cells { col, row, cols: 1, rows: 1 }.place();
                let radius = (8.0 * stage.scale).round() as i32;
                out.shapes.push(Shape::Edge { rect: place(x, y, w, h), radius, color: palette.muted, alpha: 70, width: 1.0 });
            }
        }
    }
    let mut chosen = None;
    for (index, item) in editor.layout.items().iter().enumerate() {
        let (frame, radius) = tile(&mut out, editor, item, data, stage, lang);
        if editing {
            // a see-through tile still shows where it is
            if item.background == 0 {
                out.shapes.push(Shape::Edge { rect: frame, radius, color: palette.muted, alpha: 90, width: 1.0 });
            }
            out.frames.push((frame, index));
            if editor.selected == Some(index) {
                chosen = Some((frame, radius));
            }
        }
    }
    if editing {
        out.hits.clear();
    }
    if let Some((frame, radius)) = chosen {
        let width = (3.0 * stage.scale).max(2.0);
        out.shapes.push(Shape::Edge { rect: frame, radius, color: palette.text, alpha: 255, width });
        let side = ((26.0 * stage.scale).round() as i32).max(12);
        let handle = Rect { x: frame.x + frame.w - side * 3 / 4, y: frame.y + frame.h - side * 3 / 4, w: side, h: side };
        out.shapes.push(Shape::Box { rect: handle, radius: side / 2, color: palette.text, alpha: 255 });
        out.handle = Some(handle);
    }
    out
}
