//! A separate, non-elevated instance owns this native window. All inventory and
//! disk work is serialized outside the window thread, only on explicit actions.
#![allow(unsafe_op_in_unsafe_fn)]
use super::sys::wide;
mod table;
use std::collections::HashMap;
use table::{layout, scale};
use windows_sys::Win32::UI::{Controls::*, HiDpi::*};
const DPI: u32 = WM_APP + 83;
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
    Apps(Vec<App>, Vec<String>, HashMap<String, Option<table::Icon>>),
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
    desc: bool,
    selected: Option<String>,
    indices: HashMap<String, i32>,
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
        super::embedded::THEME => {
            let light=w!=0;
            if let Some(accent)=winapril::theme::ACCENTS.into_iter().find(|a|colors(*a,light,0,false).accent==l as u32) {
                let c=winapril::theme::panel(colors(accent,light,0,false));
                let new=Paint{c,bg:CreateSolidBrush(rgb(c.bg)),card:CreateSolidBrush(rgb(c.card))};
                SetClassLongPtrW(h,GCLP_HBRBACKGROUND,new.bg as isize);
                if let Some(old)=PAINT.replace(Some(new)) {
                    DeleteObject(old.bg);
                    DeleteObject(old.card);
                }
                for id in 1..=13 {
                    let child=GetDlgItem(h,id);
                    if child.is_null(){continue}
                    SetWindowTheme(child,wide(if light {"Explorer"}else{"DarkMode_Explorer"}).as_ptr(),null_mut());
                    InvalidateRect(child,null_mut(),1);
                }
                for (msg,color) in [(LVM_SETBKCOLOR,c.card),(LVM_SETTEXTBKCOLOR,c.card),(LVM_SETTEXTCOLOR,c.text)] {
                    SendMessageW(GetDlgItem(h,6),msg,0,rgb(color) as _);
                }
                InvalidateRect(h,null_mut(),1);
            }
            0
        }
        WM_EXITSIZEMOVE => {
            super::placement::save(h, "apps");
            0
        }
        WM_SIZE => {
            layout(h);
            0
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(l as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT {
                x: scale(h, 800),
                y: scale(h, 580),
            };
            0
        }
        0x02E3 => {
            PostMessageW(h,DPI,0,0);
            0
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            PostMessageW(h, DPI, 0, 0);
            0
        }
        WM_NOTIFY if l != 0 && (*(l as *const NMHDR)).idFrom == 6 => {
            let n = &*(l as *const NMHDR);
            match n.code {
                LVN_COLUMNCLICK => {
                    let col = (*(l as *const NMLISTVIEW)).iSubItem;
                    if (0..4).contains(&col) {
                        PostMessageW(h, EVENT, 20 + col as usize, 0);
                    }
                }
                LVN_ITEMCHANGED => {
                    let item = &*(l as *const NMLISTVIEW);
                    if (item.uOldState ^ item.uNewState) & LVIS_SELECTED != 0 {
                        PostMessageW(h, EVENT, 6, 0);
                    }
                }
                NM_CUSTOMDRAW => {
                    let d = &mut *(l as *mut NMLVCUSTOMDRAW);
                    if d.nmcd.dwDrawStage == CDDS_PREPAINT {
                        return CDRF_NOTIFYITEMDRAW as _;
                    }
                    if d.nmcd.dwDrawStage == CDDS_ITEMPREPAINT
                        && d.nmcd.uItemState & CDIS_SELECTED != 0
                    {
                        if let Some(p) = PAINT.get() {
                            d.nmcd.uItemState &= !CDIS_SELECTED;
                            d.clrTextBk = rgb(p.c.accent);
                            d.clrText = rgb(p.c.on_accent);
                            return CDRF_NEWFONT as _;
                        }
                    }
                }
                _ => {}
            }
            0
        }

        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let focus = windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus();
            if !focus.is_null()
                && focus == GetDlgItem(h, 4)
                && let Some(p) = PAINT.get()
            {
                let mut rect = RECT::default();
                GetWindowRect(focus, &mut rect);
                MapWindowPoints(null_mut(), h, &mut rect as *mut _ as *mut POINT, 2);
                rect.top = rect.bottom;
                rect.bottom += scale(h, 2);
                let brush = CreateSolidBrush(rgb(p.c.accent));
                FillRect(dc, &rect, brush);
                DeleteObject(brush);
            }
            EndPaint(h, &ps);
            0
        }
        WM_COMMAND | WM_CLOSE | WM_TIMER => {
            if m == WM_COMMAND
                && w & 65535 == 4
                && matches!((w >> 16) as u32, EN_SETFOCUS | EN_KILLFOCUS)
            {
                InvalidateRect(h, null_mut(), 1);
            }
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
            let label = m == WM_CTLCOLORSTATIC && GetDlgCtrlID(l as HWND) != 8;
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
    let apps: Vec<_> = inv
        .apps
        .into_iter()
        .filter(|a| matches!(a.category, Category::Apps | Category::Store))
        .collect();
    let mut icons = HashMap::new();
    for a in &apps {
        icons
            .entry(a.icon.clone())
            .or_insert_with(|| table::icon(&a.icon));
    }
    Ok(Page::Apps(apps, inv.warnings, icons))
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
        unsafe { SetPropW(self.h,wide("WinAprilBusy").as_ptr(),self.h); }
        self.label(9, self.t("Đang xử lý…", "Working…"));
        unsafe {
            for i in 3..=13 {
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
        unsafe { RemovePropW(self.h,wide("WinAprilBusy").as_ptr()); }
        unsafe {
            KillTimer(self.h, 1);
            for i in 3..=13 {
                EnableWindow(self.ctl(i), 1);
            }
        }
        match r {
            Ok(Page::Message(msg)) => {
                self.alert(&msg);
                self.start(inventory);
                return;
            }
            Ok(p) => {
                self.page = p;
                self.refresh_images();
            }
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
    fn refresh_images(&mut self) {
        if let Page::Apps(_, _, icons) = &self.page {
            self.indices = unsafe { table::images(self.ctl(6), icons) };
        }
    }
    fn index(&self) -> Option<usize> {
        self.rows
            .get(unsafe {
                if matches!(self.page, Page::Apps(..)) {
                    SendMessageW(self.ctl(6), LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as _)
                } else {
                    SendMessageW(self.ctl(7), LB_GETCURSEL, 0, 0)
                }
            } as usize)
            .copied()
    }
    fn detail(&mut self) {
        if let Page::Apps(a, ..) = &self.page {
            let app = self.index().and_then(|i| a.get(i));
            self.selected = app.map(|x| x.id.clone());
            let allowed = app.is_some_and(|x| !x.broken && policy::route(&x.id).is_some());
            unsafe {
                EnableWindow(self.ctl(10), (allowed && self.busy.is_none()) as i32);
            }
        }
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
            Page::Apps(a, ..) => {
                let a = &a[i];
                let mut meta = vec![a.name.clone(), a.publisher.clone(), a.version.clone()];
                if let Some(k) = a.size_kb {
                    meta.push(format!("{:.1} MiB", k as f64 / 1024.));
                }
                if let Some(date) = &a.install_date {
                    meta.push(format!("{} {date}", self.t("Ngày cài", "Installed")));
                }
                meta.retain(|v| !v.is_empty());
                let reason = if a.broken || policy::route(&a.id).is_none() {
                    self.t(
                        "Không thể gỡ mục bị lỗi hoặc chưa được hỗ trợ.\r\n",
                        "Cannot uninstall a broken or unsupported entry.\r\n",
                    )
                } else {
                    ""
                };
                format!(
                    "{reason}{}\r\n{}\r\n{}",
                    meta.join("  ·  "),
                    a.install_location,
                    a.id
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
        self.show(7, !apps);
        self.show(13, !review);
        unsafe {
            InvalidateRect(self.h, null_mut(), 1);
        }
        unsafe {
            layout(self.h);
        }
        self.rows.clear();
        let mut lines = vec![];
        let (title, action, hint) = match &self.page {
            Page::Apps(a, w, _) => {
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
                        3 => table::scope(x, self.lang).to_lowercase(),
                        _ => x.name.to_lowercase(),
                    }
                });
                if self.desc {
                    self.rows.reverse();
                }
                unsafe {
                    let list = self.ctl(6);
                    SendMessageW(list, WM_SETREDRAW, 0, 0);
                    SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);
                    table::headers(list, self.lang, self.sort, self.desc, false);
                    for (pos, &i) in self.rows.iter().enumerate() {
                        let app = &a[i];
                        if !table::row(
                            list,
                            pos,
                            app,
                            self.lang,
                            *self.indices.get(&app.icon).unwrap_or(&0),
                            self.selected.as_ref() == Some(&app.id),
                        ) {
                            self.rows.truncate(pos);
                            break;
                        }
                    }
                    SendMessageW(list, WM_SETREDRAW, 1, 0);
                    InvalidateRect(list, null_mut(), 1);
                }
                (
                    self.t("Quản lý ứng dụng", "Manage apps"),
                    self.t("Gỡ ứng dụng…", "Uninstall…"),
                    format!(
                        "{} {}  ·  {} {}",
                        self.rows.len(),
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
        unsafe {
            for (id, on) in [(12, apps), (3, matches!(self.page, Page::History(_)))] {
                SendMessageW(self.ctl(id), BM_SETSTATE, on as usize, 0);
            }
        }
        self.label(9, &hint);
        self.label(10, action);
        if apps {
            self.detail();
            return;
        }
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
            12 => self.start(inventory),
            13 => {
                if matches!(self.page, Page::History(_)) {
                    self.start(history)
                } else if matches!(self.page, Page::Apps(..)) {
                    self.start(inventory)
                }
            }
            3 => self.start(history),
            4 if notification == EN_CHANGE => self.draw(),
            5 if notification == CBN_SELCHANGE => {
                let n = unsafe { SendMessageW(self.ctl(5), CB_GETCURSEL, 0, 0) };
                if (0..4).contains(&n) {
                    self.filter = n as u8;
                    self.draw()
                }
            }
            6 if matches!(self.page, Page::Apps(..)) => self.detail(),
            20..=23 => {
                let col = (id - 20) as u8;
                self.desc = self.sort == col && !self.desc;
                self.sort = col;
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
                    Page::Apps(v, ..) if id == 10 => {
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
    let [lang, accent, mode, extra @ ..] = args else { return };
    let parent = if let [id] = extra {
        let Some(hwnd) = id.parse::<usize>().ok().map(|n|n as HWND) else {return};
        let mut name=[0u16;64];
        let n=unsafe{GetClassNameW(hwnd,name.as_mut_ptr(),name.len() as i32)};
        if String::from_utf16_lossy(&name[..n as usize])!="WinAprilPanel" {return}
        hwnd
    } else { null_mut() };
    let embedded = !parent.is_null();
    let l = Lang::parse(lang);
    let mut c = colors(Accent::parse(accent), mode == "light", 0, false);
    unsafe {
        let light = mode == "light";
        c.bg = if light { 0xf5f6f8 } else { 0x202124 };
        c.card = if light { 0xffffff } else { 0x2b2d31 };
        c.text = if light { 0x191b20 } else { 0xf5f6f8 };
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
            dwICC: ICC_LISTVIEW_CLASSES,
        });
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
            (if embedded {WS_CHILD} else {WS_OVERLAPPEDWINDOW}) | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1024,
            740,
            parent,
            if embedded {super::embedded::APPS_ID as _} else {null_mut()},
            inst,
            null_mut(),
        );
        if h.is_null() {
            return;
        }
        let child = |id: i32, kind: &str, text: &str, style: u32| {
            let ctl = CreateWindowExW(
                0,
                wide(kind).as_ptr(),
                wide(text).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                0,
                0,
                1,
                1,
                h,
                id as _,
                inst,
                null_mut(),
            );
            SetWindowTheme(
                ctl,
                wide(if light {
                    "Explorer"
                } else {
                    "DarkMode_Explorer"
                })
                .as_ptr(),
                null_mut(),
            );
            ctl
        };
        child(1, "STATIC", title, 0);
        child(13, "BUTTON", l.pick("Tải lại", "Refresh"), WS_TABSTOP);
        child(12, "BUTTON", l.pick("Ứng dụng", "Apps"), WS_TABSTOP);
        child(3, "BUTTON", l.pick("Khu cách ly", "Quarantine"), WS_TABSTOP);
        let search = child(
            4,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
        );
        SendMessageW(
            search,
            0x1501,
            1,
            wide(l.pick("Tìm kiếm ứng dụng...", "Search apps...")).as_ptr() as _,
        );
        let combo = child(5, "COMBOBOX", "", WS_TABSTOP | CBS_DROPDOWNLIST as u32);
        for label in [
            l.pick("Tất cả", "All"),
            l.pick("Cá nhân", "User"),
            l.pick("Toàn máy", "Machine"),
            "Store",
        ] {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(label).as_ptr() as _);
        }
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
        let list = child(
            6,
            "SysListView32",
            "",
            WS_TABSTOP | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS,
        );
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            0,
            (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP) as _,
        );
        for (msg, color) in [
            (LVM_SETBKCOLOR, c.card),
            (LVM_SETTEXTBKCOLOR, c.card),
            (LVM_SETTEXTCOLOR, c.text),
        ] {
            SendMessageW(list, msg, 0, rgb(color) as _);
        }
        table::headers(list, l, 0, false, true);
        child(
            7,
            "LISTBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | WS_HSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
        );
        child(
            8,
            "EDIT",
            "",
            WS_TABSTOP | WS_VSCROLL | (ES_READONLY | ES_MULTILINE) as u32,
        );
        child(9, "STATIC", "", 128); // SS_NOPREFIX
        child(11, "BUTTON", "", WS_TABSTOP);
        child(10, "BUTTON", "", WS_TABSTOP);
        let mut fonts = table::fonts(h);
        let mut area = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        let mut width = scale(h, 1024);
        let mut height = scale(h, 740);
        if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut area) != 0 {
            width = width.min(area.rcWork.right - area.rcWork.left);
            height = height.min(area.rcWork.bottom - area.rcWork.top);
        }
        if embedded {
            SetWindowPos(h,null_mut(),0,0,1,1,SWP_NOACTIVATE|SWP_NOZORDER);
        } else if let Some((x,y,w,height)) = super::placement::restore("apps") {
            SetWindowPos(h, null_mut(), x, y, w, height, SWP_NOZORDER);
        } else {
            SetWindowPos(h, null_mut(), 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER);
        }
        let mut ui = Ui {
            h,
            lang: l,
            page: Page::Apps(vec![], vec![], HashMap::new()),
            filter: 0,
            sort: 0,
            desc: false,
            indices: HashMap::new(),
            selected: None,
            rows: vec![],
            busy: None,
        };
        ui.draw();
        if embedded {PostMessageW(parent,super::embedded::READY,0,0);} else {ShowWindow(h, SW_SHOW);}
        ui.start(inventory);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd == h && msg.message == DPI {
                for font in std::mem::replace(&mut fonts, table::fonts(h)) {
                    DeleteObject(font);
                }
                layout(h);
                ui.refresh_images();
                if ui.busy.is_none() {
                    ui.draw();
                }
            } else if msg.hwnd == h && msg.message == EVENT {
                ui.event(msg.wParam)
            } else if msg.hwnd == h && msg.message == CHECK {
                ui.poll()
            } else if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        for font in fonts {
            DeleteObject(font);
        }
        if let Some(last)=PAINT.take(){DeleteObject(last.card);DeleteObject(last.bg);}
        CloseHandle(mutex);
    }
}
