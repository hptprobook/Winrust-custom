//! What the WinRust taskbar shows: a few `key=value` lines in `bar.txt`, never a URL.
//! The reader is `winrust/plugins/topbar/src/downloads/state.rs`.
use super::{Status::*, View};
use std::sync::Mutex;

pub fn status(v: &View) -> String {
    let jobs = &v.queue.jobs;
    let Some(job) = [Running, Queued, Paused]
        .iter()
        .find_map(|&s| jobs.iter().find(|j| j.status == s))
    else {
        return String::new();
    };
    let (state, live) = match job.status {
        Running => ("running", true),
        Paused => ("paused", false),
        _ => ("queued", false),
    };
    let waiting = jobs
        .iter()
        .filter(|j| j.status == Queued && j.id != job.id)
        .count();
    // several may run at once: the line shows this one's own figures
    let (bytes, total, speed) = v
        .live
        .iter()
        .find(|l| l.id == job.id)
        .map_or((v.bytes, v.total, v.speed), |l| (l.bytes, l.total, l.speed));
    let n = |x: u64| if live { x } else { 0 };
    format!(
        "id={}\nstate={state}\nname={}\nbytes={}\ntotal={}\nspeed={}\nwaiting={waiting}\n",
        job.id,
        job.name,
        n(bytes),
        n(total),
        n(speed)
    )
}

pub(super) fn publish(text: String) {
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if last.as_ref() != Some(&text)
        && let Ok(root) = super::root()
        && super::atomic(&root.join("bar.txt"), text.as_bytes()).is_ok()
    {
        *last = Some(text);
    }
}
