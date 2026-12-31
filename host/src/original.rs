//! What Windows showed before our pictures, kept in `wallpaper.bak` until it is put back.

use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Slideshow {
    pub items: Vec<String>,
    pub options: i32,
    pub tick: u32,
}

#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Original {
    /// The picture; empty for a solid colour.
    pub path: String,
    /// 0 picture, 1 solid colour, 2 slideshow.
    pub background_type: Option<u32>,
    pub position: Option<i32>,
    /// Device path in lower case and picture.
    pub monitors: Vec<(String, String)>,
    pub slideshow: Option<Slideshow>,
}

impl Original {
    /// Version 0.2.1 and older wrote only the picture's path.
    pub fn parse(text: &str) -> Original {
        let text = text.trim_start_matches('\u{feff}');
        serde_json::from_str(text).unwrap_or_else(|_| Original { path: text.to_string(), ..Original::default() })
    }

    /// The picture of one display.
    pub fn picture(&self, key: &str) -> &str {
        self.monitors.iter().find(|(k, _)| k == key).map_or(&self.path, |(_, p)| p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_backup_and_a_new_one_are_both_read() {
        assert_eq!(Original::parse(r"C:\Windows\Web\a.jpg").path, r"C:\Windows\Web\a.jpg");
        assert_eq!(Original::parse(""), Original::default());
        let full = Original {
            path: "a.jpg".into(),
            background_type: Some(1),
            position: Some(4),
            monitors: vec![("one".into(), "b.jpg".into())],
            slideshow: Some(Slideshow { items: vec!["d".into()], options: 1, tick: 60_000 }),
        };
        assert_eq!(Original::parse(&serde_json::to_string(&full).unwrap()), full);
        assert_eq!((full.picture("one"), full.picture("two")), ("b.jpg", "a.jpg"));
    }
}
