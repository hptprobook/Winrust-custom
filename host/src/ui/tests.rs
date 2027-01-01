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
            check(&page_items(&view, page), WIDTH, HEIGHT, &format!("{page:?}"));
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
fn every_destination_is_a_full_sidebar_row() {
    let items = page_items(&View::default(), Page::Overview);
    let rows: Vec<&Item> = items.iter().filter(|i| matches!(i.kind, Kind::Side { .. })).collect();
    assert_eq!(rows.len(), PAGES.len());
    for (page, ..) in PAGES {
        let row = rows.iter().find(|i| i.cmd == Some(Cmd::Go(page))).unwrap();
        assert_eq!((row.rect.w, row.rect.h), (208, 37));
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
        assert!(page_items(&v,Page::Components).iter().any(|i|i.cmd==Some(Cmd::Tools)));
    }
    v.settings.mic_key="Ctrl+Alt+M".into();
    assert_eq!(Settings::parse(&v.settings.text()).mic_key,"Ctrl+Alt+M");
    let keys=["PrintScreen","Ctrl+PrintScreen","none","Ctrl+Shift+D","Alt+Shift+V","none"];
    assert!(crate::hotkey::check(5,"Ctrl+Shift+D",&keys,None).is_err());
}
