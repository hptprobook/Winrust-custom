//! What the browser would send to get a sign-in download: its cookies, the page it came from and its
//! name. Kept in the queue only until the file is saved or cancelled, protected for this Windows user.
use super::*;
use ureq::{RequestBuilder, typestate::WithoutBody};

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    cookie: String,
    referrer: String,
    agent: String,
}

#[cfg(windows)]
fn crypt(data: &[u8], protect: bool) -> Option<Vec<u8>> {
    crate::dpapi::crypt(data, protect)
}
/// Only Windows builds are shipped; elsewhere (the tests) the bytes pass through.
#[cfg(not(windows))]
fn crypt(data: &[u8], _: bool) -> Option<Vec<u8>> {
    Some(data.to_vec())
}

fn header_safe(s: &str, max: usize) -> bool {
    s.len() <= max && s.bytes().all(|b| (0x20..0x7f).contains(&b))
}

impl Session {
    pub(super) fn cookie(&self) -> &str {
        &self.cookie
    }
    pub(super) fn referrer(&self) -> &str {
        &self.referrer
    }
    pub(super) fn agent(&self) -> &str {
        &self.agent
    }
    /// `None` when there is nothing to send; `Err` for text that cannot be a header.
    pub fn new(
        cookie: Option<String>,
        referrer: Option<String>,
        agent: Option<String>,
    ) -> std::result::Result<Option<Session>, &'static str> {
        let s = Session {
            cookie: cookie.unwrap_or_default(),
            referrer: referrer.unwrap_or_default(),
            agent: agent.unwrap_or_default(),
        };
        if !header_safe(&s.cookie, 32_768)
            || !header_safe(&s.referrer, 8192)
            || !header_safe(&s.agent, 512)
        {
            return Err("invalid");
        }
        Ok((!(s.cookie.is_empty() && s.referrer.is_empty() && s.agent.is_empty())).then_some(s))
    }
    pub fn seal(&self) -> Option<String> {
        let sealed = crypt(&serde_json::to_vec(self).ok()?, true)?;
        Some(sealed.iter().map(|b| format!("{b:02x}")).collect())
    }
    /// `None` also for another user's or a damaged entry: the link is then fetched without it.
    pub fn open(text: &str) -> Option<Session> {
        if text.is_empty() || !text.len().is_multiple_of(2) || !text.is_ascii() {
            return None;
        }
        let bytes = (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
            .collect::<Option<Vec<_>>>()?;
        serde_json::from_slice(&crypt(&bytes, false)?).ok()
    }
}

/// Adds the browser's headers for one hop. Cookies go only to the origin they were read for.
pub(super) fn dress(
    mut request: RequestBuilder<WithoutBody>,
    session: Option<&Session>,
    asked: &Url,
    hop: &Url,
) -> RequestBuilder<WithoutBody> {
    let Some(s) = session else { return request };
    for (name, value) in [("User-Agent", &s.agent), ("Referer", &s.referrer)] {
        if !value.is_empty() {
            request = request.header(name, value.as_str());
        }
    }
    if !s.cookie.is_empty() && asked.origin() == hop.origin() {
        request = request.header("Cookie", s.cookie.as_str());
    }
    request
}
