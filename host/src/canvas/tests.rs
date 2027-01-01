use super::{view::*, *};

fn monitor(key: &str, x: i32, y: i32) -> Monitor {
    Monitor { key: key.into(), x, y, width: 1920, height: 1080, ..Monitor::default() }
}

#[test]
fn only_a_display_that_is_not_primary_is_chosen() {
    let three = [monitor("main", 0, 0), monitor("left", -1920, 0), monitor("right", 1920, 0)];
    assert_eq!(choose(&three, "").unwrap().key, "left");
    assert_eq!(choose(&three, "right").unwrap().key, "right");
    // The saved display was unplugged, or became the primary one.
    assert_eq!(choose(&three, "gone").unwrap().key, "left");
    assert_eq!(choose(&three, "main").unwrap().key, "left");
    // One display, or two showing the same picture.
    assert!(choose(&[monitor("main", 0, 0)], "main").is_none());
    assert!(choose(&[monitor("main", 0, 0), monitor("mirror", 0, 0)], "mirror").is_none());
    assert!(choose(&[], "").is_none());
}

const SECOND: Area = Area { left: 1920, top: 0, right: 3840, bottom: 1080 };

fn window(left: i32, top: i32, right: i32, bottom: i32) -> Window<'static> {
    Window { visible: true, area: Area { left, top, right, bottom }, class: "App", ..Window::default() }
}

#[test]
fn a_full_screen_or_maximized_window_hides_canvas() {
    assert!(covers(&window(1920, 0, 3840, 1080), SECOND));
    let maximized = Window { maximized: true, ..window(1912, -8, 3848, 1048) };
    assert!(covers(&maximized, SECOND));
    // A tool window that is maximized is still in the way.
    assert!(covers(&Window { tool: true, ..maximized }, SECOND));
}

#[test]
fn a_small_window_or_another_display_does_not_hide_canvas() {
    assert!(!covers(&window(2000, 100, 2600, 700), SECOND));
    assert!(!covers(&window(0, 0, 1920, 1080), SECOND));
    // Maximized on the primary display, its border reaching over the edge.
    assert!(!covers(&Window { maximized: true, ..window(-8, -8, 1928, 1048) }, SECOND));
    // Almost full but not maximized.
    assert!(!covers(&window(1920, 0, 3840, 1040), SECOND));
}

#[test]
fn the_desktop_overlays_and_unseen_windows_do_not_hide_canvas() {
    let full = window(1920, 0, 3840, 1080);
    for w in [
        Window { visible: false, ..full },
        Window { minimized: true, ..full },
        Window { cloaked: true, ..full },
        Window { click_through: true, ..full },
        Window { tool: true, ..full },
        Window { ours: true, ..full },
        Window { class: "Progman", ..full },
        Window { class: "WorkerW", ..full },
    ] {
        assert!(!covers(&w, SECOND), "{w:?}");
    }
}

#[test]
fn the_stage_is_fitted_and_centred() {
    let same = Stage::new(1280, 720);
    assert_eq!((same.scale, same.left, same.top), (1.0, 0.0, 0.0));
    let tall = Stage::new(1920, 1160);
    assert_eq!((tall.scale, tall.left, tall.top), (1.5, 0.0, 40.0));
    assert_eq!(tall.design(0, 40), (0.0, 0.0));
    // A saved widget outside a narrow display is drawn inside it, and its saved place stays.
    let portrait = Stage::new(720, 1280);
    let item = Item::new(Scene::Gaming, Widget::Clock, 3000.0, -2000.0);
    let (x, y) = portrait.place(&item);
    assert!(x + 360.0 <= portrait.bounds().2 && y >= portrait.bounds().1);
}

#[test]
fn every_default_widget_is_inside_the_design() {
    for scene in Scene::ALL {
        let items = scene.default_items();
        assert!(!items.is_empty());
        for item in items {
            let (w, h) = item.widget.size();
            assert!(item.x >= 0.0 && item.y >= 32.0 && item.x + w <= STAGE.0 && item.y + h <= STAGE.1, "{scene:?} {item:?}");
        }
    }
}

fn editing(items: &[(Widget, f32, f32)]) -> Editor {
    let mut layout = Layout { locked: false, ..Layout::default() };
    *layout.items_mut() = items.iter().map(|&(w, x, y)| Item::new(Scene::Gaming, w, x, y)).collect();
    Editor::new(layout)
}

fn at(editor: &Editor, index: usize) -> (f32, f32) {
    let item = &editor.layout.items()[index];
    (item.x, item.y)
}

#[test]
fn dragging_snaps_to_the_grid_and_the_middle_and_is_one_undo_step() {
    let stage = Stage::new(1280, 720);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.begin(0, false, (40.0, 40.0), &stage);
    e.drag((47.0, 61.0), &stage);
    assert_eq!(at(&e, 0), (32.0, 48.0));
    // 360 wide: centred at x = 460.
    e.drag((40.0 + 425.0, 40.0), &stage);
    assert_eq!(at(&e, 0), (460.0, 32.0));
    assert_eq!(e.guides, (true, false));
    assert!(e.end());
    assert_eq!(e.guides, (false, false));
    e.undo();
    assert_eq!(at(&e, 0), (32.0, 32.0));
    assert!(!e.can_undo());
    e.redo();
    assert_eq!(at(&e, 0), (460.0, 32.0));
}

#[test]
fn a_widget_stays_on_the_display_and_a_click_changes_nothing() {
    let stage = Stage::new(1280, 720);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.begin(0, false, (40.0, 40.0), &stage);
    assert!(!e.end());
    assert!(!e.can_undo());
    e.begin(0, false, (40.0, 40.0), &stage);
    e.drag((-900.0, 5000.0), &stage);
    assert_eq!(at(&e, 0), (0.0, 550.0));
    e.end();
}

#[test]
fn resizing_keeps_the_limits() {
    let stage = Stage::new(1280, 720);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.begin(0, true, (392.0, 202.0), &stage);
    e.drag((2000.0, 2000.0), &stage);
    assert_eq!(e.layout.items()[0].size, 1.8);
    e.drag((-2000.0, -2000.0), &stage);
    assert_eq!(e.layout.items()[0].size, 0.5);
    e.drag((392.0 + 360.0 * 0.5, 202.0), &stage);
    assert_eq!(e.layout.items()[0].size, 1.25);
}

#[test]
fn a_locked_layout_does_not_change() {
    let stage = Stage::new(1280, 720);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.lock(true);
    let before = e.layout.clone();
    e.select(Some(0));
    assert_eq!(e.selected, None);
    e.begin(0, false, (40.0, 40.0), &stage);
    e.drag((400.0, 400.0), &stage);
    e.end();
    e.add(Widget::Notes);
    e.reset();
    e.show_hide(0);
    assert_eq!(e.layout, before);
}

#[test]
fn add_remove_order_and_properties_can_be_undone() {
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.add(Widget::Notes);
    assert_eq!((e.selected, e.layout.items().len()), (Some(1), 2));
    e.order(false);
    assert_eq!((e.selected, e.layout.items()[0].widget), (Some(0), Widget::Notes));
    // A slider being dragged is one step.
    for value in [60, 80, 120] {
        e.size(value);
    }
    assert_eq!(e.layout.items()[0].size, 1.2);
    e.undo();
    assert_eq!(e.layout.items()[0].size, 1.0);
    e.select(Some(0));
    e.delete();
    assert_eq!(e.layout.items().len(), 1);
    e.undo();
    assert_eq!(e.layout.items().len(), 2);
    e.scene(Scene::Music);
    assert!(!e.can_undo(), "history is per scene");
}

#[test]
fn a_layout_is_read_back_and_unknown_parts_are_skipped() {
    let mut layout = Layout { scene: Scene::Ambient, locked: false, ..Layout::default() };
    layout.apps.push(App { name: "Web".into(), path: r"C:\web.lnk".into() });
    layout.items_mut().pop();
    let text = serde_json::to_string(&layout).unwrap();
    assert_eq!(Layout::parse(&text), Some(layout));

    let newer = r#"{"scene":"space","scenes":{"gaming":[{"widget":"fps","x":1,"y":2},{"widget":"clock","x":1,"y":2,"size":99,"color":200}],"space":[]}}"#;
    let read = Layout::parse(newer).unwrap();
    assert_eq!((read.scene, read.locked), (Scene::Gaming, true));
    assert_eq!(read.items().len(), 1);
    assert_eq!((read.items()[0].size, read.items()[0].color), (1.8, 5));
    assert_eq!(read.scenes[&Scene::Music], Scene::Music.default_items());
    assert_eq!(Layout::parse("{"), None);
    assert_eq!(Layout::parse(""), None);
}

#[test]
fn a_layout_is_saved_and_a_damaged_file_is_kept() {
    let folder = std::env::temp_dir().join(format!("winapril-canvas-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(Layout::load(&folder), Layout::default());
    let layout = Layout { scene: Scene::Developer, ..Layout::default() };
    layout.save(&folder).unwrap();
    assert_eq!(Layout::load(&folder), layout);
    std::fs::write(folder.join(FILE), "not json").unwrap();
    assert_eq!(Layout::load(&folder), Layout::default());
    assert_eq!(std::fs::read_to_string(folder.join("canvas.damaged.json")).unwrap(), "not json");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn todo_lines_are_ticked_without_touching_the_rest() {
    let text = "\u{feff}[x] Build\r\n\r\n[ ] Review\r\nPlain task\n[ ]\n";
    assert_eq!(todos(text), [(true, "Build".into()), (false, "Review".into()), (false, "Plain task".into())]);
    assert_eq!(toggle_todo(text, 1), "\u{feff}[x] Build\r\n\r\n[x] Review\r\nPlain task\n[ ]\n");
    assert_eq!(toggle_todo(text, 2), "\u{feff}[x] Build\r\n\r\n[ ] Review\r\n[x] Plain task\n[ ]\n");
    assert_eq!(todos(&toggle_todo(text, 0))[0], (false, "Build".into()));
    assert_eq!(toggle_todo(text, 9), text);
}

#[test]
fn the_pomodoro_runs_pauses_and_ends() {
    let mut p = Pomodoro::default();
    p.toggle(100);
    assert_eq!((p.left(160), p.running(160)), (1440, true));
    p.toggle(160);
    assert_eq!((p.left(900), p.running(900)), (1440, false));
    p.toggle(900);
    assert_eq!((p.left(9000), p.running(9000)), (0, false));
    p.toggle(9000);
    assert_eq!(p.left(9000), Pomodoro::LENGTH);
    p.reset();
    assert!(!p.running(9001));
}

#[test]
fn the_launcher_keeps_the_users_apps_first() {
    let lang = Lang::Vi;
    assert_eq!(App::launcher(&[], lang).len(), 4);
    let mine: Vec<App> = (0..5).map(|i| App { name: format!("a{i}"), path: "x".into() }).collect();
    let all = App::launcher(&mine, lang);
    assert_eq!((all.len(), all[0].name.as_str(), all[5].path.as_str()), (MAX_APPS, "a0", "winapril:explorer"));
}

#[test]
fn controls_are_clickable_and_editing_adds_grab_areas() {
    let stage = Stage::new(1920, 1080);
    let data = Data { media: Some(Media { title: "Song".into(), duration: 100, ..Media::default() }), ..Data::default() };
    let mut e = editing(&[(Widget::Music, 32.0, 100.0), (Widget::BigClock, 600.0, 300.0)]);
    e.layout.items_mut()[1].background = 0;
    e.lock(true);
    let locked = picture(&e, &data, &stage, Lang::Vi);
    assert!(locked.frames.is_empty() && locked.handle.is_none());
    let play = locked.hits.iter().find(|h| h.1 == Act::PlayPause).unwrap().0;
    assert_eq!(locked.act(play.x + play.w / 2, play.y + play.h / 2).unwrap().1, Act::PlayPause);
    // The see-through clock draws no card, so a click beside its digits reaches the desktop.
    assert_eq!(locked.shapes.iter().filter(|s| matches!(s, Shape::Box { color: 0x0e101c, alpha: 140, .. })).count(), 1);

    e.lock(false);
    e.select(Some(1));
    let open = picture(&e, &data, &stage, Lang::En);
    assert_eq!(open.frames.len(), 2);
    let handle = open.handle.unwrap();
    assert_eq!(open.grab(handle.x + 1, handle.y + 1, e.selected), Some((1, true)));
    let clock = open.frames[1].0;
    assert_eq!(open.grab(clock.x + 5, clock.y + 5, e.selected), Some((1, false)));
    assert_eq!(open.grab(1, 1079, e.selected), None);
}

#[test]
fn every_widget_draws_with_and_without_data() {
    let full = Data {
        cpu: Some(20),
        ram: Some((8 << 30, 16 << 30)),
        disk: Some((1 << 30, 2 << 30)),
        batteries: vec![("Mouse".into(), Some(10), false)],
        levels: vec![Level { name: "Speakers".into(), volume: 100, muted: false }],
        mic_muted: Some(true),
        media: Some(Media { title: "t".into(), playing: true, art: Some("a.png".into()), ..Media::default() }),
        todos: (0..8).map(|i| (i % 2 == 0, "task".into())).collect(),
        notes: vec!["note".into()],
        downloads: vec![("a.iso".into(), 50), ("b".into(), 1)],
        apps: App::launcher(&[], Lang::En),
        ..Data::default()
    };
    let stage = Stage::new(1280, 720);
    for widget in Widget::ALL {
        let mut e = editing(&[(widget, 100.0, 100.0)]);
        e.lock(true);
        let (w, h) = widget.size();
        for data in [&full, &Data::default()] {
            let drawn = picture(&e, data, &stage, Lang::Vi);
            for (r, _) in drawn.hits.iter().filter(|(_, a)| !matches!(a, Act::Scene(_) | Act::Lock)) {
                assert!(r.x >= 100 && r.y >= 100 && r.x + r.w <= 100 + w as i32 && r.y + r.h <= 100 + h as i32, "{widget:?} {r:?}");
            }
        }
    }
}
