//! Shared geometry for the layered window, painting, input and previews.
use super::*;

#[derive(Clone, Copy, Debug)]
pub struct LayoutBox {
    pub side: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub wide: bool,
}

impl LayoutBox {
    pub fn new(_page: Page, pixels: (i32, i32), dpi: u32, override_open: Option<bool>) -> Self {
        let (w, h) = pixels;
        let unit = dpi.max(96) as f32 / 96.;
        let logical = (w as i64 * 96 / dpi.max(96) as i64) as i32;
        let default = match logical {
            ..640 => 0,
            640..900 => 64,
            900..1200 => 200,
            _ => 232,
        };
        let side = match override_open {
            Some(true) => 232,
            Some(false) if logical < 640 => 0,
            Some(false) => 64,
            None => default,
        };
        let scale = unit;
        Self {
            side,
            width: (w as f32 / scale).round() as i32,
            height: (h as f32 / scale).round() as i32,
            scale,
            wide: logical >= 1200,
        }
    }

    pub fn arrange(self, items: &mut Vec<Item>, page: Page, _lang: Lang, zoom: bool) {
        let rail = self.side <= 64;
        let gap = self.width - self.side - (size(page).0 - SIDE);
        let shift = self.side - SIDE + gap / 2;
        let stacked = !self.wide
            && page == Page::Overview
            && items.iter().any(|i| i.cmd == Some(Cmd::Wallpaper(1)));
        let mut n = 0;
        let mut first_toggle = None;
        let mut buttons = Vec::new();
        let mut popup = false;
        let mut y = 60;
        let step = ((self.height - 64 - 4 * 16) / 18).clamp(32, 42);
        items.retain_mut(|i| {
            let r = &mut i.rect;
            match i.kind {
                Kind::Logo => return false,
                Kind::Brand => {
                    r.x = 60;
                    r.w = self.side - 64;
                    return !rail;
                }
                Kind::Group if r.x < SIDE => {
                    if rail {
                        return false;
                    }
                    r.y = y;
                    r.h = 16;
                    r.w = self.side - 24;
                    r.x = 14;
                    y += 16;
                    return true;
                }
                Kind::Side { .. } => {
                    if self.side == 0 {
                        return false;
                    }
                    *r = Rect {
                        x: 8,
                        y,
                        w: self.side - 16,
                        h: step,
                    };
                    y += step;
                    return true;
                }
                _ => {}
            }
            popup |= i.kind == Kind::Popup;
            if popup {
                r.x += shift;
                return true;
            }
            // Keep monitor previews and their links in the same grid cell.
            if stacked && (169..349).contains(&r.y) {
                if r.x >= LEFT + 370 {
                    r.y += 193;
                    r.x -= 370;
                }
                if matches!(i.kind, Kind::Screen { .. }) {
                    r.w = BODY;
                }
                if matches!(i.kind, Kind::Link) {
                    r.x = LEFT + BODY - r.w;
                }
            } else if stacked && r.y == 368 {
                r.y += 193;
            }
            r.x += shift;
            if matches!(i.cmd, Some(Cmd::Minimize | Cmd::Close)) {
                r.x = self.width - if i.cmd == Some(Cmd::Close) { 42 } else { 122 };
                r.w = 36;
            } else if matches!(i.cmd, Some(Cmd::Appearance | Cmd::Language)) && r.y < 60 {
                r.x = self.width
                    - if i.cmd == Some(Cmd::Language) {
                        222
                    } else {
                        348
                    };
            } else if matches!(i.kind, Kind::Search { .. }) {
                r.x = self.side.max(42) + 16;
                r.w = (self.width - if r.w == 244 { 536 } else { 360 } - r.x).min(r.w);
            } else if r.y < 60 && i.cmd == Some(Cmd::Go(Page::Update)) {
                r.x = self.width - 530;
            } else if self.wide
                && matches!(
                    page,
                    Page::Components
                        | Page::Performance
                        | Page::Taskbar
                        | Page::Devices
                        | Page::Clipboard
                )
                && matches!(i.kind, Kind::Toggle { .. })
            {
                let col = (self.width - self.side - 84) / 2;
                r.x = self.side + 36 + (n % 2) * (col + 12);
                r.w = col;
                r.y = *first_toggle.get_or_insert(r.y) + (n / 2) * 79;
                n += 1;
            }
            true
        });
        let mut add = |x, y, w, h, label: &str, cmd| {
            buttons.push(Item {
                rect: Rect { x, y, w, h },
                kind: Kind::Quiet,
                text: label.into(),
                sub: String::new(),
                cmd: Some(cmd),
            })
        };
        add(10, 14, 38, 40, "☰", Cmd::Navigation);
        add(
            self.width - 82,
            18,
            36,
            36,
            if zoom { "❐" } else { "□" },
            Cmd::Maximize,
        );
        items.splice(0..0, buttons);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dpi_boundaries() {
        for (w, side) in [
            (480, 0),
            (639, 0),
            (640, 64),
            (899, 64),
            (900, 200),
            (1199, 200),
            (1200, 232),
        ] {
            for factor in [1, 2] {
                for &(page, _, _) in &PAGES {
                    let layout =
                        LayoutBox::new(page, (w * factor, 720 * factor), 96 * factor as u32, None);
                    assert_eq!(layout.side, side);
                    assert_eq!(layout.width,w);
                    assert_eq!(layout.height,720);
                }
            }
        }
    }
}
