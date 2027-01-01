//! Changes to a layout: pointer gestures, the properties in the control panel, undo and redo.

use super::{Item, Layout, Scene, Stage, Widget};
use std::collections::BTreeMap;

const GRID: f32 = 16.0;
/// How close to the middle of the design a widget is pulled onto it.
const NEAR: f32 = 14.0;
const HISTORY: usize = 50;

#[derive(Clone, Copy)]
struct Gesture {
    index: usize,
    resize: bool,
    from: (f32, f32),
    start: Item,
}

/// A run of changes of one kind to one widget is one step to undo.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Size,
    Background,
    Corner,
    Nudge,
}

#[derive(Default)]
pub struct Editor {
    pub layout: Layout,
    pub selected: Option<usize>,
    /// Shown while a widget is on the vertical or horizontal middle.
    pub guides: (bool, bool),
    gesture: Option<(Gesture, Vec<Item>)>,
    undo: BTreeMap<Scene, Vec<Vec<Item>>>,
    redo: BTreeMap<Scene, Vec<Vec<Item>>>,
    last: Option<(Step, usize)>,
}

impl Editor {
    pub fn new(layout: Layout) -> Editor {
        Editor { layout, ..Editor::default() }
    }

    pub fn item(&self) -> Option<&Item> {
        self.selected.and_then(|i| self.layout.items().get(i))
    }

    pub fn dragging(&self) -> bool {
        self.gesture.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.undo.get(&self.layout.scene).is_some_and(|h| !h.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.redo.get(&self.layout.scene).is_some_and(|h| !h.is_empty())
    }

    fn deselect(&mut self) {
        (self.selected, self.gesture, self.last, self.guides) = (None, None, None, (false, false));
    }

    pub fn scene(&mut self, scene: Scene) {
        self.deselect();
        self.layout.scene = scene;
    }

    pub fn lock(&mut self, locked: bool) {
        self.deselect();
        self.layout.locked = locked;
    }

    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| !self.layout.locked && i < self.layout.items().len());
        self.last = None;
    }

    fn remember(&mut self, before: Vec<Item>) {
        let history = self.undo.entry(self.layout.scene).or_default();
        history.push(before);
        if history.len() > HISTORY {
            history.remove(0);
        }
        self.redo.remove(&self.layout.scene);
    }

    /// Applies `change` to the items unless the layout is locked. Nothing is remembered if nothing changed.
    fn change(&mut self, step: Option<Step>, change: impl FnOnce(&mut Vec<Item>)) {
        if self.layout.locked {
            return;
        }
        let before = self.layout.items().to_vec();
        change(self.layout.items_mut());
        if self.layout.items() == before {
            return;
        }
        let tag = step.zip(self.selected);
        if tag.is_none() || tag != self.last {
            self.remember(before);
        }
        self.last = tag;
    }

    fn change_selected(&mut self, step: Option<Step>, change: impl FnOnce(&mut Item)) {
        let selected = self.selected;
        self.change(step, |items| {
            if let Some(item) = selected.and_then(|i| items.get_mut(i)) {
                change(item);
            }
        });
    }

    /// The pointer went down on a widget, at `at` in design units.
    pub fn begin(&mut self, index: usize, resize: bool, at: (f32, f32), stage: &Stage) {
        self.select(Some(index));
        if let Some(&item) = self.item() {
            let mut start = item;
            (start.x, start.y) = stage.place(&item);
            self.gesture = Some((Gesture { index, resize, from: at, start }, self.layout.items().to_vec()));
        }
    }

    pub fn drag(&mut self, to: (f32, f32), stage: &Stage) {
        let Some((gesture, _)) = &self.gesture else { return };
        let Gesture { index, resize, from, start } = *gesture;
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let (w, h) = start.widget.size();
        let Some(item) = self.layout.items_mut().get_mut(index) else { return };
        if resize {
            item.size = ((start.size + (dx / w + dy / h) / 2.0) * 100.0).round().clamp(50.0, 180.0) / 100.0;
            return;
        }
        if dx.abs() < 2.0 && dy.abs() < 2.0 && (item.x, item.y) == (start.x, start.y) {
            return;
        }
        let (w, h) = (w * start.size, h * start.size);
        let mut x = ((start.x + dx) / GRID).round() * GRID;
        let mut y = ((start.y + dy) / GRID).round() * GRID;
        let guides = ((x + w / 2.0 - super::STAGE.0 / 2.0).abs() < NEAR, (y + h / 2.0 - super::STAGE.1 / 2.0).abs() < NEAR);
        if guides.0 {
            x = (super::STAGE.0 - w) / 2.0;
        }
        if guides.1 {
            y = (super::STAGE.1 - h) / 2.0;
        }
        (item.x, item.y) = stage.clamp(x, y, w, h);
        self.guides = guides;
    }

    /// True if the gesture changed the layout.
    pub fn end(&mut self) -> bool {
        self.guides = (false, false);
        let Some((gesture, before)) = self.gesture.take() else { return false };
        // A click alone must not move a widget that is only drawn clamped.
        let changed = self.layout.items().get(gesture.index) != before.get(gesture.index);
        if changed {
            self.remember(before);
        }
        changed
    }

    pub fn nudge(&mut self, dx: f32, dy: f32, stage: &Stage) {
        self.change_selected(Some(Step::Nudge), |item| {
            let (w, h) = item.widget.size();
            let (x, y) = stage.place(item);
            (item.x, item.y) = stage.clamp(x + dx, y + dy, w * item.size, h * item.size);
        });
    }

    pub fn add(&mut self, widget: Widget) {
        if self.layout.locked || self.layout.items().len() >= 40 {
            return;
        }
        let (w, h) = widget.size();
        let centred = |full: f32, size: f32| ((full - size) / 2.0 / GRID).round() * GRID;
        let mut item = Item::new(self.layout.scene, widget, centred(super::STAGE.0, w), centred(super::STAGE.1, h));
        item.background = 70;
        self.change(None, |items| items.push(item));
        self.selected = Some(self.layout.items().len() - 1);
    }

    pub fn delete(&mut self) {
        let Some(index) = self.selected else { return };
        self.change(None, |items| {
            if index < items.len() {
                items.remove(index);
            }
        });
        if !self.layout.locked {
            self.deselect();
        }
    }

    /// Size in percent, 50 to 180.
    pub fn size(&mut self, percent: u8) {
        self.change_selected(Some(Step::Size), |i| i.size = f32::from(percent.clamp(50, 180)) / 100.0);
    }

    pub fn background(&mut self, percent: u8) {
        self.change_selected(Some(Step::Background), |i| i.background = percent.min(100));
    }

    pub fn corner(&mut self, radius: u8) {
        self.change_selected(Some(Step::Corner), |i| i.corner = radius.min(48));
    }

    pub fn color(&mut self, color: u8) {
        self.change_selected(None, |i| i.color = color.min(super::COLORS.len() as u8 - 1));
    }

    pub fn show_hide(&mut self, index: usize) {
        self.change(None, |items| {
            if let Some(item) = items.get_mut(index) {
                item.hidden = !item.hidden;
            }
        });
    }

    /// Moves the selected widget above (`front`) or below every other one.
    pub fn order(&mut self, front: bool) {
        let Some(index) = self.selected else { return };
        self.change(None, |items| {
            if index < items.len() {
                let item = items.remove(index);
                items.insert(if front { items.len() } else { 0 }, item);
            }
        });
        if !self.layout.locked {
            self.selected = Some(if front { self.layout.items().len().saturating_sub(1) } else { 0 });
        }
    }

    pub fn reset(&mut self) {
        let scene = self.layout.scene;
        self.change(None, |items| *items = scene.default_items());
        self.deselect();
    }

    pub fn undo(&mut self) {
        self.step(false);
    }

    pub fn redo(&mut self) {
        self.step(true);
    }

    fn step(&mut self, forward: bool) {
        if self.layout.locked {
            return;
        }
        let scene = self.layout.scene;
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(items) = from.get_mut(&scene).and_then(Vec::pop) else { return };
        to.entry(scene).or_default().push(std::mem::replace(self.layout.items_mut(), items));
        self.deselect();
    }
}
