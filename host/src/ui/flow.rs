//! Reflow only the content. Keep the caption, navigation and modal layer fixed.
//! All rectangles stay in device-independent pixels, including the hit targets.
use super::*;
use responsive::LayoutBox;

/// Height of one sidebar row when the rows are placed here.
const SIDE_ROW: i32 = 44;

#[derive(Default)]
pub struct Viewport {
    pub offset: i32,
    pub limit: i32,
    pub start: usize,
    pub end: usize,
    pub menu: bool,
    /// Sidebar rows scrolled past, and how many can be. Only a very short window needs it.
    pub side_offset: i32,
    pub side_limit: i32,
}

fn pack(items: &mut [Item], left: i32, width: i32, top: i32) -> i32 {
    let mut order: Vec<_> = (0..items.len()).collect();
    order.sort_by_key(|&i| (items[i].rect.y / 8, items[i].rect.x));
    let (mut x, mut y, mut line, mut source) = (left, top, 0, -100);
    for i in order {
        let item = &mut items[i];
        let r = &mut item.rect;
        let mut w = r.w.min(width);
        let mut h = r.h;
        match item.kind {
            Kind::Title if item.text.is_empty() => {
                (r.x, r.y, r.w, r.h) = (left, y, 0, 0);
                continue;
            }
            Kind::Panel | Kind::Divider => {
                r.w = 0;
                r.h = 0;
                r.x = left;
                r.y = y;
                continue;
            }
            Kind::Board | Kind::Preview | Kind::Screen { .. } => {
                w = width;
                h = w * 9 / 16;
            }
            Kind::Toggle { .. } => {
                w = width;
                if !item.sub.is_empty() {
                    h = h.max(88);
                }
            }
            Kind::Text | Kind::Warning | Kind::Notice
                if r.w > width || item.text.chars().count() as i32 * 7 > width =>
            {
                w = width;
                h = h.max(
                    20 * ((item.text.chars().count() as i32 * 8 + width - 1) / width).clamp(1, 5),
                );
            }
            Kind::Title => {
                w = width;
                h = 46;
            }
            _ => {}
        }
        if x > left && (x + w > left + width || (r.y - source).abs() > 16) {
            x = left;
            y += line + 8;
            line = 0;
        }
        if x == left {
            source = r.y;
        }
        *r = Rect { x, y, w, h };
        x += w + 8;
        line = line.max(h);
    }
    y + line
}

fn compact(body: &mut [Item], page: Page, left: i32, width: i32) {
    // A shelf follows its board, even when a widget has a long property list.
    let origin = body.first().map_or(LEFT, |i| i.rect.x);
    if page == Page::Canvas {
        for i in body.iter_mut() {
            if i.rect.x >= origin + 756 && i.rect.y >= 180 {
                i.rect.y += 640;
            }
        }
    }
    // one display under the other, each with its own name and link
    if page == Page::Overview {
        for i in body.iter_mut().filter(|i| i.rect.y >= overview::DISPLAYS) {
            let (at, column) = (i.rect.y - overview::DISPLAYS, (i.rect.x - origin) / 370);
            let (row, inside) = (at / overview::DISPLAY_ROW, at % overview::DISPLAY_ROW);
            i.rect.y = overview::DISPLAYS + (row * 2 + column.clamp(0, 1)) * (overview::DISPLAY_ROW + width * 9 / 16 - 104) + inside;
            i.rect.x -= column.clamp(0, 1) * 370;
        }
    }
    if page == Page::Toolbar {
        for i in body.iter_mut() {
            if i.rect.x >= origin + 368 && (169..660).contains(&i.rect.y) {
                i.rect.y += 510;
            } else if i.rect.y >= 660 {
                i.rect.y += 550;
            }
        }
    }
    if page == Page::Wallpaper {
        let mut monitor: i32 = 0;
        for i in body.iter_mut() {
            let r = &mut i.rect;
            if matches!(i.kind, Kind::Screen { .. }) {
                monitor += 1;
            }
            if (142..300).contains(&r.y) {
                r.y += (monitor - 1).max(0) * 160;
            } else if r.y >= 300 {
                r.y += 960;
            }
        }
    }
    if page == Page::Library {
        let columns = (width / 190).clamp(1, 4);
        let card_width = (width - 24 - (columns - 1) * 8) / columns;
        let mut k = 0;
        for item in body.iter_mut() {
            match item.kind {
                Kind::Card { .. } => {
                    item.rect.w = card_width;
                    item.rect.h = card_width * 9 / 16;
                    item.rect.x = left + (k % columns) * (card_width + 8);
                    item.rect.y = 200 + k / columns * 32;
                    k += 1;
                }
                Kind::LibraryScroll { .. } => item.rect.y = 3000,
                _ if item.rect.y >= 627 => item.rect.y += 1800,
                _ => {}
            }
        }
        pack(body, left, width, 78);
        let mut cards = body.iter().filter(|i| matches!(i.kind, Kind::Card { .. }));
        if let Some(first) = cards.next() {
            let y = first.rect.y;
            let bottom = cards
                .map(|i| i.rect.y + i.rect.h)
                .max()
                .unwrap_or(y + first.rect.h);
            if let Some(track) = body
                .iter_mut()
                .find(|i| matches!(i.kind, Kind::LibraryScroll { .. }))
            {
                track.rect = Rect {
                    x: left + width - 20,
                    y,
                    w: 20,
                    h: bottom - y,
                };
            }
        }
        return;
    }
    pack(body, left, width, 78);
}

fn modal(layer: &mut [Item], w: i32, h: i32, anchor: Option<Rect>) {
    let Some((box_item, content)) = layer.split_first_mut() else {
        return;
    };
    let old = box_item.rect;
    if old.w == 800 && (w < 824 || h < 576) {
        let outer = (w - 24).min(800);
        let x = (w - outer) / 2;
        let image_h = (h - 254).clamp(96, 372);
        let y = (h - image_h - 236).max(0) / 2;
        let mut buttons = Vec::new();
        for i in content.iter_mut() {
            let r = &mut i.rect;
            match i.kind {
                Kind::Preview | Kind::Panel => {
                    *r = Rect {
                        x: x + 60,
                        y: y + 52,
                        w: outer - 120,
                        h: image_h,
                    }
                }
                Kind::Heading => {
                    *r = Rect {
                        x: x + 14,
                        y: y + 10,
                        w: outer - 176,
                        h: 32,
                    }
                }
                Kind::Button { .. } if i.text == "×" => {
                    *r = Rect {
                        x: x + outer - 54,
                        y: y + 6,
                        w: 40,
                        h: 38,
                    }
                }
                Kind::Button { .. } if i.text == "‹" || i.text == "›" => {
                    *r = Rect {
                        x: if i.text == "‹" {
                            x + 10
                        } else {
                            x + outer - 50
                        },
                        y: y + image_h / 2 + 32,
                        w: 40,
                        h: 40,
                    }
                }
                Kind::Button { .. } if matches!(i.cmd, Some(Cmd::Screen(_))) => {
                    r.x = x + 12 + (r.x - old.x - 20);
                    r.y = y + image_h + 58;
                }
                Kind::Button { .. } => buttons.push(i),
                _ if r.y < 140 => {
                    r.x = x + outer - 154;
                    r.y = y + 16;
                }
                _ if r.y < 500 => {
                    r.x = x + 68;
                    r.y = y + image_h / 2 + 40;
                    r.w = outer - 136;
                }
                _ if r.y < 595 => {
                    r.x = x + 12;
                    r.y = y + image_h + 66;
                }
                _ => {
                    r.x = x + 12;
                    r.y = y + image_h + 192;
                    r.w = outer - 24;
                }
            }
        }
        for (index, b) in buttons.into_iter().enumerate() {
            let bw = (outer - 36) / 2;
            b.rect = Rect {
                x: x + 12 + index as i32 % 2 * (bw + 10),
                y: y + image_h + 104 + index as i32 / 2 * 44,
                w: bw,
                h: 38,
            };
        }
        box_item.rect = Rect {
            x,
            y,
            w: outer,
            h: image_h + 232,
        };
        return;
    }
    let width = old.w.min(w - 24);
    if old.w > width || old.h > h - 16 {
        let left = (w - width) / 2;
        let mut bottom = pack(content, left + 12, width - 24, 16);
        if bottom > h - 12 {
            // Preview actions remain accessible in a short window.
            for item in content.iter_mut() {
                if item.kind == Kind::Preview {
                    item.rect.h = (item.rect.h - (bottom - h + 16)).max(48);
                }
            }
            let mut y = 16;
            let mut last = -1;
            let mut end = y;
            for i in content.iter_mut() {
                if i.rect.y != last {
                    last = i.rect.y;
                    y = end;
                }
                i.rect.y = y;
                end = end.max(y + i.rect.h + 4);
            }
            bottom = end;
        }
        box_item.rect = Rect {
            x: left,
            y: 4,
            w: width,
            h: (bottom + 8).min(h - 4),
        };
        return;
    }
    let (x, y) = if let Some(r) = anchor {
        (
            r.x,
            if r.y + r.h + 6 + old.h < h {
                r.y + r.h + 6
            } else {
                r.y - old.h - 6
            },
        )
    } else {
        ((w - width) / 2, (h - old.h) / 2)
    };
    let x = x.clamp(8, (w - width - 8).max(8));
    let y = y.clamp(8, (h - old.h - 8).max(8));
    for i in layer {
        i.rect.x += x - old.x;
        i.rect.y += y - old.y;
    }
}

impl Viewport {
    pub fn layout(
        &mut self,
        layout: LayoutBox,
        items: &mut Vec<Item>,
        page: Page,
        lang: Lang,
        zoom: bool,
        focus: Option<usize>,
    ) {
        let (w, h, side) = (layout.width, layout.height, layout.side);
        let mut base = layout;
        base.width = w.max(size(page).0 - SIDE + side);
        base.height = h.max(720);
        base.arrange(items, page, lang, zoom);
        self.start = items
            .iter()
            .position(|i| i.kind == Kind::Title)
            .unwrap_or(items.len());
        self.end = items
            .iter()
            .position(|i| matches!(i.kind, Kind::Scrim | Kind::Popup))
            .unwrap_or(items.len());
        self.menu = side > 64 && w - side < 440;
        let mut nav = 0;
        let mut nav_ids = Vec::new();
        let narrow = w - side < 790;
        for (index, i) in items[..self.start].iter_mut().enumerate() {
            let r = &mut i.rect;
            if matches!(i.kind, Kind::Side { .. }) {
                nav += 1;
                nav_ids.push(index);
                continue;
            }
            if self.menu
                && !matches!(
                    i.cmd,
                    Some(Cmd::Navigation | Cmd::Minimize | Cmd::Maximize | Cmd::Close)
                )
            {
                r.x = 0;
                r.y = 0;
                r.w = 0;
                r.h = 0;
                continue;
            }
            if r.y < 60 && !matches!(i.cmd, Some(Cmd::Navigation)) && i.kind != Kind::Brand {
                if matches!(i.kind, Kind::Search { .. }) {
                    r.x = side.max(44) + 10;
                    r.w = r.w.min(w - r.x - if r.w <= 244 { 538 } else { 360 });
                } else {
                    r.x -= base.width - w;
                }
                if narrow {
                    match i.cmd {
                        Some(Cmd::Language) => {
                            r.x = w - 185;
                            r.w = 54;
                            i.text = lang.pick("VI", "EN").into();
                        }
                        Some(Cmd::Appearance) => {
                            r.x = w - 233;
                            r.w = 42;
                            i.text.clear();
                        }
                        Some(Cmd::Go(Page::Update)) => {
                            r.x = w - 277;
                            r.w = 38;
                            i.text = "↑".into();
                        }
                        Some(Cmd::Search) => {
                            r.x = side.max(44) + 10;
                            r.w = (w - 284 - r.x).max(40);
                        }
                        _ => {}
                    }
                }
            }
        }
        self.side_limit = 0;
        if self.menu || h < 720 {
            let cols = if self.menu { 2 } else { 1 };
            let cell = if self.menu { (w - 24) / 2 } else { side - 16 };
            // rows keep their size; the ones that do not fit are scrolled to
            let visible = ((h - 68) / SIDE_ROW).max(1);
            self.side_limit = ((nav + cols - 1) / cols - visible).max(0);
            if let Some(j) = focus.and_then(|f| nav_ids.iter().position(|&i| i == f)) {
                let row = j as i32 / cols;
                self.side_offset = self.side_offset.min(row).max(row + 1 - visible);
            }
            self.side_offset = self.side_offset.clamp(0, self.side_limit);
            for (j, index) in nav_ids.into_iter().enumerate() {
                let k = j as i32;
                let row = k / cols - self.side_offset;
                // a row out of sight keeps its place in the keyboard order, with no height to press or draw
                let shown = (0..visible).contains(&row);
                items[index].rect = Rect {
                    x: 8 + (k % cols) * (cell + 8),
                    y: 62 + row.clamp(0, visible - 1) * SIDE_ROW,
                    w: cell,
                    h: if shown { SIDE_ROW - 4 } else { 0 },
                };
            }
        } else {
            self.side_offset = 0;
        }
        if self.menu {
            items.truncate(self.start);
            self.end = self.start;
            self.limit = 0;
            return;
        }
        let body = &mut items[self.start..self.end];
        if w - side < size(page).0 - SIDE || (page == Page::Toolbar && !layout.wide) {
            compact(body, page, side + 16, w - side - 36);
        }
        self.limit = (body.iter().map(|i| i.rect.y + i.rect.h).max().unwrap_or(0) + 12 - h).max(0);
        if let Some(f) = focus.filter(|f| (self.start..self.end).contains(f)) {
            let r = body[f - self.start].rect;
            self.offset = self.offset.min(r.y - 74).max(r.y + r.h + 8 - h);
        }
        self.offset = self.offset.clamp(0, self.limit);
        for i in body {
            i.rect.y -= self.offset;
        }
        if let Some(index) = items.iter().rposition(|i| i.kind == Kind::Popup) {
            let anchor = items[..index]
                .iter()
                .find(|i| {
                    matches!(
                        i.kind,
                        Kind::Dropdown { open: true } | Kind::Search { active: true }
                    )
                })
                .map(|i| i.rect);
            if items[self.end].kind == Kind::Scrim {
                items[self.end].rect = Rect { x: 0, y: 0, w, h };
            }
            modal(&mut items[index..], w, h, anchor);
        }
    }
}
