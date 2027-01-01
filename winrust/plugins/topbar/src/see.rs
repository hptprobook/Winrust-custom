//! Start and the flyouts with a see-through background (WinApril). Only the background fades: the window shows its
//! frames with per-pixel alpha, so text and icons stay solid. Opening and closing fades change its constant alpha.
use super::*;

/// The fade a window is at, plus one.
const FADE: &str = "winapril-fade";
/// Set while a window shows per-pixel frames.
const SEE: &str = "winapril-see";

/// The background's alpha for the window last named to `on_window`; 255: opaque. Never 0, so that clicks still land.
pub(crate) fn alpha() -> u8 {
    i18n::style::winapril::start_opacity().map_or(255, |opacity| ((255 * u32::from(opacity.min(100)) / 100) as u8).max(1))
}

fn blend(constant: u8) -> BLENDFUNCTION {
    BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: constant, AlphaFormat: AC_SRC_ALPHA as u8 }
}

unsafe fn prop(hwnd: HWND, name: &str) -> usize {
    GetPropW(hwnd, wide(name).as_ptr()) as usize
}

unsafe fn fade_of(hwnd: HWND) -> u8 {
    prop(hwnd, FADE).checked_sub(1).map_or(255, |v| v as u8)
}

/// Fades the whole window: for a flyout in place of `SetLayeredWindowAttributes`, which would end its per-pixel frames.
pub(crate) unsafe fn set_fade(hwnd: HWND, constant: u8) {
    SetPropW(hwnd, wide(FADE).as_ptr(), (usize::from(constant) + 1) as _);
    if prop(hwnd, SEE) != 0 {
        UpdateLayeredWindow(hwnd, null_mut(), null(), null(), null_mut(), null(), 0, &blend(constant), ULW_ALPHA);
    } else {
        SetLayeredWindowAttributes(hwnd, 0, constant, LWA_ALPHA);
    }
}

/// Shows the frame in `dc`, whose pixels are `bits`: what still is `background` gets `alpha`.
pub(crate) unsafe fn present(hwnd: HWND, dc: HDC, bits: *mut u32, background: &[u32], size: (i32, i32), alpha: u8) {
    if bits.is_null() || background.len() != (size.0.max(0) * size.1.max(0)) as usize {
        return;
    }
    if prop(hwnd, SEE) == 0 {
        crate::paint::layer(hwnd, true);
        SetPropW(hwnd, wide(SEE).as_ptr(), 1 as _);
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, background.len());
    px.iter_mut().zip(background).for_each(|(p, &b)| *p = crate::paint::composite_pixel(b, *p, alpha));
    let (size, from) = (SIZE { cx: size.0, cy: size.1 }, POINT { x: 0, y: 0 });
    UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &from, 0, &blend(fade_of(hwnd)), ULW_ALPHA);
}

/// Back to an ordinary frame, when the flyout's background became opaque.
pub(crate) unsafe fn opaque(hwnd: HWND) {
    if prop(hwnd, SEE) != 0 {
        RemovePropW(hwnd, wide(SEE).as_ptr());
        crate::paint::layer(hwnd, false);
        SetLayeredWindowAttributes(hwnd, 0, fade_of(hwnd), LWA_ALPHA);
    }
}
