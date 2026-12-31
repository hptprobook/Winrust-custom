//! The Windows calls of a display switch. The decisions are in `winapril::switch`.
use super::{
    display::{clear, journal, string, LOG},
    panel, wide,
};
use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use winapril::{
    profiles::*,
    switch::{self, Attempt, Stage},
    text::Lang,
};
use windows::Win32::{
    Devices::Display::*,
    Graphics::Dxgi::{Common::*, *},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Snapshot {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    screens: Vec<Screen>,
    /// The size of the signal each monitor receives.
    signals: Vec<(u32, u32)>,
}

fn snapshot() -> Result<Snapshot, Stage> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        let code = GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).0;
        if code != 0 {
            return Err(Stage::Query("GetDisplayConfigBufferSizes", code));
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        let code = QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None).0;
        if code != 0 {
            return Err(Stage::Query("QueryDisplayConfig", code));
        }
        paths.truncate(n as usize);
        modes.truncate(m as usize);
        let (mut screens, mut signals) = (vec![], vec![]);
        for p in &paths {
            let t = p.targetInfo;
            let s = p.sourceInfo;
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
            target.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of_val(&target) as _,
                adapterId: t.adapterId,
                id: t.id,
            };
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            source.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: size_of_val(&source) as _,
                adapterId: s.adapterId,
                id: s.id,
            };
            for header in [&mut target.header, &mut source.header] {
                let code = DisplayConfigGetDeviceInfo(header);
                if code != 0 {
                    return Err(Stage::Query("DisplayConfigGetDeviceInfo", code as u32));
                }
            }
            let path = string(&target.monitorDevicePath);
            let (Some(sm), Some(signal), false) = (
                modes.get(s.Anonymous.modeInfoIdx as usize).map(|m| m.Anonymous.sourceMode),
                modes.get(t.Anonymous.modeInfoIdx as usize).map(|m| m.Anonymous.targetMode.targetVideoSignalInfo),
                path.is_empty(),
            ) else {
                return Err(Stage::Query("QueryDisplayConfig", 0));
            };
            let a = t.adapterId;
            screens.push(Screen {
                id: format!("{path}|{}:{}:{}", a.HighPart, a.LowPart, t.id),
                name: string(&source.viewGdiDeviceName),
                x: sm.position.x,
                y: sm.position.y,
                rotation: t.rotation.0,
                scaling: t.scaling.0,
                mode: Mode { w: sm.width, h: sm.height, n: signal.vSyncFreq.Numerator, d: signal.vSyncFreq.Denominator }.normalized(),
            });
            signals.push((signal.activeSize.cx, signal.activeSize.cy));
        }
        Ok(Snapshot { paths, modes, screens, signals })
    }
}

/// The active displays; empty while Windows cannot tell.
pub fn screens() -> Vec<Screen> {
    snapshot().map(|s| s.screens).unwrap_or_default()
}

pub fn supported(name: &str) -> Option<Vec<Mode>> {
    unsafe {
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for i in 0..64 {
            let a = f.EnumAdapters1(i).ok()?;
            for j in 0..64 {
                let Ok(o) = a.EnumOutputs(j) else { break };
                if string(&o.GetDesc().ok()?.DeviceName) != name {
                    continue;
                }
                let mut n = 0;
                let fmt = DXGI_FORMAT_R8G8B8A8_UNORM;
                o.GetDisplayModeList(fmt, DXGI_ENUM_MODES_SCALING, &mut n, None).ok()?;
                let mut v = vec![DXGI_MODE_DESC::default(); n as usize];
                o.GetDisplayModeList(fmt, DXGI_ENUM_MODES_SCALING, &mut n, Some(v.as_mut_ptr())).ok()?;
                let mut list: Vec<_> = v
                    .into_iter()
                    .take(n as usize)
                    .filter(|x| x.ScanlineOrdering.0 <= 1)
                    .map(|x| Mode { w: x.Width, h: x.Height, n: x.RefreshRate.Numerator, d: x.RefreshRate.Denominator }.normalized())
                    .filter(Mode::valid)
                    .collect();
                list.sort_by(|a, b| (a.w, a.h).cmp(&(b.w, b.h)).then_with(|| (a.n as u64 * b.d as u64).cmp(&(b.n as u64 * a.d as u64))));
                list.dedup();
                return Some(list);
            }
        }
        None
    }
}

/// Validates or applies one attempt at `mode` on display `i`, with every display at the place
/// `places` gives it. Returns the code of SetDisplayConfig; 0 is success.
fn set(snap: &Snapshot, i: usize, mode: &Mode, places: &[Screen], a: Attempt, apply: bool) -> i32 {
    unsafe {
        let (mut paths, mut modes) = (snap.paths.clone(), snap.modes.clone());
        for (path, place) in paths.iter().zip(places) {
            if let Some(m) = modes.get_mut(path.sourceInfo.Anonymous.modeInfoIdx as usize) {
                m.Anonymous.sourceMode.position.x = place.x;
                m.Anonymous.sourceMode.position.y = place.y;
            }
        }
        let Some(p) = paths.get_mut(i) else { return -1 };
        let Some(source) = modes.get_mut(p.sourceInfo.Anonymous.modeInfoIdx as usize) else { return -1 };
        source.Anonymous.sourceMode.width = mode.w;
        source.Anonymous.sourceMode.height = mode.h;
        p.targetInfo.scaling = DISPLAYCONFIG_SCALING(a.scaling);
        if !a.keep_signal {
            // Let Windows find a supported target timing. Never synthesize a custom timing.
            p.targetInfo.Anonymous.modeInfoIdx = u32::MAX;
            p.targetInfo.refreshRate = DISPLAYCONFIG_RATIONAL { Numerator: mode.n, Denominator: mode.d };
        }
        let mut flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG | if apply { SDC_APPLY } else { SDC_VALIDATE };
        if a.allow_changes {
            flags |= SDC_ALLOW_CHANGES;
        }
        SetDisplayConfig(Some(&paths), Some(&modes), flags)
    }
}

/// Tries each way of asking until the displays show `wanted`. `undo` runs after a try that
/// changed something else.
fn change(i: usize, places: &[Screen], wanted: &[Screen], scaling: i32, undo: &dyn Fn() -> bool) -> Result<Vec<Screen>, Stage> {
    let mode = &wanted[i].mode;
    let now = snapshot()?;
    let (Some(screen), Some(signal)) = (now.screens.get(i), now.signals.get(i)) else {
        return Err(Stage::Changed);
    };
    let (mut rejected, mut failed, mut missed) = (vec![], vec![], None);
    for a in switch::attempts(mode, scaling, *signal, &screen.mode) {
        let snap = snapshot()?;
        let code = set(&snap, i, mode, places, a, false);
        if code != 0 {
            rejected.push(code);
            continue;
        }
        let code = set(&snap, i, mode, places, a, true);
        let actual = snapshot()?.screens;
        let result = switch::reached(wanted, &actual, i);
        if code == 0 && result.is_ok() {
            return Ok(actual);
        }
        if code != 0 {
            failed.push(code);
        } else {
            missed = result.err();
        }
        if !switch::same_screens(&snap.screens, &actual) && !undo() {
            return Err(Stage::Stuck(Box::new(missed.unwrap_or(Stage::Apply(failed)))));
        }
    }
    Err(match missed {
        Some(why) => why,
        None if !failed.is_empty() => Stage::Apply(failed),
        None => Stage::Rejected(rejected),
    })
}

/// Puts a captured configuration back exactly, or else the one Windows has saved: a switch
/// is never saved, so that is the configuration from before it.
fn put_back(before: &[Screen], captured: Option<&Snapshot>) -> bool {
    unsafe {
        if let Some(s) = captured {
            let flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_APPLY | SDC_ALLOW_CHANGES;
            SetDisplayConfig(Some(&s.paths), Some(&s.modes), flags);
            if switch::same_screens(before, &screens()) {
                return true;
            }
        }
        SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT);
        switch::same_screens(before, &screens())
    }
}

/// Ends the temporary mode. A damaged recovery file is set aside so that it cannot block
/// every later switch.
pub fn restore() -> Result<(), Stage> {
    let Some(j) = journal() else {
        return set_aside();
    };
    let now = snapshot()?;
    if j.restore(&now.screens).is_none() {
        clear(&j.token);
        return if switch::same_screens(&j.before, &now.screens) { Ok(()) } else { Err(Stage::Changed) };
    }
    let scaling = j.before.get(j.index).map_or(switch::PREFERRED, |s| s.scaling);
    let undo = || true;
    if let Err(why) = change(j.index, &j.before, &j.before, scaling, &undo)
        && !put_back(&j.before, None)
    {
        return Err(Stage::Stuck(Box::new(why)));
    }
    clear(&j.token);
    Ok(())
}

fn set_aside() -> Result<(), Stage> {
    let path = file(LOG);
    if !path.exists() || journal().is_some() {
        return Ok(());
    }
    fs::rename(&path, path.with_extension("damaged")).map_err(|_| Stage::Journal)
}

/// A journal left by an earlier switch blocks only while the displays still show its mode.
fn settle() -> Result<(), Stage> {
    set_aside()?;
    let Some(j) = journal() else { return Ok(()) };
    if switch::same_screens(&j.after, &snapshot()?.screens) {
        return Err(Stage::Active);
    }
    clear(&j.token);
    Ok(())
}

fn ask(text: &str) -> bool {
    unsafe {
        MessageBoxW(
            panel::owner(),
            wide(text).as_ptr(),
            wide("WinApril • Gaming Display").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_TOPMOST | MB_ICONQUESTION,
        ) == IDYES
    }
}

/// Starts the guard and waits until it says it watches the journal.
fn arm(token: &str) -> Result<(), Stage> {
    let failed = |e: std::io::Error| Stage::Guard(e.raw_os_error().unwrap_or(0));
    let ready = file("display-ready");
    let mut child = Command::new(std::env::current_exe().map_err(failed)?)
        .args(["--display-guard", &std::process::id().to_string(), token])
        .spawn()
        .map_err(failed)?;
    for _ in 0..250 {
        if fs::read_to_string(&ready).ok().as_deref() == Some(token) {
            let _ = fs::remove_file(&ready);
            break;
        }
        if child.try_wait().map_err(failed)?.is_some() {
            return Err(Stage::Guard(0));
        }
        thread::sleep(Duration::from_millis(20))
    }
    match child.try_wait().map_err(failed)? {
        None if !ready.exists() => Ok(()),
        _ => Err(Stage::Guard(0)),
    }
}

/// Switches to a saved profile for at most 15 seconds unless the user keeps it.
pub fn start(p: &Preset, lang: Lang) -> Result<Instant, Stage> {
    settle()?;
    let snap = snapshot()?;
    if !p.mode.valid() {
        return Err(Stage::Missing);
    }
    let i = switch::find(&snap.screens, &p.id)?;
    let screen = &snap.screens[i];
    let list = supported(&screen.name).ok_or(Stage::Modes)?;
    let mode = list
        .iter()
        .find(|m| **m == p.mode)
        .or_else(|| list.iter().find(|m| m.same_timing(&p.mode)))
        .cloned()
        .ok_or_else(|| Stage::Unsupported(p.mode.clone()))?;
    if mode.same_timing(&screen.mode) {
        return Err(Stage::Same);
    }
    let same_rate = Mode { w: screen.mode.w, h: screen.mode.h, ..mode.clone() }.same_timing(&screen.mode);
    if !same_rate
        && mode.lower(&screen.mode)
        && !ask(&format!("{} {} → {}?", lang.pick("Giảm tần số", "Lower refresh rate"), screen.mode.hz(), mode.hz()))
    {
        return Err(Stage::Declined);
    }
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let token = format!("{}-{}", std::process::id(), since.as_nanos());
    let mut j = Journal::prepare(snap.screens.clone(), i, mode, &list, token.clone()).ok_or(Stage::Ambiguous)?;
    write(&file(LOG), &j).map_err(|e| Stage::Unsaved(e.raw_os_error().unwrap_or(0)))?;
    let _ = fs::remove_file(file("display-ready"));
    let result = arm(&token).and_then(|()| {
        // the question above and the guard take time: nothing may have moved meanwhile
        if !switch::same_screens(&j.before, &screens()) {
            return Err(Stage::Changed);
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        let undo = || put_back(&j.before, Some(&snap));
        let actual = change(i, &j.before, &j.after, j.before[i].scaling, &undo)?;
        // what Windows reports now is what recovery must recognize
        j.after = actual;
        write(&file(LOG), &j).map_err(|e| Stage::Unsaved(e.raw_os_error().unwrap_or(0)))?;
        Ok(deadline)
    });
    if result.is_err() {
        if matches!(result, Err(Stage::Unsaved(_))) {
            put_back(&j.before, Some(&snap));
        }
        // a failed switch leaves nothing to recover once the old mode shows again
        if switch::same_screens(&j.before, &screens()) {
            clear(&token);
        }
    }
    result
}
