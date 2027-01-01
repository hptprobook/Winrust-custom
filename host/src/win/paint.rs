//! Draws the items of `ui` with GDI+ into a per-pixel-alpha bitmap, so surfaces can be see-through while
//! text stays solid.

use super::sys::wide;
use winapril::{
    icons,
    theme::{self, Colors, colors},
    ui::{self, Item, Kind, Page, Rect},
};
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use winapril::canvas::view::Picture;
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
    /// The pictures inside the Canvas preview.
    static BOARD: RefCell<super::canvas::Pictures> = RefCell::default();
    /// Pictures already decoded, shrunk, by path and width. Null = cannot be read.
    static IMAGES: RefCell<HashMap<(String, u32), *mut GpImage>> = RefCell::new(HashMap::new());
}

pub fn clear_previews() {
    IMAGES.with_borrow_mut(|cache|cache.retain(|(_,width),image|{
        if *width<640 {return true}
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
        self.string(r, text, size, bold, centered, color, StringFormatFlagsNoWrap);
    }

    #[allow(clippy::too_many_arguments)]
    fn string(&self, r: Rect, text: &str, size: f32, bold: bool, centered: bool, color: u32, flags: i32) {
        unsafe {
            let (mut family, mut font, mut format, mut brush) = (null_mut(), null_mut(), null_mut(), null_mut());
            GdipCreateFontFamilyFromName(wide("Segoe UI").as_ptr(), null_mut(), &mut family);
            if family.is_null() {
                GdipGetGenericFontFamilySansSerif(&mut family);
            }
            GdipCreateFont(family, size, i32::from(bold), UnitPixel, &mut font);
            GdipCreateStringFormat(flags, 0, &mut format);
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

    fn line(&self, points: &[(f32, f32)], color: u32, width: f32) {
        let points: Vec<PointF> = points.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(color, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawLines(self.0, pen, points.as_ptr(), points.len() as i32);
            GdipDeletePen(pen);
        }
    }

    /// A sidebar icon, its 24 unit grid `size` wide at (x, y).
    fn icon(&self, page: Page, x: i32, y: i32, size: f32, color: u32) {
        self.glyph(icons::lines(page), x, y, size, color);
    }

    fn glyph(&self, lines: Vec<icons::Line>, x: i32, y: i32, size: f32, color: u32) {
        let k = size / 24.0;
        for line in lines {
            let at: Vec<(f32, f32)> = line.iter().map(|p| (x as f32 + p.0 * k, y as f32 + p.1 * k)).collect();
            self.line(&at, color, 1.6);
        }
    }

    /// The WinApril mark: three slanted shapes, each with its own gradient.
    fn logo(&self, x: i32, y: i32, size: i32) {
        type Shape = (&'static [(f32, f32)], u32, u32);
        const SHAPES: [Shape; 3] = [
            (&[(2.0, 14.0), (23.0, 14.0), (38.0, 71.0), (26.0, 88.0)], 0x0ACAF7, 0x2256E8),
            (&[(26.0, 88.0), (43.0, 30.0), (45.0, 27.0), (48.0, 26.0), (59.0, 26.0), (74.0, 88.0), (56.0, 88.0), (50.0, 64.0), (43.0, 88.0)], 0x648AFF, 0x4025BD),
            (&[(56.0, 88.0), (77.0, 14.0), (98.0, 14.0), (74.0, 88.0)], 0xB586FF, 0x6332ED),
        ];
        let k = size as f32 / 100.0;
        for (points, from, to) in SHAPES {
            let at: Vec<PointF> = points.iter().map(|p| PointF { X: x as f32 + p.0 * k, Y: y as f32 + p.1 * k }).collect();
            let start = PointF { X: x as f32, Y: y as f32 };
            let end = PointF { X: x as f32 + size as f32 * 0.35, Y: y as f32 + size as f32 };
            unsafe {
                let mut brush = null_mut();
                if GdipCreateLineBrush(&start, &end, argb(from, 255), argb(to, 255), WrapModeTileFlipXY, &mut brush) == 0 {
                    GdipFillPolygon(self.0, brush.cast(), at.as_ptr(), at.len() as i32, FillModeAlternate);
                    GdipDeleteBrush(brush.cast());
                }
            }
        }
    }

    /// The arrow of a closed list.
    fn chevron(&self, x: i32, y: i32, color: u32) {
        let (x, y) = (x as f32, y as f32);
        self.line(&[(x - 4.5, y - 2.0), (x, y + 2.5), (x + 4.5, y - 2.0)], color, 1.6);
    }

    /// The picture covering `r`, cropped, within rounded corners.
    fn picture(&self, path: &str, width: u32, r: Rect, radius: i32) -> bool {
        let picture = image(path, width);
        self.draw_picture(picture,r,radius)
    }

    /// A picture file, or a video's still.
    fn media(&self, path: &str, r: Rect, radius: i32) {
        if path.is_empty() || self.picture(path, 640, r, radius) {
            return;
        }
        let h = super::library::poster(path);
        let mut bitmap = null_mut();
        if h != 0 && unsafe { GdipCreateBitmapFromHBITMAP(h as _, null_mut(), &mut bitmap) } == 0 {
            self.draw_picture(bitmap.cast(), r, radius);
            unsafe { GdipDisposeImage(bitmap.cast()) };
        }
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
    pub viewport: Option<&'a ui::flow::Viewport>,
    pub items: &'a [Item],
    pub colors: Colors,
    pub size: (i32, i32),
    pub popup: bool,
    pub hover: Option<usize>,
    pub focus: Option<usize>,
    /// Picture behind a see-through panel, and in the library preview.
    pub backdrop: Option<String>,
    pub preview: Option<String>,
    /// The Canvas, built for the size of the `Board` item.
    pub board: Option<&'a Picture>,
}

/// Draws into `bits` (top-down premultiplied BGRA of `pixels` size).
pub fn draw(scene: &Scene, bits: *mut u8, pixels: (i32, i32), scale: f32) {
    let c = theme::panel(scene.colors);
    // never fully clear: a layered window lets the pointer through where its alpha is 0
    let surface = ((c.alpha as u32 * 255 / 100) as u8).max(1);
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
        // the background is painted solid and made see-through as one, so that its layers do not add up
        canvas.fill(whole, 19, argb(c.bg, 255));
        // frosted glass: the WinRust picture, blurred by shrinking it far down, under a wash
        if let Some(path) = &scene.backdrop
            && c.effects
            && c.alpha < 100
            && canvas.picture(path, 64, whole, 19)
        {
            canvas.fill(whole, 19, argb(c.bg, 204));
        }
        let sidebar=scene.items.iter().find(|i|matches!(i.kind,Kind::Side{..})).map_or(0,|i|i.rect.w+16);
        if !scene.popup && sidebar>0 {
            let side = Rect { x: 0, y: 0, w: sidebar, h: height };
            let clip = Canvas::path(side, 1);
            GdipSetClipPath(g, clip, CombineModeReplace);
            canvas.fill(whole, 19, argb(c.side, 255));
            GdipResetClip(g);
            GdipDeletePath(clip);
        }
        if surface < 255 {
            GdipFlush(g, FlushIntentionSync);
            let all = std::slice::from_raw_parts_mut(bits, (pixels.0 * pixels.1 * 4) as usize);
            for p in all.as_chunks_mut::<4>().0 {
                if p[3] > 0 {
                    // premultiplied: the colours go down with the alpha
                    *p = p.map(|v| (u16::from(v) * u16::from(surface) / 255) as u8);
                    p[3] = p[3].max(1);
                }
            }
        }
        if !scene.popup && sidebar>0 {
            canvas.fill(Rect { x: sidebar - 1, y: 0, w: 1, h: height }, 1, argb(c.line, 255));
        }
        canvas.stroke(Rect { x: 0, y: 0, w: width - 1, h: height - 1 }, 19, argb(c.line, 255), 1.0);

        for (i, item) in scene.items.iter().enumerate() {
            if let Some(v)=scene.viewport {
                if i==v.end {GdipResetClip(g);}
                if i==v.start && v.start<v.end {
                    GdipSetClipRectI(g,0,ui::HEADER,width,height-ui::HEADER,CombineModeReplace);
                }
            }
            let r = item.rect;
            if r.w<=0 || r.h<=0 || r.y+r.h<0 || r.y>height {continue}
            let hovered = scene.hover == Some(i) && item.cmd.is_some();
            let inner = |x: i32, y: i32, w: i32, h: i32| Rect { x: r.x + x, y: r.y + y, w, h };
            let text = argb(c.text, 255);
            let dim = argb(c.dim, 255);
            let card = argb(if hovered { c.hover } else { c.card }, surface);
            match item.kind {
                Kind::LibraryScroll{row,last}=>{
                    canvas.fill(inner(8,0,4,r.h),2,argb(c.line,255));
                    let top=((r.h-38) as usize*row/last.max(1)) as i32;
                    canvas.fill(inner(6,top,8,38),4,argb(if hovered{c.accent}else{c.dim},255));
                }
                Kind::Scrim => canvas.fill(r, 19, argb(0x0B0C14, 150)),
                Kind::Finder { typed, editing } => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(if editing { c.accent } else { c.line }, 255), if editing { 2.0 } else { 1.0 });
                    let (x, y) = ((r.x + 18) as f32, (r.y + r.h / 2 - 2) as f32);
                    canvas.stroke(Rect { x: r.x + 12, y: r.y + r.h / 2 - 8, w: 12, h: 12 }, 6, dim, 1.6);
                    canvas.line(&[(x + 4.0, y + 4.0), (x + 9.0, y + 9.0)], dim, 1.6);
                    let ink = if typed || editing { text } else { dim };
                    canvas.text(inner(36, 0, r.w - 42, r.h), &item.text, 13.5, false, false, ink);
                }
                Kind::Nav { on } => {
                    if on || hovered {
                        canvas.fill(r, 8, argb(if on { c.active } else { c.hover }, surface));
                    }
                    if on {
                        canvas.fill(inner(0, r.h/4, 3, r.h/2), 1, argb(c.accent, 255));
                    }
                    use ui::Cmd;
                    let own=if scene.popup {item.cmd.and_then(icons::command)} else {None};
                    let icon=if scene.popup {match item.cmd {
                        Some(Cmd::OpenPanel)=>Some(Page::Overview),
                        Some(Cmd::OpenDownloads)=>Some(Page::Downloads),
                        Some(Cmd::OpenExplorer)=>Some(Page::Explorer),
                        Some(Cmd::ManageApps)=>Some(Page::Components),
                        Some(Cmd::Capture(_))=>Some(Page::Capture),
                        Some(Cmd::ClipboardOpen|Cmd::ClipboardPause)=>Some(Page::Clipboard),
                        Some(Cmd::Restore(_))=>Some(Page::Recovery),
                        Some(Cmd::OpenUpdate)=>Some(Page::Update),
                        Some(Cmd::Pause(_))=>Some(Page::Wallpaper),
                        Some(Cmd::Flip(_))=>Some(Page::Taskbar),
                        _=>None,
                    }}else{None};
                    let lines=own.or_else(||icon.map(icons::lines));
                    let pad=if let Some(lines)=lines {canvas.glyph(lines,r.x+12,r.y+9,18.0,argb(c.accent,255));40}else{14};
                    canvas.text(inner(pad, 0, r.w-pad-6, r.h), &item.text, 14.0, on, false, text);
                }
                Kind::Button { primary: true } => {
                    // an unusable button stays visible, faded
                    let on = item.cmd.is_some() || item.text.is_empty();
                    canvas.fill(r, 8, argb(c.accent, if on { 255 } else { 110 }));
                    if hovered {
                        canvas.stroke(r, 8, text, 1.5);
                    }
                    canvas.text(r, &item.text, 13.5, true, true, argb(c.on_accent, 255));
                }
                Kind::Button { primary: false } => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(c.line, 255), 1.0);
                    canvas.text(r, &item.text, 13.5, false, true, if item.cmd.is_some() { text } else { dim });
                }
                Kind::Side { on, page } => {
                    if on || hovered {
                        canvas.fill(r, 8, argb(if on { c.active } else { c.hover }, surface));
                    }
                    if on {
                        canvas.fill(inner(0, r.h/4, 4, r.h/2), 2, argb(c.accent, 255));
                    }
                    let ink = if on { argb(c.accent, 255) } else { text };
                    let glyph=(r.h-3).clamp(12,20);
                    let lines = item.cmd.and_then(icons::command).unwrap_or_else(|| icons::lines(page));
                    canvas.glyph(lines, r.x + 14, r.y + (r.h-glyph)/2, glyph as f32, ink);
                    if r.w>64 {canvas.text(inner(40, 0, r.w - 42, r.h), &item.text, 13.5, on, false, ink);}
                }
                Kind::Clip { on, mark } => {
                    canvas.fill(r, 8, argb(if on { c.active } else if hovered { c.hover } else { c.card }, surface));
                    if on {
                        canvas.fill(inner(0, r.h/4, 3, r.h/2), 1, argb(c.accent, 255));
                    }
                    let slot = winapril::clipboard::popup::SLOT;
                    let slot = inner(slot.x, slot.y, slot.w, slot.h);
                    canvas.stroke(r,8,argb(if on {c.accent}else{c.line},180),1.0);
                    canvas.fill(slot, 8, argb(c.active, 230));
                    canvas.text(slot, mark, 13.0, true, true, argb(c.accent,255));
                    canvas.text(inner(76, 5, r.w - 86, 22), &item.text, 13.5, false, false, text);
                    canvas.text(inner(76, 27, r.w - 86, 18), &item.sub, 12.0, false, false, dim);
                }
                Kind::Group => canvas.text(r, &item.text, 11.0, true, false, dim),
                Kind::Brand => canvas.text(r, &item.text, 21.0, true, false, text),
                Kind::Logo => canvas.logo(r.x, r.y, r.w),
                Kind::Icon { page } => canvas.icon(page, r.x, r.y, r.w as f32, argb(c.accent, 255)),
                Kind::Search { active } => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(if active { c.accent } else { c.line }, 255), if active { 2.0 } else { 1.0 });
                    let (x, y) = ((r.x + 20) as f32, (r.y + r.h / 2 - 2) as f32);
                    canvas.stroke(Rect { x: r.x + 14, y: r.y + r.h / 2 - 8, w: 12, h: 12 }, 6, dim, 1.6);
                    canvas.line(&[(x + 4.0, y + 4.0), (x + 9.0, y + 9.0)], dim, 1.6);
                    let typed = active && item.text != "Tìm cài đặt" && item.text != "Search settings";
                    if r.w>86 {canvas.text(inner(40, 0, r.w - if r.w<235 {46}else{100}, r.h), &item.text, 14.0, false, false, if typed { text } else { dim });}
                    if r.w>=235 {canvas.text(inner(r.w - 56, 0, 48, r.h), &item.sub, 12.0, false, true, dim);}
                }
                Kind::Appearance => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(c.line, 255), 1.0);
                    canvas.fill(inner(14, r.h / 2 - 6, 12, 12), 6, argb(c.accent, 255));
                    canvas.text(inner(33, 0, r.w - 37, r.h), &item.text, 13.5, false, false, text);
                }
                Kind::Quiet => {
                    if hovered {
                        canvas.fill(r, 8, argb(c.hover, surface));
                    }
                    // the window's own buttons are drawn: the font's characters differ in size and weight
                    let (x, y) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
                    match item.cmd {
                        Some(ui::Cmd::Navigation) => {
                            for dy in [-5.0, 0.0, 5.0] {
                                canvas.line(&[(x - 7.0, y + dy), (x + 7.0, y + dy)], text, 1.4);
                            }
                        }
                        Some(ui::Cmd::Minimize) => canvas.line(&[(x - 6.0, y), (x + 6.0, y)], text, 1.4),
                        Some(ui::Cmd::Maximize) if item.text == "❐" => {
                            canvas.stroke(Rect { x: r.x + r.w / 2 - 6, y: r.y + r.h / 2 - 3, w: 9, h: 9 }, 1, text, 1.4);
                            canvas.line(&[(x - 3.0, y - 3.0), (x - 3.0, y - 6.0), (x + 6.0, y - 6.0), (x + 6.0, y + 3.0), (x + 3.0, y + 3.0)], text, 1.4);
                        }
                        Some(ui::Cmd::Maximize) => canvas.stroke(Rect { x: r.x + r.w / 2 - 6, y: r.y + r.h / 2 - 6, w: 12, h: 12 }, 1, text, 1.4),
                        Some(ui::Cmd::Close) => {
                            canvas.line(&[(x - 5.5, y - 5.5), (x + 5.5, y + 5.5)], text, 1.4);
                            canvas.line(&[(x + 5.5, y - 5.5), (x - 5.5, y + 5.5)], text, 1.4);
                        }
                        _ => {
                            let left = item.sub == "left";
                            let size = if item.text.chars().count() == 1 { 20.0 } else { 14.0 };
                            canvas.text(r, &item.text, size, left, !left, text);
                        }
                    }
                }
                Kind::Field => canvas.text(r, &item.text, 13.5, true, false, dim),
                Kind::Key => {
                    canvas.fill(r, 8, argb(c.card, surface));
                    canvas.stroke(r, 8, argb(c.line, 255), 1.0);
                    canvas.text(r, &item.text, 13.5, true, true, text);
                }
                Kind::Divider => canvas.fill(r, 1, argb(c.line, 150)),
                Kind::Panel => {canvas.fill(r, 8, argb(c.card, surface));canvas.stroke(r,8,argb(c.line,surface),1.0);},
                Kind::Popup => {
                    canvas.fill(r, 12, argb(c.bg, 255));
                    canvas.stroke(r, 12, argb(c.line, 255), 1.0);
                }
                Kind::Notice => canvas.string(r, &item.text, 12.5, true, false, argb(c.accent, 255), 0),
                Kind::Toggle { on } => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r,8,argb(c.line,surface),1.0);
                    let single = item.sub.is_empty();
                    canvas.text(inner(18, if single { 0 } else { 10 }, r.w - 96, if single { r.h } else { 24 }), &item.text, if r.h < 50 { 13.5 } else { 15.0 }, r.h >= 50, false, text);
                    if !single {
                        canvas.string(inner(18, 32, r.w - 96, r.h - 34), &item.sub, 13.0, false, false, dim, 0);
                    }
                    let track = inner(r.w - 62, (r.h - 24) / 2, 46, 24);
                    canvas.fill(track, 12, argb(if on { c.accent } else { c.line }, 255));
                    let knob = Rect { x: track.x + if on { 24 } else { 2 }, y: track.y + 2, w: 20, h: 20 };
                    canvas.fill(knob, 10, argb(if on { c.on_accent } else { c.text }, 255));
                }
                Kind::Slider { value, max } => {
                    let pad = ui::slider_pad(r);
                    if r.h >= 70 {
                        canvas.fill(r, 12, argb(c.card, surface));
                    }
                    let label = if r.h >= 70 { inner(pad, 8, r.w - 2 * pad, 24) } else { inner(0, 0, r.w, 24) };
                    canvas.text(label, &item.text, 13.5, r.h < 70, false, text);
                    let track = inner(pad, r.h - 22, r.w - 2 * pad, 6);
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
                Kind::Card { ready } => {
                    canvas.fill(r, 12, argb(c.active, 255));
                    let mut bitmap = null_mut();
                    let h = if ready { super::library::bitmap(&item.sub) } else { 0 };
                    if h != 0 && GdipCreateBitmapFromHBITMAP(h as _, null_mut(), &mut bitmap) == 0 {
                        canvas.draw_picture(bitmap.cast(), r, 12);
                        GdipDisposeImage(bitmap.cast());
                    } else {
                        // no picture (yet): the name tells the file apart, also a missing one
                        let name = item.sub.rsplit(['/', '\\']).next().unwrap_or(&item.sub);
                        canvas.text(inner(8, r.h - 28, r.w - 16, 22), name, 12.0, false, true, dim);
                    }
                    if !item.text.is_empty() {
                        let width = (item.text.chars().count() as i32 * 7 + 18).min(r.w - 8);
                        canvas.fill(inner(4, 4, width, 23), 7, argb(c.bg, 230));
                        canvas.text(inner(10, 4, width - 10, 23), &item.text, 12.0, false, false, text);
                    }
                    canvas.stroke(r, 12, argb(if hovered { c.accent } else { c.line }, 255), 1.0);
                }
                Kind::Preview => {
                    canvas.fill(r, 17, argb(c.active, 255));
                    canvas.glow(r.x + r.w * 3 / 4, r.y + r.h / 3, r.h / 2, c.accent, 120);
                    if let Some(path) = &scene.preview {
                        canvas.picture(path, 1280, r, 17);
                    }
                    canvas.stroke(r, 17, argb(c.line, 255), 1.0);
                    if item.text.is_empty() { continue; }
                    let chip = inner(10, r.h - 36, r.w - 20, 26);
                    canvas.fill(chip, 9, argb(c.bg, 220));
                    canvas.text(Rect { x: chip.x + 10, w: chip.w - 20, ..chip }, &item.text, 12.5, false, false, text);
                }
                Kind::Board => {
                    // the wallpaper of that display, or a dark stand-in for it
                    canvas.fill(r, 12, argb(0x11131C, 255));
                    if !item.sub.is_empty() {
                        canvas.media(&item.sub, r, 12);
                    }
                    if let Some(board) = scene.board {
                        let mut state = 0;
                        GdipSaveGraphics(g, &mut state);
                        GdipTranslateWorldTransform(g, r.x as f32, r.y as f32, MatrixOrderPrepend);
                        BOARD.with_borrow_mut(|pictures| super::canvas::paint(g, &board.shapes, pictures));
                        GdipRestoreGraphics(g, state);
                    }
                    canvas.stroke(r, 12, argb(c.line, 255), 1.0);
                }
                Kind::Input => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(c.accent, 255), 2.0);
                    canvas.text(inner(12, 0, r.w - 24, r.h), &format!("{}▏", item.text), 14.0, false, false, text);
                }
                Kind::Tab { on } => {
                    if hovered {
                        canvas.fill(r, 6, argb(c.hover, surface));
                    }
                    if on {
                        canvas.fill(inner(r.w / 2 - 12, r.h - 3, 24, 3), 1, argb(c.accent, 255));
                    }
                    canvas.text(r, &item.text, 14.0, on, true, if on { text } else { dim });
                }
                Kind::Zones => {
                    canvas.fill(r, 8, argb(c.card, surface));
                    canvas.stroke(r, 8, argb(c.line, 255), 1.0);
                    match winapril::zones::parse(&item.sub) {
                        Some(zones) => {
                            for (n, zone) in zones.into_iter().enumerate() {
                                let [x, y, u, v] = winapril::zones::scale([r.x + 6, r.y + 6, r.x + r.w - 6, r.y + r.h - 6], zone);
                                let cell = Rect { x: x + 2, y: y + 2, w: (u - x - 4).max(1), h: (v - y - 4).max(1) };
                                canvas.fill(cell, 4, argb(c.active, 255));
                                canvas.stroke(cell, 4, argb(c.accent, 255), 1.0);
                                canvas.text(cell, &(n + 1).to_string(), 15.0, true, true, text);
                            }
                        }
                        None => canvas.text(r, "?", 24.0, true, true, dim),
                    }
                }
                Kind::Art => {
                    canvas.fill(r, 8, argb(c.card, surface));
                    canvas.picture(&item.sub, 96, inner(6, 6, r.w - 12, r.h - 12), 4);
                }
                Kind::Title => canvas.text(r, &item.text, 30.0, true, false, text),
                Kind::Heading => canvas.text(r, &item.text, if r.h >= 26 { 18.0 } else { 15.0 }, true, false, text),
                Kind::Text if r.h>32 => canvas.string(r,&item.text,13.0,false,false,dim,0),
                Kind::Text => canvas.text(r, &item.text, 13.5, false, false, dim),
                // amber, so that a warning does not read like a link
                Kind::Warning => canvas.text(r, &item.text, 13.5, true, false, argb(if c.light { 0x9A5B00 } else { 0xF2B04C }, 255)),
                Kind::Dropdown { open } => {
                    canvas.fill(r, 8, card);
                    canvas.stroke(r, 8, argb(if open || hovered { c.accent } else { c.line }, 255), 1.0);
                    canvas.text(inner(12, 0, r.w - 40, r.h), &item.text, 14.0, false, false, if item.cmd.is_some() { text } else { dim });
                    canvas.chevron(r.x + r.w - 18, r.y + r.h / 2, dim);
                }
                Kind::Option { on } => {
                    if on || hovered {
                        canvas.fill(r, 8, argb(if hovered { c.hover } else { c.active }, surface));
                    }
                    canvas.text(inner(14, 0, r.w - 46, r.h), &item.text, 14.0, on, false, text);
                    if on {
                        let (x, y) = ((r.x + r.w - 25) as f32, (r.y + r.h / 2) as f32);
                        canvas.line(&[(x, y), (x + 4.0, y + 4.0), (x + 11.0, y - 4.0)], argb(c.accent, 255), 2.0);
                    }
                }
                Kind::Link => {
                    if hovered {
                        canvas.fill(r, 8, argb(c.hover, surface));
                    }
                    canvas.text(r, &item.text, 13.5, true, true, argb(c.accent, 255));
                }
                Kind::Badge { good } => canvas.text(r, &item.text, 12.5, good, false, argb(if good { c.accent } else { c.dim }, 255)),
                Kind::Switch { on } => {
                    let track = inner(r.w - 46, (r.h - 24) / 2, 46, 24);
                    canvas.fill(track, 12, argb(if on { c.accent } else { c.line }, 255));
                    canvas.fill(Rect { x: track.x + if on { 24 } else { 2 }, y: track.y + 2, w: 20, h: 20 }, 10, argb(if on { c.on_accent } else { c.text }, 255));
                    canvas.text(inner(0, 0, r.w - 52, r.h), &item.text, 14.0, false, false, if item.cmd.is_some() { text } else { dim });
                }
                Kind::Screen { number, on } => {
                    canvas.fill(r, 10, argb(c.active, 255));
                    canvas.media(&item.sub, r, 10);
                    let tag = inner(12, 12, 34, 30);
                    canvas.fill(tag, 7, argb(0x17203A, 235));
                    canvas.text(tag, &number.to_string(), 15.0, true, true, argb(0xFFFFFF, 255));
                    let edge = if on || hovered { c.accent } else { c.line };
                    canvas.stroke(r, 10, argb(edge, 255), if on { 4.0 } else { 1.0 });
                }
            }
            if scene.focus == Some(i) {
                canvas.stroke(Rect { x: r.x - 2, y: r.y - 2, w: r.w + 4, h: r.h + 4 }, 11, argb(c.accent, 255), 2.0);
            }
        }
        GdipResetClip(g);
        if let Some(v)=scene.viewport && v.limit>0 && v.end==scene.items.len(){
            let track=height-88;
            let thumb=(track*track/(track+v.limit)).max(28);
            canvas.fill(Rect{x:width-9,y:76+(track-thumb)*v.offset/v.limit,w:4,h:thumb},2,argb(c.dim,180));
        }
        // the sidebar's own, when its rows do not all fit
        if let Some(v) = scene.viewport && v.side_limit > 0 {
            let track = height - 68;
            let visible = (track / 44).max(1);
            let thumb = (track * visible / (visible + v.side_limit)).max(28);
            canvas.fill(Rect { x: 2, y: 62 + (track - thumb) * v.side_offset / v.side_limit, w: 3, h: thumb }, 2, argb(c.dim, 180));
        }
        GdipDeleteGraphics(g);
        GdipDisposeImage(bitmap.cast());
    }
}
