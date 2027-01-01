//! Reads the battery of the connected wireless devices once: Windows' Bluetooth battery property, and the HID reports of
//! the devices that keep their level to themselves. Only level queries are sent; no setting of a device is written.

use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{Condvar, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::{
    Win32::{
        Devices::{DeviceAndDriverInstallation::*, HumanInterfaceDevice::*, Properties::DEVPKEY_Device_FriendlyName},
        Foundation::{CloseHandle, DEVPROPKEY, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, SYSTEMTIME, WAIT_OBJECT_0},
        Storage::FileSystem::{CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile, WriteFile},
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            SystemInformation::GetLocalTime,
            Threading::{CreateEventW, WaitForSingleObject},
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::GUID,
};
use winapril::battery::{Kind, Reading, rawm, reports::*};

const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 }; // DEVPKEY_Bluetooth_Battery
const BATTERY_UPDATED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 7 }; // FILETIME of last battery update
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29), pid: 15 }; // a paired device's node stays "present" while it is off
const BT_ADDR: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 1 }; // DEVPKEY_Bluetooth_DeviceAddress
const CLASS: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 10 }; // DEVPKEY_Bluetooth_ClassOfDevice
const CLASS_ALT: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a), pid: 4 }; // ClassOfDevice on HFP/BTHENUM nodes
const CONTAINER: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 }; // DEVPKEY_Device_ContainerId
const LOCAL_CONTAINER: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];

unsafe fn prop(set: HDEVINFO, info: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<Vec<u8>> {
    let (mut ty, mut n, mut buf) = (0u32, 0u32, [0u8; 512]);
    let ok = unsafe { SetupDiGetDevicePropertyW(set, info, key, &mut ty, buf.as_mut_ptr(), buf.len() as u32, &mut n, 0) } != 0;
    ok.then(|| buf[..n as usize].to_vec())
}

fn read_u32(b: Option<Vec<u8>>) -> u32 {
    b.and_then(|c| c.get(..4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))).unwrap_or(0)
}

fn read_u64(b: Option<Vec<u8>>) -> u64 {
    b.and_then(|c| c.get(..8).map(|x| u64::from_le_bytes([x[0], x[1], x[2], x[3], x[4], x[5], x[6], x[7]]))).unwrap_or(0)
}

fn valid_container(b: Option<Vec<u8>>) -> Option<[u8; 16]> {
    let raw = b?;
    let arr: [u8; 16] = raw.get(..16)?.try_into().ok()?;
    (arr != [0; 16] && arr != LOCAL_CONTAINER).then_some(arr)
}

unsafe fn bluetooth() -> Vec<Reading> {
    let mut nodes: Vec<BtNode> = Vec::new();
    unsafe {
        let set = SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if set == INVALID_HANDLE_VALUE as HDEVINFO {
            return Vec::new();
        }
        let mut info: SP_DEVINFO_DATA = zeroed();
        info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        let mut i = 0;
        while SetupDiEnumDeviceInfo(set, i, &mut info) != 0 {
            i += 1;
            let pct = prop(set, &info, &BATTERY).and_then(|b| b.first().copied()).filter(|&p| p <= 100);
            if pct.is_none() && prop(set, &info, &BT_ADDR).is_none() {
                continue;
            }
            let container = valid_container(prop(set, &info, &CONTAINER));
            let connected = prop(set, &info, &CONNECTED).and_then(|c| c.first().map(|&v| v != 0));
            let updated = if pct.is_some() { read_u64(prop(set, &info, &BATTERY_UPDATED)) } else { 0 };
            let name = prop(set, &info, &DEVPKEY_Device_FriendlyName).map(|b| utf16(&b)).unwrap_or_default();
            let cod = match read_u32(prop(set, &info, &CLASS)) {
                0 => read_u32(prop(set, &info, &CLASS_ALT)),
                c => c,
            };
            nodes.push(BtNode { container, name, pct, updated, connected, cod });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    resolve_bt_nodes(&nodes)
}

fn utf16(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&w)
}

/// One look at every supported device.
pub fn read() -> Vec<Reading> {
    let mut found = unsafe { bluetooth() };
    for d in unsafe { hid_devices() } {
        // Windows may give a Bluetooth DualSense's level; only the controller says whether it is charging
        let same = |o: &Reading| {
            o.name == d.name || (d.name.starts_with("DualSense") && o.name.contains("DualSense") && o.name.contains("DualSense Edge") == (d.name == "DualSense Edge"))
        };
        match found.iter_mut().find(|o| same(o)) {
            Some(o) => {
                o.charging |= d.charging;
                o.pct = o.pct.or(d.pct);
            }
            None => found.push(d),
        }
    }
    found
}

/// The DualSense, a Logitech mouse or keyboard on a receiver (HID++), a SteelSeries Arctis Nova 7 headset on its dongle
/// and a RAWM Leviathan V4. A device that is plugged in but does not answer is returned without a level.
unsafe fn hid_devices() -> Vec<Reading> {
    let paths = unsafe { hid_paths() };
    let mut out = Vec::new();
    let read_write = GENERIC_READ | GENERIC_WRITE;
    for (s, path) in &paths {
        if s.contains("054c") && ["pid&0ce6", "pid_0ce6", "pid&0df2", "pid_0df2"].iter().any(|p| s.contains(p)) {
            let got = unsafe { Hid::open(path, GENERIC_READ).and_then(|h| read_dualsense(&h)) };
            let name = if s.contains("0df2") { "DualSense Edge" } else { "DualSense" }.into();
            // over Bluetooth the basic report has no battery: leave the level to Windows
            if let Some((pct, charging)) = got {
                out.push(Reading { name, kind: Kind::Pad, pct: Some(pct), charging });
            }
        }
        // the receiver's HID++ pair: short reports (0x10) go out on Col01, the long answers (0x11) come back on Col02
        if s.contains("vid_046d") && s.contains("&mi_02&col01") {
            let long = paths.iter().find(|(l, _)| hidpp_pair(s, l));
            if let (Some(short), Some(long)) = (unsafe { Hid::open(path, read_write) }, long.and_then(|(_, l)| unsafe { Hid::open(l, read_write) })) {
                // shortcut: device slots 1..=2 only (one mouse, maybe a keyboard); a Unifying receiver with more is rare
                out.extend((1..=2).filter_map(|dev| unsafe { logitech(&short, &long, dev) }));
            }
        }
        // shortcut: only the Arctis Nova 7 Gen 2 (1038:227E) is checked; other Arctis models answer other commands
        if s.contains("vid_1038&pid_227e&mi_03")
            && let Some(h) = unsafe { Hid::open(path, read_write) }
        {
            out.push(Reading { name: "Arctis Nova 7".into(), kind: Kind::Audio, pct: unsafe { read_arctis(&h) }, charging: false });
        }
        let receiver = s.contains(rawm::RECEIVER);
        if s.contains(rawm::VENDOR)
            && (receiver || s.contains(rawm::CABLE))
            && let Some(h) = unsafe { Hid::open(path, read_write) }
            && unsafe { is_rawm_collection(h.0) }
        {
            let (pct, charging) = unsafe { read_rawm(&h, receiver) };
            out.push(Reading { name: "RAWM Leviathan V4".into(), kind: Kind::Mouse, pct, charging });
        }
    }
    out
}

/// Exactly the maker's collection, with its report sizes: nothing is written to any other.
unsafe fn is_rawm_collection(h: HANDLE) -> bool {
    unsafe {
        let mut data: PHIDP_PREPARSED_DATA = zeroed();
        if !HidD_GetPreparsedData(h, &mut data) {
            return false;
        }
        let mut caps: HIDP_CAPS = zeroed();
        let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
        HidD_FreePreparsedData(data);
        ok && caps.UsagePage == rawm::USAGE_PAGE
            && caps.Usage == rawm::USAGE
            && usize::from(caps.InputReportByteLength) == rawm::REPORT
            && usize::from(caps.OutputReportByteLength) == rawm::REPORT
    }
}

/// Asks for the level, pinging while waiting; a sleeping mouse does not answer within the 1.2 s.
unsafe fn read_rawm(h: &Hid, receiver: bool) -> (Option<u8>, bool) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let channel = receiver.then_some(0);
    let mut link = rawm::Link::default();
    // the receiver first, as the maker's app does, then the mouse behind it
    if receiver && !unsafe { h.write(&rawm::query(now, None)) } {
        return (None, false);
    }
    if !unsafe { h.write(&rawm::query(now, channel)) } {
        return (None, false);
    }
    let end = Instant::now() + Duration::from_millis(1200);
    let mut input = [0u8; rawm::REPORT];
    while Instant::now() < end {
        match unsafe { h.read_within(&mut input, 80) } {
            Some(n) if n > 1 => link.feed(&input[1..n]),
            _ => {
                if !unsafe { h.write(&rawm::ping(channel)) } {
                    break;
                }
            }
        }
        let s = if receiver { &link.channel0 } else { &link.direct };
        if s.percent.is_some() {
            break;
        }
    }
    let s = if receiver { &link.channel0 } else { &link.direct };
    (s.percent, s.charging)
}

unsafe fn hid_paths() -> Vec<(String, Vec<u16>)> {
    unsafe {
        let mut g: GUID = zeroed();
        HidD_GetHidGuid(&mut g);
        let mut len = 0u32;
        if CM_Get_Device_Interface_List_SizeW(&mut len, &g, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if CM_Get_Device_Interface_ListW(&g, null(), buf.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
            return Vec::new();
        }
        buf.split(|&c| c == 0).filter(|p| !p.is_empty()).map(|p| (String::from_utf16_lossy(p).to_lowercase(), p.iter().copied().chain([0]).collect())).collect()
    }
}

/// A HID collection opened for overlapped I/O: every read and write gives up after the given time (1.5 s unless said), so a device that does not
/// answer (asleep, out of range) cannot hold up the poller. A mouse behind a Logitech receiver takes up to ~0.8 s.
struct Hid(HANDLE);

impl Hid {
    unsafe fn open(path: &[u16], access: u32) -> Option<Hid> {
        let h = unsafe { CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, FILE_FLAG_OVERLAPPED, null_mut()) };
        (h != INVALID_HANDLE_VALUE).then(|| Hid(h))
    }
    unsafe fn write(&self, b: &[u8]) -> bool {
        unsafe { self.io(b.as_ptr().cast_mut(), b.len(), true, 1500) }.is_some()
    }
    unsafe fn read(&self, b: &mut [u8]) -> Option<usize> {
        unsafe { self.read_within(b, 1500) }
    }
    unsafe fn read_within(&self, b: &mut [u8], ms: u32) -> Option<usize> {
        unsafe { self.io(b.as_mut_ptr(), b.len(), false, ms) }
    }
    unsafe fn io(&self, p: *mut u8, n: usize, write: bool, ms: u32) -> Option<usize> {
        unsafe {
            let mut ov: OVERLAPPED = zeroed();
            ov.hEvent = CreateEventW(null(), 1, 0, null());
            if ov.hEvent.is_null() {
                return None;
            }
            let ok = if write { WriteFile(self.0, p, n as u32, null_mut(), &mut ov) } else { ReadFile(self.0, p, n as u32, null_mut(), &mut ov) };
            let mut got = 0u32;
            let done = (ok != 0 || GetLastError() == ERROR_IO_PENDING) && WaitForSingleObject(ov.hEvent, ms) == WAIT_OBJECT_0 && GetOverlappedResult(self.0, &ov, &mut got, 0) != 0;
            if !done {
                CancelIoEx(self.0, &ov);
                GetOverlappedResult(self.0, &ov, &mut got, 1); // the buffer must outlive the cancelled request
            }
            CloseHandle(ov.hEvent);
            done.then_some(got as usize)
        }
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

unsafe fn read_dualsense(h: &Hid) -> Option<(u8, bool)> {
    // Requesting calibration (feature 0x05) changes the Bluetooth report format for every reader, including games.
    // Leave that choice to the game. The basic report has no battery; keep Windows' reading if one exists.
    let mut r = [0u8; 128];
    let n = unsafe { h.read(&mut r) }?;
    battery_of_report(&r[..n])
}

/// One HID++ 2.0 request to device slot `dev` of a receiver and its answer (feature `feat`, function `func`).
unsafe fn hidpp(short: &Hid, long: &Hid, dev: u8, feat: u8, func: u8, params: [u8; 3]) -> Option<[u8; 20]> {
    const SW: u8 = 0x0a; // our software id, to tell our answers from G HUB's
    let id = func << 4 | SW;
    if !unsafe { short.write(&[0x10, dev, feat, id, params[0], params[1], params[2]]) } {
        return None;
    }
    let mut r = [0u8; 20];
    for _ in 0..8 {
        // other software and the device's own notices share the channel
        let n = unsafe { long.read(&mut r) }?;
        if n >= 5 && r[..4] == [0x11, dev, feat, id] {
            return Some(r);
        }
    }
    None
}

/// A Logitech device behind a receiver: its Unified Battery (0x1004) level and its name (0x0005).
/// shortcut: devices with only the older Battery Voltage feature (0x1001) are not read; add its voltage curve if one shows up
unsafe fn logitech(short: &Hid, long: &Hid, dev: u8) -> Option<Reading> {
    let feature = |id: u16| unsafe { hidpp(short, long, dev, 0, 0, [(id >> 8) as u8, id as u8, 0]) }.map(|r| r[4]).filter(|&i| i != 0);
    let bat = feature(0x1004)?;
    let pct = unsafe { hidpp(short, long, dev, bat, 1, [0; 3]) }?[4].min(100);
    let info = feature(0x0005); // DeviceNameType
    let name = info.and_then(|f| {
        let len = unsafe { hidpp(short, long, dev, f, 0, [0; 3]) }?[4] as usize;
        let mut b = Vec::new();
        while b.len() < len {
            let r = unsafe { hidpp(short, long, dev, f, 1, [b.len() as u8, 0, 0]) }?;
            b.extend_from_slice(&r[4..20]);
        }
        b.truncate(len);
        Some(String::from_utf8_lossy(&b).trim().to_string())
    });
    let name = name.filter(|n| !n.is_empty()).unwrap_or_else(|| "Logitech".into());
    let code = info.and_then(|f| unsafe { hidpp(short, long, dev, f, 2, [0; 3]) }).map(|r| r[4]);
    Some(Reading { kind: logitech_kind(code).unwrap_or_else(|| kind(0, &name)), name, pct: Some(pct), charging: false })
}

unsafe fn read_arctis(h: &Hid) -> Option<u8> {
    let mut r = [0u8; 65];
    r[1] = 0xb0;
    if !unsafe { h.write(&r) } {
        return None;
    }
    for _ in 0..4 {
        let n = unsafe { h.read(&mut r) }?;
        if let Some(p) = arctis_level(&r[..n]) {
            return Some(p);
        }
    }
    None
}

/// What the last look found, until the host window takes it.
static INBOX: Mutex<Option<Vec<Reading>>> = Mutex::new(None);
static WAKE: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// The one reader: every 60 s and shortly after a device comes or goes, on its own thread (walking the devices of the PC
/// is too slow for the window's). `message` tells `hwnd` there is a new look to `take`.
pub fn start(hwnd: HWND, message: u32) {
    let hwnd = hwnd as isize;
    std::thread::spawn(move || {
        loop {
            let found = read();
            *INBOX.lock().unwrap_or_else(|e| e.into_inner()) = Some(found);
            unsafe { PostMessageW(hwnd as HWND, message, 0, 0) };
            let guard = WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
            let (mut woken, _) = WAKE.1.wait_timeout_while(guard, Duration::from_secs(60), |woken| !*woken).unwrap_or_else(|e| e.into_inner());
            if std::mem::take(&mut *woken) {
                drop(woken);
                std::thread::sleep(Duration::from_secs(2)); // Windows announces a device before it is ready
                *WAKE.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
            }
        }
    });
}

/// A device was plugged in, removed or reconnected.
pub fn wake() {
    *WAKE.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
    WAKE.1.notify_all();
}

pub fn take() -> Option<Vec<Reading>> {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Seconds since 1970 and the local time of day.
pub fn now() -> (u64, String) {
    let mut t: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    (SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()), format!("{:02}:{:02}", t.wHour, t.wMinute))
}
