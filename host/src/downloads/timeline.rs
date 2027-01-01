//! Static DASH SegmentTemplate with an explicitly bounded SegmentTimeline.
use super::media::{Media, link};
use super::{Status::Unsupported, Url};
use roxmltree::Node;

fn number(n: Node<'_, '_>, key: &str, default: u64) -> Media<u64> {
    n.attribute(key)
        .map_or(Ok(default), |v| v.parse().map_err(|_| Unsupported))
}
pub(super) fn expand(base: &Url, r: Node<'_, '_>, t: Node<'_, '_>) -> Media<Vec<Url>> {
    let init = t.attribute("initialization").ok_or(Unsupported)?;
    let media = t.attribute("media").ok_or(Unsupported)?;
    let timeline = t
        .children()
        .find(|c| c.has_tag_name("SegmentTimeline"))
        .ok_or(Unsupported)?;
    let mut num = number(t, "startNumber", 1)?;
    let mut time = 0u64;
    let render = |template: &str, num: u64, time: u64| -> Media<Url> {
        if template.len() > 2048 {
            return Err(Unsupported);
        }
        let mut s = template.to_owned();
        for (token, key) in [("$RepresentationID$", "id"), ("$Bandwidth$", "bandwidth")] {
            if s.contains(token) {
                let v = r
                    .attribute(key)
                    .filter(|v| {
                        v.len() <= 128
                            && v.chars()
                                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                    })
                    .ok_or(Unsupported)?;
                s = s.replace(token, v);
            }
        }
        s = s
            .replace("$Number$", &num.to_string())
            .replace("$Time$", &time.to_string());
        if let Some((_, suffix)) = s.split_once("$Number%0") {
            let digits = suffix.split_once("d$").ok_or(Unsupported)?.0;
            let width = digits.parse::<usize>().map_err(|_| Unsupported)?;
            if width > 12 {
                return Err(Unsupported);
            }
            s = s.replace(&format!("$Number%0{digits}d$"), &format!("{num:0width$}"));
        }
        if s.contains('$') {
            return Err(Unsupported);
        }
        link(base, &s)
    };
    let mut urls = vec![render(init, num, time)?];
    for seg in timeline.children().filter(|n| n.has_tag_name("S")) {
        time = number(seg, "t", time)?;
        let duration = number(seg, "d", 0)?;
        let repeat = number(seg, "r", 0)?;
        if duration == 0 || repeat >= 20000 {
            return Err(Unsupported);
        }
        for _ in 0..=repeat {
            if urls.len() >= 20000 {
                return Err(Unsupported);
            }
            urls.push(render(media, num, time)?);
            num = num.checked_add(1).ok_or(Unsupported)?;
            time = time.checked_add(duration).ok_or(Unsupported)?;
        }
    }
    if urls.len() == 1 {
        return Err(Unsupported);
    }
    Ok(urls)
}
