//! Draws the items of `ui` with GDI+ into a per-pixel-alpha bitmap, so surfaces can be see-through while
//! text stays solid.

use super::sys::wide;
use winapril::{
    theme::{Colors, colors},
    ui::{Item, Kind, Rect, SIDE, Target},
};
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use windows_sys::Win32::Graphics::GdiPlus::*;

const PARGB: i32 = 0x000E_200B;

pub fn start() {
    let mut token = 0;
    let input = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
    unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
}

fn argb(color: u32, alpha: u8) -> u32 {
    (alpha as u32) << 24 | color
}

thread_local! {
    /// Pictures already decoded, shrunk, by path and width. Null = cannot be read.
    static IMAGES: RefCell<HashMap<(String, u32), *mut GpImage>> = RefCell::new(HashMap::new());
}

pub fn clear_previews() {
    IMAGES.with_borrow_mut(|cache|cache.retain(|(_,width),image|{
        if *width!=640 {return true}
        if !image.is_null(){unsafe{GdipDisposeImage(*image);}}
        false
    }));
}

fn image(path: &str, width: u32) -> *mut GpImage {
    IMAGES.with(|cache| {
        *cache.borrow_mut().entry((path.to_string(), width)).or_insert_with(|| unsafe {
            let (mut full, mut small) = (null_mut(), null_mut());
            if GdipLoadImageFromFile(wide(path).as_ptr(), &mut full) != 0 {
                return null_mut();
            }
            let (mut w, mut h) = (0, 0);
            GdipGetImageWidth(full, &mut w);
            GdipGetImageHeight(full, &mut h);
            if w > 0 {
                GdipGetImageThumbnail(full, width, (h as u64 * width as u64 / w as u64).max(1) as u32, &mut small, 0, null_mut());
            }
            GdipDisposeImage(full); // also lets go of the file
            small
        })
    })
}

struct Canvas(*mut GpGraphics);

impl Canvas {
    unsafe fn path(r: Rect, radius: i32) -> *mut GpPath {
        unsafe {
            let mut p = null_mut();
            GdipCreatePath(FillModeAlternate, &mut p);
            let (x, y, w, h) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
            let d = (radius.max(1) * 2) as f32;
            GdipAddPathArc(p, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(p, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(p, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(p, x, y + h - d, d, d, 90.0, 90.0);
            GdipClosePathFigure(p);
            p
        }
    }

    fn fill(&self, r: Rect, radius: i32, color: u32) {
        unsafe {
            let p = Self::path(r, radius);
            let mut brush = null_mut();
            GdipCreateSolidFill(color, &mut brush);
            GdipFillPath(self.0, brush.cast(), p);
            GdipDeleteBrush(brush.cast());
            GdipDeletePath(p);
        }
    }

    fn stroke(&self, r: Rect, radius: i32, color: u32, width: f32) {
        unsafe {
            let p = Self::path(r, radius);
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipDrawPath(self.0, pen, p);
            GdipDeletePen(pen);
            GdipDeletePath(p);
        }
    }

    /// A soft round light, strongest in its middle.
    fn glow(&self, x: i32, y: i32, radius: i32, color: u32, alpha: u8) {
        unsafe {
            let p = Self::path(Rect { x: x - radius, y: y - radius, w: radius * 2, h: radius * 2 }, radius);
            let mut brush = null_mut();
            if GdipCreatePathGradientFromPath(p, &mut brush) == 0 {
                GdipSetPathGradientCenterColor(brush, argb(color, alpha));
                let (edge, mut count) = (argb(color, 0), 1);
                GdipSetPathGradientSurroundColorsWithCount(brush, &edge, &mut count);
                GdipFillPath(self.0, brush.cast(), p);
                GdipDeleteBrush(brush.cast());
            }
            GdipDeletePath(p);
        }
    }

    fn text(&self, r: Rect, text: &str, size: f32, bold: bool, centered: bool, color: u32) {
        unsafe {
            let (mut family, mut font, mut format, mut brush) = (null_mut(), null_mut(), null_mut(), null_mut());
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
            if family.is_null() {
                GdipGetGenericFontFamilySansSerif(&mut family);
            }
            GdipCreateFont(family, size, i32::from(bold), UnitPixel, &mut font);
            GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut format);
            GdipSetStringFormatAlign(format, if centered { StringAlignmentCenter } else { StringAlignmentNear });
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipCreateSolidFill(color, &mut brush);
            let area = RectF { X: r.x as f32, Y: r.y as f32, Width: r.w as f32, Height: r.h as f32 };
            GdipDrawString(self.0, wide(text).as_ptr(), -1, font, &area, format, brush.cast());
            GdipDeleteBrush(brush.cast());
            GdipDeleteStringFormat(format);
            GdipDeleteFont(font);
            GdipDeleteFontFamily(family);
        }
    }

    /// The picture covering `r`, cropped, within rounded corners.
    fn picture(&self, path: &str, width: u32, r: Rect, radius: i32) -> bool {
        let picture = image(path, width);
        self.draw_picture(picture,r,radius)
    }

    fn draw_picture(&self,picture:*mut GpImage,r:Rect,radius:i32)->bool {
        if picture.is_null() {
            return false;
        }
        unsafe {
            let (mut w, mut h) = (0, 0);
            GdipGetImageWidth(picture, &mut w);
            GdipGetImageHeight(picture, &mut h);
            let scale = (r.w as f32 / w.max(1) as f32).max(r.h as f32 / h.max(1) as f32);
            let (sw, sh) = ((r.w as f32 / scale) as i32, (r.h as f32 / scale) as i32);
            let clip = Self::path(r, radius);
            GdipSetClipPath(self.0, clip, CombineModeReplace);
            GdipDrawImageRectRectI(self.0, picture, r.x, r.y, r.w, r.h, (w as i32 - sw) / 2, (h as i32 - sh) / 2, sw, sh, UnitPixel, null_mut(), 0, null_mut());
            GdipResetClip(self.0);
            GdipDeletePath(clip);
        }
        true
    }
}

pub struct Scene<'a> {
    pub items: &'a [Item],
    pub colors: Colors,
    pub size: (i32, i32),
    pub popup: bool,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    /// Picture behind the panel, and in each preview.
    pub backdrop: Option<String>,
    pub previews: [Option<String>; 2],
}

/// Draws into `bits` (top-down premultiplied BGRA of `pixels` size).
pub fn draw(scene: &Scene, bits: *mut u8, pixels: (i32, i32), scale: f32) {
    let c = scene.colors;
    let surface = (c.alpha as u32 * 255 / 100) as u8;
    let panel = ((c.alpha as u32 + 100) * 255 / 200) as u8;
    let (width, height) = scene.size;
    unsafe {
        let (mut bitmap, mut g) = (null_mut(), null_mut());
        GdipCreateBitmapFromScan0(pixels.0, pixels.1, pixels.0 * 4, PARGB, bits, &mut bitmap);
        GdipGetImageGraphicsContext(bitmap.cast(), &mut g);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBilinear);
        GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
        GdipGraphicsClear(g, 0);
        let canvas = Canvas(g);

        let whole = Rect { x: 0, y: 0, w: width, h: height };
        canvas.fill(whole, 19, argb(c.bg, surface));
        // frosted glass: the WinRust picture, blurred by shrinking it far down, under a wash
        if let Some(path) = &scene.backdrop
            && c.effects
            && canvas.picture(path, 64, whole, 19)
        {
            canvas.fill(whole, 19, argb(c.bg, (surface as u32 * 4 / 5) as u8));
        }
        if c.effects {
            canvas.glow(width - 120, 40, 320, c.accent, 46);
            canvas.glow(80, height, 300, c.hover, 120);
        }
        if !scene.popup {
            canvas.fill(Rect { x: 8, y: 60, w: SIDE - 16, h: height - 68 }, 17, argb(c.side, surface));
        }
        canvas.stroke(Rect { x: 0, y: 0, w: width - 1, h: height - 1 }, 19, argb(c.line, 255), 1.0);

        for (i, item) in scene.items.iter().enumerate() {
            let r = item.rect;
            let hovered = scene.hover == Some(i) && item.cmd.is_some();
            let inner = |x: i32, y: i32, w: i32, h: i32| Rect { x: r.x + x, y: r.y + y, w, h };
            let text = argb(c.text, 255);
            let dim = argb(c.dim, 255);
            let card = argb(if hovered { c.hover } else { c.card }, panel);
            match item.kind {
                Kind::Nav { on } => {
                    if on || hovered {
                        canvas.fill(r, 9, argb(if on { c.active } else { c.hover }, panel));
                    }
                    if on {
                        canvas.fill(inner(0, 10, 3, r.h - 20), 1, argb(c.accent, 255));
                    }
                    canvas.text(inner(14, 0, r.w - 20, r.h), &item.text, 14.0, on, false, text);
                }
                Kind::Button { primary: true } => {
                    canvas.fill(r, 9, argb(c.accent, 255));
                    if hovered {
                        canvas.stroke(r, 9, text, 1.5);
                    }
                    canvas.text(r, &item.text, 13.5, true, true, argb(c.on_accent, 255));
                }
                Kind::Button { primary: false } => {
                    canvas.fill(r, 9, card);
                    canvas.stroke(r, 9, argb(c.line, 255), 1.0);
                    canvas.text(r, &item.text, 13.5, false, true, text);
                }
                Kind::Card => {
                    canvas.fill(r, 13, card);
                    canvas.stroke(r, 13, argb(c.line, 255), 1.0);
                    canvas.text(inner(14, 12, r.w - 24, 22), &item.text, 14.0, true, false, text);
                    canvas.text(inner(14, 38, r.w - 24, 20), &item.sub, 12.0, false, false, dim);
                }
                Kind::Toggle { on } => {
                    canvas.fill(r, 13, card);
                    canvas.stroke(r, 13, argb(c.line, 255), 1.0);
                    let single = item.sub.is_empty();
                    canvas.text(inner(16, if single { 0 } else { 7 }, r.w - 90, if single { r.h } else { 24 }), &item.text, 14.0, true, false, text);
                    canvas.text(inner(16, 31, r.w - 90, 20), &item.sub, 12.0, false, false, dim);
                    let track = inner(r.w - 62, (r.h - 24) / 2, 44, 24);
                    canvas.fill(track, 12, argb(if on { c.accent } else { c.line }, 255));
                    let knob = Rect { x: track.x + if on { 23 } else { 3 }, y: track.y + 3, w: 18, h: 18 };
                    canvas.fill(knob, 9, argb(if on { c.on_accent } else { c.text }, 255));
                }
                Kind::Slider { value, max } => {
                    canvas.fill(r, 13, argb(c.card, panel));
                    canvas.text(inner(16, 4, r.w - 32, 24), &item.text, 13.5, false, false, text);
                    let track = inner(16, 36, r.w - 32, 6);
                    canvas.fill(track, 3, argb(c.line, 255));
                    let done = (track.w * value.min(max) as i32 / max.max(1) as i32).max(6);
                    canvas.fill(Rect { w: done, ..track }, 3, argb(c.accent, 255));
                    canvas.fill(Rect { x: track.x + done - 9, y: track.y - 6, w: 18, h: 18 }, 9, argb(c.accent, 255));
                }
                Kind::Swatch { accent, on } => {
                    let own = colors(accent, c.light, 0, false).accent;
                    canvas.fill(inner(4, 4, r.w - 8, r.h - 8), (r.w - 8) / 2, argb(own, 255));
                    if on || hovered {
                        canvas.stroke(r, r.w / 2, text, if on { 2.0 } else { 1.0 });
                    }
                }
                Kind::Dot { color, on } => {
                    canvas.fill(inner(4, 4, r.w - 8, r.h - 8), (r.w - 8) / 2, argb(color, 255));
                    canvas.stroke(inner(4, 4, r.w - 9, r.h - 9), (r.w - 8) / 2, argb(c.line, 255), 1.0);
                    if on || hovered {
                        canvas.stroke(r, r.w / 2, text, if on { 2.0 } else { 1.0 });
                    }
                }
                Kind::Thumbnail{selected,ready}=>{
                    canvas.fill(r,12,argb(c.active,255));
                    if ready {
                        let h=super::library::bitmap(&item.sub);
                        let mut bitmap=null_mut();
                        if h!=0 && GdipCreateBitmapFromHBITMAP(h as _,null_mut(),&mut bitmap)==0 {
                            canvas.draw_picture(bitmap.cast(),r,12);
                            GdipDisposeImage(bitmap.cast());
                        }
                    }
                    canvas.fill(inner(4,r.h-29,r.w-8,25),8,argb(c.bg,230));
                    canvas.text(inner(10,r.h-29,r.w-20,25),&item.text,12.5,false,false,text);
                    canvas.stroke(r,12,argb(if selected||hovered{c.accent}else{c.line},255),if selected{3.0}else{1.0});
                }
                Kind::Preview { target } => {
                    canvas.fill(r, 17, argb(c.active, 255));
                    canvas.glow(r.x + r.w * 3 / 4, r.y + r.h / 3, r.h / 2, c.accent, 120);
                    if let Some(path) = &scene.previews[usize::from(target == Target::Windows)] {
                        canvas.picture(path, 640, r, 17);
                    }
                    canvas.stroke(r, 17, argb(c.line, 255), 1.0);
                    let chip = inner(10, r.h - 36, r.w - 20, 26);
                    canvas.fill(chip, 9, argb(c.bg, 220));
                    canvas.text(Rect { x: chip.x + 10, w: chip.w - 20, ..chip }, &item.text, 12.5, false, false, text);
                }
                Kind::Title => canvas.text(r, &item.text, 22.0, true, false, text),
                Kind::Heading => canvas.text(r, &item.text, 15.0, true, false, text),
                Kind::Text => canvas.text(r, &item.text, 13.0, false, false, dim),
                Kind::Warning => canvas.text(r, &format!("! {}", item.text), 13.0, false, false, text),
            }
            if scene.focus == Some(i) {
                canvas.stroke(Rect { x: r.x - 2, y: r.y - 2, w: r.w + 4, h: r.h + 4 }, 11, argb(c.accent, 255), 2.0);
            }
        }
        GdipDeleteGraphics(g);
        GdipDisposeImage(bitmap.cast());
    }
}
