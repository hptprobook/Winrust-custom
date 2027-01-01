//! RAWM mice (Leviathan V4: receiver 1915:2346, cable 1915:234A), vendor HID collection FF00:0001, reports of 65 bytes.
//! Only the level is asked for: the query the maker's web app sends on connect, and its keep-alive ping. Nothing that
//! changes a setting is ever sent. Written from the protocol notes of RAWM Control (NasirA1991/rawmctl, MIT) and
//! Wireless-Device-Battery-Monitor (krisgfx9, GPL-3.0); see NOTICE.
//!
//! A report starts with a packet byte: 0x80|size = event data, 0x40 = flow control, 0xC0|n = the next packet belongs to
//! the device behind the receiver on channel n (the mouse is 0). Event data is a byte stream of
//! `FF FF FF FF, cmd|len high bits, len low, body`, len counting those two header bytes.

pub const VENDOR: &str = "vid_1915";
pub const RECEIVER: &str = "pid_2346";
pub const CABLE: &str = "pid_234a";
pub const USAGE_PAGE: u16 = 0xFF00;
pub const USAGE: u16 = 1;
/// The report ID (0) and 64 bytes, both ways.
pub const REPORT: usize = 65;

const QUERY: u8 = 0x01;
const QUERY_RESULT: u8 = 0x02;
const NOTIFY: u8 = 0x0B;
const PING: u8 = 0x0E;
const NOTIFY_BATTERY: u8 = 0x17;

fn report(event: &[u8], channel: Option<u8>) -> [u8; REPORT] {
    let mut r = [0; REPORT];
    let mut at = 1;
    if let Some(c) = channel {
        r[at] = 0xC0 | (c & 0x3F);
        at += 1;
    }
    r[at] = 0x80 | (event.len() as u8 & 0x3F);
    r[at + 1..at + 1 + event.len()].copy_from_slice(event);
    r
}

pub fn query(unix_seconds: u64, channel: Option<u8>) -> [u8; REPORT] {
    let mut event = [0; 13];
    event[..3].copy_from_slice(&[QUERY, 13, 3]); // 3: a PC asks
    event[5..].copy_from_slice(&unix_seconds.to_le_bytes());
    report(&event, channel)
}

pub fn ping(channel: Option<u8>) -> [u8; REPORT] {
    report(&[PING, 4, 0, 0], channel)
}

/// Puts the event stream of one end back together and keeps what it says about the battery.
#[derive(Default)]
pub struct Stream {
    buffer: Vec<u8>,
    pub percent: Option<u8>,
    pub charging: bool,
}

impl Stream {
    fn append(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
        let mut o = 0;
        while o + 6 <= self.buffer.len() {
            if self.buffer[o..o + 4] != [0xFF; 4] {
                o += 1;
                continue;
            }
            let h = o + 4;
            let cmd = self.buffer[h] & 0x0F;
            let len = (usize::from(self.buffer[h] & 0xF0) << 4) | usize::from(self.buffer[h + 1]);
            if len < 2 {
                o = h;
                continue;
            }
            if h + len > self.buffer.len() {
                break; // wait for the rest
            }
            let body = &self.buffer[h + 2..h + len];
            match cmd {
                QUERY_RESULT => {
                    let text = body.split(|&b| b == 0).next().unwrap_or_default();
                    if let Ok(json) = serde_json::from_slice::<serde_json::Value>(text) {
                        if let Some(p) = json["battery"].as_u64().filter(|&p| p <= 100) {
                            self.percent = Some(p as u8);
                        }
                        if let Some(c) = json["chr"].as_u64() {
                            self.charging = c == 1;
                        }
                    }
                }
                NOTIFY if body.len() >= 3 && body[0] == NOTIFY_BATTERY && body[1] <= 100 => {
                    self.percent = Some(body[1]);
                    self.charging = body[2] == 1;
                }
                _ => {}
            }
            o = h + len;
        }
        self.buffer.drain(..o);
        if self.buffer.len() > 8192 {
            self.buffer.clear(); // never a real event
        }
    }
}

/// The USB device itself, and the mouse behind it when it is a receiver.
#[derive(Default)]
pub struct Link {
    pub direct: Stream,
    pub channel0: Stream,
}

impl Link {
    /// One input report without its report ID.
    pub fn feed(&mut self, mut r: &[u8]) {
        let mut stream = &mut self.direct;
        let Some(&first) = r.first() else { return };
        if first & 0xC0 == 0xC0 {
            if first & 0x3F != 0 {
                return;
            }
            stream = &mut self.channel0;
            r = &r[1..];
        }
        let Some((&head, data)) = r.split_first() else { return };
        if head & 0xC0 == 0x80 {
            stream.append(&data[..data.len().min(usize::from(head & 0x3F))]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(cmd: u8, body: &[u8]) -> Vec<u8> {
        let mut e = vec![0xFF; 4];
        let len = body.len() + 2;
        e.extend([cmd | ((len >> 4) & 0xF0) as u8, len as u8]);
        e.extend_from_slice(body);
        e
    }

    fn reports(stream: &[u8], channel: bool) -> Vec<Vec<u8>> {
        stream
            .chunks(62)
            .map(|c| {
                let mut r = if channel { vec![0xC0] } else { Vec::new() };
                r.push(0x80 | c.len() as u8);
                r.extend_from_slice(c);
                r.resize(64, 0);
                r
            })
            .collect()
    }

    #[test]
    fn what_is_sent() {
        assert_eq!(query(0x0102030405060708, None)[..16], [0, 0x8D, 1, 13, 3, 0, 0, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
        assert_eq!(query(0, Some(0))[..4], [0, 0xC0, 0x8D, 1]);
        assert_eq!(ping(None)[..7], [0, 0x84, 0x0E, 4, 0, 0, 0]);
    }

    #[test]
    fn a_long_answer_of_the_mouse_behind_the_receiver() {
        let json = format!("{{\"dn\":\"{}\",\"battery\":73,\"chr\":1}}\0", "x".repeat(300));
        let mut link = Link::default();
        for r in reports(&event(QUERY_RESULT, json.as_bytes()), true) {
            link.feed(&[0x40, 1, 2]); // flow control in between
            link.feed(&r);
        }
        assert_eq!((link.channel0.percent, link.channel0.charging), (Some(73), true));
        assert_eq!(link.direct.percent, None);
    }

    #[test]
    fn a_notification_and_nonsense() {
        let mut link = Link::default();
        link.feed(&reports(&event(NOTIFY, &[NOTIFY_BATTERY, 42, 0]), false)[0]);
        assert_eq!((link.direct.percent, link.direct.charging), (Some(42), false));
        for junk in [&[][..], &[0xC0], &[0x80], &[0xBF, 0xFF, 0xFF, 0xFF, 0xFF, 2, 1]] {
            link.feed(junk);
        }
        link.feed(&reports(&event(QUERY_RESULT, b"{\"battery\":250}"), false)[0]);
        assert_eq!(link.direct.percent, Some(42));
    }
}
