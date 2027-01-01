//! The connected displays, and the clean-up after the gaming mode of version 0.2.
use std::fs;
use winapril::{
    files::file,
    screen::{Journal, Mode, Screen},
};
use windows::Win32::Devices::Display::*;

/// Where version 0.2 recorded a temporary resolution.
const LOG: &str = "display-session.json";

fn string(s: &[u16]) -> String {
    String::from_utf16_lossy(s.split(|x| *x == 0).next().unwrap_or_default())
}

/// The active displays; empty while Windows cannot tell.
pub fn list() -> Vec<Screen> {
    query().unwrap_or_default()
}

fn query() -> Option<Vec<Screen>> {
    unsafe {
        let (mut n, mut m) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut n, &mut m).0 != 0 {
            return None;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); n as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); m as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut n, paths.as_mut_ptr(), &mut m, modes.as_mut_ptr(), None).0 != 0 {
            return None;
        }
        paths.truncate(n as usize);
        modes.truncate(m as usize);
        let mut screens = vec![];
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
                if DisplayConfigGetDeviceInfo(header) != 0 {
                    return None;
                }
            }
            let path = string(&target.monitorDevicePath);
            let sm = modes.get(s.Anonymous.modeInfoIdx as usize)?.Anonymous.sourceMode;
            let signal = modes.get(t.Anonymous.modeInfoIdx as usize)?.Anonymous.targetMode.targetVideoSignalInfo;
            if path.is_empty() {
                return None;
            }
            let a = t.adapterId;
            screens.push(Screen {
                id: format!("{path}|{}:{}:{}", a.HighPart, a.LowPart, t.id),
                name: string(&source.viewGdiDeviceName),
                x: sm.position.x,
                y: sm.position.y,
                rotation: t.rotation.0,
                mode: Mode { w: sm.width, h: sm.height, n: signal.vSyncFreq.Numerator, d: signal.vSyncFreq.Denominator },
            });
        }
        Some(screens)
    }
}

/// Ends a temporary resolution version 0.2 left on screen. It never saved its switch, so the
/// configuration Windows has saved is the one from before. Nothing is touched once the
/// displays show anything else. The file stays for the next start while Windows cannot tell.
pub fn recover_old_switch() {
    let path = file(LOG);
    let Ok(bytes) = fs::read(&path) else { return };
    if let Ok(journal) = serde_json::from_slice::<Journal>(&bytes) {
        let Some(now) = query() else { return };
        if journal.still_shown(&now) && unsafe { SetDisplayConfig(None, None, SDC_APPLY | SDC_USE_DATABASE_CURRENT) } != 0 {
            return;
        }
    }
    let _ = fs::remove_file(path);
}
