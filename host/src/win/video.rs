//! A looping, silent video in a small window over the settings panel, played by the engine's libmpv.
//! mpv draws from its own threads into a child of our window, so the UI thread never waits on it:
//! commands are asynchronous and a player is torn down elsewhere.

use super::sys::wide;
use std::{ffi::CString, os::raw::c_char, path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HMODULE, HWND},
    Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn},
    System::LibraryLoader::*,
    UI::WindowsAndMessaging::*,
};

type Handle = *mut core::ffi::c_void;

struct Api {
    create: unsafe extern "C" fn() -> Handle,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> i32,
    initialize: unsafe extern "C" fn(Handle) -> i32,
    command: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> i32,
    destroy: unsafe extern "C" fn(Handle),
}

// each field fixes the type its pointer is read as
#[allow(clippy::missing_transmute_annotations)]
fn api(dll: &Path) -> Option<Api> {
    unsafe {
        let module: HMODULE = LoadLibraryExW(wide(dll).as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if module.is_null() {
            return None;
        }
        macro_rules! get {
            ($name:literal) => {
                std::mem::transmute(GetProcAddress(module, concat!($name, "\0").as_ptr())?)
            };
        }
        Some(Api {
            create: get!("mpv_create"),
            option: get!("mpv_set_option_string"),
            initialize: get!("mpv_initialize"),
            command: get!("mpv_command_async"),
            destroy: get!("mpv_terminate_destroy"),
        })
    }
}

pub struct Player {
    api: Api,
    mpv: Handle,
    window: HWND,
    pub path: String,
    paused: bool,
}

impl Player {
    /// None when the file is not a video mpv can show (a web page) or libmpv is missing.
    pub fn new(dll: &Path, owner: HWND, path: &str) -> Option<Player> {
        let lower = path.to_lowercase();
        if lower.ends_with(".html") || lower.ends_with(".json") {
            return None;
        }
        let api = api(dll)?;
        let file = CString::new(path).ok()?;
        unsafe {
            let class = wide("STATIC");
            let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1, 1, owner, null_mut(), null_mut(), std::ptr::null());
            if window.is_null() {
                return None;
            }
            let mpv = (api.create)();
            if mpv.is_null() {
                DestroyWindow(window);
                return None;
            }
            let wid = CString::new((window as isize).to_string()).ok()?;
            (api.option)(mpv, c"wid".as_ptr(), wid.as_ptr());
            for (name, value) in [(c"config", c"no"), (c"loop-file", c"inf"), (c"mute", c"yes"), (c"hwdec", c"auto-safe"), (c"panscan", c"1.0"), (c"osc", c"no"), (c"input-default-bindings", c"no")] {
                (api.option)(mpv, name.as_ptr(), value.as_ptr());
            }
            let player = Player { api, mpv, window, path: path.to_string(), paused: false };
            if (player.api.initialize)(mpv) < 0 {
                return None;
            }
            let command = [c"loadfile".as_ptr(), file.as_ptr(), std::ptr::null()];
            (player.api.command)(mpv, 0, command.as_ptr());
            Some(player)
        }
    }

    /// Screen rectangle in device pixels.
    pub fn place(&self, x: i32, y: i32, w: i32, h: i32, radius: i32) {
        unsafe {
            SetWindowRgn(self.window, CreateRoundRectRgn(0, 0, w + 1, h + 1, radius * 2, radius * 2), 0);
            SetWindowPos(self.window, null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        }
    }

    pub fn pause(&mut self, paused: bool) {
        if paused != self.paused {
            self.paused = paused;
            let value = if paused { c"yes" } else { c"no" };
            let command = [c"set".as_ptr(), c"pause".as_ptr(), value.as_ptr(), std::ptr::null()];
            unsafe { (self.api.command)(self.mpv, 0, command.as_ptr()) };
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { ShowWindow(self.window, SW_HIDE) };
        let (destroy, mpv, window) = (self.api.destroy, self.mpv as usize, self.window as usize);
        std::thread::spawn(move || unsafe {
            destroy(mpv as Handle);
            // only the creating thread may destroy a window: ask it to
            PostMessageW(window as HWND, WM_CLOSE, 0, 0);
        });
    }
}
