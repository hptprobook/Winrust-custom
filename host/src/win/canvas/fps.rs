//! Frames a second of the game in front, counted from the events Windows itself writes when a program
//! shows a frame (Event Tracing). Nothing is put into the game. It needs an administrator, a member of
//! the "Performance Log Users" group or the right `permission` gives, and it runs only while the widget
//! and a game are there.
//! DirectX is covered; OpenGL and Vulkan are not.

use std::{
    collections::VecDeque,
    ptr::{null, null_mut},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
use winapril::canvas::{
    fps::Meter,
    view::{Fps, FpsState},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Diagnostics::Etw::*, Threading::*},
    },
    core::GUID,
};

const SESSION: &str = "WinApril-Fps";
/// The session keeps one identity, so that the right to start it can be given ahead.
pub const SESSION_GUID: GUID = GUID::from_u128(0x6F1C2A84_9B3D_4E57_A1C8_2D5E7F90B346);
pub const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
pub const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
/// `Present` starts of DXGI (plain and with overlay planes) and of Direct3D 9.
const DXGI_PRESENT: u16 = 42;
const DXGI_OVERLAY: u16 = 55;
const D3D9_PRESENT: u16 = 1;

/// Frames of one process, in buckets of one second of event time.
#[derive(Default)]
struct Count {
    pid: u32,
    second: i64,
    /// DXGI and Direct3D 9. A program may use both for one frame, so they are not added up.
    frames: [u32; 2],
    done: VecDeque<u32>,
    /// The first second is cut short.
    partial: bool,
}

static COUNT: Mutex<Count> = Mutex::new(Count { pid: 0, second: 0, frames: [0; 2], done: VecDeque::new(), partial: true });

/// The right was given since WinApril started, and whether the meter has yet to try it.
static GIVEN: AtomicBool = AtomicBool::new(false);
static UNTRIED: AtomicBool = AtomicBool::new(false);

pub fn allowed() {
    GIVEN.store(true, Ordering::SeqCst);
    UNTRIED.store(true, Ordering::SeqCst);
}

fn count() -> MutexGuard<'static, Count> {
    COUNT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Counts `pid` from now on; 0 counts nothing.
fn aim(pid: u32) {
    let mut held = count();
    if held.pid != pid {
        *held = Count { pid, partial: true, ..Default::default() };
    }
}

unsafe extern "system" fn event(record: *mut EVENT_RECORD) {
    let record = unsafe { &*record };
    let header = &record.EventHeader;
    let id = header.EventDescriptor.Id;
    let api = if header.ProviderId.data1 == DXGI.data1 && (id == DXGI_PRESENT || id == DXGI_OVERLAY) {
        0
    } else if header.ProviderId.data1 == D3D9.data1 && id == D3D9_PRESENT {
        1
    } else {
        return;
    };
    let mut held = count();
    if held.pid == 0 || header.ProcessId != held.pid {
        return;
    }
    if api == 0 && id == DXGI_PRESENT {
        // the swap chain's address comes first, then the flags; 1 = only a test, nothing is shown
        let at = if u32::from(header.Flags) & EVENT_HEADER_FLAG_32_BIT_HEADER != 0 { 4 } else { 8 };
        if usize::from(record.UserDataLength) >= at + 4 {
            let flags = unsafe { record.UserData.cast::<u8>().add(at).cast::<u32>().read_unaligned() };
            if flags & 1 != 0 {
                return;
            }
        }
    }
    // event time is in units of 100 ns
    let second = header.TimeStamp / 10_000_000;
    if second > held.second {
        if held.second != 0 {
            let frames = held.frames[0].max(held.frames[1]);
            if !std::mem::take(&mut held.partial) && held.done.len() < 30 {
                held.done.push_back(frames);
            }
        }
        (held.second, held.frames) = (second, [0; 2]);
    }
    held.frames[api] += 1;
}

/// The trace session and the thread that reads it.
struct Trace {
    control: CONTROLTRACE_HANDLE,
    reading: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
}

#[repr(C)]
struct Properties {
    head: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}

fn properties() -> Box<Properties> {
    let mut p: Box<Properties> = Box::new(unsafe { std::mem::zeroed() });
    p.head.Wnode.BufferSize = size_of::<Properties>() as u32;
    p.head.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    p.head.Wnode.Guid = SESSION_GUID;
    p.head.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    p.head.LoggerNameOffset = std::mem::offset_of!(Properties, name) as u32;
    // kilobytes, and seconds until a part-filled buffer is delivered
    p.head.BufferSize = 64;
    p.head.FlushTimer = 1;
    p
}

fn name() -> Vec<u16> {
    super::super::sys::wide(SESSION)
}

/// Ends the session of this name, ours or one left behind by a crash.
unsafe fn stop(control: CONTROLTRACE_HANDLE) {
    let mut p = properties();
    let name = name();
    let name = if control.Value == 0 { name.as_ptr() } else { null() };
    unsafe { ControlTraceW(control, name, &mut p.head, EVENT_TRACE_CONTROL_STOP) };
}

impl Trace {
    /// The error is what the widget shows.
    fn start() -> Result<Trace, FpsState> {
        let failed = |code: u32| match code {
            // given and still refused: it counts from the next sign in
            ERROR_ACCESS_DENIED if GIVEN.load(Ordering::SeqCst) => FpsState::SignOut,
            ERROR_ACCESS_DENIED => FpsState::Denied,
            _ => FpsState::Failed,
        };
        let mut name = name();
        unsafe {
            let mut control = CONTROLTRACE_HANDLE { Value: 0 };
            let mut code = StartTraceW(&mut control, name.as_ptr(), &mut properties().head);
            if code == ERROR_ALREADY_EXISTS {
                stop(CONTROLTRACE_HANDLE { Value: 0 });
                code = StartTraceW(&mut control, name.as_ptr(), &mut properties().head);
            }
            if code != ERROR_SUCCESS {
                return Err(failed(code));
            }
            for provider in [&DXGI, &D3D9] {
                // 1 = enable, 5 = every level
                let code = EnableTraceEx2(control, provider, 1, 5, 0, 0, 0, null());
                if code != ERROR_SUCCESS {
                    stop(control);
                    return Err(failed(code));
                }
            }
            let mut log: EVENT_TRACE_LOGFILEW = std::mem::zeroed();
            log.LoggerName = name.as_mut_ptr();
            log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
            log.Anonymous2.EventRecordCallback = Some(event);
            let reading = OpenTraceW(&mut log);
            if reading.Value == u64::MAX {
                let code = GetLastError();
                stop(control);
                return Err(failed(code));
            }
            let handle = reading.Value;
            // returns when the session is stopped
            let thread = std::thread::spawn(move || {
                let handle = PROCESSTRACE_HANDLE { Value: handle };
                ProcessTrace(&handle, 1, null_mut(), null_mut());
            });
            Ok(Trace { control, reading, thread: Some(thread) })
        }
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        aim(0);
        unsafe {
            stop(self.control);
            CloseTrace(self.reading);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The game being measured.
struct Game {
    pid: u32,
    name: String,
}

#[derive(Default)]
pub struct Counter {
    trace: Option<Trace>,
    /// Why there is no trace; not tried again until the widget is shown anew.
    problem: Option<FpsState>,
    meter: Meter,
    game: Option<Game>,
    /// Seconds without a finished bucket.
    silent: u32,
}

impl Counter {
    /// Call once a second. `front` is the game in front, if there is one; `wanted` is false when the
    /// widget is not on the screen.
    pub fn step(&mut self, wanted: bool, front: Option<(u32, String)>) -> Fps {
        if !wanted {
            (self.trace, self.problem) = (None, None);
            return self.shown();
        }
        // tried at once, game or not, so the widget says whether the right works
        if UNTRIED.swap(false, Ordering::SeqCst) && self.trace.is_none() {
            self.problem = Trace::start().err();
        }
        let front_pid = front.as_ref().map(|f| f.0);
        if let Some((pid, name)) = front
            && self.game.as_ref().is_none_or(|g| g.pid != pid)
        {
            self.game = Some(Game { pid, name });
            self.meter.reset();
        }
        if self.game.as_ref().is_some_and(|g| !alive(g.pid)) {
            self.game = None;
            self.meter.reset();
        }
        let Some(pid) = self.game.as_ref().map(|g| g.pid) else {
            self.trace = None;
            return self.shown();
        };
        if self.trace.is_none() && self.problem.is_none() {
            match Trace::start() {
                Ok(trace) => self.trace = Some(trace),
                Err(problem) => self.problem = Some(problem),
            }
        }
        // a game behind another window runs slowly on purpose: that is not its frame rate
        let playing = front_pid == Some(pid);
        aim(if playing { pid } else { 0 });
        let done: Vec<u32> = count().done.drain(..).collect();
        if self.trace.is_some() && playing {
            for &frames in &done {
                self.meter.add(frames, 1000);
            }
            self.silent = if done.is_empty() { self.silent.saturating_add(1) } else { 0 };
            if self.silent >= 3 {
                self.meter.add(0, 1000);
            }
        }
        self.shown()
    }

    pub fn reset(&mut self) {
        self.meter.reset();
    }

    fn shown(&self) -> Fps {
        let state = match (self.problem, &self.game) {
            (Some(problem), _) => problem,
            (None, Some(_)) => FpsState::Running(self.meter.stats()),
            (None, None) => FpsState::Idle,
        };
        Fps { state, game: self.game.as_ref().map(|g| g.name.clone()).unwrap_or_default(), history: self.meter.history().to_vec() }
    }
}

fn alive(pid: u32) -> bool {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            // a protected process says no, which is not the same as gone
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0;
        let read = GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
        // 259 = still running
        read != 0 && code == 259
    }
}
