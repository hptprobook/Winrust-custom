use super::{view::*, *};
use crate::ui::Rect;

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
}

fn tidy_board(items: &[Item]) -> bool {
    items.iter().enumerate().all(|(i, a)| {
        a.cells().fits() && a.widget.sizes().contains(&(a.cols, a.rows)) && items[i + 1..].iter().all(|b| !a.cells().overlaps(b.cells()))
    })
}

#[test]
fn default_tiles_and_every_size_fit_the_grid() {
    for scene in Scene::ALL {
        let items = scene.default_items();
        assert!((1..=7).contains(&items.len()) && tidy_board(&items), "{scene:?} {items:?}");
    }
    for widget in Widget::ALL.into_iter().chain([Widget::Custom]) {
        assert!(!widget.sizes().is_empty());
        for &(cols, rows) in widget.sizes() {
            assert!(Cells { col: 0, row: 0, cols, rows }.fits(), "{widget:?} {cols}x{rows}");
        }
    }
}

fn editing(items: &[(Widget, u8, u8)]) -> Editor {
    let mut layout = Layout::default();
    *layout.items_mut() = items.iter().map(|&(w, col, row)| Item::new(w, col, row)).collect();
    Editor::new(layout)
}

fn at(editor: &Editor, index: usize) -> (u8, u8) {
    let item = &editor.layout.items()[index];
    (item.col, item.row)
}

fn size_of(editor: &Editor, index: usize) -> (u8, u8) {
    let item = &editor.layout.items()[index];
    (item.cols, item.rows)
}

const COL: f32 = arrange::STEP.0;
const ROW: f32 = arrange::STEP.1;

#[test]
fn dragging_moves_by_whole_cells_and_is_one_undo_step() {
    let mut e = editing(&[(Widget::Clock, 0, 0)]);
    e.begin(0, false, (40.0, 40.0));
    e.drag((40.0 + COL * 0.4, 40.0));
    assert_eq!(at(&e, 0), (0, 0));
    e.drag((40.0 + COL * 4.2, 40.0 + ROW * 2.0));
    assert_eq!(at(&e, 0), (4, 2));
    assert!(e.dragging() && e.end() && !e.dragging());
    e.undo();
    assert_eq!(at(&e, 0), (0, 0));
    assert!(!e.can_undo());
    e.redo();
    assert_eq!(at(&e, 0), (4, 2));
    // a click, and a pointer far outside
    e.begin(0, false, (40.0, 40.0));
    assert!(!e.end());
    e.begin(0, false, (40.0, 40.0));
    e.drag((-9000.0, 9000.0));
    assert_eq!(at(&e, 0), (0, 5));
    e.end();
}

#[test]
fn a_tile_in_the_way_moves_to_where_the_other_came_from() {
    let mut e = editing(&[(Widget::Clock, 0, 0), (Widget::Clock, 3, 0)]);
    e.begin(0, false, (0.0, 0.0));
    e.drag((COL * 3.0, 0.0));
    assert_eq!((at(&e, 0), at(&e, 1)), ((3, 0), (0, 0)));
    // on the way back nothing has moved for good
    e.drag((0.0, 0.0));
    assert_eq!((at(&e, 0), at(&e, 1)), ((0, 0), (3, 0)));
    assert!(!e.end());
}

#[test]
fn resizing_takes_the_nearest_size_of_the_widget() {
    let mut e = editing(&[(Widget::Clock, 0, 0)]);
    e.begin(0, true, (0.0, 0.0));
    e.drag((COL, 0.0));
    assert_eq!(size_of(&e, 0), (4, 3));
    e.drag((-COL, -ROW));
    assert_eq!(size_of(&e, 0), (2, 2));
    e.drag((9000.0, 9000.0));
    assert_eq!(size_of(&e, 0), (4, 3));
    e.end();
    // from the library's size buttons, at the edge of the grid
    let mut edge = editing(&[(Widget::Clock, 9, 5)]);
    assert!(!edge.size(9));
    edge.select(Some(0));
    assert!(edge.size(2));
    assert_eq!((at(&edge, 0), size_of(&edge, 0)), ((8, 5), (4, 3)));
}

#[test]
fn a_full_scene_takes_no_more() {
    let mut e = editing(&[]);
    while e.add(Widget::Clock) {}
    let full = e.layout.items().len();
    assert!(full > 1 && tidy_board(e.layout.items()), "{:?}", e.layout.items());
    assert!(!e.layout.room(Widget::Clock) && !e.add(Widget::Clock));
    assert_eq!(e.layout.items().len(), full);
    assert!(!e.add(Widget::Custom), "a custom tile needs a definition");
}

#[test]
fn add_delete_and_properties_can_be_undone() {
    let mut e = editing(&[(Widget::Clock, 0, 0)]);
    assert!(e.add(Widget::Notes));
    assert_eq!((e.selected, e.layout.items().len()), (Some(1), 2));
    // a slider being dragged is one step
    for value in [60, 80, 40] {
        e.background(value);
    }
    assert_eq!(e.layout.items()[1].background, 40);
    e.undo();
    assert_eq!(e.layout.items()[1].background, 88);
    e.select(Some(1));
    e.color(200);
    assert_eq!(e.layout.items()[1].color, ACCENTS - 1);
    // so is a tile pushed with the arrow keys
    let from = at(&e, 1);
    assert!(e.nudge(0, 1) && e.nudge(0, 1));
    e.undo();
    assert_eq!(at(&e, 1), from);
    e.select(Some(1));
    assert!(e.delete());
    assert_eq!(e.layout.items().len(), 1);
    e.undo();
    assert_eq!(e.layout.items().len(), 2);
    e.scene(Scene::Music);
    assert!(!e.can_undo(), "history is per scene");
    assert!(!e.reset(), "already as it came");
}

#[test]
fn tidying_and_reset_are_one_step_each() {
    let mut e = editing(&[(Widget::Clock, 8, 5), (Widget::Notes, 4, 4)]);
    let before = e.layout.items().to_vec();
    assert!(e.tidy() && tidy_board(e.layout.items()));
    assert!(e.layout.items().iter().any(|i| (i.col, i.row) == (0, 0)));
    e.undo();
    assert_eq!(e.layout.items(), before);
    assert!(e.reset());
    assert_eq!(e.layout.items(), Scene::Gaming.default_items());
    e.undo();
    assert_eq!(e.layout.items(), before);
}

#[test]
fn own_widgets_are_made_named_and_removed_everywhere() {
    let mut e = editing(&[]);
    assert_eq!(e.create(CustomKind::Text, "Empty", ""), None);
    let id = e.create(CustomKind::Text, "Note", "hello").unwrap();
    assert_eq!((e.selected, e.shelf), (Some(0), Shelf::Own));
    e.scene(Scene::Music);
    *e.layout.items_mut() = Vec::new();
    assert!(e.add_custom(id));
    e.select(Some(0));
    e.nudge(1, 0);
    assert!(e.rename(id, "Hi") && !e.rename(99, "x"));
    assert_eq!(e.layout.definition(id).unwrap().name, "Hi");
    e.delete_custom(id);
    assert!(e.layout.custom.is_empty() && e.layout.items().is_empty());
    e.undo();
    assert!(e.layout.items().iter().all(|i| i.widget != Widget::Custom), "undo must not bring a removed widget back");
    assert!(!e.add_custom(id));
    for i in 0..MAX_CUSTOM {
        assert!(e.create(CustomKind::Shortcut, "s", "https://example.test").is_some(), "{i}");
    }
    assert_eq!(e.create(CustomKind::Shortcut, "s", "https://example.test"), None);
}

#[test]
fn a_layout_is_read_back_and_unknown_parts_are_skipped() {
    let mut layout = Layout { scene: Scene::Ambient, ..Layout::default() };
    layout.apps.push(App { name: "Web".into(), path: r"C:\web.lnk".into() });
    layout.custom.push(Custom { id: 1, name: "n".into(), kind: CustomKind::Number, value: "a.txt".into() });
    layout.items_mut().pop();
    let text = serde_json::to_string(&layout).unwrap();
    assert_eq!(Layout::parse(&text), Some(layout));

    let edited = r#"{"version":3,"scene":"space","scenes":{"space":[],"gaming":[
        {"widget":"radar","col":0,"row":0,"cols":3,"rows":3},
        {"widget":"custom","col":0,"row":0,"cols":2,"rows":2,"custom":7},
        {"widget":"clock","col":99,"row":99,"cols":11,"rows":11,"background":200,"color":200},
        {"widget":"clock","col":9,"row":5,"cols":3,"rows":3}]}}"#;
    let read = Layout::parse(edited).unwrap();
    assert_eq!(read.scene, Scene::Gaming);
    let [first, second] = read.items() else { panic!("{read:?}") };
    assert_eq!((first.col, first.row, first.cols, first.rows), (9, 5, 3, 3));
    assert_eq!((first.background, first.color), (100, ACCENTS - 1));
    // it lay over the first one
    assert!(tidy_board(read.items()), "{second:?}");
    assert_eq!(read.scenes[&Scene::Music], Scene::Music.default_items());
    assert_eq!(Layout::parse("{"), None);
    assert_eq!(Layout::parse(""), None);
}

fn folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("winapril-canvas-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_layout_from_before_the_grid_is_backed_up_and_keeps_the_settings() {
    let folder = folder("old");
    let old = r#"{"version":2,"scene":"music","auto":false,"photos":"p","apps":[{"name":"a","path":"b"}],"scenes":{"music":[{"widget":"clock","x":40,"y":48}]}}"#;
    std::fs::write(folder.join(FILE), old).unwrap();
    let read = Layout::load(&folder);
    assert_eq!((read.version, read.scene, read.auto, read.photos.as_str(), read.apps.len()), (3, Scene::Music, false, "p", 1));
    assert_eq!(read.items(), Scene::Music.default_items());
    let kept = folder.join("canvas.v2.json");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), old);
    // the backup is the first one, whatever comes later
    std::fs::write(folder.join(FILE), r#"{"version":2,"scenes":{}}"#).unwrap();
    Layout::load(&folder);
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), old);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_layout_is_saved_and_a_damaged_file_is_kept() {
    let folder = folder("saved");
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
fn the_preview_picks_tiles_and_the_display_uses_their_buttons() {
    let stage = Stage::new(1280, 720);
    let data = Data { media: Some(Media { title: "Song".into(), duration: 100, ..Media::default() }), ..Data::default() };
    let mut e = editing(&[(Widget::Music, 0, 0), (Widget::BigClock, 2, 3)]);
    e.layout.items_mut()[1].background = 0;
    e.select(Some(1));
    let shown = picture(&e, &data, &stage, Lang::Vi, false);
    assert!(shown.frames.is_empty() && shown.handle.is_none());
    let play = shown.hits.iter().find(|h| h.1 == Act::PlayPause).unwrap().0;
    assert_eq!(shown.act(play.x + play.w / 2, play.y + play.h / 2).unwrap().1, Act::PlayPause);
    assert_eq!(shown.act(1, 719), None);
    // the see-through clock draws no tile
    let bg = Theme::default().palette().bg;
    let tiles = shown.shapes.iter().filter(|s| matches!(s, Shape::Box { color, alpha: 224, .. } if *color == bg));
    assert_eq!(tiles.count(), 1);

    let open = picture(&e, &data, &stage, Lang::En, true);
    assert!(open.hits.is_empty());
    assert_eq!(open.frames.len(), 2);
    let handle = open.handle.unwrap();
    assert_eq!(open.grab(handle.x + 1, handle.y + 1, e.selected), Some((1, true)));
    let clock = open.frames[1].0;
    assert_eq!(open.grab(clock.x + 5, clock.y + 5, e.selected), Some((1, false)));
    assert_eq!(open.grab(1, 719, e.selected), None);
    // the cells appear while a tile is moved
    e.begin(1, false, (0.0, 0.0));
    assert!(picture(&e, &data, &stage, Lang::En, true).shapes.len() >= open.shapes.len() + 96);
}

fn full_data() -> Data {
    Data {
        cpu: Some(20),
        ram: Some((8 << 30, 16 << 30)),
        batteries: vec![("Mouse".into(), Some(10), false); 4],
        levels: vec![Level { name: "Speakers".into(), volume: 100, muted: false }; 8],
        mic_muted: Some(true),
        media: Some(Media { title: "t".repeat(200), playing: true, art: Some("a.png".into()), duration: 9, ..Media::default() }),
        todos: (0..20).map(|i| (i % 2 == 0, "task".repeat(30))).collect(),
        notes: vec!["note ".repeat(100); 30],
        downloads: vec![("a.iso".into(), 50); 9],
        apps: App::launcher(&[], Lang::En),
        gpu: Some(100),
        cpu_history: vec![100; 70],
        ram_history: vec![90; 2],
        network: Some((1 << 20, 5)),
        network_history: vec![(1 << 20, 5); 70],
        disks: vec![("C:".into(), 99, 100); 6],
        processes: vec![("game".repeat(20), 512); 9],
        screen: (1920, 1080, 144),
        wave: vec![100; 60],
        fps: Fps { state: FpsState::Running(Default::default()), game: "game".repeat(20), history: vec![60; 60] },
        clips: Some(vec!["copied".repeat(30); 9]),
        photos: true,
        photo: Some("a.jpg".into()),
        recycle: Some((5, 2)),
        year: 2027,
        month: 1,
        day: 1,
        numbers: vec![(1, "1234567890".repeat(3))],
        ..Data::default()
    }
}

/// The rectangle a shape takes, when it is given as one or as points.
fn extent(shape: &Shape) -> Rect {
    match shape {
        Shape::Box { rect, .. }
        | Shape::Edge { rect, .. }
        | Shape::Text { rect, .. }
        | Shape::Arc { rect, .. }
        | Shape::Picture { rect, .. } => *rect,
        Shape::Polygon { points, .. } | Shape::Line { points, .. } => {
            let (x, y): (Vec<i32>, Vec<i32>) = points.iter().copied().unzip();
            let (left, top) = (*x.iter().min().unwrap(), *y.iter().min().unwrap());
            Rect { x: left, y: top, w: x.iter().max().unwrap() - left, h: y.iter().max().unwrap() - top }
        }
    }
}

#[test]
fn every_widget_stays_inside_its_tile_at_every_size() {
    let stage = Stage::new(1280, 720);
    let full = full_data();
    let [denied, signed] = [FpsState::Denied, FpsState::SignOut].map(|state| Data { fps: Fps { state, ..Fps::default() }, ..Data::default() });
    let mut layout = Layout::default();
    let kinds = [CustomKind::Shortcut, CustomKind::Text, CustomKind::Image, CustomKind::Number];
    layout.custom = (1..=4).zip(kinds).map(|(id, kind)| Custom { id, name: "name".into(), kind, value: "value ".repeat(60) }).collect();
    let own = layout.custom.iter().map(|c| (Widget::Custom, if c.kind == CustomKind::Number { 1 } else { c.id }));
    let tiles: Vec<(Widget, u32)> = Widget::ALL.into_iter().map(|w| (w, 0)).chain(own).collect();
    let mut wrong = Vec::new();
    for (widget, custom) in tiles {
        for &(cols, rows) in widget.sizes() {
            let item = Item { cols, rows, custom, ..Item::new(widget, 0, 0) };
            *layout.items_mut() = vec![item];
            let (x, y, w, h) = item.cells().place();
            let (left, top, right, bottom) = (x as i32 - 1, y as i32 - 1, (x + w) as i32 + 1, (y + h) as i32 + 1);
            let e = Editor::new(layout.clone());
            for (state, data) in [("full", &full), ("none", &Data::default()), ("denied", &denied), ("signed", &signed)] {
                for lang in [Lang::Vi, Lang::En] {
                    let drawn = picture(&e, data, &stage, lang, false);
                    let all = drawn.shapes.iter().map(extent).chain(drawn.hits.iter().map(|h| h.0));
                    for r in all {
                        if r.x < left || r.y < top || r.x + r.w > right || r.y + r.h > bottom {
                            wrong.push(format!("{widget:?} {custom} {cols}x{rows} {state} {r:?} in {w}x{h}"));
                        }
                    }
                }
            }
        }
    }
    wrong.dedup();
    assert!(wrong.is_empty(), "{} outside\n{}", wrong.len(), wrong[..wrong.len().min(40)].join("\n"));
}

#[test]
fn dates_cities_progress_and_countdown() {
    use clock::*;
    assert_eq!((days(1970, 1, 1), weekday(0)), (0, 4));
    // Friday
    let new_year = days(2027, 1, 1);
    assert_eq!((weekday(new_year), year_of(new_year), year_of(new_year - 1)), (5, 2027, 2026));
    assert_eq!((month_length(2028, 2), month_length(2027, 2), month_length(2027, 12)), (29, 28, 31));
    let utc = |m: u32, d: u32, h: i64| days(2027, m, d) * 86_400 + h * 3600;
    // London: summer time from 28 March 01:00 to 31 October 01:00 UTC in 2027
    assert_eq!((city_offset(2, utc(3, 28, 0)), city_offset(2, utc(3, 28, 1))), (0, 3600));
    assert_eq!((city_offset(2, utc(10, 31, 0)), city_offset(2, utc(10, 31, 1))), (3600, 0));
    // New York: from 14 March 07:00 to 7 November 06:00 UTC
    assert_eq!((city_offset(3, utc(3, 14, 6)), city_offset(3, utc(3, 14, 7))), (-18_000, -14_400));
    assert_eq!((city_offset(3, utc(11, 7, 5)), city_offset(3, utc(11, 7, 6))), (-14_400, -18_000));
    assert_eq!((city_offset(0, 0), city_offset(1, 0)), (25_200, 32_400));
    assert_eq!(progress(2027, 1, 1, 12, 0), [50, 64, 1, 0]);
    assert_eq!(progress(2027, 12, 31, 23, 59), [99, 71, 99, 99]);
    let today = days(2027, 1, 10);
    let file = "# 2027-02-01 comment\n2027-01-01 gone\nnot a date\n2027-02-30 no such day\n2027-02-06 Tết Nguyên Đán\n";
    assert_eq!(countdown(file, today, Lang::Vi), (27, "Tết Nguyên Đán".into()));
    assert_eq!(countdown("", today, Lang::Vi), (356, "Tết Dương lịch".into()));
    let mut watch = Stopwatch::default();
    watch.toggle(10);
    assert_eq!((watch.seconds(15), watch.running()), (5, true));
    watch.toggle(15);
    watch.toggle(100);
    assert_eq!(watch.seconds(103), 8);
    watch.reset();
    assert_eq!((watch.seconds(200), watch.running()), (0, false));
}

#[test]
fn frames_a_second_are_averaged_over_the_whole_run() {
    use fps::Meter;
    let mut meter = Meter::default();
    // three seconds of warming up are not counted
    for _ in 0..6 {
        meter.add(15, 500);
    }
    assert_eq!((meter.stats().current, meter.stats().average, meter.history().len()), (30, 0, 0));
    for frames in [60, 60, 144, 36] {
        meter.add(frames, 1000);
    }
    let s = meter.stats();
    assert_eq!((s.current, s.average, s.highest, s.lowest), (36, 75, 144, 36));
    // a loading screen and a sleeping computer change nothing else
    meter.add(0, 1000);
    meter.add(900, 60_000);
    let after = meter.stats();
    assert_eq!((after.current, after.average, after.highest, after.lowest), (0, 75, 144, 36));
    for _ in 0..80 {
        meter.add(50, 1000);
    }
    assert_eq!(meter.history().len(), 60);
    meter.reset();
    assert_eq!(meter.stats(), fps::Stats::default());
}

#[test]
fn the_scene_follows_the_program_in_front_and_comes_back() {
    use detect::{Auto, Front, classify, game};
    let front = |exe, fullscreen| Front { exe, fullscreen, ..Front::default() };
    assert_eq!(classify(&front("unknown-game", true)), Some(Scene::Gaming));
    assert_eq!(classify(&front("dota2", false)), Some(Scene::Gaming));
    assert_eq!(classify(&front("code", true)), Some(Scene::Developer));
    assert_eq!(classify(&front("spotify", false)), Some(Scene::Music));
    for other in ["chrome", "vlc", "explorer", "winword"] {
        assert!(!game(&front(other, false)), "{other}");
    }
    assert!(!game(&front("chrome", true)) && !game(&front("", true)));
    assert_eq!(classify(&front("chrome", true)), None);
    assert_eq!(classify(&Front { idle: 600, ..front("chrome", false) }), Some(Scene::Ambient));
    assert_eq!(classify(&Front { idle: 600, playing: true, ..front("chrome", false) }), Some(Scene::Music));
    // a game played with a controller is not "away"
    assert_eq!(classify(&Front { idle: 600, ..front("unknown-game", true) }), Some(Scene::Gaming));

    let mut auto = Auto::default();
    let mine = Scene::Music;
    assert_eq!(auto.step(Some(Scene::Gaming), mine, 0), None);
    assert_eq!(auto.step(Some(Scene::Gaming), mine, 2000), None);
    assert_eq!(auto.step(Some(Scene::Gaming), mine, 3000), Some(Scene::Gaming));
    assert_eq!(auto.step(Some(Scene::Gaming), Scene::Gaming, 9000), None);
    // back to the user's scene once the game is gone
    assert_eq!(auto.step(None, Scene::Gaming, 10_000), None);
    assert_eq!(auto.step(None, Scene::Gaming, 13_000), Some(mine));
    // a scene picked by hand stays while the same program is in front
    auto.step(Some(Scene::Developer), mine, 20_000);
    assert_eq!(auto.step(Some(Scene::Developer), mine, 23_000), Some(Scene::Developer));
    auto.manual(Scene::Ambient);
    assert_eq!(auto.step(Some(Scene::Developer), Scene::Ambient, 40_000), None);
    auto.step(None, Scene::Ambient, 41_000);
    assert_eq!(auto.step(None, Scene::Ambient, 45_000), None);
}
