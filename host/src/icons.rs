//! The line icons of the sidebar: SVG path data on a 24 unit grid, turned into points so that any painter
//! can draw them. Only the commands these icons use: M L H V A Z, absolute or relative.

use std::f32::consts::{PI, TAU};

/// In `Page` order.
const PATHS: [&str; 17] = [
    "M3 10L12 3 21 10V21H15V14H9V21H3Z",
    "M3 3H21V21H3ZM3 17L9 11 14 16 17 13 21 17M15 8h1",
    "M3 4H7V20H3ZM10 4H14V20H10ZM17 5L21 19",
    "M3 8V3H8M16 3H21V8M21 16V21H16M8 21H3V16M8 9H16V15H8Z",
    "M2 5H22V19H2ZM6 10h1m4 0h1m4 0h1M8 15H16",
    "M3 18A10 10 0 1 1 21 18ZM12 15L17 9",
    "M2 4H22V20H2ZM2 14H22M9 17H15",
    "M3 3H10V10H3ZM14 3H21V10H14ZM3 14H10V21H3ZM14 14H21V21H14Z",
    "M2 6H10L12 8H22V20H2ZM2 11H22",
    "M3 4V10H9M4 9A9 9 0 1 1 5 18",
    "M3 7H21V17H3ZM8 7V17M16 7V17",
    "M12 3V16M6 10L12 16 18 10M3 17V21H21V17",
    "M3 7H18V17H3ZM21 10V14M7 10V14M11 10V14",
    "M12 2V14M7 9L12 14 17 9M3 13V21H21V13M7 18H17",
    "M8 4H5V21H19V4H16M8 3H16V6H8ZM8 11H16M8 15H16",
    "M2 4H22V18H2ZM5 7H11V11H5ZM13 7H19V15H13ZM5 13H11V15H5ZM8 21H16",
    "M3 4H21V20H3ZM3 9H21M12 9V20",
];

pub type Line = Vec<(f32, f32)>;

/// The icon of a sidebar row that opens a management page instead of one of `Page`.
pub fn command(cmd: crate::ui::Cmd) -> Option<Vec<Line>> {
    use crate::ui::Cmd;
    match cmd {
        // a half-filled circle and a power button, for the tray rows without a page
        Cmd::Mode => Some(parse("M12 3A9 9 0 1 1 11 3ZM12 3V21")),
        Cmd::Exit => Some(parse("M12 3V11M7 5A9 9 0 1 0 17 5")),
        Cmd::ManageApps => Some(parse("M12 2L21 7V17L12 22 3 17V7ZM3 7L12 12 21 7M12 12V22")),
        _ => None,
    }
}

pub fn lines(page: crate::ui::Page) -> Vec<Line> {
    parse(PATHS[page as usize])
}

fn parse(path: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut line: Line = Vec::new();
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    let mut command = 'M';
    let mut rest = path;
    loop {
        rest = rest.trim_start_matches([' ', ',']);
        let Some(c) = rest.chars().next() else { break };
        if c.is_ascii_alphabetic() {
            command = c;
            rest = &rest[1..];
            if c.eq_ignore_ascii_case(&'z') {
                line.push(start);
                at = start;
                out.push(std::mem::take(&mut line));
                continue;
            }
        }
        let mut number = || {
            rest = rest.trim_start_matches([' ', ',']);
            let end = rest
                .char_indices()
                .find(|&(i, c)| !(c.is_ascii_digit() || c == '.' || (c == '-' && i == 0)))
                .map_or(rest.len(), |x| x.0);
            let value: f32 = rest[..end].parse().unwrap_or(0.0);
            rest = &rest[end..];
            value
        };
        let base = if command.is_ascii_lowercase() { at } else { (0.0, 0.0) };
        match command.to_ascii_uppercase() {
            'M' => {
                if line.len() > 1 {
                    out.push(std::mem::take(&mut line));
                }
                at = (base.0 + number(), base.1 + number());
                start = at;
                line = vec![at];
                // further pairs are lines
                command = if command == 'm' { 'l' } else { 'L' };
                continue;
            }
            'L' => at = (base.0 + number(), base.1 + number()),
            'H' => at.0 = base.0 + number(),
            'V' => at.1 = base.1 + number(),
            'A' => {
                let r = number();
                let _ = (number(), number());
                let (large, sweep) = (number() != 0.0, number() != 0.0);
                let to = (base.0 + number(), base.1 + number());
                if line.is_empty() {
                    line.push(at);
                }
                arc(&mut line, at, to, r, large, sweep);
                at = to;
                continue;
            }
            _ => break,
        }
        if line.is_empty() {
            line.push(start);
        }
        line.push(at);
    }
    if line.len() > 1 {
        out.push(line);
    }
    out
}

/// A circular arc as short straight pieces (SVG end point form).
fn arc(line: &mut Line, a: (f32, f32), b: (f32, f32), r: f32, large: bool, sweep: bool) {
    let (dx, dy) = ((b.0 - a.0) / 2.0, (b.1 - a.1) / 2.0);
    let half = (dx * dx + dy * dy).sqrt();
    if half == 0.0 {
        return;
    }
    let r = r.max(half);
    let h = (r * r - half * half).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let centre = (a.0 + dx - dy / half * h, a.1 + dy + dx / half * h);
    let from = (a.1 - centre.1).atan2(a.0 - centre.0);
    let mut turn = (b.1 - centre.1).atan2(b.0 - centre.0) - from;
    if sweep && turn < 0.0 {
        turn += TAU;
    } else if !sweep && turn > 0.0 {
        turn -= TAU;
    }
    let steps = (turn.abs() / (PI / 16.0)).ceil().max(1.0) as usize;
    for i in 1..=steps {
        let angle = from + turn * i as f32 / steps as f32;
        line.push((centre.0 + r * angle.cos(), centre.1 + r * angle.sin()));
    }
    if let Some(end) = line.last_mut() {
        *end = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_parses_and_stays_on_its_grid() {
        for (page, ..) in crate::ui::PAGES {
            let lines = lines(page);
            assert!(!lines.is_empty(), "{page:?}");
            for &(x, y) in lines.iter().flatten() {
                assert!((0.0..=24.0).contains(&x) && (0.0..=24.0).contains(&y), "{page:?} {x},{y}");
            }
        }
        assert_eq!(parse("M6 10h1m4 0h1"), [vec![(6.0, 10.0), (7.0, 10.0)], vec![(11.0, 10.0), (12.0, 10.0)]]);
    }
}
