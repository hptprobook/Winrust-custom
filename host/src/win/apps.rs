//! A separate, non-elevated instance owns this native window. All inventory and
//! disk work is serialized outside the window thread, only on explicit actions.
#![allow(unsafe_op_in_unsafe_fn)]
use super::sys::wide;
use rid_core::{
    elevation,
    inventory::{self, App, Category},
    policy::{self, Status},
    scan::Target,
    vault::{self, Item, Record},
    worker,
};
use std::{
    cell::Cell,
    ptr::null_mut,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use winapril::{
    text::Lang,
    theme::{Accent, Colors, colors},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{Input::KeyboardAndMouse::EnableWindow, WindowsAndMessaging::*},
};
const EVENT: u32 = WM_APP + 81;
const CHECK: u32 = WM_APP + 82;
const CLASS: &str = "WinAprilApps04";
type Response = Result<Page, String>;
enum Page {
    Apps(Vec<App>, Vec<String>),
    Review(App, Vec<(Item, bool)>),
    History(Vec<Record>),
    Message(String),
}
struct Ui {
    h: HWND,
    lang: Lang,
    page: Page,
    rows: Vec<usize>,
    filter: u8,
    sort: u8,
    busy: Option<Receiver<Response>>,
}
fn rgb(c: u32) -> u32 {
    (c & 255) << 16 | c & 0xff00 | c >> 16
}
#[derive(Clone, Copy)]
struct Paint {
    c: Colors,
    bg: HBRUSH,
    card: HBRUSH,
}
thread_local! {static PAINT:Cell<Option<Paint>>=const{Cell::new(None)};}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND | WM_CLOSE | WM_TIMER => {
            PostMessageW(
                h,
                if m == WM_TIMER { CHECK } else { EVENT },
                if m == WM_CLOSE { 99 } else { w },
                0,
            );
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => PAINT.with(|p| {
            let Some(p) = p.get() else {
                return DefWindowProcW(h, m, w, l);
            };
            let dc = w as HDC;
            let label = m == WM_CTLCOLORSTATIC;
            SetBkColor(dc, rgb(if label { p.c.bg } else { p.c.card }));
            SetTextColor(
                dc,
                rgb(if GetDlgCtrlID(l as HWND) == 1 {
                    p.c.accent
                } else {
                    p.c.text
                }),
            );
            if label {
                p.bg as isize
            } else {
                p.card as isize
            }
        }),
        _ => DefWindowProcW(h, m, w, l),
    }
}
fn describe(i: &Item, l: Lang) -> String {
    match &i.target {
        Target::Dir { path } => format!(
            "{}  ·  {path}",
            l.pick("Thư mục cài đặt trống", "Empty installation folder")
        ),
        Target::File { path } => format!(
            "{}  ·  {path}",
            l.pick(
                "Lối tắt trỏ vào thư mục ứng dụng",
                "Shortcut into app folder"
            )
        ),
        Target::RegValue { key, name } => format!(
            "{}  ·  {key}  ·  {name}",
            l.pick("Khởi động từ thư mục ứng dụng", "Starts from app folder")
        ),
    }
}
fn inventory() -> Response {
    let inv = inventory::list_full();
    Ok(Page::Apps(
        inv.apps
            .into_iter()
            .filter(|a| matches!(a.category, Category::Apps | Category::Store))
            .collect(),
        inv.warnings,
    ))
}
fn history() -> Response {
    vault::history()
        .map(Page::History)
        .map_err(|e| e.to_string())
}
fn remove(a: App, h: isize, l: Lang) -> Response {
    let result = if a.id.starts_with("HKLM:") {
        let result = worker::run_machine(&a, h);
        result.map_err(|e| {
            if e == worker::DECLINED {
                l.pick("Đã từ chối quyền quản trị", "Elevation declined")
                    .into()
            } else {
                e
            }
        })?
    } else {
        worker::run_user(&a)?
    };
    let code = result.exit_code;
    let fresh = inventory::list();
    let msg = match policy::result(
        code,
        result.cancelled,
        fresh.apps.iter().any(|x| x.id == a.id),
    ) {
        Status::Cancelled => l.pick("Đã hủy", "Cancelled"),
        Status::Reboot => l.pick("Cần khởi động lại Windows", "Windows restart required"),
        Status::Failed => l.pick("Gỡ thất bại", "Uninstall failed"),
        Status::StillInstalled => l.pick(
            "Ứng dụng vẫn còn trong danh sách",
            "Application still registered",
        ),
        Status::Removed => {
            if !fresh.warnings.is_empty() {
                return Ok(Page::Message(
                    l.pick(
                        "Chưa xác minh được kết quả. Hãy tải lại.",
                        "Result unverified. Refresh the list.",
                    )
                    .into(),
                ));
            }
            if let Ok(items) = vault::review(&a) {
                return Ok(Page::Review(
                    a,
                    items.into_iter().map(|i| (i, false)).collect(),
                ));
            }
            l.pick(
                "Đã gỡ. Không đủ bằng chứng để dọn an toàn.",
                "Removed. Insufficient evidence for safe cleanup.",
            )
        }
    };
    Ok(Page::Message(format!("{} · {msg} ({code})", a.name)))
}
impl Ui {
    fn t(&self, vi: &'static str, en: &'static str) -> &'static str {
        self.lang.pick(vi, en)
    }
    fn ctl(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.h, id) }
    }
    fn label(&self, id: i32, s: &str) {
        unsafe {
            SetWindowTextW(self.ctl(id), wide(s).as_ptr());
        }
    }
    fn show(&self, id: i32, on: bool) {
        unsafe {
            ShowWindow(self.ctl(id), if on { SW_SHOW } else { SW_HIDE });
        }
    }
    fn confirm(&self, s: &str) -> bool {
        unsafe {
            MessageBoxW(
                self.h,
                wide(s).as_ptr(),
                wide(self.t("Xác nhận", "Confirm")).as_ptr(),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) == IDYES
        }
    }
    fn start(&mut self, job: impl FnOnce() -> Response + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.busy = Some(rx);
        self.label(9, self.t("Đang xử lý…", "Working…"));
        unsafe {
            for i in 2..=11 {
                EnableWindow(self.ctl(i), 0);
            }
            SetTimer(self.h, 1, 120, None);
        }
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }
    fn poll(&mut self) {
        let Some(rx) = &self.busy else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            _ => Err(self.t("Tác vụ gián đoạn", "Operation interrupted").into()),
        };
        self.busy = None;
        unsafe {
            KillTimer(self.h, 1);
            for i in 2..=11 {
                EnableWindow(self.ctl(i), 1);
            }
        }
        match r {
            Ok(Page::Message(msg)) => {
                self.alert(&msg);
                self.start(inventory);
                return;
            }
            Ok(p) => self.page = p,
            Err(e) => {
                self.alert(&format!(
                    "{}\n{e}",
                    self.t(
                        "Không hoàn tất. Kiểm tra lại danh sách và khu cách ly.",
                        "Incomplete. Check the inventory and quarantine."
                    )
                ));
                self.start_after_failure();
                return;
            }
        }
        self.draw();
    }
    fn start_after_failure(&mut self) {
        self.draw();
        self.label(
            9,
            self.t(
                "Thao tác không hoàn tất. Hãy tải lại.",
                "Operation incomplete. Refresh before continuing.",
            ),
        );
    }
    fn alert(&self, msg: &str) {
        unsafe {
            MessageBoxW(
                self.h,
                wide(msg).as_ptr(),
                wide("WinApril").as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }
    fn index(&self) -> Option<usize> {
        self.rows
            .get(unsafe { SendMessageW(self.ctl(7), LB_GETCURSEL, 0, 0) } as usize)
            .copied()
    }
    fn detail(&self) {
        let Some(i) = self.index() else {
            self.label(
                8,
                self.t(
                    "Chọn một mục để xem chi tiết.",
                    "Select an item to see details.",
                ),
            );
            return;
        };
        let line = match &self.page {
            Page::Apps(a, _) => {
                let a = &a[i];
                format!(
                    "{}  ·  {}  ·  {}\r\n{}\r\n{}",
                    a.name, a.version, a.publisher, a.install_location, a.id
                )
            }
            Page::Review(_, v) => describe(&v[i].0, self.lang),
            Page::History(v) => format!(
                "{}  ·  {}\r\n{}",
                v[i].app,
                v[i].id,
                describe(&v[i].item, self.lang)
            ),
            Page::Message(_) => String::new(),
        };
        self.label(8, &line);
    }
    fn draw(&mut self) {
        let apps = matches!(self.page, Page::Apps(..));
        let review = matches!(self.page, Page::Review(..));
        for id in 4..=6 {
            self.show(id, apps)
        }
        self.show(11, !apps);
        self.rows.clear();
        let mut lines = vec![];
        let (title, action, hint) = match &self.page {
            Page::Apps(a, w) => {
                let mut buf = [0u16; 512];
                let n = unsafe { GetWindowTextW(self.ctl(4), buf.as_mut_ptr(), 512) };
                let q = String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
                self.rows = (0..a.len())
                    .filter(|&i| {
                        let a = &a[i];
                        let group = if a.id.starts_with("APPX:") {
                            3
                        } else if a.id.starts_with("HKLM:") {
                            2
                        } else if a.id.starts_with("HKCU:") {
                            1
                        } else {
                            4
                        };
                        (self.filter == 0 || group == self.filter)
                            && format!(
                                "{} {} {} {}",
                                a.name, a.publisher, a.version, a.install_location
                            )
                            .to_lowercase()
                            .contains(&q)
                    })
                    .collect();
                self.rows.sort_by_key(|&i| {
                    let x = &a[i];
                    match self.sort {
                        1 => x.publisher.to_lowercase(),
                        2 => x.version.to_lowercase(),
                        _ => x.name.to_lowercase(),
                    }
                });
                for &i in &self.rows {
                    let a = &a[i];
                    lines.push(format!(
                        "{}   ·   {}   ·   {}   ·   {}",
                        a.name, a.version, a.publisher, a.id
                    ))
                }
                self.label(
                    5,
                    [
                        self.t("Tất cả", "All"),
                        self.t("Cá nhân", "User"),
                        self.t("Toàn máy", "Machine"),
                        "Store",
                    ][self.filter as usize],
                );
                self.label(
                    6,
                    [
                        self.t("Tên ↑", "Name ↑"),
                        self.t("Nhà phát hành ↑", "Publisher ↑"),
                        self.t("Phiên bản ↑", "Version ↑"),
                    ][self.sort as usize],
                );
                (
                    self.t("Quản lý ứng dụng", "Manage apps"),
                    self.t("Gỡ ứng dụng…", "Uninstall…"),
                    format!(
                        "{} {}  ·  {} {}",
                        lines.len(),
                        self.t("ứng dụng", "apps"),
                        w.len(),
                        self.t("nguồn không đọc được", "unavailable sources")
                    ),
                )
            }
            Page::Review(a, v) => {
                for (item, on) in v {
                    lines.push(format!(
                        "{}  {}",
                        if *on { "[✓]" } else { "[  ]" },
                        describe(item, self.lang)
                    ))
                }
                self.label(11, self.t("Chọn / bỏ chọn", "Toggle selection"));
                (
                    self.t("Duyệt mục còn sót", "Review leftovers"),
                    self.t("Cách ly…", "Quarantine…"),
                    format!(
                        "{} · {} · {}/{} {}",
                        a.name,
                        self.t("Đã gỡ", "Removed"),
                        v.iter().filter(|i| i.1).count(),
                        v.len(),
                        self.t("đã chọn", "selected")
                    ),
                )
            }
            Page::History(v) => {
                for r in v {
                    let age = vault::now().saturating_sub(r.created) / 86400;
                    lines.push(format!(
                        "{} · {} {} · {} · {}",
                        r.app,
                        age,
                        self.t("ngày", "days"),
                        if policy::expired(r.created, vault::now()) {
                            self.t("Quá hạn", "Expired")
                        } else {
                            self.t("Đang giữ", "Retained")
                        },
                        describe(&r.item, self.lang)
                    ))
                }
                self.label(11, self.t("Xóa vĩnh viễn…", "Delete forever…"));
                (self.t("Khu cách ly","Quarantine"),self.t("Khôi phục…","Restore…"),self.t("Giữ 30 ngày. Quá hạn vẫn cần xác nhận xóa. Khôi phục không cài lại ứng dụng.","30 days. Expiry still requires confirmation. Restore does not reinstall apps.").into())
            }
            _ => return,
        };
        if !apps {
            self.rows = (0..lines.len()).collect()
        }
        self.label(1, title);
        self.label(9, &hint);
        self.label(10, action);
        unsafe {
            let list = self.ctl(7);
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            for line in lines {
                if SendMessageW(list, LB_ADDSTRING, 0, wide(line).as_ptr() as isize) < 0 {
                    self.rows.clear();
                    break;
                }
            }
            SendMessageW(list, LB_SETHORIZONTALEXTENT, 2000, 0);
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null_mut(), 1);
            EnableWindow(
                self.ctl(10),
                (!self.rows.is_empty()
                    && (!review || matches!(&self.page,Page::Review(_,v) if v.iter().any(|i|i.1))))
                    as i32,
            );
        }
        self.detail();
    }
    fn event(&mut self, w: usize) {
        if self.busy.is_some() {
            return;
        }
        let id = w & 65535;
        let notification = (w >> 16) as u32;
        match id {
            99 => unsafe {
                DestroyWindow(self.h);
            },
            2 => self.start(inventory),
            3 => self.start(history),
            4 if notification == EN_CHANGE => self.draw(),
            5 => {
                self.filter = (self.filter + 1) % 4;
                self.draw()
            }
            6 => {
                self.sort = (self.sort + 1) % 3;
                self.draw()
            }
            7 if notification == LBN_SELCHANGE => self.detail(),
            10 | 11 => {
                let l = self.lang;
                if let Page::Review(a, v) = &self.page
                    && id == 10
                {
                    let items: Vec<_> = v.iter().filter(|i| i.1).map(|i| i.0.clone()).collect();
                    if !items.is_empty()
                        && self.confirm(&format!(
                            "{} · {}\n{}\n{}",
                            a.name,
                            items.len(),
                            self.t("Cách ly các mục đã chọn?", "Quarantine selected items?"),
                            items
                                .iter()
                                .map(|i| describe(i, l))
                                .collect::<Vec<_>>()
                                .join("\n")
                        ))
                    {
                        let a = a.clone();
                        self.start(move || {
                            vault::save(&a, &items).map_err(|e| e.to_string())?;
                            history()
                        })
                    }
                    return;
                }
                let Some(i) = self.index() else { return };
                match &mut self.page {
                    Page::Apps(v, _) if id == 10 => {
                        let a = v[i].clone();
                        let h = self.h as isize;
                        if policy::route(&a.id).is_none() || a.broken {
                            self.alert(self.t(
                                "Không hỗ trợ gỡ mục này.",
                                "Uninstall unavailable for this entry.",
                            ));
                            return;
                        }
                        if self.confirm(&format!(
                            "{}\n\n{}  {}\n{}\n{}\n{}\n\n{}",
                            self.t("Gỡ ứng dụng này?", "Uninstall this application?"),
                            a.name,
                            a.version,
                            a.publisher,
                            a.install_location,
                            a.id,
                            self.t(
                                "Khu cách ly không thể hoàn tác thao tác gỡ.",
                                "Quarantine cannot undo the uninstall."
                            )
                        )) {
                            self.start(move || remove(a, h, l))
                        }
                    }
                    Page::Review(_, v) if id == 11 => {
                        v[i].1 = !v[i].1;
                        self.draw();
                        unsafe {
                            SendMessageW(self.ctl(7), LB_SETCURSEL, i, 0);
                        }
                        self.detail()
                    }
                    Page::History(v) => {
                        let rec = v[i].clone();
                        let purge = id == 11;
                        let question = if purge {
                            self.t(
                                "Xóa vĩnh viễn bản cách ly này? Không thể hoàn tác.",
                                "Delete this backup forever? This cannot be undone.",
                            )
                        } else {
                            self.t(
                                "Khôi phục về vị trí cũ? Không ghi đè nếu đã tồn tại.",
                                "Restore to the original location without overwriting?",
                            )
                        };
                        if self.confirm(&format!(
                            "{question}\n{}\n{}",
                            rec.app,
                            describe(&rec.item, l)
                        )) {
                            self.start(move || {
                                vault::finish(&rec, purge).map_err(|e| e.to_string())?;
                                history()
                            })
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
pub fn open(args: &[String]) {
    let [lang, accent, mode] = args else { return };
    let l = Lang::parse(lang);
    let c = colors(Accent::parse(accent), mode == "light", 0, false);
    unsafe {
        if !matches!(elevation::elevated(), Ok(false)) {
            MessageBoxW(
                null_mut(),
                wide(l.pick(
                    "Hãy mở WinApril bằng quyền người dùng thường.",
                    "Start WinApril as a standard user.",
                ))
                .as_ptr(),
                wide("WinApril").as_ptr(),
                MB_OK,
            );
            return;
        }
        let mutex = CreateMutexW(
            null_mut(),
            0,
            wide("Local\\WinAprilApplicationManager").as_ptr(),
        );
        if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            let h = FindWindowW(wide(CLASS).as_ptr(), null_mut());
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
            return;
        }
        let inst = GetModuleHandleW(null_mut());
        let class = wide(CLASS);
        let p = Paint {
            c,
            bg: CreateSolidBrush(rgb(c.bg)),
            card: CreateSolidBrush(rgb(c.card)),
        };
        PAINT.set(Some(p));
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            hbrBackground: p.bg,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        if RegisterClassW(&wc) == 0 {
            return;
        }
        let title = l.pick("Quản lý ứng dụng", "Manage apps");
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(format!("WinApril  ·  {title}")).as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            850,
            624,
            null_mut(),
            null_mut(),
            inst,
            null_mut(),
        );
        if h.is_null() {
            return;
        }
        let font = CreateFontW(
            -17,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let child = |id: i32, kind: &str, text: &str, x, y, w, height, style: u32| {
            let ctl = CreateWindowExW(
                0,
                wide(kind).as_ptr(),
                wide(text).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                x,
                y,
                w,
                height,
                h,
                id as _,
                inst,
                null_mut(),
            );
            SendMessageW(ctl, WM_SETFONT, font as usize, 1);
        };
        child(1, "STATIC", title, 22, 20, 395, 30, 0);
        child(
            2,
            "BUTTON",
            l.pick("Ứng dụng / Tải lại", "Apps / Refresh"),
            462,
            12,
            172,
            36,
            WS_TABSTOP,
        );
        child(
            3,
            "BUTTON",
            l.pick("Khu cách ly", "Quarantine"),
            644,
            12,
            168,
            36,
            WS_TABSTOP,
        );
        child(
            4,
            "EDIT",
            "",
            22,
            62,
            434,
            32,
            WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        );
        SendMessageW(
            GetDlgItem(h, 4),
            0x1501,
            1,
            wide(l.pick(
                "Tìm theo tên, nhà phát hành, phiên bản, đường dẫn",
                "Search name, publisher, version or path",
            ))
            .as_ptr() as isize,
        );
        child(5, "BUTTON", "", 468, 60, 148, 36, WS_TABSTOP);
        child(6, "BUTTON", "", 626, 60, 186, 36, WS_TABSTOP);
        child(
            7,
            "LISTBOX",
            "",
            22,
            106,
            790,
            286,
            WS_TABSTOP
                | WS_BORDER
                | WS_VSCROLL
                | WS_HSCROLL
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
        );
        child(
            8,
            "EDIT",
            "",
            22,
            402,
            790,
            72,
            WS_TABSTOP | WS_VSCROLL | (ES_READONLY | ES_MULTILINE) as u32,
        );
        child(9, "STATIC", "", 22, 484, 790, 40, 128);
        child(11, "BUTTON", "", 416, 530, 194, 38, WS_TABSTOP);
        child(10, "BUTTON", "", 620, 530, 192, 38, WS_TABSTOP);
        let mut ui = Ui {
            h,
            lang: l,
            page: Page::Apps(vec![], vec![]),
            filter: 0,
            sort: 0,
            rows: vec![],
            busy: None,
        };
        ui.draw();
        ShowWindow(h, SW_SHOW);
        ui.start(inventory);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd == h && msg.message == EVENT {
                ui.event(msg.wParam)
            } else if msg.hwnd == h && msg.message == CHECK {
                ui.poll()
            } else if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        DeleteObject(font);
        DeleteObject(p.card);
        DeleteObject(p.bg);
        CloseHandle(mutex);
    }
}
