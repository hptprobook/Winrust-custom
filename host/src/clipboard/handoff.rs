//! "Download with WinApril": the one way a copied link may reach a downloader. It is only ever
//! offered in the menu of an entry and only ever runs when chosen.

use super::{Clip, rules};

pub trait Downloader {
    /// Queues the link. `Err` holds what to tell the user; nothing is queued then.
    fn add(&self, url: &str) -> Result<(), String>;
}

/// The link to hand over: the entry is one HTTP(S) URL and nothing else.
pub fn link(clip: &Clip) -> Option<&str> {
    match clip {
        Clip::Text(text) => rules::single_url(text),
        _ => None,
    }
}

/// The host name of a link, without user, port, path or query.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.split(':').next().unwrap_or(""),
    }
}
