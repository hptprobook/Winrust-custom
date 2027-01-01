//! Paints a Canvas picture with GDI+ into a bitmap that is kept between frames, and shows it as the
//! window's per-pixel-alpha content.

use super::super::sys::wide;
use std::{
    path::{Path, PathBuf},
    ptr::null_mut,
};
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
/// Pictures kept: the album, the photo frame and the pictures of the user's widgets.
const PICTURES: usize = 12;

pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut core::ffi::c_void,
    size: (i32, i32),
    pictures: Pictures,
}

/// The pictures on screen, each already cut down to its place. Null = the file cannot be read.
#[derive(Default)]
pub struct Pictures(Vec<(PathBuf, (i32, i32), *mut GpImage)>);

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
            Some(Surface { dc, bitmap, old, bits, size: (width, height), pictures: Pictures::default() })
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
            paint(g, &picture.shapes, &mut self.pictures);
            GdipDeleteGraphics(g);
            GdipDisposeImage(bitmap.cast());

            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let (size, from, to) = (SIZE { cx: width, cy: height }, POINT { x: 0, y: 0 }, POINT { x: origin.0, y: origin.1 });
            UpdateLayeredWindow(hwnd, null_mut(), &to, &size, self.dc, &from, 0, &blend, ULW_ALPHA);
        }
    }
}

/// Paints `shapes` onto `g`, whose transform says where they go.
///
/// # Safety
/// `g` must be a live GDI+ graphics.
pub unsafe fn paint(g: *mut GpGraphics, shapes: &[Shape], pictures: &mut Pictures) {
    for shape in shapes {
        unsafe { one(g, shape, pictures) };
    }
}

unsafe fn one(g: *mut GpGraphics, shape: &Shape, pictures: &mut Pictures) {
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
                // thin, large numbers
                let names: &[&str] = if !*bold && *size >= 32.0 {
                    &["Segoe UI Light", "Segoe UI"]
                } else {
                    &["Segoe UI"]
                };
                for name in names {
                    GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family);
                    if !family.is_null() {
                        break;
                    }
                }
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
                // a large number is made smaller rather than cut: fonts differ in width
                if *size >= 28.0 {
                    let room = RectF { X: 0.0, Y: 0.0, Width: 100_000.0, Height: rect.h as f32 };
                    let mut used = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
                    let text = wide(text);
                    GdipMeasureString(g, text.as_ptr(), -1, font, &room, format, &mut used, null_mut(), null_mut());
                    // the measure is a little short of what is drawn
                    let room = rect.w as f32 * 0.94;
                    if used.Width > room {
                        GdipDeleteFont(font);
                        GdipCreateFont(family, size * room / used.Width, style, UnitPixel, &mut font);
                    }
                    GdipSetStringFormatTrimming(format, StringTrimmingNone);
                }
                GdipCreateSolidFill(argb(*color, 255), &mut brush);
                let area = RectF { X: rect.x as f32, Y: rect.y as f32, Width: rect.w as f32, Height: rect.h as f32 };
                GdipDrawString(g, wide(text).as_ptr(), -1, font, &area, format, brush.cast());
                GdipDeleteBrush(brush.cast());
                GdipDeleteStringFormat(format);
                GdipDeleteFont(font);
                GdipDeleteFontFamily(family);
            }
            Shape::Polygon { points, color, alpha } => {
                let points = corners(points);
                let mut brush = null_mut();
                GdipCreateSolidFill(argb(*color, *alpha), &mut brush);
                GdipFillPolygonI(g, brush.cast(), points.as_ptr(), points.len() as i32, FillModeAlternate);
                GdipDeleteBrush(brush.cast());
            }
            Shape::Line { points, color, width } => {
                let points = corners(points);
                let mut pen = null_mut();
                GdipCreatePen1(argb(*color, 255), *width, UnitPixel, &mut pen);
                GdipSetPenLineJoin(pen, LineJoinRound);
                GdipDrawLinesI(g, pen, points.as_ptr(), points.len() as i32);
                GdipDeletePen(pen);
            }
            Shape::Arc { rect, start, sweep, color, width } => {
                let mut pen = null_mut();
                GdipCreatePen1(argb(*color, 255), *width, UnitPixel, &mut pen);
                GdipDrawArc(g, pen, rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32, *start, *sweep);
                GdipDeletePen(pen);
            }
            Shape::Picture { rect, path, radius } => {
                let picture = pictures.get(path, (rect.w, rect.h));
                if picture.is_null() {
                    return;
                }
                let (mut w, mut h) = (0, 0);
                GdipGetImageWidth(picture, &mut w);
                GdipGetImageHeight(picture, &mut h);
                let clip = rounded(*rect, *radius);
                GdipSetClipPath(g, clip, CombineModeReplace);
                // the middle of the picture, in the shape of its place
                let (x, y) = ((w as i32 - rect.w) / 2, (h as i32 - rect.h) / 2);
                GdipDrawImageRectRectI(g, picture, rect.x, rect.y, rect.w, rect.h, x, y, rect.w, rect.h, UnitPixel, null_mut(), 0, null_mut());
                GdipResetClip(g);
                GdipDeletePath(clip);
            }
        }
    }
}

impl Pictures {
    unsafe fn get(&mut self, path: &Path, size: (i32, i32)) -> *mut GpImage {
        if let Some(held) = self.0.iter().find(|p| p.0 == path && p.1 == size) {
            return held.2;
        }
        while self.0.len() >= PICTURES {
            release(self.0.remove(0).2);
        }
        let picture = unsafe { load(path, size) };
        self.0.push((path.to_path_buf(), size, picture));
        picture
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        for (_, _, picture) in self.0.drain(..) {
            release(picture);
        }
    }
}

fn corners(points: &[(i32, i32)]) -> Vec<Point> {
    points.iter().map(|&(x, y)| Point { X: x, Y: y }).collect()
}

fn release(picture: *mut GpImage) {
    if !picture.is_null() {
        unsafe { GdipDisposeImage(picture) };
    }
}

/// The file scaled so that it just covers `size`. A copy, so the file is not held open and a large photo
/// is not scaled again on every frame.
unsafe fn load(path: &Path, size: (i32, i32)) -> *mut GpImage {
    unsafe {
        let mut whole = null_mut();
        if GdipLoadImageFromFile(wide(path).as_ptr(), &mut whole) != 0 {
            return null_mut();
        }
        turn(whole);
        let (mut w, mut h) = (0, 0);
        GdipGetImageWidth(whole, &mut w);
        GdipGetImageHeight(whole, &mut h);
        let mut small = null_mut();
        if w > 0 && h > 0 {
            let scale = (size.0 as f32 / w as f32).max(size.1 as f32 / h as f32);
            let (sw, sh) = ((w as f32 * scale).ceil() as u32, (h as f32 * scale).ceil() as u32);
            if GdipGetImageThumbnail(whole, sw.max(1), sh.max(1), &mut small, 0, null_mut()) != 0 {
                small = null_mut();
            }
        }
        GdipDisposeImage(whole);
        small
    }
}

/// Phones store a photo lying down and note which way is up.
unsafe fn turn(picture: *mut GpImage) {
    const ORIENTATION: u32 = 0x0112;
    unsafe {
        let mut size = 0;
        if GdipGetPropertyItemSize(picture, ORIENTATION, &mut size) != 0 || (size as usize) < size_of::<PropertyItem>() {
            return;
        }
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let item = buffer.as_mut_ptr().cast::<PropertyItem>();
        if GdipGetPropertyItem(picture, ORIENTATION, size, item) != 0 || (*item).value.is_null() {
            return;
        }
        let way = match (*item).value.cast::<u16>().read_unaligned() {
            3 => Rotate180FlipNone,
            6 => Rotate90FlipNone,
            8 => Rotate270FlipNone,
            _ => return,
        };
        GdipImageRotateFlip(picture, way);
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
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
