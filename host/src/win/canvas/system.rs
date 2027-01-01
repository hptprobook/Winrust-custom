//! The computer's numbers, read once a second and only for the widgets that are on the board.

use super::super::sys::wide;
use std::{
    collections::HashMap,
    net::UdpSocket,
    ptr::{null, null_mut},
};
use winapril::canvas::view::Data;
use windows_sys::Win32::{
    Foundation::*,
    NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
    System::{
        Diagnostics::ToolHelp::*,
        Performance::*,
        Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW},
        SystemInformation::*,
        Threading::*,
    },
    UI::Shell::{SHEmptyRecycleBinW, SHQUERYRBINFO, SHQueryRecycleBinW},
};

/// Samples kept for the charts.
const HISTORY: usize = 60;
/// Drives and programs a widget has room for.
const DISKS: usize = 4;
const PROCESSES: usize = 5;

/// What the widgets on the board need. Everything else is not read.
#[derive(Clone, Copy, Default)]
pub struct Need {
    pub gpu: bool,
    pub network: bool,
    pub processes: bool,
    pub disks: bool,
    pub recycle: bool,
    pub about: bool,
}

#[derive(Default)]
pub struct System {
    /// Idle, kernel and user time at the last reading.
    cpu: (u64, u64, u64),
    /// Received, sent and the time in milliseconds at the last reading.
    network: Option<(u64, u64, u64)>,
    /// Processor time of each process at the last reading.
    processes: HashMap<u32, u64>,
    processes_at: u64,
    gpu: Option<Gpu>,
    /// Seconds read since the board was last shown.
    step: u32,
}

impl System {
    /// Forgets the earlier readings, so nothing is averaged over the time the board was hidden.
    pub fn restart(&mut self) {
        self.cpu = (0, 0, 0);
        self.network = None;
        self.processes.clear();
        self.step = 0;
    }

    /// Call once a second.
    pub fn read(&mut self, data: &mut Data, need: Need) {
        let step = self.step;
        self.step = self.step.wrapping_add(1);
        self.processor(data);
        memory(data);
        if need.gpu {
            let gpu = self.gpu.get_or_insert_with(Gpu::open);
            data.gpu = gpu.read();
        } else {
            (self.gpu, data.gpu) = (None, None);
        }
        if let Some(cpu) = data.cpu {
            push(&mut data.cpu_history, cpu);
        }
        if let Some((used, all)) = data.ram {
            push(&mut data.ram_history, (used.saturating_mul(100) / all.max(1)) as u8);
        }
        if need.network {
            self.network(data);
        } else {
            (self.network, data.network) = (None, None);
        }
        if need.processes && step.is_multiple_of(2) {
            self.processes(data);
        }
        // the slow ones
        if step.is_multiple_of(10) {
            if need.disks {
                data.disks = disks();
            }
            if need.recycle {
                data.recycle = recycle();
            }
            if need.about {
                if data.windows.is_empty() {
                    data.windows = version();
                }
                data.ip = address();
            }
        }
        if need.about {
            data.uptime = unsafe { GetTickCount64() } / 1000;
        }
    }

    fn processor(&mut self, data: &mut Data) {
        unsafe {
            let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                return;
            }
            let now = (value(idle), value(kernel), value(user));
            // kernel time includes idle time
            let all = (now.1 + now.2).saturating_sub(self.cpu.1 + self.cpu.2);
            let idle = now.0.saturating_sub(self.cpu.0);
            if self.cpu != (0, 0, 0) && all > 0 {
                data.cpu = Some((all.saturating_sub(idle) * 100 / all) as u8);
            }
            self.cpu = now;
        }
    }

    /// Bytes a second through the network cards that are up.
    fn network(&mut self, data: &mut Data) {
        let (mut received, mut sent) = (0u64, 0u64);
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = null_mut();
            if GetIfTable2(&mut table) != 0 || table.is_null() {
                return;
            }
            let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>(), (*table).NumEntries as usize);
            for row in rows {
                // bit 0: a real network card; 1 = up, 24 = loopback
                if row.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && row.OperStatus == 1 && row.Type != 24 {
                    received = received.saturating_add(row.InOctets);
                    sent = sent.saturating_add(row.OutOctets);
                }
            }
            FreeMibTable(table.cast());
        }
        let now = unsafe { GetTickCount64() };
        if let Some((r, s, at)) = self.network
            && now > at
        {
            let speed = |new: u64, old: u64| new.saturating_sub(old).saturating_mul(1000) / (now - at);
            let both = (speed(received, r), speed(sent, s));
            data.network = Some(both);
            push(&mut data.network_history, both);
        }
        self.network = Some((received, sent, now));
    }

    /// The programs that used the processors most since the last call.
    fn processes(&mut self, data: &mut Data) {
        let now = unsafe { GetTickCount64() };
        // in the units of process times, for every processor together
        let processors = std::thread::available_parallelism().map_or(1, |n| n.get()) as u64;
        let all = now.saturating_sub(self.processes_at).saturating_mul(10_000) * processors;
        let mut seen = HashMap::new();
        let mut used: HashMap<String, u64> = HashMap::new();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut more = Process32FirstW(snapshot, &mut entry);
            while more != 0 {
                let pid = entry.th32ProcessID;
                if pid != 0
                    && let Some(time) = processor_time(pid)
                {
                    seen.insert(pid, time);
                    if let Some(before) = self.processes.get(&pid) {
                        let length = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                        let name = String::from_utf16_lossy(&entry.szExeFile[..length]);
                        let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                        *used.entry(name).or_default() += time.saturating_sub(*before);
                    }
                }
                more = Process32NextW(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
        }
        if !self.processes.is_empty() && all > 0 {
            let mut top: Vec<(String, u32)> = used.into_iter().map(|(name, time)| (name, (time * 1000 / all).min(1000) as u32)).collect();
            top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            top.truncate(PROCESSES);
            data.processes = top;
        }
        (self.processes, self.processes_at) = (seen, now);
    }
}

fn push<T>(history: &mut Vec<T>, value: T) {
    history.push(value);
    if history.len() > HISTORY {
        history.remove(0);
    }
}

fn value(f: FILETIME) -> u64 {
    (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)
}

unsafe fn processor_time(pid: u32) -> Option<u64> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let (mut created, mut ended, mut kernel, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        let read = GetProcessTimes(process, &mut created, &mut ended, &mut kernel, &mut user);
        CloseHandle(process);
        (read != 0).then(|| value(kernel) + value(user))
    }
}

fn memory(data: &mut Data) {
    unsafe {
        let mut memory: MEMORYSTATUSEX = std::mem::zeroed();
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        data.ram = (GlobalMemoryStatusEx(&mut memory) != 0).then(|| (memory.ullTotalPhys - memory.ullAvailPhys, memory.ullTotalPhys));
    }
}

/// The fixed drives: name, used and total bytes.
fn disks() -> Vec<(String, u64, u64)> {
    let mut found = Vec::new();
    unsafe {
        let drives = GetLogicalDrives();
        for letter in 0..26u8 {
            if drives & (1 << letter) == 0 || found.len() >= DISKS {
                continue;
            }
            let name = format!("{}:", char::from(b'A' + letter));
            let root = wide(format!("{name}\\"));
            // 3 = a fixed drive: asking an empty card reader or a lost network drive can stall
            if GetDriveTypeW(root.as_ptr()) != 3 {
                continue;
            }
            let (mut free, mut all) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut all, null_mut()) != 0 && all > 0 {
                found.push((name, all.saturating_sub(free), all));
            }
        }
    }
    found
}

fn recycle() -> Option<(u64, u64)> {
    unsafe {
        let mut about: SHQUERYRBINFO = std::mem::zeroed();
        about.cbSize = size_of::<SHQUERYRBINFO>() as u32;
        let read = SHQueryRecycleBinW(null(), &mut about);
        (read >= 0).then(|| (about.i64Size.max(0) as u64, about.i64NumItems.max(0) as u64))
    }
}

/// Empties the recycle bin. Windows asks first; the question waits on its own thread.
pub fn empty_recycle() {
    std::thread::spawn(|| unsafe {
        SHEmptyRecycleBinW(null_mut(), null(), 0);
    });
}

fn registry(name: &str) -> Option<String> {
    unsafe {
        let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let mut text = [0u16; 128];
        let mut size = size_of_val(&text) as u32;
        let read = RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), text.as_mut_ptr().cast(), &mut size);
        if read != 0 {
            return None;
        }
        let length = text.iter().position(|&c| c == 0).unwrap_or(text.len());
        Some(String::from_utf16_lossy(&text[..length]))
    }
}

/// "Windows 11 Pro 24H2".
fn version() -> String {
    let build: u32 = registry("CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
    // the registry still calls Windows 11 "Windows 10"
    let mut name = String::from(if build >= 22000 { "Windows 11" } else { "Windows 10" });
    let edition = match registry("EditionID").as_deref() {
        Some("Core" | "CoreSingleLanguage" | "CoreCountrySpecific") => " Home",
        Some("Professional") => " Pro",
        Some("Enterprise") => " Enterprise",
        Some("Education") => " Education",
        _ => "",
    };
    name.push_str(edition);
    if let Some(release) = registry("DisplayVersion") {
        name = format!("{name} {release}");
    }
    name
}

/// The address this computer uses on the network. Nothing is sent: choosing the route is enough.
fn address() -> String {
    let found = || {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        // an address reserved for documentation
        socket.connect("192.0.2.1:9").ok()?;
        Some(socket.local_addr().ok()?.ip().to_string())
    };
    found().unwrap_or_default()
}

/// The share of the graphics card's 3D engines in use, as Task Manager counts it.
struct Gpu {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Gpu {
    fn open() -> Gpu {
        let (mut query, mut counter) = (null_mut(), null_mut());
        unsafe {
            if PdhOpenQueryW(null(), 0, &mut query) == 0 {
                let path = wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage");
                if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                    counter = null_mut();
                }
                PdhCollectQueryData(query);
            }
        }
        Gpu { query, counter }
    }

    /// `None` on the first reading and where Windows has no such counter.
    fn read(&mut self) -> Option<u8> {
        if self.counter.is_null() {
            return None;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, null_mut()) != PDH_MORE_DATA || size == 0 {
                return None;
            }
            // whole items, for their alignment; the names are stored after them
            let mut buffer: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::new();
            buffer.resize_with((size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()), Default::default);
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, buffer.as_mut_ptr()) != 0 {
                return None;
            }
            let total: f64 = buffer.iter().take(count as usize).filter(|i| i.FmtValue.CStatus <= 1).map(|i| i.FmtValue.Anonymous.doubleValue).sum();
            Some(total.round().clamp(0.0, 100.0) as u8)
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}
