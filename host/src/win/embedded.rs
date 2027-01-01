//! Native management pages. The app inventory stays in its non-elevated process.
use super::*;
use winapril::theme::Colors;
pub const THEME: u32 = WM_APP + 316;
pub const RETURN: u32 = WM_APP + 314;
pub const READY: u32 = WM_APP + 315;
pub const APPS_ID: i32 = 3101;

#[derive(Default)]
pub struct Pages {
    pub selected: Option<Cmd>,
    pub tools: HWND,
    pub worker: Option<std::process::Child>,
    pub failed: bool,
    palette: Option<(bool, u32)>,
}

impl Pages {
    pub fn select(&mut self, owner: HWND, cmd: Cmd, settings: &Settings, colors: Colors) {
        self.selected = Some(cmd);
        self.failed = false;
        if cmd == Cmd::Tools {
            if self.tools.is_null() {
                self.tools = tools::create(owner, settings.language, colors);
                self.failed = self.tools.is_null();
            }
        } else {
            if self
                .worker
                .as_mut()
                .is_some_and(|p| matches!(p.try_wait(), Ok(None)))
            {
                return;
            }
            let mode = if colors.light { "light" } else { "dark" };
            self.palette = None;
            self.worker = std::env::current_exe()
                .and_then(|exe| {
                    Command::new(exe)
                        .args([
                            "--apps",
                            settings.language.code(),
                            settings.accent.code(),
                            mode,
                            &(owner as usize).to_string(),
                        ])
                        .spawn()
                })
                .ok();
            self.failed = self.worker.is_none();
        }
    }

    fn apps(&self, owner: HWND) -> HWND {
        unsafe {
            let h = GetDlgItem(owner, APPS_ID);
            let mut pid = 0;
            if !h.is_null()
                && GetWindowThreadProcessId(h, &mut pid) != 0
                && self.worker.as_ref().is_some_and(|p| p.id() == pid)
            {
                h
            } else {
                null_mut()
            }
        }
    }

    pub fn busy(&self, owner: HWND) -> bool {
        let h = self.apps(owner);
        !h.is_null() && unsafe { !GetPropW(h, wide("WinAprilBusy").as_ptr()).is_null() }
    }

    pub fn place(
        &mut self,
        owner: HWND,
        rect: winapril::ui::Rect,
        scale: f32,
        covered: bool,
        colors: Colors,
    ) {
        let px = |n: i32| (n as f32 * scale).round() as i32;
        if self.selected == Some(Cmd::ManageApps)
            && self
                .worker
                .as_mut()
                .is_some_and(|p| matches!(p.try_wait(), Ok(Some(_))))
        {
            self.failed = true;
        }
        for (cmd, h) in [
            (Cmd::Tools, self.tools),
            (Cmd::ManageApps, self.apps(owner)),
        ] {
            if h.is_null() {
                continue;
            }
            unsafe {
                if covered || self.selected != Some(cmd) {
                    if IsWindowVisible(h) != 0 {
                        ShowWindowAsync(h, SW_HIDE);
                    }
                    continue;
                }
                if cmd == Cmd::Tools {
                    tools::palette(h, colors);
                } else if self.palette != Some((colors.light, colors.accent)) {
                    PostMessageW(h, THEME, colors.light as usize, colors.accent as isize);
                    self.palette = Some((colors.light, colors.accent));
                }
                let (x, y, w, height) = (px(rect.x), px(rect.y), px(rect.w), px(rect.h));
                let mut old = std::mem::zeroed();
                GetWindowRect(h, &mut old);
                let mut origin = POINT::default();
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(owner, &mut origin);
                if IsWindowVisible(h) == 0
                    || (
                        old.left - origin.x,
                        old.top - origin.y,
                        old.right - old.left,
                        old.bottom - old.top,
                    ) != (x, y, w, height)
                {
                    SetWindowPos(
                        h,
                        null_mut(),
                        x,
                        y,
                        w,
                        height,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
    }
}
