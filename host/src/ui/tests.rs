use super::*;


fn check(items: &[Item], width: i32, height: i32, what: &str) {
    for (i, a) in items.iter().enumerate() {
        let r = a.rect;
        assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= width && r.y + r.h <= height, "{what}: {} leaves the window", a.text);
        for o in items.iter().skip(i + 1).filter(|o| a.cmd.is_some() && o.cmd.is_some()) {
            let s = o.rect;
            let apart = r.x + r.w <= s.x || s.x + s.w <= r.x || r.y + r.h <= s.y || s.y + s.h <= r.y;
            assert!(apart, "{what}: {} overlaps {}", a.text, o.text);
        }
    }
}

#[test]
fn library_states() {
    use crate::library::Action;
    for language in [Lang::Vi, Lang::En] {
        let mut view=View::default();
        view.settings.language=language;
        view.library.count=18;
        view.library.total=18;
        view.library.page=1;
        view.library.cards=(6..12).map(|i|(i,format!("D:/Ảnh/{i}.mp4"),false,true)).collect();
        view.library.preview=Background::Live("D:/Ảnh/6.mp4".into());
        for (draft,missing) in [(true,false),(false,false),(false,true)] {
            view.library.draft=draft;
            view.library.missing=missing;
            let items=page_items(&view,Page::Library);
            check(&items,WIDTH,HEIGHT,"library");
            let has=|a|items.iter().any(|i|i.cmd==Some(Cmd::Library(a)));
            assert_eq!(has(Action::Save),draft);
            assert_eq!(has(Action::Locate),missing);
            for t in [Target::Windows,Target::WinApril] {assert_eq!(has(Action::Apply(t)),!draft&&!missing)}
        }
    }
}

#[test]
fn every_page_fits_in_both_languages() {
    for language in [Lang::Vi, Lang::En] {
        let mut view = View::default();
        view.settings.language = language;
        view.settings.winapril_background = Background::Live("a.mp4".into());
        view.settings.windows_background = Background::Live("b.mp4".into());
        view.problems = vec!["x".into(); 9];
        view.wall = Wall { monitors: (1..=4).map(|n| Tile { number: n, ..Tile::default() }).collect(), ..Wall::default() };
        view.status = vec!["x".into(); 9];
        view.settings.pen_color = 0x123456;
        view.settings.save_folder = r"C:\a".into();
        view.update = UpdateView { offer: Some(Offer { version: "9.9.9".into(), prerelease: true, notes: vec!["x".into(); 20] }), ..Default::default() };
        for (page, ..) in PAGES {
            let (w, mut h) = size(page);
            // Overview scrolls: a second row of displays hangs below the window
            if page == Page::Overview {
                h += 200;
            }
            check(&page_items(&view, page), w, h, &format!("{page:?}"));
        }
        let (items, height) = tray_items(&view);
        check(&items, TRAY_WIDTH, height, "tray");
    }
}

#[test]
fn a_new_version_shows_in_the_panel_and_tray_until_put_off() {
    let mut view = View::default();
    view.update.offer = Some(Offer { version: "0.3.0".into(), ..Default::default() });
    let has = |v: &View| page_items(v, Page::Overview).iter().any(|i| i.text.contains("0.3.0"));
    assert!(has(&view) && tray_items(&view).0.iter().any(|i| i.cmd == Some(Cmd::OpenUpdate)));
    view.update.postponed = true;
    assert!(!has(&view) && !tray_items(&view).0.iter().any(|i| i.cmd == Some(Cmd::OpenUpdate)));
    // the Updates page still offers it
    for cmd in [Cmd::UpdateNow, Cmd::UpdateLater, Cmd::UpdateSkip] {
        assert!(page_items(&view, Page::Update).iter().any(|i| i.cmd == Some(cmd)));
    }
}

#[test]
fn a_running_update_shows_how_far_and_offers_no_second_start() {
    let cmds = |status: UpdateStatus| {
        let update = UpdateView { status, offer: Some(Offer { version: "0.3.0".into(), ..Default::default() }), ..Default::default() };
        page_items(&View { update, ..Default::default() }, Page::Update)
    };
    assert!(cmds(UpdateStatus::Downloading(42)).iter().any(|i| i.text.contains("42%")));
    for status in [UpdateStatus::Downloading(0), UpdateStatus::Installing] {
        assert!(!cmds(status).iter().any(|i| matches!(i.cmd, Some(Cmd::UpdateNow | Cmd::CheckUpdate))));
    }
    for status in [UpdateStatus::Idle, UpdateStatus::Failed("x".into())] {
        assert!(cmds(status).iter().any(|i| i.cmd == Some(Cmd::UpdateNow)));
    }
}

#[test]
fn five_accents_are_offered_and_the_chosen_one_is_marked() {
    let view = View { popup: Popup::Appearance, ..Default::default() };
    let items = page_items(&view, Page::Overview);
    let swatches: Vec<bool> = items.iter().filter_map(|i| match i.kind { Kind::Swatch { on, .. } => Some(on), _ => None }).collect();
    assert_eq!(swatches, [true, false, false, false, false]);
}

#[test]
fn seven_sidebar_rows_and_their_tabs_reach_every_page() {
    let rows = |items: &[Item]| items.iter().filter(|i| matches!(i.kind, Kind::Side { .. })).cloned().collect::<Vec<_>>();
    let sidebar = rows(&page_items(&View::default(), Page::Overview));
    assert_eq!(sidebar.len(), 7);
    assert!(sidebar.iter().all(|r| (r.rect.w, r.rect.h) == (208, 40) && r.rect.y + r.rect.h <= HEIGHT));
    let mut reached = Vec::new();
    for lang in [Lang::Vi, Lang::En] {
        let mut view = View::default();
        view.settings.language = lang;
        for &(page, _, _) in &PAGES {
            let items = page_items(&view, page);
            assert_eq!(rows(&items).iter().filter(|r| matches!(r.kind, Kind::Side { on: true, .. })).count(), 1, "{page:?}");
            let tabs: Vec<Item> = items.iter().filter(|i| matches!(i.kind, Kind::Tab { .. })).cloned().collect();
            check(&tabs, size(page).0, size(page).1, &format!("tabs of {page:?}"));
            reached.extend(tabs.iter().chain(&rows(&items)).filter_map(|i| i.cmd));
        }
    }
    for cmd in PAGES.iter().map(|p| Cmd::Go(p.0)).chain([Cmd::ManageApps]) {
        assert!(reached.contains(&cmd), "{cmd:?}");
    }
}

#[test]
fn the_window_manager_page_fits_with_every_state() {
    for language in [Lang::Vi, Lang::En] {
        for popup in [Popup::None, Popup::Select(List::ZoneLayout), Popup::Select(List::IconTheme)] {
            let mut view = View { popup: popup.clone(), ..Default::default() };
            view.settings.language = language;
            view.tools.layouts = vec!["Làm việc".into(), "Đọc".into()];
            view.tools.name = "Làm việc".into();
            view.tools.rule = "0,0,50,100;50,0,50,100".into();
            view.tools.status = "x".repeat(90);
            view.tools.failed = true;
            let items = page_items(&view, Page::Tools);
            let from = if popup == Popup::None { 0 } else { layer_start(&items) };
            check(&items[from..], WIDTH, HEIGHT, "window manager");
        }
    }
}

#[test]
fn the_overview_shows_every_display_one_under_the_other_when_narrow() {
    let tile = |number| Tile { number, ..Tile::default() };
    let view = View { wall: Wall { monitors: (1..=4).map(tile).collect(), ..Wall::default() }, ..Default::default() };
    let items = page_items(&view, Page::Overview);
    assert_eq!(items.iter().filter(|i| matches!(i.kind, Kind::Screen { .. })).count(), 4);
    for (width, dpi) in [(1024, 96), (700, 96), (1400, 192)] {
        let mut shown = items.clone();
        let layout = responsive::LayoutBox::new(Page::Overview, (width, 720), dpi, None);
        let mut viewport = flow::Viewport::default();
        viewport.layout(layout, &mut shown, Page::Overview, Lang::Vi, false, None);
        let screens: Vec<Rect> = shown.iter().filter(|i| matches!(i.kind, Kind::Screen { .. })).map(|i| i.rect).collect();
        assert_eq!(screens.len(), 4);
        for (i, a) in screens.iter().enumerate() {
            assert!(screens[i + 1..].iter().all(|b| a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y), "{width}: {screens:?}");
        }
        assert!(viewport.limit > 0, "{width}: scrolls to the last display");
    }
}

#[test]
fn wallpaper_page_marks_then_applies_a_library_file() {
    let wall = Wall { monitors: vec![Tile { number: 1, ..Tile::default() }, Tile { number: 2, ..Tile::default() }], ..Wall::default() };
    let mut view = View { wall, ..Default::default() };
    view.library.count = 7;
    view.library.cards = (0..6).map(|i| (i, format!("D:/{i}.png"), i == 5, true)).collect();
    let items = page_items(&view, Page::Wallpaper);
    check(&items, WIDTH, HEIGHT, "nothing picked");
    let has = |i: &[Item], c| i.iter().any(|x| x.cmd == Some(c));
    assert!(!has(&items, Cmd::ApplyPick) && !has(&items, Cmd::Pick(5)));
    assert!(has(&items, Cmd::Pick(4)) && has(&items, Cmd::Menu(Target::Windows)) && has(&items, Cmd::Identify));
    view.pick = Some((2, "D:/2.png".into()));
    view.layer = Some(Target::WinApril);
    let items = page_items(&view, Page::Wallpaper);
    check(&items, WIDTH, HEIGHT, "picked");
    assert!(has(&items, Cmd::ApplyPick) && has(&items, Cmd::CancelPick) && has(&items, Cmd::Menu(Target::WinApril)));
}

#[test]
fn popups_lie_over_the_page_and_stay_inside_the_window() {
    for popup in [Popup::Appearance, Popup::Search("a".into()), Popup::Search("zzzz".into())] {
        let view = View { popup, ..Default::default() };
        let items = page_items(&view, Page::Overview);
        let at = items.iter().position(|i| i.kind == Kind::Popup).unwrap();
        check(&items[at..], WIDTH, HEIGHT, "popup");
    }
}

#[test]
fn tools_are_reachable_and_mic_is_opt_in() {
    let mut v=View::default();
    assert_eq!(v.settings.mic_key,"none");
    for lang in [Lang::Vi,Lang::En] {
        v.settings.language=lang;
        assert!(page_items(&v,Page::Shortcuts).iter().any(|i|i.cmd==Some(Cmd::EditKey(5))));
        assert!(page_items(&v,Page::Components).iter().any(|i|i.cmd==Some(Cmd::Go(Page::Tools))));
    }
    v.settings.mic_key="Ctrl+Alt+M".into();
    assert_eq!(Settings::parse(&v.settings.text()).mic_key,"Ctrl+Alt+M");
    let keys=["PrintScreen","Ctrl+PrintScreen","none","Ctrl+Shift+D","Alt+Shift+V","none"];
    assert!(crate::hotkey::check(5,"Ctrl+Shift+D",&keys,None).is_err());
}

#[test]
fn the_browser_tab_fits_and_offers_only_what_the_state_allows() {
    use crate::downloads::{Action, BrowserView, bridge, seen::Seen};
    for language in [Lang::Vi, Lang::En] {
        for state in [bridge::State::Missing, bridge::State::Connected, bridge::State::Elsewhere, bridge::State::Broken] {
            let mut view = View::default();
            view.settings.language = language;
            view.downloads.browser = Some(BrowserView {
                states: [state, bridge::State::Missing],
                seen: [Some(Seen { at: 1, version: "0.6.1".into() }), None],
                check: Some(false),
                folder: r"C:\Users\name\AppData\Local\Programs\WinApril\extension".into(),
                copied: true,
            });
            view.downloads.error = true;
            let items = page_items(&view, Page::Downloads);
            check(&items, WIDTH, HEIGHT, "browser tab");
            let has = |a| items.iter().any(|i| i.cmd == Some(Cmd::Downloads(a)));
            assert!(has(Action::Connect(bridge::Browser::Chrome)) && has(Action::Connect(bridge::Browser::Edge)));
            assert_eq!(has(Action::Disconnect(bridge::Browser::Chrome)), matches!(state, bridge::State::Connected | bridge::State::Broken));
            assert!(!has(Action::Disconnect(bridge::Browser::Edge)));
            assert!(has(Action::Browser(false)) && has(Action::CopyPath) && has(Action::ExtensionFolder));
            assert!(items.iter().any(|i| i.cmd == Some(Cmd::Flip(Switch::DownloadClipboard))));
        }
    }
}

#[test]
fn a_download_opens_its_details_and_the_save_options_fit() {
    use crate::downloads::Action;
    let job = |status: &str, extra: &str| {
        serde_json::from_str(&format!(
            r#"{{"id":7,"request":"","url":"https://example.test/v","name":"{} đoạn phim.mp4","status":"{status}","qualities":[],"choice":0,"selected":false{extra}}}"#,
            "rất dài ".repeat(20)
        ))
        .unwrap()
    };
    let long = format!(
        r#","video":"1080","site":"youtube.com","link":"https://example.test/{}","reload":true,"size":123456789,"added":1,"finished":2,"file":"D:/Tải về/{}.mp4","error":"auth","detail":"{}""#,
        "a".repeat(300),
        "b".repeat(200),
        "Sign in to confirm. ".repeat(10)
    );
    for language in [Lang::Vi, Lang::En] {
        let mut view = View::default();
        view.settings.language = language;
        for (status, extra) in [("Done", long.as_str()), ("Failed", long.as_str()), ("Running", ""), ("Paused", "")] {
            view.downloads.queue.jobs = vec![job(status, extra)];
            view.downloads.detail = None;
            view.downloads.error = true;
            let list = page_items(&view, Page::Downloads);
            check(&list, WIDTH, HEIGHT, status);
            let has = |items: &[Item], a| items.iter().any(|i| i.cmd == Some(Cmd::Downloads(a)));
            assert!(has(&list, Action::Detail(Some(7))) && has(&list, Action::Options(true)));
            view.downloads.detail = Some(7);
            let detail = page_items(&view, Page::Downloads);
            check(&detail, WIDTH, HEIGHT, status);
            assert!(has(&detail, Action::Detail(None)) && has(&detail, Action::Remove(7)));
            assert_eq!(has(&detail, Action::ShowFile(7)), status == "Done");
            assert_eq!(has(&detail, Action::Reload(7)), !extra.is_empty() && status != "Running");
            assert_eq!(has(&detail, Action::CopyLink(7)), !extra.is_empty());
        }
        view.downloads.detail = None;
        view.downloads.options = true;
        view.downloads.folder = format!("C:/Users/{}/Downloads/WinApril", "Tên".repeat(40));
        for folder in [String::new(), "D:/Kho".into()] {
            view.downloads.queue.folder = folder.clone();
            let items = page_items(&view, Page::Downloads);
            check(&items, WIDTH, HEIGHT, "save options");
            let has = |a| items.iter().any(|i| i.cmd == Some(Cmd::Downloads(a)));
            assert!(has(Action::ChooseFolder) && has(Action::Sort) && has(Action::Options(false)));
            assert_eq!(has(Action::DefaultFolder), !folder.is_empty());
        }
    }
}

#[test]
fn a_failed_download_offers_the_way_out_of_its_cause() {
    use crate::downloads::Action::{ChooseFolder, OpenLink, Toggle};
    let mut view = View::default();
    view.downloads.detail = Some(7);
    // code, then whether trying again, the browser and another folder are offered
    for (code, retry, browser, folder) in [
        ("network", true, false, false),
        ("disk", true, false, true),
        ("auth", false, true, false),
        ("dangerous", false, true, false),
        ("gone", false, false, false),
        ("redirect", false, false, false),
    ] {
        let job = format!(
            r#"{{"id":7,"request":"","url":"https://example.test/v","name":"a.zip","status":"Failed","qualities":[],"choice":0,"selected":false,"reload":true,"link":"https://example.test/v","error":"{code}"}}"#
        );
        view.downloads.queue.jobs = vec![serde_json::from_str(&job).unwrap()];
        let items = page_items(&view, Page::Downloads);
        check(&items, WIDTH, HEIGHT, code);
        let has = |a| items.iter().any(|i| i.cmd == Some(Cmd::Downloads(a)));
        assert_eq!((has(Toggle(7)), has(OpenLink(7)), has(ChooseFolder)), (retry, browser, folder), "{code}");
    }
}

#[test]
fn a_short_sidebar_scrolls_to_the_focused_row_and_every_display_is_listed() {
    let l = responsive::LayoutBox::new(Page::Overview, (1200, 300), 96, None);
    let draw = |focus| {
        let mut viewport = flow::Viewport::default();
        let mut items = page_items(&View::default(), Page::Overview);
        viewport.layout(l, &mut items, Page::Overview, Lang::Vi, false, focus);
        (viewport, items)
    };
    let (viewport, items) = draw(None);
    let side: Vec<_> = (0..items.len()).filter(|&i| matches!(items[i].kind, Kind::Side { .. })).collect();
    let last = *side.last().unwrap();
    assert!(viewport.side_limit > 0 && items[last].rect.h == 0);
    let (viewport, items) = draw(Some(last));
    assert!(viewport.side_offset > 0 && items[last].rect.h == 40 && items[last].rect.y + 40 <= 300);
    assert!(side.iter().all(|&i| items[i].rect.h == 0 || items[i].rect.h == 40));

    let mut view = View::default();
    view.wall.monitors = (1..=8).map(|number| Tile { number, ..Tile::default() }).collect();
    let screens = |items: Vec<Item>| items.iter().filter(|i| matches!(i.kind, Kind::Screen { .. })).count();
    assert_eq!(screens(page_items(&view, Page::Overview)), 8);
}

#[test]
fn library_virtual_grid_199() {
    use crate::library::Action::*;
    let entries:Vec<_>=(0..199).map(|i|format!("D:/Hình/Đồi {i}.{}",if i%2==0{"png"}else{"mp4"})).collect();
    for language in [Lang::En,Lang::Vi] {
        let mut v=View::default();
        v.settings.language=language;
        v.wall.monitors=vec![Tile{number:1,..Default::default()},Tile{number:2,..Default::default()}];
        v.library.count=entries.len();
        v.library.total=entries.len();
        for expected in [16,25,9] {
            v.library.grid.row=0;
            let mut seen=std::collections::HashSet::new();
            loop {
                let g=&mut v.library.grid;
                let range=g.range(entries.len());
                if g.row==0 {assert_eq!(range.len(),expected)}
                assert!(range.len()<=expected);
                seen.extend(range.clone());
                v.library.cards=range.map(|i|(i,entries[i].clone(),i==198,true)).collect();
                let items=page_items(&v,Page::Library);
                check(&items,WIDTH,HEIGHT,"scrolling library");
                assert!(items.iter().any(|i|i.cmd==Some(Cmd::Screen(1))));
                assert!(!items.iter().any(|i|matches!(i.cmd,Some(Cmd::Library(Next|Previous)))));
                if v.library.grid.row==v.library.grid.last {break}
                v.library.grid.change(Scroll(1));
            }
            assert_eq!(seen.len(),199);
            let next=(v.library.grid.density+1)%3;
            v.library.grid.change(Density(next));
        }
        let grid=&mut v.library.grid;
        grid.change(Seek(usize::MAX));
        assert_eq!(grid.range(199),184..199);
        grid.change(Filter(1));
        assert_eq!(grid.matches(&entries).len(),100);
        grid.change(Filter(2));
        assert_eq!(grid.matches(&entries).len(),99);
        for c in "doi 197".chars(){grid.change(Type(c))}
        assert_eq!(grid.matches(&entries),[197]);
        assert_eq!(grid.range(1),0..1);
        grid.change(Type('x'));
        assert!(grid.matches(&entries).is_empty());
        assert_eq!(grid.range(0),0..0);
        grid.change(Type('\u{8}'));
        grid.change(Scroll(-1));
        assert_eq!(grid.row,0);
        assert_eq!(grid.matches(&entries),[197]);
    }
}

#[test]
fn large_view_covers_the_grid_and_only_its_own_controls_work() {
    use crate::library::Action::*;
    for language in [Lang::Vi, Lang::En] {
        let mut v = View::default();
        v.settings.language = language;
        v.wall.monitors = (1..=4)
            .map(|number| Tile {
                number,
                ..Default::default()
            })
            .collect();
        v.library.count = 199;
        v.library.total = 199;
        v.library.selected = Some(2);
        v.library.grid.position = 2;
        v.library.grid.range(199);
        v.library.cards = (0..16)
            .map(|i| (i, format!("D:/{i}.png"), false, true))
            .collect();
        v.library.preview = Background::Image("D:/2.png".into());
        for (draft, missing) in [(false, false), (false, true), (true, false)] {
            (v.library.draft, v.library.missing) = (draft, missing);
            let items = page_items(&v, Page::Library);
            check(&items, WIDTH, HEIGHT, "large view");
            let popup = items.iter().position(|i| i.kind == Kind::Popup).unwrap();
            // the grid is still there behind, but only the box answers
            assert!(items[..popup].iter().any(|i| i.text.contains("199")));
            assert!(items[..popup].iter().all(|i| i.cmd.is_none()));
            let area = items[popup].rect;
            let inside = |r: Rect| {
                area.contains(r.x, r.y) && area.contains(r.x + r.w - 1, r.y + r.h - 1)
            };
            assert!(items[popup + 1..].iter().all(|i| inside(i.rect)));
            let has = |a| items[popup..].iter().any(|i| i.cmd == Some(Cmd::Library(a)));
            assert!(has(Back));
            assert_eq!(has(Browse(1)), !draft);
            assert_eq!(has(Remove), !draft);
            let monitors = (0..4).all(|n| items.iter().any(|i| i.cmd == Some(Cmd::Screen(n))));
            assert!(monitors);
            let position = items.iter().any(|i| i.text == "3 / 199");
            assert_eq!(position, !draft);
            // the video window must not cover a control
            if let Some(preview) = items.iter().find(|i| i.kind == Kind::Preview) {
                let a = preview.rect;
                for b in items[popup..].iter().filter(|i| i.cmd.is_some()) {
                    let b = b.rect;
                    assert!(
                        a.x + a.w <= b.x
                            || b.x + b.w <= a.x
                            || a.y + a.h <= b.y
                            || b.y + b.h <= a.y
                    );
                }
            }
        }
    }
}

#[test]
fn library_toolbar_shows_counts_and_both_empty_states() {
    let mut v = View::default();
    v.settings.language = Lang::Vi;
    let text = |v: &View, t: &str| page_items(v, Page::Library).iter().any(|i| i.text == t);
    assert!(text(&v, "0 mục") && text(&v, "Thư viện trống. Bấm Thêm… để chọn ảnh hoặc video."));
    v.library.total = 199;
    assert!(text(&v, "0 / 199") && text(&v, "Không tìm thấy hình nền."));
    v.library.count = 199;
    v.library.grid.density = 2;
    assert!(text(&v, "199 mục") && text(&v, "Tất cả") && text(&v, "Lưới lớn"));
    v.library.grid.query = "đồi".into();
    check(&page_items(&v, Page::Library), WIDTH, HEIGHT, "typed search");
}

#[test]
fn the_quick_pick_strip_keeps_its_six_named_thumbnails() {
    let mut v = View::default();
    v.library.count = 199;
    v.library.total = 199;
    v.library.cards = (0..6)
        .map(|i| (i, format!("D:/{i}.png"), false, true))
        .collect();
    let items = page_items(&v, Page::Wallpaper);
    let strip: Vec<_> = items
        .iter()
        .filter(|i| matches!(i.kind, Kind::Thumbnail { .. }))
        .collect();
    assert_eq!(strip.len(), 6);
    assert!(strip.iter().all(|i| i.rect.w == 110 && i.rect.y == 427));
    assert_eq!(strip[5].text, "5.png");
    assert!(!items.iter().any(|i| matches!(i.kind, Kind::Card { .. })));
}

#[test]
fn the_canvas_page_fits_in_every_state() {
    use crate::canvas::{Action, CustomKind, Item, Layout, MAX_APPS, MAX_CUSTOM, Make, Scene, Shelf, Status, Widget};
    let (width, height) = size(Page::Canvas);
    for language in [Lang::Vi, Lang::En] {
        let mut view = View::default();
        view.settings.language = language;
        let fits = |v: &View, what: &str| check(&page_items(v, Page::Canvas), width, height, what);
        let has = |v: &View, a: Action| page_items(v, Page::Canvas).iter().any(|i| i.cmd == Some(Cmd::Canvas(a)));
        let board = |v: &View| page_items(v, Page::Canvas).iter().any(|i| i.kind == Kind::Board && i.rect == BOARD);
        fits(&view, "one display");
        assert!(!board(&view) && !has(&view, Action::Add(Widget::Clock)));

        view.settings.canvas = true;
        let layout = Layout { apps: vec![Default::default(); MAX_APPS - 1], ..Default::default() };
        view.canvas = Status { displays: vec!["x".into(); 3], running: true, layout, ..Default::default() };
        fits(&view, "nothing selected");
        assert!(board(&view) && has(&view, Action::Scene(Scene::Music)) && has(&view, Action::Auto) && has(&view, Action::Tidy));
        assert!(!has(&view, Action::Delete) && !has(&view, Action::Undo));

        view.canvas.can_undo = true;
        view.canvas.can_redo = true;
        view.canvas.selected = view.canvas.layout.items().iter().position(|i| i.widget == Widget::Fps);
        fits(&view, "fps selected");
        assert!(has(&view, Action::Size(0)) && has(&view, Action::Delete) && has(&view, Action::AllowFps) && has(&view, Action::Undo));

        view.canvas.layout.items_mut().push(Item::new(Widget::Launcher, 0, 0));
        view.canvas.selected = Some(view.canvas.layout.items().len() - 1);
        fits(&view, "launcher selected");
        assert!(has(&view, Action::AddApp) && has(&view, Action::RemoveApp(0)));

        view.canvas.selected = None;
        for group in crate::canvas::Group::ALL {
            view.canvas.shelf = Shelf::Group(group);
            fits(&view, "library");
        }
        view.canvas.shelf = Shelf::Own;
        for id in 1..=MAX_CUSTOM as u32 {
            let custom = crate::canvas::Custom { id, name: format!("w{id}"), kind: CustomKind::Text, value: "v".into() };
            view.canvas.layout.custom.push(custom);
        }
        fits(&view, "own widgets, full");
        assert!(!has(&view, Action::Create(Make::Text)) && has(&view, Action::AddCustom(1)) && has(&view, Action::DeleteCustom(1)));
        view.canvas.layout.custom.truncate(1);
        view.canvas.layout.items_mut().push(Item { custom: 1, ..Item::new(Widget::Custom, 0, 0) });
        view.canvas.selected = Some(view.canvas.layout.items().len() - 1);
        fits(&view, "own widget selected");
        assert!(has(&view, Action::Create(Make::App)) && has(&view, Action::Rename));
    }
}

#[test]
fn the_entry_box_fits_and_can_be_left() {
    let (width, height) = size(Page::Canvas);
    for entry in [Entry::Site, Entry::Text, Entry::Rename(1)] {
        let view = View { popup: Popup::Entry { entry, text: "dài ".repeat(100) }, ..Default::default() };
        let items = page_items(&view, Page::Canvas);
        let layer = &items[layer_start(&items)..];
        check(layer, width, height, "entry");
        for cmd in [Cmd::EntryDone, Cmd::EntryCancel, Cmd::EntryPaste] {
            assert!(layer.iter().any(|i| i.cmd == Some(cmd)), "{cmd:?}");
        }
    }
}

/// The page and view each list is on.
fn with_list(list: List, language: Lang) -> (View, Page) {
    let mut view = View { popup: Popup::Select(list), ..Default::default() };
    view.settings.language = language;
    view.library.count = 12;
    view.library.total = 12;
    view.library.cards = (0..6).map(|i| (i, format!("D:/{i}.png"), false, true)).collect();
    let page = match list {
        List::Layout | List::Layer => Page::Wallpaper,
        List::Filter | List::Density => Page::Library,
        List::Kind | List::VideoQuality => Page::Downloads,
        List::ZoneLayout | List::IconTheme => Page::Tools,
    };
    view.tools.layouts = vec!["a".into(), "b".into(), "c".into()];
    view.tools.name = "a".into();
    view.downloads.options = list == List::VideoQuality;
    (view, page)
}

const LISTS: [List; 8] = [List::Layout, List::Layer, List::Filter, List::Density, List::Kind, List::VideoQuality, List::ZoneLayout, List::IconTheme];

#[test]
fn an_open_list_sits_under_its_field_and_marks_the_value_in_use() {
    for language in [Lang::Vi, Lang::En] {
        for list in LISTS {
            let (view, page) = with_list(list, language);
            let items = page_items(&view, page);
            let field = items.iter().find(|i| i.cmd == Some(Cmd::List(list))).unwrap();
            assert_eq!(field.kind, Kind::Dropdown { open: true });
            let rows = &items[layer_start(&items)..];
            check(rows, WIDTH, HEIGHT, &format!("{list:?}"));
            assert!(rows[0].rect.y > field.rect.y + field.rect.h, "{list:?}");
            let chosen: Vec<&str> = rows.iter().filter(|i| i.kind == Kind::Option { on: true }).map(|i| i.text.as_str()).collect();
            assert_eq!(chosen, [field.text.as_str()], "{list:?}");
            assert!(rows.len() >= 3 && rows[1..].iter().all(|i| matches!(i.kind, Kind::Option { .. }) && i.cmd.is_some()));
        }
    }
}

#[test]
fn the_options_of_a_list_lie_over_the_page() {
    for list in LISTS {
        let (view, page) = with_list(list, Lang::Vi);
        let items = page_items(&view, page);
        let start = layer_start(&items);
        for (i, row) in items.iter().enumerate().skip(start + 1) {
            let (x, y) = (row.rect.x + row.rect.w / 2, row.rect.y + row.rect.h / 2);
            assert_eq!(hit(&items, x, y), Some(i));
            assert!(!leaves(&items, &view.popup, x, y));
        }
        // a press elsewhere only closes it; on its field it closes it through the field's own command
        assert!(leaves(&items, &view.popup, 500, 700));
        let field = items.iter().position(|i| i.cmd == Some(Cmd::List(list))).unwrap();
        let r = items[field].rect;
        assert_eq!(hit(&items, r.x + 4, r.y + 4), Some(field));
        assert!(!leaves(&items, &view.popup, r.x + 4, r.y + 4));
    }
}

#[test]
fn a_field_under_another_popup_cannot_be_pressed() {
    let (mut view, page) = with_list(List::Filter, Lang::Vi);
    // the appearance box covers the library's lists
    view.popup = Popup::Appearance;
    let items = page_items(&view, page);
    let field = items.iter().find(|i| i.cmd == Some(Cmd::List(List::Filter))).unwrap().rect;
    let found = hit(&items, field.x + 60, field.y + 4);
    assert_ne!(found.and_then(|i| items[i].cmd), Some(Cmd::List(List::Filter)));
}

#[test]
fn a_list_whose_field_is_not_shown_draws_nothing() {
    let view = View { popup: Popup::Select(List::Density), ..Default::default() };
    assert!(!page_items(&view, Page::Overview).iter().any(|i| matches!(i.kind, Kind::Popup | Kind::Option { .. })));
}

#[test]
fn responsive_pages_keep_hit_targets_separate() {
    for language in [Lang::Vi, Lang::En] {
        let mut view = View::default();
        view.settings.language = language;
        view.update.offer = Some(Offer { version: "1.0".into(), ..Default::default() });
        view.wall.monitors=(1..=2).map(|number|Tile {number,..Default::default()}).collect();
        for (page, _, _) in PAGES {
            for width in [480, 639, 640, 899, 900, 1199, 1200, 1600] {
                for open in [None, Some(false), Some(true)] {
                    let layout = responsive::LayoutBox::new(page, (width, 760), 96, open);
                    let mut items = page_items(&view, page);
                    let mut viewport=flow::Viewport::default();
                    viewport.layout(layout,&mut items,page,language,false,None);
                    check(&items, layout.width, layout.height+viewport.limit, &format!("{page:?} {width} {open:?}"));
                }
            }
        }
    }
}

#[test]
fn adaptive_content_and_caption_at_fractional_dpi() {
    for (width,height) in [(480,420),(639,480),(640,600),(899,719),(900,620),(1199,720),(1200,900)] {
        for dpi in [96,120,144,192] {
            let mut v=View::default();
            v.wall.monitors=(1..=4).map(|number|Tile{number,..Default::default()}).collect();
            v.canvas.running=true;
            v.settings.canvas=true;
            v.canvas.displays=vec!["Display".into();3];
            v.library.count=199;
            v.library.total=199;
            v.library.grid.range(199);
            v.library.cards=(0..12).map(|n|(n,format!("D:/{n}.png"),false,true)).collect();
            for page in [Page::Canvas,Page::Wallpaper,Page::Library,Page::Components,Page::Downloads]{
                let l=responsive::LayoutBox::new(page,(width*dpi/96,height*dpi/96),dpi as u32,None);
                assert_eq!(l.scale,dpi as f32/96.);
                let mut viewport=flow::Viewport::default();
                let mut items=page_items(&v,page);
                viewport.layout(l,&mut items,page,Lang::Vi,false,None);
                check(&items,l.width,l.height+viewport.limit,&format!("{page:?} {width} {dpi}"));
                for cmd in [Cmd::Navigation,Cmd::Minimize,Cmd::Maximize,Cmd::Close] {
                    let r=items.iter().find(|i|i.cmd==Some(cmd)).unwrap().rect;
                    assert!(r.w>=28 && r.y+r.h<=HEADER);
                    assert_eq!(items[hit(&items,r.x+8,r.y+8).unwrap()].cmd,Some(cmd));
                }
                if page==Page::Canvas && width<900 {
                    let board=items.iter().find(|i|i.kind==Kind::Board).unwrap();
                    assert!(board.rect.w>350 && viewport.limit>0);
                }
            }
            v.library.preview=Background::Image("D:/0.png".into());
            let l=responsive::LayoutBox::new(Page::Library,(width,height),96,None);
            let mut items=page_items(&v,Page::Library);
            flow::Viewport::default().layout(l,&mut items,Page::Library,Lang::Vi,true,None);
            check(&items[layer_start(&items)..],width,height,"adaptive library detail");
        }
    }
}
