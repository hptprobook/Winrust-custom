//! Changes to a layout: moving and resizing tiles on the grid, their properties, undo and redo.

use super::{ACCENTS, Cells, Custom, CustomKind, Item, Layout, MAX_CUSTOM, Scene, Shelf, Theme, Widget, arrange};
use std::collections::BTreeMap;

const HISTORY: usize = 50;

struct Gesture {
    index: usize,
    resize: bool,
    /// Where the pointer went down, in design units.
    from: (f32, f32),
    /// The tiles as they were, so every move is worked out from there.
    before: Vec<Item>,
}

/// A run of changes of one kind to one tile is one step to undo.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Background,
    Nudge,
}

#[derive(Default)]
pub struct Editor {
    pub layout: Layout,
    pub selected: Option<usize>,
    /// The part of the library shown.
    pub shelf: Shelf,
    gesture: Option<Gesture>,
    undo: BTreeMap<Scene, Vec<Vec<Item>>>,
    redo: BTreeMap<Scene, Vec<Vec<Item>>>,
    last: Option<(Step, usize)>,
}

/// The tiles with `index` on `target`. Tiles in the way go where it came from, else to a free spot.
/// `None` when one of them fits nowhere.
fn settle(items: &[Item], index: usize, target: Cells) -> Option<Vec<Item>> {
    let origin = items.get(index)?.cells();
    if !target.fits() {
        return None;
    }
    let mut out = items.to_vec();
    out[index].put(target);
    let (stay, move_): (Vec<usize>, Vec<usize>) =
        (0..items.len()).filter(|&i| i != index).partition(|&i| !items[i].cells().overlaps(target));
    let mut taken: Vec<Cells> = stay.iter().map(|&i| items[i].cells()).collect();
    taken.push(target);
    for i in move_ {
        let cells = items[i].cells();
        let shift = |v: u8, from: u8, to: u8| u8::try_from(i16::from(v) - i16::from(from) + i16::from(to)).ok();
        let swapped = shift(cells.col, target.col, origin.col)
            .zip(shift(cells.row, target.row, origin.row))
            .map(|(col, row)| Cells { col, row, ..cells })
            .filter(|c| c.free_in(&taken));
        let cells = swapped.or_else(|| arrange::free(cells.cols, cells.rows, &taken))?;
        out[i].put(cells);
        taken.push(cells);
    }
    Some(out)
}

/// `cells` given another size, moved back inside the grid when needed.
fn sized(cells: Cells, (cols, rows): (u8, u8)) -> Cells {
    Cells { col: cells.col.min(arrange::COLS - cols), row: cells.row.min(arrange::ROWS - rows), cols, rows }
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

    pub fn scene(&mut self, scene: Scene) {
        (self.layout.scene, self.selected, self.gesture, self.last) = (scene, None, None, None);
    }

    pub fn theme(&mut self, theme: Theme) {
        self.layout.theme = theme;
    }

    pub fn select(&mut self, selected: Option<usize>) {
        self.selected = selected.filter(|&i| i < self.layout.items().len());
        self.last = None;
    }

    /// The tiles as they are now become a step to undo.
    fn remember(&mut self, before: Vec<Item>) {
        let history = self.undo.entry(self.layout.scene).or_default();
        history.push(before);
        if history.len() > HISTORY {
            history.remove(0);
        }
        self.redo.remove(&self.layout.scene);
    }

    /// Replaces the tiles, if that changes anything.
    fn commit(&mut self, step: Option<Step>, items: Vec<Item>) -> bool {
        let before = self.layout.items().to_vec();
        if before == items {
            return false;
        }
        let run = step.zip(self.selected);
        if run.is_none() || run != self.last {
            self.remember(before);
        }
        *self.layout.items_mut() = items;
        self.last = run;
        true
    }

    fn change_selected(&mut self, step: Option<Step>, change: impl FnOnce(&mut Item)) -> bool {
        let Some(index) = self.selected else { return false };
        let mut items = self.layout.items().to_vec();
        let Some(item) = items.get_mut(index) else { return false };
        change(item);
        self.commit(step, items)
    }

    /// The pointer went down on tile `index`, on its corner handle when `resize`.
    pub fn begin(&mut self, index: usize, resize: bool, at: (f32, f32)) {
        self.select(Some(index));
        if self.selected.is_some() {
            let before = self.layout.items().to_vec();
            self.gesture = Some(Gesture { index, resize, from: at, before });
        }
    }

    pub fn drag(&mut self, to: (f32, f32)) {
        let Some(gesture) = &self.gesture else { return };
        let Some(item) = gesture.before.get(gesture.index) else { return };
        let (dx, dy) = (to.0 - gesture.from.0, to.1 - gesture.from.1);
        let cells = item.cells();
        let target = if gesture.resize {
            // the size closest to where the corner now is
            let (_, _, width, height) = cells.place();
            let off = |&size: &(u8, u8)| {
                let (_, _, w, h) = sized(cells, size).place();
                (w - width - dx).abs() + (h - height - dy).abs()
            };
            let size = item.widget.sizes().iter().copied().min_by(|a, b| off(a).total_cmp(&off(b)));
            sized(cells, size.unwrap_or((cells.cols, cells.rows)))
        } else {
            let moved = |v: u8, by: f32, step: f32, most: u8| (f32::from(v) + (by / step).round()).clamp(0.0, f32::from(most)) as u8;
            Cells {
                col: moved(cells.col, dx, arrange::STEP.0, arrange::COLS - cells.cols),
                row: moved(cells.row, dy, arrange::STEP.1, arrange::ROWS - cells.rows),
                ..cells
            }
        };
        // where nothing can make room, the tiles stay as they last were
        if let Some(items) = settle(&gesture.before, gesture.index, target) {
            *self.layout.items_mut() = items;
        }
    }

    /// Ends the gesture. True when it changed the layout.
    pub fn end(&mut self) -> bool {
        let Some(gesture) = self.gesture.take() else { return false };
        let changed = self.layout.items() != gesture.before.as_slice();
        if changed {
            self.remember(gesture.before);
        }
        self.last = None;
        changed
    }

    pub fn nudge(&mut self, dx: i8, dy: i8) -> bool {
        let Some(index) = self.selected else { return false };
        let Some(cells) = self.item().map(Item::cells) else { return false };
        let moved = |v: u8, by: i8, most: u8| (i16::from(v) + i16::from(by)).clamp(0, i16::from(most)) as u8;
        let target = Cells {
            col: moved(cells.col, dx, arrange::COLS - cells.cols),
            row: moved(cells.row, dy, arrange::ROWS - cells.rows),
            ..cells
        };
        settle(self.layout.items(), index, target).is_some_and(|items| self.commit(Some(Step::Nudge), items))
    }

    /// The selected tile takes the size at `choice` of its widget's sizes.
    pub fn size(&mut self, choice: usize) -> bool {
        let Some(index) = self.selected else { return false };
        let Some(item) = self.item() else { return false };
        let Some(&size) = item.widget.sizes().get(choice) else { return false };
        let target = sized(item.cells(), size);
        settle(self.layout.items(), index, target).is_some_and(|items| self.commit(None, items))
    }

    /// Adds a tile in the first free spot, in the largest size offered there that still fits.
    fn place(&mut self, mut item: Item) -> bool {
        let taken: Vec<Cells> = self.layout.items().iter().map(Item::cells).collect();
        let spot = item.widget.sizes().iter().find_map(|&(cols, rows)| arrange::free(cols, rows, &taken));
        let Some(cells) = spot else { return false };
        item.put(cells);
        let mut items = self.layout.items().to_vec();
        items.push(item);
        self.commit(None, items);
        self.selected = Some(self.layout.items().len() - 1);
        true
    }

    /// False when the scene has no room left.
    pub fn add(&mut self, widget: Widget) -> bool {
        widget != Widget::Custom && self.place(Item::new(widget, 0, 0))
    }

    pub fn add_custom(&mut self, id: u32) -> bool {
        self.layout.definition(id).is_some()
            && self.place(Item { custom: id, ..Item::new(Widget::Custom, 0, 0) })
    }

    /// A new widget of the user's, also put on the scene when there is room. `None` when there are too many.
    pub fn create(&mut self, kind: CustomKind, name: &str, value: &str) -> Option<u32> {
        if self.layout.custom.len() >= MAX_CUSTOM || value.is_empty() {
            return None;
        }
        let id = self.layout.custom.iter().map(|c| c.id).max().unwrap_or(0).checked_add(1)?;
        self.layout.custom.push(Custom { id, name: name.into(), kind, value: value.into() });
        self.shelf = Shelf::Own;
        self.add_custom(id);
        Some(id)
    }

    pub fn rename(&mut self, id: u32, name: &str) -> bool {
        let Some(custom) = self.layout.custom.iter_mut().find(|c| c.id == id) else { return false };
        custom.name = name.into();
        true
    }

    /// Removes the definition and its tiles in every scene. This is not a step to undo.
    pub fn delete_custom(&mut self, id: u32) {
        self.layout.custom.retain(|c| c.id != id);
        let gone = |item: &Item| item.widget == Widget::Custom && item.custom == id;
        for items in self.layout.scenes.values_mut() {
            items.retain(|i| !gone(i));
        }
        for history in self.undo.values_mut().chain(self.redo.values_mut()) {
            history.iter_mut().for_each(|items| items.retain(|i| !gone(i)));
        }
        self.selected = None;
    }

    /// Packs the tiles from the top, larger ones first.
    pub fn tidy(&mut self) -> bool {
        let mut items = self.layout.items().to_vec();
        let sizes: Vec<(u8, u8)> = items.iter().map(|i| (i.cols, i.rows)).collect();
        let Some(places) = arrange::pack(&sizes) else { return false };
        items.iter_mut().zip(places).for_each(|(item, cells)| item.put(cells));
        self.selected = None;
        self.commit(None, items)
    }

    pub fn delete(&mut self) -> bool {
        let Some(index) = self.selected.filter(|&i| i < self.layout.items().len()) else { return false };
        let mut items = self.layout.items().to_vec();
        items.remove(index);
        self.commit(None, items);
        self.selected = None;
        true
    }

    pub fn background(&mut self, percent: u8) -> bool {
        self.change_selected(Some(Step::Background), |i| i.background = percent.min(100))
    }

    pub fn color(&mut self, color: u8) -> bool {
        self.change_selected(None, |i| i.color = color.min(ACCENTS - 1))
    }

    /// The scene goes back to how it came.
    pub fn reset(&mut self) -> bool {
        self.selected = None;
        let items = self.layout.scene.default_items();
        self.commit(None, items)
    }

    pub fn undo(&mut self) -> bool {
        self.step(false)
    }

    pub fn redo(&mut self) -> bool {
        self.step(true)
    }

    fn step(&mut self, forward: bool) -> bool {
        let scene = self.layout.scene;
        let (from, to) = match forward {
            true => (&mut self.redo, &mut self.undo),
            false => (&mut self.undo, &mut self.redo),
        };
        let Some(items) = from.entry(scene).or_default().pop() else { return false };
        to.entry(scene).or_default().push(std::mem::replace(self.layout.items_mut(), items));
        (self.selected, self.gesture, self.last) = (None, None, None);
        true
    }
}
