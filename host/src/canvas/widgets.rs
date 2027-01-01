//! The widgets: the tile sizes each one offers, their name and their group in the library.

use crate::text::Lang;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Widget {
    Clock,
    BigClock,
    Calendar,
    World,
    Countdown,
    Stopwatch,
    Progress,
    System,
    History,
    Network,
    Disks,
    Processes,
    PcInfo,
    Battery,
    Fps,
    Todo,
    Pomodoro,
    Notes,
    Clipboard,
    Music,
    Wave,
    Album,
    Mixer,
    Photo,
    Switches,
    Launcher,
    Downloads,
    Recycle,
    /// One the user made: a shortcut, a text, an image or a number from a file.
    Custom,
}

/// A part of the library.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Time,
    Computer,
    Work,
    Media,
    Tools,
}

impl Group {
    pub const ALL: [Group; 5] = [Group::Time, Group::Computer, Group::Work, Group::Media, Group::Tools];

    pub fn name(self, lang: Lang) -> &'static str {
        let (vi, en) = match self {
            Group::Time => ("Thời gian", "Time"),
            Group::Computer => ("Hệ thống", "System"),
            Group::Work => ("Công việc", "Work"),
            Group::Media => ("Media", "Media"),
            Group::Tools => ("Tiện ích", "Tools"),
        };
        lang.pick(vi, en)
    }
}

impl Widget {
    pub const ALL: [Widget; 28] = [
        Widget::Clock,
        Widget::BigClock,
        Widget::Calendar,
        Widget::World,
        Widget::Countdown,
        Widget::Stopwatch,
        Widget::Progress,
        Widget::System,
        Widget::History,
        Widget::Network,
        Widget::Disks,
        Widget::Processes,
        Widget::PcInfo,
        Widget::Battery,
        Widget::Fps,
        Widget::Todo,
        Widget::Pomodoro,
        Widget::Notes,
        Widget::Clipboard,
        Widget::Music,
        Widget::Wave,
        Widget::Album,
        Widget::Mixer,
        Widget::Photo,
        Widget::Switches,
        Widget::Launcher,
        Widget::Downloads,
        Widget::Recycle,
    ];

    /// Columns by rows of the grid this widget can take, the first one is the one it is added with.
    pub fn sizes(self) -> &'static [(u8, u8)] {
        use Widget::*;
        match self {
            Clock => &[(3, 3), (3, 2), (4, 3), (2, 2), (3, 4)],
            BigClock => &[(6, 4), (8, 4), (6, 3)],
            Calendar => &[(3, 3), (3, 4), (4, 4)],
            World => &[(4, 3), (3, 3)],
            Countdown => &[(3, 2), (2, 2), (4, 3)],
            Stopwatch => &[(3, 2), (4, 3)],
            Progress => &[(3, 3), (3, 2)],
            System => &[(3, 4), (3, 6), (6, 3), (6, 2)],
            History => &[(3, 2), (6, 2), (6, 3)],
            Network => &[(3, 2), (3, 3), (4, 2)],
            Disks => &[(3, 3), (3, 2), (4, 3)],
            Processes => &[(3, 2), (3, 3), (3, 5), (4, 3)],
            PcInfo => &[(3, 2), (3, 3), (4, 3)],
            Battery => &[(3, 2), (3, 3), (2, 2)],
            Fps => &[(6, 4), (6, 3), (4, 3), (3, 2)],
            Todo => &[(3, 3), (3, 5), (4, 4)],
            Pomodoro => &[(3, 3), (3, 2), (2, 2)],
            Notes => &[(3, 3), (4, 3), (3, 2)],
            Clipboard => &[(3, 3), (4, 3), (3, 2)],
            Music => &[(6, 2), (4, 2), (7, 2), (6, 3)],
            Wave => &[(6, 2), (7, 3), (3, 2)],
            Album => &[(3, 4), (4, 5), (5, 8), (2, 3)],
            Mixer => &[(3, 3), (3, 4), (4, 3)],
            Photo => &[(4, 3), (3, 3), (6, 4), (4, 5)],
            Switches => &[(3, 2), (2, 2), (4, 1), (6, 1)],
            Launcher => &[(3, 2), (3, 3), (6, 1), (2, 3)],
            Downloads => &[(3, 2), (3, 3), (4, 2)],
            Recycle => &[(2, 2), (3, 2)],
            Custom => &[(2, 2), (2, 1), (3, 2), (3, 3), (4, 3), (6, 4)],
        }
    }

    pub fn group(self) -> Group {
        use Widget::*;
        match self {
            Clock | BigClock | Calendar | World | Countdown | Stopwatch | Progress => Group::Time,
            System | History | Network | Disks | Processes | PcInfo | Battery | Fps => Group::Computer,
            Todo | Pomodoro | Notes | Clipboard => Group::Work,
            Music | Wave | Album | Mixer | Photo => Group::Media,
            Switches | Launcher | Downloads | Recycle | Custom => Group::Tools,
        }
    }

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Widget::Clock => ("Đồng hồ", "Clock"),
            Widget::BigClock => ("Đồng hồ lớn", "Big clock"),
            Widget::Calendar => ("Lịch tháng", "Calendar"),
            Widget::World => ("Giờ thế giới", "World clock"),
            Widget::Countdown => ("Đếm ngược", "Countdown"),
            Widget::Stopwatch => ("Bấm giờ", "Stopwatch"),
            Widget::Progress => ("Tiến độ thời gian", "Time progress"),
            Widget::System => ("Máy tính", "Computer"),
            Widget::History => ("Biểu đồ CPU/RAM", "CPU/RAM chart"),
            Widget::Network => ("Mạng", "Network"),
            Widget::Disks => ("Ổ đĩa", "Disks"),
            Widget::Processes => ("Tiến trình nặng", "Top processes"),
            Widget::PcInfo => ("Thông tin máy", "This computer"),
            Widget::Battery => ("Pin thiết bị", "Device batteries"),
            Widget::Fps => ("FPS trong game", "Game FPS"),
            Widget::Todo => ("Việc hôm nay", "Today"),
            Widget::Pomodoro => ("Pomodoro", "Pomodoro"),
            Widget::Notes => ("Ghi chú", "Notes"),
            Widget::Clipboard => ("Bộ nhớ tạm", "Clipboard"),
            Widget::Music => ("Đang phát", "Now playing"),
            Widget::Wave => ("Sóng âm", "Sound wave"),
            Widget::Album => ("Album lớn", "Large album"),
            Widget::Mixer => ("Âm lượng", "Volume"),
            Widget::Photo => ("Khung ảnh", "Photo frame"),
            Widget::Switches => ("Công tắc nhanh", "Quick switches"),
            Widget::Launcher => ("Mở nhanh", "Launcher"),
            Widget::Downloads => ("Tải xuống", "Downloads"),
            Widget::Recycle => ("Thùng rác", "Recycle bin"),
            Widget::Custom => ("Tự tạo", "Your own"),
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        let (vi, en) = self.names();
        lang.pick(vi, en)
    }
}
