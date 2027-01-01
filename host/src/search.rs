//! "Tìm cài đặt": finds the page that holds a setting, with or without Vietnamese marks.

use crate::{
    text::Lang,
    ui::{PAGES, Page},
};

/// Words found on each page besides its name, both languages.
const WORDS: [(Page, &str); 17] = [
    (Page::Overview, "xem desktop show desktop"),
    (Page::Wallpaper, "hình nền màn hình video âm lượng trong suốt đồng bộ trải dài nhận diện wallpaper display volume transparency span identify"),
    (Page::Library, "thêm ảnh video thư viện add picture library"),
    (Page::Capture, "chụp vùng toàn màn hình bút màu độ dày thư mục lưu capture pen color thickness save folder"),
    (Page::Shortcuts, "phím tắt hotkey keyboard shortcut"),
    (Page::Performance, "pin tiết kiệm toàn màn hình tạm dừng battery saver full screen pause"),
    (Page::Taskbar, "thanh tác vụ start nổi căn trái taskbar floating aligned left"),
    (Page::Components, "thành phần windows khởi động cùng windows autostart restart settings file quản lý gỡ ứng dụng apps uninstall"),
    (Page::Explorer, "quản lý tệp file manager"),
    (Page::Recovery, "khôi phục trở về windows restore recovery"),
    (Page::Toolbar, "nút công cụ chụp toolbar buttons tools"),
    (Page::Update, "cập nhật phiên bản update version"),
    (Page::Devices, "pin thiết bị không dây chuột bàn phím tai nghe tay cầm wireless device battery mouse keyboard headset"),
    (Page::Downloads, "tải xuống hàng đợi video lịch sử downloads queue history bandwidth chrome edge trình duyệt tiện ích mở rộng browser extension"),
    (Page::Clipboard, "lịch sử sao chép dán ghim ứng dụng loại trừ clipboard history copy paste pin exclude win+v"),
    (Page::Canvas, "canvas màn hình phụ thứ hai tiện ích widget bảng đồng hồ nhạc âm lượng ghi chú việc pomodoro second screen monitor widgets dashboard clock music notes"),
    (Page::Tools, "cửa sổ vùng chia màn hình bố cục shift biểu tượng chủ đề thư mục window manager zones snap layout icons theme shortcut"),
];

/// Lower case without Vietnamese marks.
pub fn fold(text: &str) -> String {
    const MARKED: [(char, &str); 7] = [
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
        // combining marks from decomposed input
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| MARKED.iter().find(|m| m.1.contains(c)).map_or(c, |m| m.0))
        .collect()
}

/// Pages matching every word typed; name matches first. Nothing typed lists nothing.
pub fn find(lang: Lang, query: &str) -> Vec<(Page, &'static str)> {
    let query = fold(query);
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(bool, Page, &'static str)> = PAGES
        .iter()
        .filter_map(|&(page, vi, en)| {
            let name = fold(&format!("{vi} {en}"));
            let more = WORDS.iter().find(|w| w.0 == page).map_or(String::new(), |w| fold(w.1));
            let all = |in_more: bool| words.iter().all(|w| name.contains(w) || (in_more && more.contains(w)));
            all(true).then(|| (!all(false), page, lang.pick(vi, en)))
        })
        .collect();
    found.sort_by_key(|x| x.0);
    found.into_iter().map(|x| (x.1, x.2)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pages_without_marks_and_by_setting_name() {
        assert_eq!(find(Lang::Vi, "hinh nen")[0], (Page::Wallpaper, "Hình nền"));
        assert_eq!(find(Lang::En, "volume")[0], (Page::Wallpaper, "Wallpaper"));
        assert!(find(Lang::Vi, "").is_empty() && find(Lang::Vi, "zzz").is_empty());
    }
}
