//! Paints a Canvas picture with GDI+ into a bitmap that is kept between frames, and shows it as the
//! window's per-pixel-alpha content.

use super::super::sys::wide;
use std::{path::PathBuf, ptr::null_mut};
use winapril::{
    canvas::view::{Align, Picture, Shape},
    ui::Rect,
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT, SIZE},
    Graphics::{Gdi::*, GdiPlus::*},
    UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
};

const PARGB: i32 = 0x000E_200B;

pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut core::ffi::c_void,
    size: (i32, i32),
    /// The one album picture on screen. Null = it cannot be read.
    art: Option<(PathBuf, *mut GpImage)>,
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Option<Surface> {
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(null_mut(), screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Surface { dc, bitmap, old, bits, size: (width, height), art: None })
        }
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// Paints `picture` and hands it to the window, whose top left corner goes to `origin`.
    pub fn present(&mut self, hwnd: HWND, origin: (i32, i32), picture: &Picture) {
        let (width, height) = self.size;
        unsafe {
            let (mut bitmap, mut g) = (null_mut(), null_mut());
            GdipCreateBitmapFromScan0(width, height, width * 4, PARGB, self.bits.cast(), &mut bitmap);
            GdipGetImageGraphicsContext(bitmap.cast(), &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            GdipSetInterpolationMode(g, InterpolationModeHighQualityBilinear);
            GdipGraphicsClear(g, 0);
            for shape in &picture.shapes {
                self.shape(g, shape);
            }
            GdipDeleteGraphics(g);
            GdipDisposeImage(bitmap.cast());

            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let (size, from, to) = (SIZE { cx: width, cy: height }, POINT { x: 0, y: 0 }, POINT { x: origin.0, y: origin.1 });
            UpdateLayeredWindow(hwnd, null_mut(), &to, &size, self.dc, &from, 0, &blend, ULW_ALPHA);
        }
    }

    unsafe fn shape(&mut self, g: *mut GpGraphics, shape: &Shape) {
        unsafe {
            match shape {
                Shape::Box { rect, radius, color, alpha } => fill(g, *rect, *radius, argb(*color, *alpha)),
                Shape::Edge { rect, radius, color, alpha, width } => {
                    let path = rounded(*rect, *radius);
                    let mut pen = null_mut();
                    GdipCreatePen1(argb(*color, *alpha), *width, UnitPixel, &mut pen);
                    GdipDrawPath(g, pen, path);
                    GdipDeletePen(pen);
                    GdipDeletePath(path);
                }
                Shape::Text { rect, text, size, bold, struck, align, color } => {
                    let (mut family, mut font, mut format, mut brush) = (null_mut(), null_mut(), null_mut(), null_mut());
                    GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
                    if family.is_null() {
                        GdipGetGenericFontFamilySansSerif(&mut family);
                    }
                    let style = i32::from(*bold) | if *struck { 8 } else { 0 };
                    GdipCreateFont(family, *size, style, UnitPixel, &mut font);
                    GdipCreateStringFormat(StringFormatFlagsNoWrap | StringFormatFlagsNoClip, 0, &mut format);
                    let across = match align {
                        Align::Left => StringAlignmentNear,
                        Align::Center => StringAlignmentCenter,
                        Align::Right => StringAlignmentFar,
                    };
                    GdipSetStringFormatAlign(format, across);
                    GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
                    GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
                    GdipCreateSolidFill(argb(*color, 255), &mut brush);
                    let area = RectF { X: rect.x as f32, Y: rect.y as f32, Width: rect.w as f32, Height: rect.h as f32 };
                    GdipDrawString(g, wide(text).as_ptr(), -1, font, &area, format, brush.cast());
                    GdipDeleteBrush(brush.cast());
                    GdipDeleteStringFormat(format);
                    GdipDeleteFont(font);
                    GdipDeleteFontFamily(family);
                }
                Shape::Polygon { points, color } => {
                    let points: Vec<Point> = points.iter().map(|&(x, y)| Point { X: x, Y: y }).collect();
                    let mut brush = null_mut();
                    GdipCreateSolidFill(argb(*color, 255), &mut brush);
                    GdipFillPolygonI(g, brush.cast(), points.as_ptr(), points.len() as i32, FillModeAlternate);
                    GdipDeleteBrush(brush.cast());
                }
                Shape::Picture { rect, path, radius } => {
                    let picture = self.art(path);
                    if picture.is_null() {
                        return;
                    }
                    let (mut w, mut h) = (0, 0);
                    GdipGetImageWidth(picture, &mut w);
                    GdipGetImageHeight(picture, &mut h);
                    let clip = rounded(*rect, *radius);
                    GdipSetClipPath(g, clip, CombineModeReplace);
                    // the middle square of the picture
                    let side = w.min(h) as i32;
                    let (x, y) = ((w as i32 - side) / 2, (h as i32 - side) / 2);
                    GdipDrawImageRectRectI(g, picture, rect.x, rect.y, rect.w, rect.h, x, y, side, side, UnitPixel, null_mut(), 0, null_mut());
                    GdipResetClip(g);
                    GdipDeletePath(clip);
                }
            }
        }
    }

    unsafe fn art(&mut self, path: &PathBuf) -> *mut GpImage {
        if let Some((held, picture)) = &self.art
            && held == path
        {
            return *picture;
        }
        self.forget();
        let mut picture = null_mut();
        if unsafe { GdipLoadImageFromFile(wide(path).as_ptr(), &mut picture) } != 0 {
            picture = null_mut();
        }
        self.art = Some((path.clone(), picture));
        picture
    }

    fn forget(&mut self) {
        if let Some((_, picture)) = self.art.take()
            && !picture.is_null()
        {
            unsafe { GdipDisposeImage(picture) };
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.forget();
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn argb(color: u32, alpha: u8) -> u32 {
    (alpha as u32) << 24 | color
}

unsafe fn rounded(r: Rect, radius: i32) -> *mut GpPath {
    unsafe {
        let mut path = null_mut();
        GdipCreatePath(FillModeAlternate, &mut path);
        let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        if radius <= 0 {
            GdipAddPathRectangle(path, x, y, w, h);
            return path;
        }
        let d = (radius as f32 * 2.0).min(w).min(h).max(1.0);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        path
    }
}

unsafe fn fill(g: *mut GpGraphics, r: Rect, radius: i32, color: u32) {
    unsafe {
        let path = rounded(r, radius);
        let mut brush = null_mut();
        GdipCreateSolidFill(color, &mut brush);
        GdipFillPath(g, brush.cast(), path);
        GdipDeleteBrush(brush.cast());
        GdipDeletePath(path);
    }
}
