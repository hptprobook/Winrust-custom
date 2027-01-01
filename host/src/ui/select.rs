//! The panel's own closed list: a field with the value in use, and the options in a box under it. Every choice
//! from a few values goes through here, so they all look and behave the same.

use super::*;
use crate::library::Action;

/// A closed list of the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    Layout,
    Layer,
    Filter,
    Density,
    /// Which kind of download the list shows.
    Kind,
    /// The quality a video is downloaded in when none was picked.
    VideoQuality,
    /// A saved window layout.
    ZoneLayout,
    /// The icon theme shown.
    IconTheme,
}

const ROW: i32 = 38;
const MIN_WIDTH: i32 = 180;

/// Each option: its name, whether it is the one in use, and what picking it does.
fn options(v: &View, list: List) -> Vec<(String, bool, Cmd)> {
    use super::tools::Tool;
    let lang = v.settings.language;
    let grid = &v.library.grid;
    let fixed: Vec<(&'static str, bool, Cmd)> = match list {
        List::ZoneLayout => {
            let t = &v.tools;
            return t.layouts.iter().enumerate().map(|(i, name)| (name.clone(), *name == t.name, Cmd::Tool(Tool::Pick(i)))).collect();
        }
        List::IconTheme => crate::artwork::THEMES.iter().enumerate().map(|(i, name)| (*name, i == v.tools.theme, Cmd::Tool(Tool::Theme(i)))).collect(),
        List::Layout => [Layout::Each, Layout::Sync, Layout::Span].map(|l| (wallpaper::layout_name(l, lang), l == v.wall.layout, Cmd::Layout(l))).into(),
        List::Layer => {
            let used = v.layer.unwrap_or(Target::Windows);
            [Target::Windows, Target::WinApril].map(|t| (wallpaper::layer_name(t, lang), t == used, Cmd::Layer(t))).into()
        }
        List::Filter => [0, 1, 2].map(|f| (filter_name(f, lang), f == grid.filter, Cmd::Library(Action::Filter(f)))).into(),
        List::Density => DENSITIES.map(|d| (density_name(d, lang), d == grid.density, Cmd::Library(Action::Density(d)))).into(),
        List::Kind => (0..=crate::downloads::names::CATEGORIES.len())
            .map(|k| (downloads::kind_name(k, lang), k == v.downloads.filter, Cmd::Downloads(crate::downloads::Action::Filter(k))))
            .collect(),
        List::VideoQuality => (0..crate::downloads::video::QUALITIES.len())
            .map(|q| {
                let on = crate::downloads::video::QUALITIES[q] == v.downloads.queue.quality();
                (downloads::quality_name(q, lang), on, Cmd::Downloads(crate::downloads::Action::VideoQuality(q)))
            })
            .collect(),
    };
    fixed.into_iter().map(|(name, on, cmd)| (name.to_string(), on, cmd)).collect()
}

/// The closed list on a page.
pub(super) fn field(b: &mut Builder, v: &View, list: List, rect: Rect) {
    let text = options(v, list).into_iter().find(|o| o.1).map_or_else(String::new, |o| o.0);
    let open = v.popup == Popup::Select(list);
    b.push(rect.x, rect.y, rect.w, rect.h, Kind::Dropdown { open }, text, String::new(), Some(Cmd::List(list)));
}

/// The open list: under its field, or above it at the foot of the window. Nothing when the page has no such field.
pub(super) fn open(b: &mut Builder, v: &View, list: List) {
    let Some(field) = b.items.iter().find(|i| i.cmd == Some(Cmd::List(list))).map(|i| i.rect) else { return };
    let options = options(v, list);
    let height = options.len() as i32 * ROW + 14;
    let width = field.w.max(MIN_WIDTH);
    let x = field.x.min(WIDTH - width - 8);
    let below = field.y + field.h + 6;
    let y = if below + height <= HEIGHT { below } else { field.y - 6 - height };
    b.push(x, y, width, height, Kind::Popup, String::new(), String::new(), None);
    for (i, (name, on, cmd)) in options.into_iter().enumerate() {
        b.push(x + 8, y + 8 + i as i32 * ROW, width - 16, ROW - 2, Kind::Option { on }, name, String::new(), Some(cmd));
    }
}
