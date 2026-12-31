//! What Windows says (light or dark, power), and the theme file the parts read.

use super::sys::wide;
use winapril::{
    displays::Panel,
    settings::{Background, Settings},
    theme::{Colors, colors},
};
use std::path::PathBuf;
use windows_sys::Win32::{
    System::{Power::*, Registry::*},
    UI::Shell::*,
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Copy, Default)]
pub struct Power {
    pub on_battery: bool,
    pub saver: bool,
}

pub fn power() -> Power {
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut status) == 0 {
            return Power::default();
        }
        Power { on_battery: status.ACLineStatus == 0, saver: status.SystemStatusFlag == 1 }
    }
}

fn system_light() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut value, mut size) = (1u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut size);
    }
    value != 0
}

pub fn current(s: &Settings) -> Colors {
    colors(s.accent, s.mode.light(system_light()), s.transparency, power().saver)
}

/// The surfaces' opacity at `transparency`.
pub fn alpha(s: &Settings, transparency: u8) -> u8 {
    current(&Settings { transparency, ..s.clone() }).alpha
}

/// Writes the theme file when it differs and tells the running parts. False when it cannot be written.
/// A full-screen program, a game or a presentation is in front.
pub fn busy() -> bool {
    let mut state = 0;
    unsafe { SHQueryUserNotificationState(&mut state) == 0 && [QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_PRESENTATION_MODE].contains(&state) }
}

/// `own`: the displays whose panels differ from the shared background.
pub fn publish(s: &Settings, own: &[(String, Panel)], see_through: &[(String, u8)]) -> bool {
    let Some(root) = std::env::var_os("ProgramData") else { return false };
    let dir = PathBuf::from(root).join("WinRust");
    // the picture behind the WinRust panels; a video reaches them as frames (frames.rs)
    let backdrop = match &s.winapril_background {
        Background::Image(path) => path.as_str(),
        _ => "",
    };
    let mut text = current(s).file(backdrop);
    for (key, panel) in own {
        let value = match panel {
            Panel::None => "none".into(),
            Panel::Image(path) => format!("image|{path}"),
            Panel::Frames(index) => format!("frames|{index}"),
        };
        text.push_str(&format!("on.{key}={value}\n"));
    }
    for (key, transparency) in see_through {
        text.push_str(&format!("alpha.{key}={}\n", alpha(s, *transparency)));
    }
    let target = dir.join("winapril-theme.txt");
    if std::fs::read_to_string(&target).is_ok_and(|old| old == text) {
        return true;
    }
    // a rename moves the folder's time, which is what the readers' caches watch
    let temp = dir.join("winapril-theme.tmp");
    let written = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&temp, &text))
        .and_then(|()| std::fs::rename(&temp, &target))
        .is_ok();
    if written {
        unsafe { PostMessageW(HWND_BROADCAST, RegisterWindowMessageW(wide("WinRustStyleChanged").as_ptr()), 0, 0) };
    }
    written
}
