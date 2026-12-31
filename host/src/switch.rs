//! The decisions of a display switch: which monitor, which requests to try, whether Windows
//! did what was asked, and what to tell the user when it did not. No Windows calls here.
use crate::{
    profiles::{Mode, Screen},
    text::Lang,
};

/// DISPLAYCONFIG_SCALING values.
pub const IDENTITY: i32 = 1;
pub const PREFERRED: i32 = 128;

/// The part of a display id that survives a reboot: the adapter LUID after '|' does not.
pub fn device(id: &str) -> &str {
    id.split('|').next().unwrap_or_default()
}

/// The saved monitor among the connected ones: the exact id, else its device path.
pub fn find(screens: &[Screen], id: &str) -> Result<usize, Stage> {
    if let Some(i) = screens.iter().position(|s| s.id == id) {
        return Ok(i);
    }
    let mut same = screens.iter().enumerate().filter(|(_, s)| !id.is_empty() && device(&s.id) == device(id));
    match (same.next(), same.next()) {
        (Some((i, _)), None) => Ok(i),
        (Some(_), Some(_)) => Err(Stage::Ambiguous),
        _ => Err(Stage::Missing),
    }
}

/// The same monitor showing the same picture. Windows may report a refresh rate as another
/// fraction, move displays to keep them touching, and pick another scaling: none of that counts.
fn same_screen(a: &Screen, b: &Screen) -> bool {
    device(&a.id) == device(&b.id) && a.rotation == b.rotation && a.mode.same_timing(&b.mode)
}

pub fn same_screens(a: &[Screen], b: &[Screen]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same_screen(a, b))
}

/// Whether the displays show what was asked. A lower refresh rate is never accepted.
pub fn reached(wanted: &[Screen], actual: &[Screen], index: usize) -> Result<(), Stage> {
    if same_screens(wanted, actual) {
        return Ok(());
    }
    match (wanted.get(index), actual.get(index)) {
        (Some(w), Some(a)) if device(&w.id) == device(&a.id) && !w.mode.same_timing(&a.mode) => {
            Err(Stage::Mismatch(a.mode.clone()))
        }
        _ => Err(Stage::Changed),
    }
}

/// One way of asking Windows for a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// Keep the signal the monitor receives now and let the GPU scale the picture into it.
    /// Otherwise Windows looks for a timing of the asked size.
    pub keep_signal: bool,
    pub scaling: i32,
    /// SDC_ALLOW_CHANGES: the result is checked afterwards, so Windows may complete the request.
    pub allow_changes: bool,
}

/// Strictest first. Keeping the signal is only possible when the refresh rate does not change
/// and the picture fits into it.
pub fn attempts(mode: &Mode, scaling: i32, signal: (u32, u32), rate: &Mode) -> Vec<Attempt> {
    let mut list = vec![
        Attempt { keep_signal: false, scaling, allow_changes: false },
        Attempt { keep_signal: false, scaling, allow_changes: true },
    ];
    let same_rate = Mode { w: rate.w, h: rate.h, ..mode.clone() }.same_timing(rate);
    if same_rate && mode.w <= signal.0 && mode.h <= signal.1 {
        // "identity" forbids any scaling, so a smaller picture needs another choice
        let scaling = if scaling == IDENTITY { PREFERRED } else { scaling };
        list.push(Attempt { keep_signal: true, scaling, allow_changes: true });
    }
    list.push(Attempt { keep_signal: false, scaling: PREFERRED, allow_changes: true });
    list.dedup();
    list
}

/// Where a switch stopped. Numbers are the codes Windows returned.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// A game mode is already on.
    Active,
    Journal,
    Query(&'static str, u32),
    Missing,
    Ambiguous,
    Modes,
    Unsupported(Mode),
    /// The display already shows the mode.
    Same,
    Declined,
    Unsaved(i32),
    Rejected(Vec<i32>),
    Guard(i32),
    Changed,
    Apply(Vec<i32>),
    Mismatch(Mode),
    /// The switch failed and the old mode could not be put back.
    Stuck(Box<Stage>),
}

fn codes(list: &[i32]) -> String {
    list.iter().map(i32::to_string).collect::<Vec<_>>().join(", ")
}

impl Stage {
    /// Worth a warning; the others only need a line on the page.
    pub fn is_error(&self) -> bool {
        !matches!(self, Stage::Same | Stage::Declined)
    }

    pub fn message(&self, l: Lang) -> String {
        let t = |vi: &'static str, en: &'static str| l.pick(vi, en);
        match self {
            Stage::Active => t("Một chế độ game đang bật. Bấm Khôi phục ban đầu rồi áp dụng lại.", "A game mode is on. Restore first, then apply.").into(),
            Stage::Journal => t("Tệp khôi phục cũ bị hỏng và không xoá được: %APPDATA%\\WinApril\\display-session.json", "The old recovery file is damaged and cannot be removed: %APPDATA%\\WinApril\\display-session.json").into(),
            Stage::Query(call, code) => format!("{} ({call} {code})", t("Windows không trả lời cấu hình màn hình", "Windows did not report the displays")),
            Stage::Missing => t("Không thấy màn hình đã lưu. Chọn màn hình rồi Lưu cấu hình lại.", "The saved monitor is not connected. Choose a monitor and save the profile again.").into(),
            Stage::Ambiguous => t("Có hai màn hình giống nhau. Chọn màn hình rồi Lưu cấu hình lại.", "Two monitors match. Choose a monitor and save the profile again.").into(),
            Stage::Modes => t("Không đọc được danh sách chế độ của card đồ hoạ (DXGI).", "Cannot read the mode list of the graphics card (DXGI).").into(),
            Stage::Unsupported(m) => format!("{}: {} × {} {}", t("Màn hình không báo hỗ trợ chế độ này", "The monitor does not report this mode"), m.w, m.h, m.hz()),
            Stage::Same => t("Màn hình đang dùng đúng chế độ này.", "The display already uses this mode.").into(),
            Stage::Declined => t("Đã huỷ, không đổi gì.", "Cancelled, nothing changed.").into(),
            Stage::Unsaved(code) => format!("{} (OS {code})", t("Không ghi được tệp khôi phục nên không đổi", "Cannot write the recovery file, so nothing was changed")),
            Stage::Rejected(c) => format!("{} (SetDisplayConfig {}). {}", t("Windows từ chối chế độ này khi kiểm tra", "Windows rejected the mode on validation"), codes(c), t("Bật co giãn bằng GPU trong phần mềm card đồ hoạ rồi thử lại.", "Turn on GPU scaling in the graphics software and retry.")),
            Stage::Guard(code) => format!("{} (OS {code})", t("Không khởi động được tiến trình tự hoàn tác nên không đổi", "The auto-revert guard did not start, so nothing was changed")),
            Stage::Changed => t("Cấu hình màn hình thay đổi giữa chừng. Bấm Quét lại rồi thử lại.", "The displays changed meanwhile. Rescan and retry.").into(),
            Stage::Apply(c) => format!("{} (SetDisplayConfig {})", t("Windows không áp dụng được chế độ đã kiểm tra", "Windows could not apply the validated mode"), codes(c)),
            Stage::Mismatch(m) => format!("{} {} × {} {}. {}", t("Windows đổi sang", "Windows switched to"), m.w, m.h, m.hz(), t("Khác chế độ đã lưu nên đã hoàn tác.", "Not the saved mode, so it was reverted.")),
            Stage::Stuck(why) => format!("{} {}", why.message(l), t("Chưa hoàn tác được: mở Cài đặt Windows > Màn hình để đặt lại.", "Could not revert: set the mode in Windows Settings > Display.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Journal;

    fn mode(w: u32, h: u32, n: u32, d: u32) -> Mode {
        Mode { w, h, n, d }
    }
    /// The reported case: DISPLAY1 at 1920 × 1080 239.998 Hz, profile 1280 × 960 239.998 Hz.
    fn screen(path: &str, m: Mode) -> Screen {
        Screen { id: format!("{path}|0:1:1"), name: r"\\.\DISPLAY1".into(), scaling: IDENTITY, rotation: 1, mode: m, ..Default::default() }
    }
    fn native() -> Mode {
        mode(1920, 1080, 239_998, 1000)
    }
    fn game() -> Mode {
        mode(1280, 960, 239_998, 1000)
    }

    #[test]
    fn the_reported_switch_tolerates_how_windows_reports_it() {
        let wanted = [screen("a", game()), screen("b", native())];
        let mut actual = wanted.clone();
        // another fraction for the same rate, another scaling, the second screen moved closer
        actual[0].mode = mode(1280, 960, 575_995, 2400);
        actual[0].scaling = 3;
        actual[1].x = 1280;
        assert_eq!(reached(&wanted, &actual, 0), Ok(()));
    }

    #[test]
    fn a_lower_rate_or_another_size_is_not_accepted() {
        let wanted = [screen("a", game())];
        for got in [mode(1280, 960, 60, 1), mode(1280, 960, 239_760, 1000), native()] {
            assert_eq!(reached(&wanted, &[screen("a", got.clone())], 0), Err(Stage::Mismatch(got)));
        }
        assert_eq!(reached(&wanted, &[screen("b", game())], 0), Err(Stage::Changed));
        assert_eq!(reached(&wanted, &[], 0), Err(Stage::Changed));
        let two = [screen("a", game()), screen("b", native())];
        let mut other = two.clone();
        other[1].mode = mode(800, 600, 60, 1);
        assert_eq!(reached(&two, &other, 0), Err(Stage::Changed));
    }

    #[test]
    fn identity_scaling_still_leaves_a_way_to_a_smaller_picture() {
        let list = attempts(&game(), IDENTITY, (1920, 1080), &native());
        assert_eq!(list[0], Attempt { keep_signal: false, scaling: IDENTITY, allow_changes: false });
        assert!(list.contains(&Attempt { keep_signal: true, scaling: PREFERRED, allow_changes: true }));
        // the signal is kept only at the same refresh rate and when the picture fits
        assert!(!attempts(&mode(1280, 960, 60, 1), 3, (1920, 1080), &native()).iter().any(|a| a.keep_signal));
        assert!(!attempts(&mode(2560, 1440, 239_998, 1000), 3, (1920, 1080), &native()).iter().any(|a| a.keep_signal));
    }

    #[test]
    fn the_saved_monitor_is_found_after_a_reboot() {
        let screens = [screen("a", native()), screen("b", native())];
        assert_eq!(find(&screens, "b|0:9:9"), Ok(1));
        assert_eq!(find(&screens, "c|0:1:1"), Err(Stage::Missing));
        assert_eq!(find(&screens, ""), Err(Stage::Missing));
        let twins = [screen("a", native()), screen("a", native())];
        assert_eq!(find(&twins, "a|0:9:9"), Err(Stage::Ambiguous));
    }

    #[test]
    fn recovery_accepts_the_same_mode_reported_differently() {
        let j = Journal::prepare(vec![screen("a", native())], 0, game(), &[game()], "t".into()).unwrap();
        let mut now = j.after.clone();
        now[0].mode = mode(1280, 960, 575_995, 2400);
        now[0].scaling = 3;
        assert_eq!(j.restore(&now), Some(&native()));
        now[0].mode = mode(1280, 960, 60, 1);
        assert_eq!(j.restore(&now), None);
    }

    #[test]
    fn every_failure_says_where_and_with_which_code() {
        let text = Stage::Rejected(vec![1610, 87]).message(Lang::Vi);
        assert!(text.contains("SetDisplayConfig 1610, 87"), "{text}");
        assert!(Stage::Query("QueryDisplayConfig", 31).message(Lang::En).contains("QueryDisplayConfig 31"));
        assert!(Stage::Stuck(Box::new(Stage::Apply(vec![5]))).message(Lang::En).contains("Could not revert"));
        assert!(!Stage::Same.is_error() && Stage::Active.is_error());
    }
}
