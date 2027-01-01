//! Only sanitized pixels leave this module. Source SVG references and active content are rejected.
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use std::io::Cursor;

pub const THEMES: [&str; 5] = ["Fluent", "Minimal", "Glass", "Neon", "Pastel"];
pub const ROLES: [&str; 3] = ["folder", "document", "window"];

pub fn design(theme: usize, role: usize, accent: u32) -> String {
    let color = format!("#{:06x}", accent & 0xffffff);
    if theme == 0 {
        return [
            include_str!("../assets/tools/folder.svg"),
            include_str!("../assets/tools/document.svg"),
            include_str!("../assets/tools/window.svg"),
        ][role]
            .replace("#212121", &color);
    }
    let shape = ["M2 6H10L13 9H22V20H2Z", "M5 2H14L19 7V22H5ZM14 2V7H19M8 12H16M8 16H14", "M2 4H22V20H2ZM2 9H22M9 9V20"][role];
    let (bg, ink, fill, opacity) = match theme {
        1 => ("none", color.as_str(), "none", "1"),
        2 => (color.as_str(), "white", "white", "0.28"),
        3 => ("#11152c", "#58ffe4", "none", "1"),
        _ => ("#ffe7ed", "#654d84", "#c3cdfb", "1"),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32"><rect width="32" height="32" rx="8" fill="{bg}"/><path transform="translate(4 4)" d="{shape}" fill="{fill}" fill-opacity="{opacity}" stroke="{ink}" stroke-width="1.7" stroke-linejoin="round"/></svg>"#
    )
}

fn svg(data: &[u8]) -> Option<RgbaImage> {
    use resvg::{tiny_skia::*, usvg};
    let s = std::str::from_utf8(data).ok()?;
    if s.len() > 128 * 1024 || s.contains("<!") || s.contains('&') {
        return None;
    }
    let doc = roxmltree::Document::parse(s).ok()?;
    for (i, n) in doc.descendants().filter(|n| n.is_element()).enumerate() {
        if i >= 256
            || n.ancestors().count() > 16
            || !matches!(n.tag_name().name(), "svg" | "path" | "rect" | "circle" | "ellipse" | "g" | "line" | "polyline" | "polygon")
        {
            return None;
        }
        for a in n.attributes() {
            if !matches!(
                a.name(),
                "width"
                    | "height"
                    | "viewBox"
                    | "x"
                    | "y"
                    | "x1"
                    | "x2"
                    | "y1"
                    | "y2"
                    | "cx"
                    | "cy"
                    | "rx"
                    | "ry"
                    | "r"
                    | "d"
                    | "points"
                    | "transform"
                    | "fill"
                    | "fill-opacity"
                    | "opacity"
                    | "fill-rule"
                    | "stroke"
                    | "stroke-width"
                    | "stroke-linecap"
                    | "stroke-linejoin"
            ) || a.value().to_ascii_lowercase().contains("url")
            {
                return None;
            }
        }
    }
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).ok()?;
    let mut pix = Pixmap::new(256, 256)?;
    let (w, h) = (tree.size().width(), tree.size().height());
    if !(1.0..=4096.).contains(&w) || !(1.0..=4096.).contains(&h) {
        return None;
    }
    let f = 256. / w.max(h);
    resvg::render(&tree, Transform::from_row(f, 0., 0., f, (256. - w * f) / 2., (256. - h * f) / 2.), &mut pix.as_mut());
    let bytes = pix
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    RgbaImage::from_raw(256, 256, bytes)
}

pub fn convert(data: &[u8], ext: &str) -> Option<Vec<u8>> {
    if data.len() > 4 * 1024 * 1024 {
        return None;
    }
    let pixels = match ext {
        "svg" => svg(data)?,
        "png" | "ico" => {
            let mut r = ImageReader::with_format(Cursor::new(data), if ext == "png" { ImageFormat::Png } else { ImageFormat::Ico });
            let mut lim = image::Limits::default();
            lim.max_image_width = Some(2048);
            lim.max_image_height = Some(2048);
            lim.max_alloc = Some(32 << 20);
            r.limits(lim);
            let src = r.decode().ok()?;
            if src.width() != src.height() {
                return None;
            }
            src.resize_exact(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8()
        }
        _ => return None,
    };
    if !pixels.pixels().any(|p| p[3] != 0) {
        return None;
    }
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(pixels).write_to(&mut out, ImageFormat::Ico).ok()?;
    Some(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packs_and_import() {
        for t in 0..5 {
            for r in 0..3 {
                let ico = convert(design(t, r, 0x6633cc).as_bytes(), "svg").unwrap();
                assert!(convert(&ico, "ico").is_some());
            }
        }
        for bad in ["<svg><script/></svg>", "<svg><image href='file:///x'/></svg>", "<!DOCTYPE svg><svg/>"] {
            assert!(convert(bad.as_bytes(), "svg").is_none());
        }
        assert!(convert(&[0; 20], "png").is_none());
    }
}

pub type Overrides = std::collections::BTreeMap<String, String>;
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct History {
    previous: Vec<Overrides>,
    expected: Overrides,
}
impl History {
    pub fn push(&mut self, before: Overrides, after: &Overrides) {
        if before == *after {
            return;
        }
        if self.expected != before {
            self.previous.clear();
        }
        if self.previous.len() >= 32 {
            self.previous.remove(0);
        }
        self.previous.push(before);
        self.expected = after.clone();
    }
    pub fn undo(&mut self, current: &Overrides) -> Option<Overrides> {
        if self.expected != *current {
            return None;
        }
        let old = self.previous.pop()?;
        self.expected = old.clone();
        Some(old)
    }
}
#[cfg(test)]
mod fixtures {
    use super::*;
    #[test]
    fn display_undo_preserves_intervening_edits() {
        let mut h = History::default();
        let a = Overrides::from([("folder".into(), "a".into())]);
        let b = Overrides::from([("folder".into(), "b".into())]);
        h.push(Overrides::new(), &a);
        h.push(a.clone(), &b);
        assert!(h.undo(&a).is_none());
        assert_eq!(h.undo(&b), Some(a.clone()));
        assert_eq!(h.undo(&a), Some(Overrides::new()));
    }
    #[test]
    fn png_and_limits() {
        let mut buf = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(32, 32, image::Rgba([20, 190, 220, 255])))
            .write_to(&mut buf, ImageFormat::Png)
            .unwrap();
        assert!(convert(buf.get_ref(), "png").is_some());
        assert!(convert(&vec![0; 4 * 1024 * 1024 + 1], "ico").is_none());
        assert!(
            convert(b"<svg width='16' height='16'><rect width='16' height='16' fill='url(http://invalid)'/></svg>", "svg").is_none()
        );
    }
}
