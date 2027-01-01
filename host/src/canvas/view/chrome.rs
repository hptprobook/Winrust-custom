//! What lies over the widgets: the row at the top, the toolbar of the selected widget and the gallery.

use super::{Act, Align, Editor, Group, Pen, Picture, Scene, Shape, Stage, Theme, Widget};
use crate::{canvas::STAGE, text::Lang, ui::Rect};

const TOOLBAR: (f32, f32) = (412.0, 38.0);

fn pen<'a>(out: &'a mut Picture, editor: &Editor, stage: &Stage) -> Pen<'a> {
    let palette = editor.layout.theme.palette();
    Pen { out, left: stage.left, top: stage.top, scale: stage.scale, accent: palette.accents[0], palette }
}

/// A chip of the row at the top.
fn chip(pen: &mut Pen, x: f32, width: f32, text: &str, on: bool, solid: bool, act: Act) {
    let colors = pen.palette;
    let fill = if on { (pen.accent, 230) } else { (colors.card, if solid { 235 } else { 150 }) };
    pen.button((x, 4.0, width, 24.0), text, fill, if on { colors.bg } else { colors.text }, act);
}

/// Scenes, themes, and the lock; while editing also undo, the gallery and tidying.
pub fn bar(out: &mut Picture, editor: &Editor, stage: &Stage, lang: Lang) {
    const SCENE: f32 = 92.0;
    const GAP: f32 = 6.0;
    const DOT: f32 = 24.0;
    const SPACE: f32 = 12.0;
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    let locked = editor.layout.locked;
    let buttons: Vec<(&str, f32, Act, bool)> = if locked {
        vec![
            (t("Tự đổi cảnh", "Auto scene"), 104.0, Act::Auto, editor.layout.auto),
            (t("Sửa bố cục", "Edit layout"), 104.0, Act::Lock, false),
        ]
    } else {
        vec![
            (t("Hoàn tác", "Undo"), 84.0, Act::Undo, false),
            (t("Làm lại", "Redo"), 84.0, Act::Redo, false),
            (t("+ Thêm", "+ Add"), 84.0, Act::Gallery, false),
            (t("Tự xếp", "Tidy"), 84.0, Act::Tidy, false),
            (t("Xong", "Done"), 84.0, Act::Lock, true),
        ]
    };
    let scenes = Scene::ALL.len() as f32 * (SCENE + GAP) - GAP;
    let dots = Theme::ALL.len() as f32 * DOT;
    let rest: f32 = buttons.iter().map(|b| b.1 + GAP).sum::<f32>() - GAP;
    let mut x = (STAGE.0 - (scenes + SPACE + dots + SPACE + rest)) / 2.0;
    let mut pen = pen(out, editor, stage);
    let colors = pen.palette;
    for scene in Scene::ALL {
        chip(&mut pen, x, SCENE, scene.name(lang), scene == editor.layout.scene, !locked, Act::Scene(scene));
        x += SCENE + GAP;
    }
    x += SPACE - GAP;
    pen.fill(x, 4.0, dots, 24.0, 12.0, colors.card, if locked { 150 } else { 235 });
    for theme in Theme::ALL {
        let main = theme.palette().accents[0];
        if theme == editor.layout.theme {
            pen.edge((x + 3.0, 7.0, 18.0, 18.0), 9.0, colors.text, 2.0);
        }
        pen.fill(x + 6.0, 10.0, 12.0, 12.0, 6.0, main, 255);
        pen.hit(x, 4.0, DOT, 24.0, Act::Theme(theme));
        x += DOT;
    }
    x += SPACE;
    for (text, width, act, on) in buttons {
        chip(&mut pen, x, width, text, on, !locked, act);
        x += width + GAP;
    }
}

/// Above the selected widget, below it when there is no room, inside it as a last resort.
fn toolbar_place(frame: (f32, f32, f32, f32)) -> (f32, f32) {
    let (x, y, _, h) = frame;
    let top = if y - TOOLBAR.1 - 6.0 >= 32.0 {
        y - TOOLBAR.1 - 6.0
    } else if y + h + 14.0 + TOOLBAR.1 <= STAGE.1 {
        y + h + 14.0
    } else {
        y + 8.0
    };
    (x.min(STAGE.0 - TOOLBAR.0 - 4.0).max(4.0), top)
}

/// Size, colour, opacity and delete of the selected widget.
pub fn toolbar(out: &mut Picture, editor: &Editor, stage: &Stage, lang: Lang) {
    if editor.dragging() || editor.gallery.is_some() {
        return;
    }
    let Some(item) = editor.item().filter(|i| !i.hidden) else { return };
    let (x, y) = stage.place(item);
    let (w, h) = item.widget.size();
    let (left, top) = toolbar_place((x, y, w * item.size, h * item.size));
    let mut pen = pen(out, editor, stage);
    let colors = pen.palette;
    pen.fill(left, top, TOOLBAR.0, TOOLBAR.1, 8.0, colors.bg, 250);
    pen.edge((left, top, TOOLBAR.0, TOOLBAR.1), 8.0, colors.line, 1.0);
    pen.hit(left, top, TOOLBAR.0, TOOLBAR.1, Act::Ignore);
    let mut x = left + 8.0;
    for (name, percent) in [("S", 80u8), ("M", 100), ("L", 130)] {
        let on = (item.size * 100.0 - f32::from(percent)).abs() < 0.5;
        pen.choice((x, top + 6.0, 28.0, 26.0), name, on, Act::Preset(percent));
        x += 32.0;
    }
    x += 6.0;
    for (i, color) in colors.accents.into_iter().enumerate() {
        if usize::from(item.color) == i {
            pen.edge((x + 1.0, top + 9.0, 20.0, 20.0), 10.0, colors.text, 2.0);
        }
        pen.fill(x + 4.0, top + 12.0, 14.0, 14.0, 7.0, color, 255);
        pen.hit(x, top + 6.0, 22.0, 26.0, Act::Color(i as u8));
        x += 22.0;
    }
    x += 10.0;
    let share = f32::from(item.background.min(100)) / 100.0;
    pen.fill(x, top + 16.0, 96.0, 6.0, 3.0, colors.line, 255);
    pen.fill(x, top + 16.0, 96.0 * share, 6.0, 3.0, pen.accent, 255);
    pen.fill(x + 96.0 * share - 4.0, top + 11.0, 8.0, 16.0, 3.0, colors.text, 255);
    pen.hit(x, top + 4.0, 96.0, 30.0, Act::Opacity);
    x += 106.0;
    let delete = lang.pick("Xoá", "Delete");
    pen.button((x, top + 6.0, 48.0, 26.0), delete, (colors.accents[5], 255), colors.bg, Act::Delete);
}

/// Every widget by group, with a search box; a click adds one.
pub fn gallery(out: &mut Picture, editor: &Editor, stage: &Stage, lang: Lang) {
    let Some(query) = &editor.gallery else { return };
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en);
    // nothing under the gallery can be grabbed
    out.frames.clear();
    out.handle = None;
    let all = Rect { x: 0, y: 0, w: stage.width, h: stage.height };
    out.shapes.push(Shape::Box { rect: all, radius: 0, color: 0, alpha: 150 });
    out.hits.push((all, Act::GalleryClose));
    let mut pen = pen(out, editor, stage);
    let colors = pen.palette;
    pen.fill(90.0, 110.0, 1100.0, 500.0, 10.0, colors.card, 252);
    pen.edge((90.0, 110.0, 1100.0, 500.0), 10.0, colors.line, 1.0);
    pen.hit(90.0, 110.0, 1100.0, 500.0, Act::Ignore);
    pen.write((114.0, 126.0, 280.0, 30.0), t("Thư viện tiện ích", "Widgets"), 18.0, true, Align::Left, colors.text);
    pen.fill(430.0, 124.0, 420.0, 34.0, 6.0, colors.bg, 255);
    pen.edge((430.0, 124.0, 420.0, 34.0), 6.0, pen.accent, 1.0);
    let (text, color) = match query.is_empty() {
        true => (t("Gõ để tìm…", "Type to search…").to_string(), colors.muted),
        false => (format!("{query}▏"), colors.text),
    };
    pen.write((442.0, 129.0, 396.0, 24.0), text, 14.0, false, Align::Left, color);
    pen.choice((1134.0, 124.0, 34.0, 32.0), "×", false, Act::GalleryClose);
    let mut found = false;
    for (column, group) in Group::ALL.into_iter().enumerate() {
        let x = 114.0 + 212.0 * column as f32;
        pen.mono((x, 176.0, 200.0, 20.0), group.name(lang).to_uppercase(), 11.5, true, Align::Left, colors.muted);
        let widgets = Widget::ALL.into_iter().filter(|w| w.group() == group && w.matches(query));
        for (row, widget) in widgets.enumerate() {
            found = true;
            let y = 204.0 + 40.0 * row as f32;
            let shown = editor.layout.items().iter().any(|i| i.widget == widget);
            pen.fill(x, y, 200.0, 34.0, 6.0, colors.bg, 210);
            pen.write((x + 8.0, y + 6.0, 140.0, 22.0), widget.name(lang), 12.5, false, Align::Left, colors.text);
            if widget.new_here() {
                pen.mono((x + 140.0, y + 8.0, 40.0, 18.0), t("MỚI", "NEW"), 9.0, true, Align::Right, colors.accents[3]);
            }
            if shown {
                pen.write((x + 176.0, y + 6.0, 22.0, 22.0), "✓", 13.0, true, Align::Center, pen.accent);
            }
            pen.hit(x, y, 200.0, 34.0, Act::GalleryAdd(widget));
        }
    }
    if !found {
        pen.write((114.0, 340.0, 1052.0, 30.0), t("Không tìm thấy tiện ích nào", "No widget found"), 14.0, false, Align::Center, colors.muted);
    }
    let hint = t("Bấm để thêm vào chỗ trống · Esc để đóng", "Click to add it in a free spot · Esc closes");
    pen.write((114.0, 572.0, 1052.0, 22.0), hint, 12.0, false, Align::Center, colors.muted);
}
