//! WinApril's `bar.txt` as the taskbar shows it. Pure and without dependencies, so it is tested on any host:
//! `rustc --test plugins/topbar/src/downloads/state.rs`. The writer is `host/src/downloads/bar.rs`.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Running,
    Paused,
    Queued,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Job {
    pub id: u64,
    pub state: State,
    pub name: String,
    pub bytes: u64,
    pub total: u64,
    pub speed: u64,
    pub waiting: u64,
}

/// None for an empty, partial or foreign file: the taskbar then shows nothing.
pub(crate) fn parse(text: &str) -> Option<Job> {
    let value = |key: &str| text.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v));
    let number = |key: &str| value(key)?.parse::<u64>().ok();
    Some(Job {
        id: number("id")?,
        state: match value("state")? {
            "running" => State::Running,
            "paused" => State::Paused,
            "queued" => State::Queued,
            _ => return None,
        },
        name: value("name")?.chars().filter(|c| !c.is_control()).take(80).collect(),
        bytes: number("bytes")?,
        total: number("total")?,
        speed: number("speed")?,
        waiting: number("waiting")?,
    })
}

/// None while the size is unknown.
pub(crate) fn percent(job: &Job) -> Option<u64> {
    (job.total > 0).then(|| (job.bytes.min(job.total) as u128 * 100 / job.total as u128) as u64)
}

pub(crate) fn size(bytes: u64) -> String {
    let mib = bytes as f64 / 1048576.;
    if mib >= 1024. {
        format!("{:.1} GiB", mib / 1024.)
    } else if mib >= 1. {
        format!("{mib:.1} MiB")
    } else {
        format!("{} KiB", bytes / 1024)
    }
}

/// The text of the pill while a transfer runs: how far (or how much) and how fast.
pub(crate) fn running_pill(job: &Job) -> String {
    let short = |b: u64| if b >= 1048576 { format!("{:.1}M", b.min(999 << 20) as f64 / 1048576.) } else { format!("{}K", b / 1024) };
    let far = percent(job).map_or_else(|| short(job.bytes), |p| format!("{p}%"));
    format!("↓ {far} · {}", short(job.speed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "id=3\nstate=running\nname=3-a.mp4\nbytes=524288\ntotal=1048576\nspeed=2097152\nwaiting=1\n";

    #[test]
    fn a_full_file_is_read() {
        let job = parse(TEXT).unwrap();
        assert_eq!((job.id, job.state, job.name.as_str(), job.waiting), (3, State::Running, "3-a.mp4", 1));
        assert_eq!(percent(&job), Some(50));
        assert_eq!(running_pill(&job), "↓ 50% · 2.0M");
    }

    #[test]
    fn a_broken_file_shows_nothing() {
        assert!(parse("").is_none());
        assert!(parse(&TEXT.replace("running", "done")).is_none());
        assert!(parse(&TEXT.replace("speed=2097152\n", "")).is_none());
        assert!(parse(&TEXT.replace("bytes=524288", "bytes=-1")).is_none());
    }

    #[test]
    fn unknown_and_odd_sizes() {
        let mut job = parse(TEXT).unwrap();
        job.total = 0;
        assert_eq!(percent(&job), None);
        assert_eq!(running_pill(&job), "↓ 512K · 2.0M");
        (job.total, job.bytes) = (10, u64::MAX);
        assert_eq!(percent(&job), Some(100));
        assert_eq!((size(2048), size(3 << 20), size(5 << 30)), ("2 KiB".into(), "3.0 MiB".into(), "5.0 GiB".into()));
    }
}
