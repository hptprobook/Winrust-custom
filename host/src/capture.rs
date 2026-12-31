//! The choices for screenshots: which tools the toolbar shows and in what order, and the pen. They live in
//! the host's `settings.ini` and reach Flameshot with each capture.

pub struct Tool {
    pub code: &'static str,
    /// Flameshot's `CaptureTool::Type` number.
    pub id: u8,
    pub vi: &'static str,
    pub en: &'static str,
}

const fn tool(code: &'static str, id: u8, vi: &'static str, en: &'static str) -> Tool {
    Tool { code, id, vi, en }
}

/// In Flameshot's own order.
pub const TOOLS: [Tool; 21] = [
    tool("pencil", 0, "Bút chì", "Pencil"),
    tool("line", 1, "Đường kẻ", "Line"),
    tool("arrow", 2, "Mũi tên", "Arrow"),
    tool("selection", 3, "Khung rỗng", "Selection box"),
    tool("rectangle", 4, "Khối chữ nhật", "Filled box"),
    tool("circle", 5, "Hình tròn", "Circle"),
    tool("marker", 6, "Đánh dấu", "Marker"),
    tool("text", 18, "Chữ", "Text"),
    tool("counter", 19, "Số thứ tự", "Counter"),
    tool("pixelate", 15, "Làm mờ", "Pixelate"),
    tool("invert", 22, "Đảo màu", "Invert"),
    tool("move", 8, "Di chuyển vùng", "Move selection"),
    tool("undo", 9, "Hoàn tác", "Undo"),
    tool("redo", 16, "Làm lại", "Redo"),
    tool("copy", 10, "Sao chép", "Copy"),
    tool("save", 11, "Lưu", "Save"),
    tool("exit", 12, "Thoát", "Exit"),
    tool("open", 14, "Mở bằng…", "Open with…"),
    tool("pin", 17, "Ghim", "Pin"),
    tool("thicker", 20, "Tăng cỡ nét", "Thicker"),
    tool("thinner", 21, "Giảm cỡ nét", "Thinner"),
];

/// Every tool once, in the user's order, each shown or hidden.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Toolbar(pub Vec<(usize, bool)>);

impl Default for Toolbar {
    fn default() -> Self {
        Toolbar(TOOLS.iter().enumerate().map(|(i, t)| (i, t.id != 20 && t.id != 21)).collect())
    }
}

impl Toolbar {
    /// `pencil,-line,...`: a leading `-` hides. Unknown names are dropped, missing tools come last.
    pub fn parse(text: &str) -> Toolbar {
        let mut list: Vec<(usize, bool)> = Vec::new();
        for part in text.split(',').map(str::trim) {
            let (code, shown) = part.strip_prefix('-').map_or((part, true), |c| (c, false));
            if let Some(i) = TOOLS.iter().position(|t| t.code == code)
                && !list.iter().any(|e| e.0 == i)
            {
                list.push((i, shown));
            }
        }
        for entry in Toolbar::default().0 {
            if !list.iter().any(|e| e.0 == entry.0) {
                list.push(entry);
            }
        }
        Toolbar(list)
    }

    pub fn text(&self) -> String {
        self.0.iter().map(|&(i, shown)| format!("{}{}", if shown { "" } else { "-" }, TOOLS[i].code)).collect::<Vec<_>>().join(",")
    }

    /// The shown tools' numbers, for `WINAPRIL_TOOLBAR`.
    pub fn numbers(&self) -> String {
        self.0.iter().filter(|e| e.1).map(|&(i, _)| TOOLS[i].id.to_string()).collect::<Vec<_>>().join(",")
    }

    pub fn flip(&mut self, position: usize) {
        if let Some(entry) = self.0.get_mut(position) {
            entry.1 = !entry.1;
        }
    }

    /// Moves the tool at `position` one place earlier or later.
    pub fn shift(&mut self, position: usize, later: bool) {
        let other = if later { position + 1 } else { position.wrapping_sub(1) };
        if position < self.0.len() && other < self.0.len() {
            self.0.swap(position, other);
        }
    }
}

/// Ready-made pen colours, 0xRRGGBB with their names.
pub const PEN_COLORS: [(u32, &str, &str); 8] = [
    (0xFF0000, "Đỏ", "Red"),
    (0xFF8C00, "Cam", "Orange"),
    (0xFFD400, "Vàng", "Yellow"),
    (0x00B050, "Lục", "Green"),
    (0x1E6FFF, "Lam", "Blue"),
    (0x8E44AD, "Tím", "Purple"),
    (0x000000, "Đen", "Black"),
    (0xFFFFFF, "Trắng", "White"),
];
pub const MAX_THICKNESS: u8 = 50;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pen {
    pub color: u32,
    pub thickness: u8,
}

pub fn parse_color(text: &str) -> Option<u32> {
    let hex = text.trim().trim_matches('"').strip_prefix('#')?.get(..6)?;
    u32::from_str_radix(hex, 16).ok()
}

/// The pen Flameshot last used, from its `capture.ini`: it changes there when picked inside a capture.
pub fn read_pen(ini: &str) -> (Option<u32>, Option<u8>) {
    let (mut color, mut thickness, mut general) = (None, None, true);
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[General]";
            continue;
        }
        match line.split_once('=') {
            Some(("drawColor", v)) if general => color = parse_color(v),
            Some(("drawThickness", v)) if general => thickness = v.trim().parse::<u32>().ok().map(|n| n.clamp(1, MAX_THICKNESS as u32) as u8),
            _ => {}
        }
    }
    (color, thickness)
}

/// The settings after a capture that was started with `sent`: only what was changed inside it is taken.
pub fn adopt(current: Pen, sent: Pen, ini: &str) -> Pen {
    let (color, thickness) = read_pen(ini);
    Pen {
        color: color.filter(|&c| c != sent.color).unwrap_or(current.color),
        thickness: thickness.filter(|&t| t != sent.thickness).unwrap_or(current.thickness),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toolbar_keeps_order_and_hidden_tools() {
        let mut bar = Toolbar::default();
        assert_eq!(Toolbar::parse(""), bar);
        assert!(!bar.numbers().contains("20") && !bar.numbers().contains("21"));
        bar.shift(1, false);
        bar.flip(2);
        bar.shift(0, false); // already first
        bar.shift(20, true); // already last
        assert!(bar.numbers().starts_with("1,0,3,"), "{}", bar.numbers());
        assert_eq!(Toolbar::parse(&bar.text()), bar);
        let partial = Toolbar::parse("pin,-copy,nonsense,pin");
        assert_eq!(partial.0.len(), TOOLS.len());
        assert!(partial.text().starts_with("pin,-copy,pencil"));
    }

    #[test]
    fn a_pen_picked_inside_a_capture_is_adopted() {
        let sent = Pen { color: 0xFF0000, thickness: 3 };
        let ini = "[General]\r\ndrawColor=#00b050\r\ndrawThickness=3\r\n[Shortcuts]\r\ndrawThickness=9\r\n";
        // the panel changed the thickness while the capture ran: that stays
        let now = Pen { thickness: 8, ..sent };
        assert_eq!(adopt(now, sent, ini), Pen { color: 0x00B050, thickness: 8 });
        assert_eq!(adopt(now, sent, ""), now);
        assert_eq!(read_pen("drawColor=#ff8c0080\ndrawThickness=900"), (Some(0xFF8C00), Some(50)));
    }
}
