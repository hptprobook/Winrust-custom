//! The live wallpaper behind the WinRust panels: libmpv's software renderer draws the video into shared
//! memory, and the WinRust bar paints the newest frame as its background. No window, nothing on the
//! Windows desktop. The reader is winrust `common/src/style/live.rs`; the two must agree on this layout:
//! magic u32 @0, sequence u32 @4 (odd while writing), width u32 @8, height u32 @12,
//! heartbeat u64 @16 (GetTickCount64), BGRX pixels @32, top row first.

use super::sys::wide;
use winapril::theme::wash;
use std::{
    ffi::{CString, c_char, c_int, c_void},
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering, fence},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HMODULE, INVALID_HANDLE_VALUE},
    System::{LibraryLoader::*, Memory::*, SystemInformation::GetTickCount64},
};

const NAME: &str = r"Local\WinAprilFrame";
const MAGIC: u32 = 0x3146_4744;
const HEADER: usize = 32;
const W: usize = 640;
const H: usize = 360;
const PIXELS: usize = W * H * 4;

/// One writer at a time: a stream that is being torn down must not overwrite its successor.
static WRITE: Mutex<()> = Mutex::new(());

fn name(index: usize) -> String {
    if index == 0 { NAME.into() } else { format!("{NAME}.{index}") }
}

struct Shared {
    mapping: HANDLE,
    view: *mut u8,
}

// the view is only written under `WRITE`
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

impl Shared {
    /// Index 0 is the memory every panel reads; displays with their own video have `.n` after it.
    fn open(index: usize) -> Option<Shared> {
        unsafe {
            let mapping = CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, (HEADER + PIXELS) as u32, wide(name(index)).as_ptr());
            if mapping.is_null() {
                return None;
            }
            let view = MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, 0).Value.cast::<u8>();
            if view.is_null() {
                CloseHandle(mapping);
                return None;
            }
            Some(Shared { mapping, view })
        }
    }

    unsafe fn word(&self, at: usize) -> &AtomicU32 {
        unsafe { &*self.view.add(at).cast::<AtomicU32>() }
    }

    unsafe fn beat(&self) {
        unsafe { std::ptr::write_volatile(self.view.add(16).cast::<u64>(), GetTickCount64()) };
    }

    unsafe fn publish(&self, frame: &[u8]) {
        unsafe {
            let seq = self.word(4);
            let odd = seq.load(Ordering::Relaxed) | 1;
            seq.store(odd, Ordering::Release);
            fence(Ordering::SeqCst);
            std::ptr::copy_nonoverlapping(frame.as_ptr(), self.view.add(HEADER), PIXELS);
            self.word(8).store(W as u32, Ordering::Relaxed);
            self.word(12).store(H as u32, Ordering::Relaxed);
            self.beat();
            self.word(0).store(MAGIC, Ordering::Relaxed);
            seq.store(odd.wrapping_add(1), Ordering::Release);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view.cast() });
            CloseHandle(self.mapping);
        }
    }
}

type Handle = *mut c_void;

#[repr(C)]
struct Param {
    kind: c_int,
    data: *mut c_void,
}

struct Api {
    create: unsafe extern "C" fn() -> Handle,
    option: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> i32,
    initialize: unsafe extern "C" fn(Handle) -> i32,
    command: unsafe extern "C" fn(Handle, u64, *const *const c_char) -> i32,
    /// The returned event starts with its id; 0 = nothing waiting.
    event: unsafe extern "C" fn(Handle, f64) -> *const c_int,
    destroy: unsafe extern "C" fn(Handle),
    render_create: unsafe extern "C" fn(*mut Handle, Handle, *mut Param) -> i32,
    update: unsafe extern "C" fn(Handle) -> u64,
    render: unsafe extern "C" fn(Handle, *mut Param) -> i32,
    free: unsafe extern "C" fn(Handle),
}

// each field fixes the type its pointer is read as
#[allow(clippy::missing_transmute_annotations)]
fn api(dll: &Path) -> Option<Api> {
    unsafe {
        let module: HMODULE = LoadLibraryExW(wide(dll).as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if module.is_null() {
            return None;
        }
        macro_rules! get {
            ($name:literal) => {
                std::mem::transmute(GetProcAddress(module, concat!($name, "\0").as_ptr())?)
            };
        }
        Some(Api {
            create: get!("mpv_create"),
            option: get!("mpv_set_option_string"),
            initialize: get!("mpv_initialize"),
            command: get!("mpv_command_async"),
            event: get!("mpv_wait_event"),
            destroy: get!("mpv_terminate_destroy"),
            render_create: get!("mpv_render_context_create"),
            update: get!("mpv_render_context_update"),
            render: get!("mpv_render_context_render"),
            free: get!("mpv_render_context_free"),
        })
    }
}

#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    /// The theme's background, 0xRRGGBB: the frame is washed with it so text stays readable.
    wash: AtomicU32,
}

/// A running stream; dropping it takes the video away at once and tears mpv down on its own thread.
pub struct Stream {
    pub index: usize,
    pub path: String,
    control: Arc<Control>,
    shared: Arc<Shared>,
}

impl Stream {
    pub fn start(dll: &Path, index: usize, path: &str, paused: bool, bg: u32) -> Option<Stream> {
        let api = api(dll)?;
        let file = CString::new(path).ok()?;
        let shared = Arc::new(Shared::open(index)?);
        let control = Arc::new(Control { stop: false.into(), paused: paused.into(), wash: bg.into() });
        let (theirs, view) = (control.clone(), shared.clone());
        std::thread::Builder::new().name("winapril-frames".into()).spawn(move || unsafe { run(api, file, &theirs, &view) }).ok()?;
        Some(Stream { index, path: path.to_string(), control, shared })
    }

    pub fn set(&self, paused: bool, bg: u32) {
        self.control.paused.store(paused, Ordering::Relaxed);
        self.control.wash.store(bg, Ordering::Relaxed);
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        self.control.stop.store(true, Ordering::Relaxed);
        unsafe { self.shared.word(0).store(0, Ordering::Release) };
    }
}

unsafe fn run(api: Api, file: CString, control: &Control, shared: &Shared) {
    unsafe {
        let mpv = (api.create)();
        if mpv.is_null() {
            return;
        }
        let mut paused = control.paused.load(Ordering::Relaxed);
        for (name, value) in [
            (c"config", c"no"),
            (c"terminal", c"no"),
            (c"vo", c"libmpv"),
            (c"hwdec", c"auto-copy-safe"),
            (c"aid", c"no"),
            (c"loop-file", c"inf"),
            (c"panscan", c"1.0"),
            (c"pause", if paused { c"yes" } else { c"no" }),
        ] {
            (api.option)(mpv, name.as_ptr(), value.as_ptr());
        }
        let mut context: Handle = null_mut();
        let mut create = [Param { kind: 1, data: c"sw".as_ptr() as *mut c_void }, Param { kind: 0, data: null_mut() }];
        if (api.initialize)(mpv) < 0 || (api.render_create)(&mut context, mpv, create.as_mut_ptr()) < 0 {
            (api.destroy)(mpv);
            return;
        }
        let load = [c"loadfile".as_ptr(), file.as_ptr(), null()];
        (api.command)(mpv, 0, load.as_ptr());

        let mut raw = vec![0u8; PIXELS];
        let mut out = vec![0u8; PIXELS];
        let mut size = [W as c_int, H as c_int];
        let mut stride = W * 4;
        let mut block: c_int = 0;
        let (mut washed, mut have) = (u32::MAX, false);
        while !control.stop.load(Ordering::Relaxed) {
            while *(api.event)(mpv, 0.0) != 0 {}
            if control.paused.load(Ordering::Relaxed) != paused {
                paused = !paused;
                let set = [c"set".as_ptr(), c"pause".as_ptr(), if paused { c"yes" } else { c"no" }.as_ptr(), null()];
                (api.command)(mpv, 0, set.as_ptr());
            }
            let mut fresh = false;
            if (api.update)(context) & 1 != 0 {
                let mut params = [
                    Param { kind: 17, data: size.as_mut_ptr().cast() },
                    Param { kind: 18, data: c"bgr0".as_ptr() as *mut c_void },
                    Param { kind: 19, data: (&raw mut stride).cast() },
                    Param { kind: 20, data: raw.as_mut_ptr().cast() },
                    Param { kind: 12, data: (&raw mut block).cast() },
                    Param { kind: 0, data: null_mut() },
                ];
                fresh = (api.render)(context, params.as_mut_ptr()) >= 0;
                // before the video has a size mpv only clears the target
                have |= fresh && raw.as_chunks::<4>().0.iter().step_by(97).any(|p| p[..3] != [0, 0, 0]);
            }
            let bg = control.wash.load(Ordering::Relaxed);
            {
                let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
                if control.stop.load(Ordering::Relaxed) {
                    break;
                }
                if have && (fresh || bg != washed) {
                    washed = bg;
                    out.copy_from_slice(&raw);
                    wash(&mut out, bg);
                    shared.publish(&out);
                } else if have {
                    shared.beat();
                }
            }
            std::thread::sleep(Duration::from_millis(if paused { 200 } else { 45 }));
        }
        (api.free)(context);
        (api.destroy)(mpv);
    }
}
