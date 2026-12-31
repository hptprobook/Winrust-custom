//! The overlay badge an app puts on its taskbar button (`ITaskbarList3::SetOverlayIcon`): Discord's "9+", a chat
//! app's "17". The digits are pixels of the app's own 16 px icon, so scaling must not drop any of them.

use crate::*;

/// Windows draws a 16 px overlay on a 24 px button icon: two thirds of the icon, at every DPI.
pub(super) fn badge_side(size: i32) -> i32 {
    size * 2 / 3
}

/// Draws `badge` over the lower right corner of the `size` px icon at (x, y).
pub(super) unsafe fn overlay_badge(dc: HDC, badge: HICON, x: i32, y: i32, size: i32) {
    let d = badge_side(size).max(1);
    let (left, top) = (x + size - d, y + size - d);
    // DrawIconEx drops whole columns when it shrinks; GDI+ copies 1:1 at the icon's own size and filters otherwise
    if !crate::mac::draw_icon_temp(dc, badge, left as f32, top as f32, d as f32) {
        DrawIconEx(dc, left, top, badge, d, d, 0, null_mut(), DI_NORMAL);
    }
}

#[cfg(test)]
#[path = "badge_tests.rs"]
mod tests;
