//! What Windows plays and how loud, read and changed on its own thread so a slow player never holds up
//! the tray. The thread sleeps until asked, so a hidden Canvas costs nothing here.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};
use winapril::{
    canvas::view::{BARS, Level, Media},
    text::Lang,
};
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Storage::Streams::DataReader,
    Win32::{
        Foundation::{CloseHandle, S_OK},
        Media::Audio::{
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation},
            *,
        },
        System::{Com::*, Threading::*},
    },
    core::{Interface, PWSTR, Result},
};

const PROGRAMS: usize = 4;
/// Album art beyond this is not a thumbnail.
const ART_LIMIT: u64 = 8 << 20;

pub enum Tell {
    Read,
    PlayPause,
    Next,
    Previous,
    /// The mixer row by its name, `None` for the speakers.
    Volume(Option<String>, u8),
    Mute(Option<String>),
    Mic,
    /// How loud the speakers are this moment, for the sound wave.
    Peak,
}

#[derive(Clone, Default)]
pub struct Sound {
    pub media: Option<Media>,
    /// The speakers first.
    pub levels: Vec<Level>,
    pub mic_muted: Option<bool>,
}

pub struct Feed {
    tell: mpsc::Sender<Tell>,
    sound: Arc<Mutex<Sound>>,
    wave: Arc<Mutex<Vec<u8>>>,
}

impl Feed {
    /// `folder` holds the album picture; `changed` runs on the thread after every reading.
    pub fn start(folder: &Path, lang: Lang, changed: impl Fn() + Send + 'static) -> Feed {
        let (tell, heard) = mpsc::channel::<Tell>();
        let sound = Arc::new(Mutex::new(Sound::default()));
        let (out, folder) = (sound.clone(), folder.to_path_buf());
        let wave = Arc::new(Mutex::new(Vec::new()));
        let heights = wave.clone();
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut worker = Worker { lang, folder, manager: None, art: None, meter: None };
            while let Ok(first) = heard.recv() {
                // Timer requests that piled up behind a slow player are one request.
                let (mut reads, mut peaks, mut obeyed) = (false, false, false);
                for next in std::iter::once(first).chain(heard.try_iter()) {
                    match next {
                        Tell::Read => reads = true,
                        Tell::Peak => peaks = true,
                        other => {
                            worker.obey(other);
                            obeyed = true;
                        }
                    }
                }
                if peaks {
                    let peak = worker.peak();
                    let mut held = heights.lock().unwrap();
                    held.push(peak);
                    if held.len() > BARS {
                        held.remove(0);
                    }
                }
                if !reads && !obeyed {
                    continue;
                }
                let now = worker.read();
                let mut held = out.lock().unwrap();
                let news = held.media != now.media || held.levels != now.levels || held.mic_muted != now.mic_muted;
                *held = now;
                drop(held);
                // a command is shown at once, a timer reading by the next timer
                if news && !reads {
                    changed();
                }
            }
            worker.forget_art();
            CoUninitialize();
        });
        Feed { tell, sound, wave }
    }

    pub fn tell(&self, what: Tell) {
        let _ = self.tell.send(what);
    }

    pub fn sound(&self) -> Sound {
        self.sound.lock().unwrap().clone()
    }

    /// Percent, newest last.
    pub fn wave(&self) -> Vec<u8> {
        self.wave.lock().unwrap().clone()
    }
}

struct Worker {
    lang: Lang,
    folder: PathBuf,
    manager: Option<Manager>,
    /// Song and the file its picture was written to.
    art: Option<(String, Option<PathBuf>)>,
    /// The speakers' level meter and how often it was read.
    meter: Option<(IAudioMeterInformation, u32)>,
}

impl Worker {
    fn session(&mut self) -> Option<Session> {
        if self.manager.is_none() {
            self.manager = Manager::RequestAsync().and_then(|a| a.join()).ok();
        }
        self.manager.as_ref()?.GetCurrentSession().ok()
    }

    fn obey(&mut self, what: Tell) {
        let done: Result<()> = (|| {
            match what {
                Tell::Read | Tell::Peak => {}
                Tell::PlayPause => {
                    if let Some(s) = self.session() {
                        s.TryTogglePlayPauseAsync()?.join()?;
                    }
                }
                Tell::Next => {
                    if let Some(s) = self.session() {
                        s.TrySkipNextAsync()?.join()?;
                    }
                }
                Tell::Previous => {
                    if let Some(s) = self.session() {
                        s.TrySkipPreviousAsync()?.join()?;
                    }
                }
                Tell::Volume(None, percent) => unsafe {
                    let speakers = endpoint(eRender)?;
                    speakers.SetMute(false, std::ptr::null())?;
                    speakers.SetMasterVolumeLevelScalar(f32::from(percent.min(100)) / 100.0, std::ptr::null())?;
                },
                Tell::Mute(None) => unsafe {
                    let speakers = endpoint(eRender)?;
                    speakers.SetMute(!speakers.GetMute()?.as_bool(), std::ptr::null())?;
                },
                Tell::Volume(Some(name), percent) => unsafe {
                    for (_, control) in programs(self.lang)?.into_iter().filter(|p| p.0 == name) {
                        control.SetMute(false, std::ptr::null())?;
                        control.SetMasterVolume(f32::from(percent.min(100)) / 100.0, std::ptr::null())?;
                    }
                },
                Tell::Mute(Some(name)) => unsafe {
                    let found: Vec<_> = programs(self.lang)?.into_iter().filter(|p| p.0 == name).collect();
                    let mute = !found.first().is_some_and(|p| p.1.GetMute().is_ok_and(|m| m.as_bool()));
                    for (_, control) in found {
                        control.SetMute(mute, std::ptr::null())?;
                    }
                },
                Tell::Mic => unsafe {
                    let mic = endpoint(eCapture)?;
                    mic.SetMute(!mic.GetMute()?.as_bool(), std::ptr::null())?;
                },
            }
            Ok(())
        })();
        // A device unplugged in between: the next reading shows what is there.
        let _ = done;
    }

    fn peak(&mut self) -> u8 {
        // asked for again now and then: the default speakers can change
        if self.meter.as_ref().is_none_or(|m| m.1 >= 20) {
            self.meter = unsafe { device(eRender).and_then(|d| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)) }.ok().map(|m| (m, 0));
        }
        let Some((meter, used)) = &mut self.meter else { return 0 };
        *used += 1;
        unsafe { meter.GetPeakValue() }.map_or(0, percent)
    }

    fn read(&mut self) -> Sound {
        let mut sound = Sound { media: self.media().ok().flatten(), ..Sound::default() };
        unsafe {
            if let Ok(speakers) = endpoint(eRender)
                && let (Ok(volume), Ok(muted)) = (speakers.GetMasterVolumeLevelScalar(), speakers.GetMute())
            {
                let name = self.lang.pick("Loa", "Speakers").into();
                sound.levels.push(Level { name, volume: percent(volume), muted: muted.as_bool() });
                let mut seen: Vec<String> = Vec::new();
                for (name, control) in programs(self.lang).unwrap_or_default() {
                    if seen.contains(&name) || seen.len() >= PROGRAMS {
                        continue;
                    }
                    if let (Ok(volume), Ok(muted)) = (control.GetMasterVolume(), control.GetMute()) {
                        seen.push(name.clone());
                        sound.levels.push(Level { name, volume: percent(volume), muted: muted.as_bool() });
                    }
                }
            }
            sound.mic_muted = endpoint(eCapture).and_then(|m| m.GetMute()).ok().map(|m| m.as_bool());
        }
        sound
    }

    fn media(&mut self) -> Result<Option<Media>> {
        let Some(session) = self.session() else { return Ok(None) };
        let about = session.TryGetMediaPropertiesAsync()?.join()?;
        let title = about.Title()?.to_string();
        if title.is_empty() {
            return Ok(None);
        }
        let artist = about.Artist()?.to_string();
        let playing = session.GetPlaybackInfo()?.PlaybackStatus()? == Playback::Playing;
        let (mut position, mut duration) = (0, 0);
        if let Ok(times) = session.GetTimelineProperties() {
            let start = times.StartTime()?.Duration;
            duration = (times.EndTime()?.Duration - start).max(0) / 10_000_000;
            position = (times.Position()?.Duration - start).max(0);
            // Players report the position now and then; while playing it has moved on since.
            let stamped = times.LastUpdatedTime()?.UniversalTime;
            if playing && stamped > 0 {
                position += (now() - stamped).clamp(0, 36_000_000_000);
            }
            position = (position / 10_000_000).min(duration);
        }
        let song = format!("{title}\n{artist}\n{}", about.AlbumTitle()?);
        if self.art.as_ref().is_none_or(|(held, path)| *held != song || path.is_none()) {
            let path = self.picture(&about, &song).ok();
            if self.art.as_ref().is_some_and(|(_, old)| *old != path) {
                self.forget_art();
            }
            self.art = Some((song, path));
        }
        let art = self.art.as_ref().and_then(|a| a.1.clone());
        Ok(Some(Media { title, artist, playing, position: position as u32, duration: duration as u32, art }))
    }

    /// Players often publish the picture a moment after the title, so a missing one is asked for again.
    fn picture(
        &self,
        about: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
        song: &str,
    ) -> Result<PathBuf> {
        let stream = about.Thumbnail()?.OpenReadAsync()?.join()?;
        let size = stream.Size()?;
        if size == 0 || size > ART_LIMIT {
            return Err(windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL));
        }
        let reader = DataReader::CreateDataReader(&stream)?;
        let got = reader.LoadAsync(size as u32)?.join()?;
        let mut bytes = vec![0; got as usize];
        reader.ReadBytes(&mut bytes)?;
        // A new name for a new song, so the drawing does not keep the old picture.
        let mark = song.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        let path = self.folder.join(format!("canvas-art-{mark:016x}"));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    fn forget_art(&mut self) {
        if let Some((_, Some(path))) = self.art.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Windows time now, in the units of `DateTime`.
fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    (since.as_nanos() / 100) as i64 + 116_444_736_000_000_000
}

fn percent(level: f32) -> u8 {
    (level * 100.0).round().clamp(0.0, 100.0) as u8
}

unsafe fn device(flow: EDataFlow) -> Result<IMMDevice> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        all.GetDefaultAudioEndpoint(flow, eConsole)
    }
}

unsafe fn endpoint(flow: EDataFlow) -> Result<IAudioEndpointVolume> {
    unsafe { device(flow)?.Activate(CLSCTX_ALL, None) }
}

/// The programs with a sound session on the default speakers, by name.
unsafe fn programs(lang: Lang) -> Result<Vec<(String, ISimpleAudioVolume)>> {
    unsafe {
        let manager: IAudioSessionManager2 = device(eRender)?.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let mut out = Vec::new();
        for i in 0..sessions.GetCount()? {
            let control = sessions.GetSession(i)?;
            if control.GetState()? == AudioSessionStateExpired {
                continue;
            }
            let more: IAudioSessionControl2 = control.cast()?;
            let name = if more.IsSystemSoundsSession() == S_OK {
                lang.pick("Hệ thống", "System").into()
            } else {
                let Some(name) = more.GetProcessId().ok().and_then(|pid| program(pid)) else { continue };
                name
            };
            out.push((name, control.cast()?));
        }
        Ok(out)
    }
}

unsafe fn program(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(process);
        read.ok()?;
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned())
    }
}
