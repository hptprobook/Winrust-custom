//! What Windows' Bluetooth battery property and the HID reports of DualSense, Logitech HID++ and Arctis Nova 7 mean.

use super::{Kind, Reading};

/// One device node as Windows lists it.
#[derive(Clone, Debug)]
pub struct BtNode {
    pub container: Option<[u8; 16]>,
    pub name: String,
    pub pct: Option<u8>,
    pub updated: u64,
    pub connected: Option<bool>,
    pub cod: u32,
}

/// Strips profile suffixes Windows appends to child service nodes (e.g. "Hands-Free AG").
fn clean_bt_name(name: &str) -> String {
    let trimmed = name.trim();
    for suffix in [" Hands-Free AG", " Hands-Free"] {
        if let Some(base) = trimmed.strip_suffix(suffix) {
            if !base.trim().is_empty() {
                return base.trim().to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Resolves raw Bluetooth PnP nodes into connected devices with their freshest battery reading.
/// Windows often marks `IsConnected = true` on the parent `BTHENUM\DEV_*` node while reporting
/// `DEVPKEY_Bluetooth_Battery` on a child HFP AG node whose own `IsConnected` is `false`.
/// Grouping by `DEVPKEY_Device_ContainerId` connects both and picks the newest battery reading.
pub fn resolve_bt_nodes(nodes: &[BtNode]) -> Vec<Reading> {
    let mut groups: Vec<(Option<[u8; 16]>, Vec<&BtNode>)> = Vec::new();
    for node in nodes {
        if let Some(cid) = node.container {
            if let Some(g) = groups.iter_mut().find(|(k, _)| *k == Some(cid)) {
                g.1.push(node);
                continue;
            }
        }
        groups.push((node.container, vec![node]));
    }
    let mut out: Vec<Reading> = Vec::new();
    for (_, group) in groups {
        let best = group
            .iter()
            .copied()
            .filter_map(|n| n.pct.map(|p| (n, p)))
            .max_by_key(|(n, _)| (n.updated, n.connected == Some(true)));
        let Some((bat_node, pct)) = best else { continue };
        // Connected if any node in the container says connected, or if no node reports connection state at all.
        let connected = group.iter().any(|n| n.connected == Some(true)) || group.iter().all(|n| n.connected.is_none());
        if !connected {
            continue;
        }
        let mut name = clean_bt_name(&bat_node.name);
        if name.is_empty() {
            name = group
                .iter()
                .filter(|n| !n.name.trim().is_empty())
                .max_by_key(|n| n.connected == Some(true))
                .map(|n| clean_bt_name(&n.name))
                .unwrap_or_default();
        }
        if name.is_empty() || out.iter().any(|d| d.name == name) {
            continue;
        }
        let cod = if bat_node.cod != 0 {
            bat_node.cod
        } else {
            group.iter().map(|n| n.cod).find(|&c| c != 0).unwrap_or(0)
        };
        out.push(Reading { kind: kind(cod, &name), name, pct: Some(pct), charging: false });
    }
    out
}

/// The kind by the Bluetooth class of device, else by the name.
pub fn kind(cod: u32, name: &str) -> Kind {
    let (major, minor) = ((cod >> 8) & 0x1f, (cod >> 2) & 0x3f);
    let (mouse, keyboard, pad, audio) = (Kind::Mouse, Kind::Keyboard, Kind::Pad, Kind::Audio);
    match (major, minor & 0x30, minor & 0x0f) {
        (4, _, _) => return audio,
        (5, 0x20, _) => return mouse,
        (5, 0x10, _) => return keyboard,
        (5, _, 1 | 2) => return pad,
        _ => {}
    }
    let n = name.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    if has(&["mouse", "souris", "mx master", "mx anywhere"]) {
        mouse
    } else if has(&["keyboard", "clavier", "keys"]) {
        keyboard
    } else if has(&["controller", "manette", "gamepad", "dualsense", "xbox"]) {
        pad
    } else if has(&["head", "casque", "buds", "airpods", "beats", "ear", "audio", "speaker", "wh-", "wf-"]) {
        audio
    } else {
        Kind::Other
    }
}


/// `long` is the Col02 sibling of the Col01 interface `short` (same device instance, next collection).
pub fn hidpp_pair(short: &str, long: &str) -> bool {
    let inst = |p: &str| p.split('#').nth(2).map(|i| i[..i.len().saturating_sub(4)].to_string());
    long.replace("&col02", "&col01").split('#').nth(1) == short.split('#').nth(1) && inst(long) == inst(short) && long.contains("&col02")
}

/// HID++ getDeviceType: 0 keyboard, 3 mouse, 4 trackpad, 5 trackball, 8 headset, 11/12 joystick/gamepad.
pub fn logitech_kind(kind: Option<u8>) -> Option<Kind> {
    match kind? {
        0 | 2 => Some(Kind::Keyboard),
        3..=5 => Some(Kind::Mouse),
        8 => Some(Kind::Audio),
        11 | 12 => Some(Kind::Pad),
        _ => None,
    }
}

/// The answer to 0xb0: `00 b0 <state> <percent>`; state 0 = the headset is off (the dongle still answers).
pub fn arctis_level(r: &[u8]) -> Option<u8> {
    match r {
        [0, 0xb0, state, pct, ..] if *state != 0 && *pct <= 100 => Some(*pct),
        _ => None,
    }
}

/// DualSense (percentage, charging). The high nibble reports charging (1) or full (2), independent of the level.
pub fn battery_of_report(r: &[u8]) -> Option<(u8, bool)> {
    let b = match (r.first(), r.len()) {
        (Some(0x31), n) if n > 54 => r[54],
        (Some(0x01), 64) => r[53], // USB only. Windows can pad a basic Bluetooth report to 78 bytes.
        _ => return None,
    };
    let state = b >> 4;
    let pct = if state == 2 { 100 } else { ((b & 0x0f) * 10 + 5).min(100) };
    Some((pct, state == 1))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_by_class_then_name() {
        assert_eq!(kind(0x2508, "Wireless Controller"), Kind::Pad); // DualSense: peripheral, gamepad
        assert_eq!(kind(0x0580, "x"), Kind::Mouse); // peripheral, pointing
        assert_eq!(kind(0x240404, "x"), Kind::Audio); // audio, headset
        assert_eq!(kind(0, "MX Master 3S"), Kind::Mouse);
        assert_eq!(kind(0, "LE-Will's Beats"), Kind::Audio);
        assert_eq!(kind(0, "Galaxy S25+"), Kind::Other);
    }

    #[test]
    fn bluetooth_container_links_connected_parent_and_freshest_battery() {
        let beats = Some([1u8; 16]);
        let off = Some([2u8; 16]);
        let nodes = vec![
            // Connected parent Classic BT node (no BATTERY property on itself)
            BtNode { container: beats, name: "LE-Will's Beats".into(), pct: None, updated: 0, connected: Some(true), cod: 0x240404 },
            // Stale BLE battery node in the same container
            BtNode { container: beats, name: "LE-Will's Beats".into(), pct: Some(19), updated: 100, connected: Some(false), cod: 0 },
            // Fresh HFP AG battery node in the same container whose own IsConnected is false
            BtNode { container: beats, name: "LE-Will's Beats Hands-Free AG".into(), pct: Some(10), updated: 200, connected: Some(false), cod: 0x240404 },
            // Disconnected headset: every node in its container has IsConnected = false
            BtNode { container: off, name: "onn On-Ear".into(), pct: None, updated: 0, connected: Some(false), cod: 0x240404 },
            BtNode { container: off, name: "onn On-Ear Hands-Free AG".into(), pct: Some(60), updated: 150, connected: Some(false), cod: 0x240404 },
            // Legacy device with no container and no IsConnected property
            BtNode { container: None, name: "MX Master 3S".into(), pct: Some(85), updated: 0, connected: None, cod: 0 },
        ];
        let devs = resolve_bt_nodes(&nodes);
        assert_eq!(devs, vec![
            Reading { name: "LE-Will's Beats".into(), pct: Some(10), charging: false, kind: Kind::Audio },
            Reading { name: "MX Master 3S".into(), pct: Some(85), charging: false, kind: Kind::Mouse },
        ]);
    }

    #[test]
    fn dualsense_report_level() {
        let mut bt = [0u8; 78];
        bt[0] = 0x31;
        bt[54] = 0x07; // discharging, level 7
        assert_eq!(battery_of_report(&bt), Some((75, false)));
        bt[54] = 0x17;
        assert_eq!(battery_of_report(&bt), Some((75, true)));
        bt[54] = 0x2a; // full
        assert_eq!(battery_of_report(&bt), Some((100, false)));
        let mut usb = [0u8; 64];
        usb[0] = 0x01;
        usb[53] = 0x10; // the same low reading, with and without a charge in progress
        assert_eq!(battery_of_report(&usb), Some((5, true)));
        usb[53] = 0;
        assert_eq!(battery_of_report(&usb), Some((5, false)));
        usb[53] = 0x1a;
        assert_eq!(battery_of_report(&usb), Some((100, true)));
        assert_eq!(battery_of_report(&[0x01; 10]), None); // Bluetooth's short report has no battery
        let mut padded = [0; 78];
        padded[0] = 0x01;
        assert_eq!(battery_of_report(&padded), None, "padded Bluetooth input must not show a false 5%");
    }

    #[test]
    fn arctis_answer() {
        assert_eq!(arctis_level(&[0x00, 0xb0, 0x02, 0x4f, 0x00, 0x64]), Some(79)); // read from a Nova 7 Gen 2 that was on
        assert_eq!(arctis_level(&[0x00, 0xb0, 0x00, 0x00]), None); // headset off
        assert_eq!(arctis_level(&[0x00, 0xb7, 0x4f]), None); // an answer to something else
    }

    #[test]
    fn hidpp_collections_pair_up() {
        let short = r"\\?\hid#vid_046d&pid_c547&mi_02&col01#c&1eeec483&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let long = r"\\?\hid#vid_046d&pid_c547&mi_02&col02#c&1eeec483&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let other = r"\\?\hid#vid_046d&pid_c547&mi_02&col02#c&99999999&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(hidpp_pair(short, long));
        assert!(!hidpp_pair(short, other));
        assert!(!hidpp_pair(short, short));
    }
}
