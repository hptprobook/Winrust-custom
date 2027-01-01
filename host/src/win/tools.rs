use super::*;

// Resolve the current console capture device on every press. No recording stream is opened.
pub(super) fn microphone(hwnd: HWND) {
    use windows::Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, *},
        System::Com::*,
    };
    let lang = with(|s| s.settings.language).unwrap_or_default();
    let result = unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = (|| -> windows::core::Result<bool> {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = en.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let mic: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            mic.SetMute(!mic.GetMute()?.as_bool(), std::ptr::null())?;
            Ok(mic.GetMute()?.as_bool())
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    };
    let text = match result {
        Ok(true) => lang.pick("Đã tắt mic mặc định", "Default microphone muted"),
        Ok(false) => lang.pick("Đã bật mic mặc định", "Default microphone unmuted"),
        Err(_) => lang.pick("Không điều khiển được mic mặc định", "Default microphone unavailable"),
    };
    unsafe { tray(hwnd, NIM_MODIFY, Some(text)) };
}

mod icons;
mod layout;
mod shell;
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};
use winapril::{
    artwork,
    ui::{Entry, Tool, ToolsView},
};

/// What the Window Manager & Icons page holds between two refreshes.
#[derive(Default)]
struct Model {
    view: ToolsView,
    /// The chosen artwork: folder, text file, Start.
    images: Vec<PathBuf>,
    /// The accent the built-in artwork was drawn with.
    accent: Option<u32>,
    loaded: bool,
}
thread_local! {
    static MODEL: RefCell<Model> = RefCell::new(Model::default());
    /// The user closed a picker or said no: nothing failed.
    static CANCELLED: Cell<bool> = const { Cell::new(false) };
}

fn cancelled<T>(value: Option<T>) -> Option<T> {
    if value.is_none() {
        CANCELLED.set(true);
    }
    value
}

fn confirm(h: HWND, text: &str) -> bool {
    let yes = unsafe { MessageBoxW(h, wide(text).as_ptr(), wide("WinApril").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES };
    cancelled(yes.then_some(())).is_some()
}

/// For the overview, without loading the whole page.
pub(super) fn zones_on() -> bool {
    layout::Layouts::read().is_ok_and(|db| db.active.is_some())
}

/// The layouts on disk into the view; the edited name and rule stay.
fn reload(m: &mut Model, lang: Lang) {
    match layout::Layouts::read() {
        Ok(db) => {
            m.view.layouts = db.layouts.keys().cloned().collect();
            m.view.zones_on = db.active.is_some();
            if !m.loaded {
                m.view.name = db.active.clone().unwrap_or_else(|| lang.pick("Làm việc", "Work").into());
                m.view.rule = db.layouts.get(&m.view.name).cloned().unwrap_or_else(|| "0,0,50,100;50,0,50,100".into());
            }
        }
        Err(error) => {
            m.view.failed = true;
            m.view.status = format!("{} {error}", lang.pick("Không đọc được zones.json:", "Cannot read zones.json:"));
        }
    }
    m.loaded = true;
}

fn preview_paths(images: &[PathBuf]) -> Vec<String> {
    images.iter().map(|p| p.with_extension("png").display().to_string()).collect()
}

/// For the page, drawn again when the accent colour changes.
pub(super) fn view(lang: Lang, accent: u32) -> ToolsView {
    MODEL.with_borrow_mut(|m| {
        if !m.loaded {
            reload(m, lang);
        }
        if m.accent != Some(accent) && m.view.theme < artwork::THEMES.len() {
            m.accent = Some(accent);
            match icons::preview(m.view.theme, accent) {
                Some(images) => m.images = images,
                None => {
                    m.images.clear();
                    m.view.failed = true;
                    m.view.status = lang.pick("Không vẽ được bản xem trước. Kiểm tra dung lượng đĩa.", "Cannot draw the preview. Check free disk space.").into();
                }
            }
            m.view.previews = preview_paths(&m.images);
        }
        m.view.clone()
    })
}

/// The line typed for the layout's name or zones.
pub(super) fn typed(entry: Entry, text: &str, lang: Lang) {
    let text = text.trim();
    MODEL.with_borrow_mut(|m| {
        m.view.status.clear();
        m.view.failed = false;
        match entry {
            Entry::LayoutName if !text.is_empty() && text.chars().count() <= 40 => {
                m.view.name = text.into();
                if let Ok(db) = layout::Layouts::read()
                    && let Some(rule) = db.layouts.get(text)
                {
                    m.view.rule = rule.clone();
                }
            }
            Entry::LayoutName => {
                m.view.failed = true;
                m.view.status = lang.pick("Tên bố cục cần từ 1 đến 40 ký tự.", "A layout name has 1 to 40 characters.").into();
            }
            Entry::LayoutRule => {
                m.view.rule = text.into();
                if winapril::zones::parse(text).is_none() {
                    m.view.failed = true;
                    m.view.status = bad_rule(lang);
                }
            }
            _ => {}
        }
    });
}

fn bad_rule(lang: Lang) -> String {
    lang.pick("Các vùng chưa đúng: mỗi vùng là x,y,rộng,cao trong khoảng 0–100, ngăn bằng dấu ;", "Invalid zones: each is x,y,width,height within 0–100, separated by ;").into()
}

/// One press on the page. Pickers and questions run without a borrow: their message loops reach the panel.
pub(super) fn command(h: HWND, tool: Tool, lang: Lang, accent: u32) {
    let (name, rule, zone, images) = MODEL.with_borrow(|m| (m.view.name.clone(), m.view.rule.clone(), m.view.zone, m.images.clone()));
    let t = |vi: &'static str, en: &'static str| lang.pick(vi, en).to_string();
    CANCELLED.set(false);
    let report: Option<Result<String, String>> = match tool {
        Tool::Name | Tool::Rule => None,
        Tool::Pick(i) => {
            MODEL.with_borrow_mut(|m| {
                if let Ok(db) = layout::Layouts::read()
                    && let Some((name, rule)) = db.layouts.iter().nth(i)
                {
                    (m.view.name, m.view.rule) = (name.clone(), rule.clone());
                }
            });
            Some(Ok(String::new()))
        }
        Tool::Zone(up) => {
            let count = winapril::zones::parse(&rule).map_or(1, |z| z.len());
            MODEL.with_borrow_mut(|m| m.view.zone = if up { (zone + 1).min(count - 1) } else { zone.saturating_sub(1).min(count - 1) });
            None
        }
        Tool::Theme(theme) => {
            MODEL.with_borrow_mut(|m| (m.view.theme, m.accent) = (theme, None));
            view(lang, accent);
            Some(Ok(t("Chỉ xem trước. Bấm Áp dụng chủ đề để dùng.", "Preview only. Press Apply theme to use it.")))
        }
        Tool::Import => {
            let path = sys::pick_file(h, &t("Chọn ảnh vuông", "Select square artwork"), "PNG, SVG, ICO|*.png;*.svg;*.ico");
            path.map(|path| match icons::custom(PathBuf::from(path).as_path()) {
                Some(images) => {
                    MODEL.with_borrow_mut(|m| {
                        m.view.previews = preview_paths(&images);
                        m.images = images;
                        m.view.theme = usize::MAX;
                    });
                    Ok(t("Chỉ xem trước. Bấm Áp dụng chủ đề để dùng.", "Preview only. Press Apply theme to use it."))
                }
                None => Err(t(
                    "Không nhập được: cần tệp PNG, SVG hoặc ICO dưới 4 MB trên ổ đĩa trong máy.",
                    "Cannot import: use a PNG, SVG or ICO under 4 MB on a local drive.",
                )),
            })
        }
        Tool::Save => Some(match layout::Layouts::read().ok().and_then(|mut db| db.change(110, &name, &rule)) {
            Some(_) => Ok(t("Đã bật vùng. Giữ Shift khi kéo cửa sổ.", "Zones on. Hold Shift while dragging a window.")),
            None if winapril::zones::parse(&rule).is_none() => Err(bad_rule(lang)),
            None => Err(t("Không ghi được zones.json. Kiểm tra quyền và dung lượng đĩa.", "Cannot write zones.json. Check permissions and disk space.")),
        }),
        Tool::Disable => Some(match layout::Layouts::read().ok().and_then(|mut db| db.change(111, &name, &rule)) {
            Some(_) => Ok(t("Đã tắt vùng.", "Zones off.")),
            None => Err(t("Không ghi được zones.json.", "Cannot write zones.json.")),
        }),
        Tool::SavePlaces => match layout::Layouts::read() {
            Ok(db) if !db.layouts.contains_key(&name) => Some(Err(t("Hãy lưu bố cục này trước.", "Save this layout first."))),
            Ok(mut db) => confirm(h, &t("Lưu đường dẫn ứng dụng và thay thế vị trí đã lưu trong bố cục này?", "Save application paths and replace positions in this layout?")).then(|| {
                db.change(112, &name, &rule)
                    .map(|n| format!("{} {n}", t("Số cửa sổ đã lưu:", "Windows saved:")))
                    .ok_or_else(|| t("Không có cửa sổ nào để lưu (bỏ qua cửa sổ thu nhỏ, phóng to hoặc quyền cao).", "No window to save (minimized, maximized and elevated ones are skipped)."))
            }),
            Err(_) => Some(Err(t("Không đọc được zones.json.", "Cannot read zones.json."))),
        },
        Tool::RestorePlaces => Some(
            layout::Layouts::read()
                .ok()
                .and_then(|mut db| db.change(113, &name, &rule))
                .map(|n| format!("{} {n}", t("Số cửa sổ đã đưa về chỗ:", "Windows moved back:")))
                .ok_or_else(|| t("Bố cục này chưa lưu vị trí nào.", "This layout has no saved positions.")),
        ),
        Tool::Assign => {
            let saved = layout::Layouts::read().ok().filter(|db| db.layouts.get(&name) == Some(&rule));
            match saved {
                None => Some(Err(t("Bấm \"Lưu và bật vùng\" trước khi gán ứng dụng.", "Press \"Save and enable\" before assigning an app."))),
                Some(mut db) => sys::pick_file(h, &t("Chọn ứng dụng để khôi phục vị trí", "Choose application for manual restore"), "Application|*.exe").map(|path| {
                    db.assign(&name, &path, &sys::window_display(h), zone)
                        .map(|_| format!("{} {}", t("Đã gán vào vùng", "Assigned to zone"), zone + 1))
                        .ok_or_else(|| t("Không gán được: kiểm tra số vùng và quyền ghi.", "Cannot assign: check the zone number and write access."))
                }),
            }
        }
        Tool::ApplyTheme | Tool::ApplyFiles | Tool::ApplyFolder | Tool::UndoTheme | Tool::WindowsShortcut | Tool::WindowsFolder | Tool::UndoWindows => {
            let id = match tool {
                Tool::ApplyTheme => 127,
                Tool::ApplyFiles => 128,
                Tool::ApplyFolder => 129,
                Tool::UndoTheme => 130,
                Tool::WindowsShortcut => 131,
                Tool::WindowsFolder => 132,
                _ => 133,
            };
            let done = icons::apply(h, id, lang, &images);
            match done {
                Some(_) => Some(Ok(t("Đã lưu. Mở lại Start hoặc làm mới desktop.", "Saved. Reopen Start or refresh the desktop."))),
                None if CANCELLED.get() => None,
                None if id == 130 || id == 133 => Some(Err(t("Không có gì để hoàn tác, hoặc mục đã bị thay đổi sau đó.", "Nothing to undo, or the item was changed afterwards."))),
                None if id > 130 => Some(Err(t(
                    "Chưa đổi. Mục phải thuộc thư mục người dùng (ngoài AppData), chưa đổi trước đó và thư mục chưa có desktop.ini.",
                    "Not changed. Use an item in your user folder (not AppData), not changed before, and a folder without desktop.ini.",
                ))),
                None => Some(Err(t("Chưa áp dụng. Chọn lại chủ đề và kiểm tra quyền ghi.", "Not applied. Choose the theme again and check write access."))),
            }
        }
    };
    MODEL.with_borrow_mut(|m| {
        if let Some(report) = report {
            m.view.failed = report.is_err();
            m.view.status = report.unwrap_or_else(|e| e);
        }
        reload(m, lang);
    });
}
