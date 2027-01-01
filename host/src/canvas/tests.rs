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
    assert!(x + 320.0 <= portrait.bounds().2 && y >= portrait.bounds().1);
}

fn place(item: &Item) -> (f32, f32, f32, f32) {
    let (w, h) = item.widget.size();
    (item.x, item.y, w * item.size, h * item.size)
}

fn overlap(a: &Item, b: &Item) -> bool {
    let (a, b) = (place(a), place(b));
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn tidy_board(items: &[Item]) -> bool {
    let inside = items.iter().all(|i| {
        let (x, y, w, h) = place(i);
        x >= 0.0 && y >= 32.0 && x + w <= STAGE.0 && y + h <= STAGE.1
    });
    inside && items.iter().enumerate().all(|(i, a)| items[i + 1..].iter().all(|b| !overlap(a, b)))
}

#[test]
fn default_widgets_are_inside_the_design_and_none_lies_over_another() {
    for scene in Scene::ALL {
        let items = scene.default_items();
        assert!(!items.is_empty());
        assert!(tidy_board(&items), "{scene:?} {items:?}");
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
    assert_eq!(at(&e, 0), (40.0, 56.0));
    // 320 wide: centred at x = 480.
    e.drag((40.0 + 445.0, 40.0), &stage);
    assert_eq!(at(&e, 0), (480.0, 32.0));
    assert_eq!(e.guides, (true, false));
    assert!(e.end());
    assert_eq!(e.guides, (false, false));
    e.undo();
    assert_eq!(at(&e, 0), (32.0, 32.0));
    assert!(!e.can_undo());
    e.redo();
    assert_eq!(at(&e, 0), (480.0, 32.0));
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
    assert_eq!(at(&e, 0), (0.0, 570.0));
    e.end();
}

#[test]
fn resizing_keeps_the_limits() {
    let stage = Stage::new(1280, 720);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.begin(0, true, (352.0, 182.0), &stage);
    e.drag((2000.0, 2000.0), &stage);
    assert_eq!(e.layout.items()[0].size, 1.8);
    e.drag((-2000.0, -2000.0), &stage);
    assert_eq!(e.layout.items()[0].size, 0.5);
    e.drag((352.0 + 320.0 * 0.5, 182.0), &stage);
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

    let newer = r#"{"scene":"space","scenes":{"gaming":[{"widget":"radar","x":1,"y":2},{"widget":"clock","x":1,"y":2,"size":99,"color":200}],"space":[]}}"#;
    let read = Layout::parse(newer).unwrap();
    assert_eq!((read.scene, read.locked), (Scene::Gaming, true));
    assert_eq!(read.items().len(), 1);
    assert_eq!((read.items()[0].size, read.items()[0].color), (1.8, 5));
    assert_eq!(read.scenes[&Scene::Music], Scene::Music.default_items());
    assert_eq!((read.theme, read.auto, read.version), (Theme::Tokyo, true, 2));
    assert_eq!(Layout::parse("{"), None);
    assert_eq!(Layout::parse(""), None);
}

#[test]
fn a_first_version_layout_keeps_its_places_and_takes_the_new_look() {
    let old = r#"{"version":1,"scene":"gaming","scenes":{"gaming":[{"widget":"clock","x":40,"y":48,"size":1.2,"background":55,"corner":20,"color":2},{"widget":"notes","x":400,"y":64,"background":10,"corner":0}]}}"#;
    let read = Layout::parse(old).unwrap();
    let [clock, notes] = read.items() else { panic!("{read:?}") };
    assert_eq!((clock.x, clock.y, clock.size, clock.color), (40.0, 48.0, 1.2, 2));
    assert_eq!((clock.background, clock.corner), (80, 8));
    // what the user set himself stays
    assert_eq!((notes.background, notes.corner), (10, 0));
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
    let card = Theme::Tokyo.palette().card;
    let cards = locked.shapes.iter().filter(|s| matches!(s, Shape::Box { color, alpha: 204, .. } if *color == card));
    assert_eq!(cards.count(), 1);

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
        batteries: vec![("Mouse".into(), Some(10), false)],
        levels: vec![Level { name: "Speakers".into(), volume: 100, muted: false }],
        mic_muted: Some(true),
        media: Some(Media { title: "t".into(), playing: true, art: Some("a.png".into()), ..Media::default() }),
        todos: (0..8).map(|i| (i % 2 == 0, "task".into())).collect(),
        notes: vec!["note".into()],
        downloads: vec![("a.iso".into(), 50), ("b".into(), 1)],
        apps: App::launcher(&[], Lang::En),
        gpu: Some(100),
        cpu_history: vec![10; 70],
        ram_history: vec![90; 2],
        network: Some((1 << 20, 5)),
        network_history: vec![(1 << 20, 5); 3],
        disks: vec![("C:".into(), 99, 100); 6],
        processes: vec![("game".into(), 512); 9],
        screen: (1920, 1080, 144),
        wave: vec![50; 40],
        fps: Fps { state: FpsState::Running(Default::default()), game: "game".into(), history: vec![60; 5] },
        clips: Some(vec!["copied".into(); 9]),
        photos: true,
        photo: Some("a.jpg".into()),
        recycle: Some((5, 2)),
        year: 2027,
        month: 1,
        day: 1,
        ..Data::default()
    };
    let stage = Stage::new(1280, 720);
    for widget in Widget::ALL {
        let mut e = editing(&[(widget, 100.0, 100.0)]);
        e.lock(true);
        let (w, h) = widget.size();
        let denied = Data { fps: Fps { state: FpsState::Denied, ..Fps::default() }, ..Data::default() };
        for data in [&full, &Data::default(), &denied] {
            let drawn = picture(&e, data, &stage, Lang::Vi);
            for (r, _) in &drawn.hits[..drawn.chrome] {
                assert!(r.x >= 100 && r.y >= 100 && r.x + r.w <= 100 + w as i32 && r.y + r.h <= 100 + h as i32, "{widget:?} {r:?}");
            }
            for shape in &drawn.shapes {
                let Shape::Polygon { points, .. } = shape else { continue };
                let inside = |&(x, y): &(i32, i32)| x >= 100 && y >= 100 && x <= 100 + w as i32 && y <= 100 + h as i32;
                assert!(points.iter().all(inside), "{widget:?} {points:?}");
            }
        }
    }
}

#[test]
fn the_toolbar_lies_over_the_widgets_and_stays_on_the_display() {
    let stage = Stage::new(1280, 720);
    for (x, y) in [(32.0, 32.0), (960.0, 560.0), (0.0, 200.0)] {
        let mut e = editing(&[(Widget::Clock, x, y)]);
        e.select(Some(0));
        let drawn = picture(&e, &Data::default(), &stage, Lang::Vi);
        let (delete, _) = drawn.hits.iter().find(|h| h.1 == Act::Delete).unwrap();
        assert!(delete.x >= 0 && delete.y >= 0 && delete.x + delete.w <= 1280 && delete.y + delete.h <= 720, "{delete:?}");
        assert_eq!(drawn.button(delete.x + 2, delete.y + 2).unwrap().1, Act::Delete);
        // a press beside the buttons of the toolbar must not reach the widget below
        assert!(drawn.button(delete.x + delete.w + 4, delete.y + 2).is_some());
    }
}

#[test]
fn the_gallery_covers_the_board_and_searches_without_accents() {
    let stage = Stage::new(1920, 1080);
    let mut e = editing(&[(Widget::Clock, 32.0, 32.0)]);
    e.lock(true);
    e.gallery(true);
    assert!(!e.layout.locked);
    let all = picture(&e, &Data::default(), &stage, Lang::Vi);
    assert!(all.frames.is_empty() && all.handle.is_none());
    assert_eq!(all.hits.iter().filter(|h| matches!(h.1, Act::GalleryAdd(_))).count(), Widget::ALL.len());
    assert_eq!(all.button(2, 2).unwrap().1, Act::GalleryClose);
    for letter in "dong ho".chars() {
        e.typed(letter);
    }
    let found: Vec<Act> =
        picture(&e, &Data::default(), &stage, Lang::Vi).hits.iter().map(|h| h.1).filter(|a| matches!(a, Act::GalleryAdd(_))).collect();
    assert_eq!(found, [Act::GalleryAdd(Widget::Clock), Act::GalleryAdd(Widget::BigClock)]);
    e.typed('\u{8}');
    assert_eq!(e.gallery.as_deref(), Some("dong h"));
    e.add(Widget::Fps);
    assert_eq!((e.gallery.as_ref(), e.layout.items().len()), (None, 2));
    assert!(Widget::Recycle.matches("RAC") && !Widget::Recycle.matches("clock"));
}

#[test]
fn an_added_widget_takes_a_free_spot() {
    let mut e = editing(&[(Widget::Clock, 8.0, 32.0)]);
    for widget in [Widget::System, Widget::History, Widget::Calendar, Widget::Music, Widget::Launcher] {
        e.add(widget);
    }
    assert!(tidy_board(e.layout.items()), "{:?}", e.layout.items());
    // a full board still takes it, in the middle
    for _ in 0..12 {
        e.add(Widget::Album);
    }
    assert_eq!(e.layout.items().len(), 18);
}

#[test]
fn tidying_separates_the_widgets_in_one_step() {
    let mut e = editing(&Widget::ALL[..12].iter().map(|&w| (w, 100.0, 100.0)).collect::<Vec<_>>());
    let before = e.layout.items().to_vec();
    e.tidy();
    assert!(tidy_board(e.layout.items()), "{:?}", e.layout.items());
    assert!(e.layout.items().windows(2).all(|p| p[0].size == p[1].size));
    e.undo();
    assert_eq!(e.layout.items(), before);
    // more than fits at half size: nothing moves
    let mut crowded = editing(&[(Widget::Album, 8.0, 32.0); 30]);
    let before = crowded.layout.items().to_vec();
    crowded.tidy();
    assert_eq!(crowded.layout.items(), before);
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
