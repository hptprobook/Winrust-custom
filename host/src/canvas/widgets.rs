//! The 28 widgets: their size on the design, their name and their group in the gallery.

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
}

/// A column of the gallery.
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

    pub fn size(self) -> (f32, f32) {
        match self {
            Widget::Clock => (320.0, 150.0),
            Widget::BigClock => (560.0, 240.0),
            Widget::Calendar => (320.0, 250.0),
            Widget::World => (320.0, 160.0),
            Widget::Countdown | Widget::Stopwatch => (280.0, 150.0),
            Widget::Progress | Widget::Switches => (320.0, 92.0),
            Widget::System => (360.0, 200.0),
            Widget::History => (520.0, 200.0),
            Widget::Network => (360.0, 160.0),
            Widget::Disks => (240.0, 200.0),
            Widget::Processes => (264.0, 200.0),
            Widget::PcInfo => (300.0, 150.0),
            Widget::Battery => (280.0, 150.0),
            Widget::Fps => (256.0, 200.0),
            Widget::Todo => (320.0, 160.0),
            Widget::Pomodoro => (240.0, 220.0),
            Widget::Notes => (280.0, 170.0),
            Widget::Clipboard => (300.0, 170.0),
            Widget::Music => (376.0, 200.0),
            Widget::Wave => (504.0, 160.0),
            Widget::Album => (360.0, 420.0),
            Widget::Mixer => (300.0, 200.0),
            Widget::Photo => (320.0, 220.0),
            Widget::Launcher => (560.0, 92.0),
            Widget::Downloads => (320.0, 130.0),
            Widget::Recycle => (240.0, 130.0),
        }
    }

    pub fn group(self) -> Group {
        use Widget::*;
        match self {
            Clock | BigClock | Calendar | World | Countdown | Stopwatch | Progress => Group::Time,
            System | History | Network | Disks | Processes | PcInfo | Battery | Fps => Group::Computer,
            Todo | Pomodoro | Notes | Clipboard => Group::Work,
            Music | Wave | Album | Mixer | Photo => Group::Media,
            Switches | Launcher | Downloads | Recycle => Group::Tools,
        }
    }

    /// Added after the first Canvas.
    pub fn new_here(self) -> bool {
        use Widget::*;
        !matches!(self, Clock | BigClock | System | Battery | Mixer | Music | Album | Todo | Pomodoro | Notes | Downloads | Launcher)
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
        }
    }

    pub fn name(self, lang: Lang) -> &'static str {
        let (vi, en) = self.names();
        lang.pick(vi, en)
    }

    /// Found by either name, with or without accents.
    pub fn matches(self, query: &str) -> bool {
        let (vi, en) = self.names();
        let query = fold(query.trim());
        query.is_empty() || fold(vi).contains(&query) || fold(en).contains(&query)
    }
}

/// Lower case without Vietnamese accents.
pub fn fold(text: &str) -> String {
    const GROUPS: [(char, &str); 7] = [
        ('a', "àáảãạăằắẳẵặâầấẩẫậ"),
        ('e', "èéẻẽẹêềếểễệ"),
        ('i', "ìíỉĩị"),
        ('o', "òóỏõọôồốổỗộơờớởỡợ"),
        ('u', "ùúủũụưừứửữự"),
        ('y', "ỳýỷỹỵ"),
        ('d', "đ"),
    ];
    text.to_lowercase()
        .chars()
        // accents typed as separate marks
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| GROUPS.iter().find(|(_, all)| all.contains(c)).map_or(c, |&(plain, _)| plain))
        .collect()
}
