//! Windows' own wallpaper: picture, per display, span, and the way back to what the user had.

use super::{sys, wide};
use windows::{
    Win32::{
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree},
        UI::Shell::{
            Common::ITEMIDLIST, DESKTOP_SLIDESHOW_OPTIONS, DESKTOP_WALLPAPER_POSITION, DWPOS_SPAN, DesktopWallpaper,
            IDesktopWallpaper, ILCreateFromPathW, ILFree, SHCreateShellItemArrayFromIDLists, SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};
use windows_sys::Win32::System::Registry::*;
use winapril::{
    displays::Desktop,
    original::{Original, Slideshow},
};

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";
const TYPE: &str = "BackgroundType";

fn background_type() -> Option<u32> {
    let (mut value, mut size) = (0u32, 4u32);
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(TYPE).as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut size)
    };
    (status == 0).then_some(value)
}

fn set_background_type(value: u32) {
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(TYPE).as_ptr(), REG_DWORD, (&raw const value).cast(), 4);
    }
}

fn shell() -> Option<IDesktopWallpaper> {
    unsafe {
        // already initialised on this thread is fine
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()
    }
}

/// Takes the string Windows allocated.
fn take(s: PWSTR) -> String {
    unsafe {
        let text = if s.is_null() { String::new() } else { s.to_string().unwrap_or_default() };
        CoTaskMemFree(Some(s.0.cast()));
        text
    }
}

/// The ids of the connected displays, as Windows wants them back.
fn displays(w: &IDesktopWallpaper) -> Vec<String> {
    unsafe {
        let count = w.GetMonitorDevicePathCount().unwrap_or(0);
        (0..count).filter_map(|i| w.GetMonitorDevicePathAt(i).ok().map(take)).filter(|id| !id.is_empty()).collect()
    }
}

fn slideshow(w: &IDesktopWallpaper) -> Option<Slideshow> {
    unsafe {
        let array = w.GetSlideshow().ok()?;
        let items: Vec<String> = (0..array.GetCount().ok()?)
            .filter_map(|i| array.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok().map(take))
            .collect();
        let (mut options, mut tick) = (DESKTOP_SLIDESHOW_OPTIONS::default(), 0);
        w.GetSlideshowOptions(&mut options, &mut tick).ok()?;
        (!items.is_empty()).then_some(Slideshow { items, options: options.0, tick })
    }
}

fn set_slideshow(w: &IDesktopWallpaper, show: &Slideshow) -> bool {
    unsafe {
        let ids: Vec<*const ITEMIDLIST> =
            show.items.iter().map(|p| ILCreateFromPathW(&HSTRING::from(p)).cast_const()).filter(|p| !p.is_null()).collect();
        let done = !ids.is_empty()
            && SHCreateShellItemArrayFromIDLists(&ids).and_then(|array| w.SetSlideshow(&array)).is_ok()
            && w.SetSlideshowOptions(DESKTOP_SLIDESHOW_OPTIONS(show.options), show.tick).is_ok();
        ids.iter().for_each(|id| ILFree(Some(*id)));
        done
    }
}

pub fn capture() -> Original {
    let mut original = Original { path: sys::wallpaper(), background_type: background_type(), ..Original::default() };
    let Some(w) = shell() else { return original };
    unsafe {
        original.position = w.GetPosition().ok().map(|p| p.0);
        original.monitors = displays(&w)
            .into_iter()
            .filter_map(|id| {
                let picture = w.GetWallpaper(&HSTRING::from(&id)).ok().map(take)?;
                Some((id.to_lowercase(), picture))
            })
            .collect();
    }
    if original.background_type == Some(2) {
        original.slideshow = slideshow(&w);
    }
    original
}

fn set_one(w: &IDesktopWallpaper, id: &str, path: &str) -> bool {
    unsafe { w.SetWallpaper(&HSTRING::from(id), &HSTRING::from(path)).is_ok() }
}

/// Shows `want`; `original` supplies what the displays it does not name keep. False when Windows refused.
pub fn apply(want: &Desktop, original: &Original) -> bool {
    set_background_type(0);
    let w = shell();
    if let Some(w) = &w {
        let position = match want {
            Desktop::Span(_) => Some(DWPOS_SPAN),
            _ => original.position.map(DESKTOP_WALLPAPER_POSITION),
        };
        if let Some(position) = position {
            unsafe {
                let _ = w.SetPosition(position);
            }
        }
    }
    let everywhere = |path: &str| match &w {
        Some(w) => unsafe { w.SetWallpaper(PCWSTR::null(), &HSTRING::from(path)).is_ok() },
        None => sys::set_wallpaper(path),
    };
    match want {
        Desktop::Keep => true,
        Desktop::All(path) | Desktop::Span(path) => everywhere(path),
        Desktop::Each(own) => {
            let Some(w) = &w else { return false };
            let mut done = true;
            for id in displays(w) {
                let key = id.to_lowercase();
                match own.iter().find(|(k, _)| *k == key) {
                    Some((_, path)) => done &= set_one(w, &id, path),
                    // a solid colour has no picture to give back
                    None if !original.picture(&key).is_empty() => done &= set_one(w, &id, original.picture(&key)),
                    None => {}
                }
            }
            done
        }
    }
}

pub fn restore(original: &Original) -> bool {
    let w = shell();
    let mut done = true;
    if let Some(w) = &w
        && let Some(position) = original.position
    {
        unsafe {
            let _ = w.SetPosition(DESKTOP_WALLPAPER_POSITION(position));
        }
    }
    let shown = match (&w, &original.slideshow) {
        (Some(w), Some(show)) => set_slideshow(w, show),
        _ => false,
    };
    if !shown {
        done &= sys::set_wallpaper(&original.path);
        if let Some(w) = &w
            && original.monitors.iter().any(|(_, p)| *p != original.path)
        {
            for id in displays(w) {
                let picture = original.picture(&id.to_lowercase());
                if !picture.is_empty() {
                    done &= set_one(w, &id, picture);
                }
            }
        }
    }
    // last: the calls above turn picture mode on
    if let Some(value) = original.background_type {
        set_background_type(value);
    }
    done
}
