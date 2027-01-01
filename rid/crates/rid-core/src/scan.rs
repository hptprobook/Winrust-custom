//! Only exact installation folders, individual user shortcuts and Run values.
use crate::{
    cmdline,
    inventory::App,
    links,
    safety::{Roots, norm, within},
    startup::expand_env,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};
use winreg::{RegKey, enums::*};
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Dir {
        path: String,
    },
    File {
        path: String,
    },
    /// `HKLM\...` or `HKCU\...`, 64-bit view, `WOW6432Node` spelled out.
    RegValue {
        key: String,
        name: String,
    },
}
pub(crate) fn uninstaller_dir(app: &App) -> Option<PathBuf> {
    if app.is_msi {
        return None; // MsiExec.exe lives in System32
    }
    Some(
        Path::new(cmdline::exe_of(&app.uninstall_string)?)
            .parent()?
            .to_path_buf(),
    )
}

/// Folders the installed programs live in, except those being removed. Nothing at or above
/// these is ever a leftover.
pub fn other_program_dirs(removing: &[&str], all: &[App]) -> Vec<PathBuf> {
    all.iter()
        .filter(|o| !removing.contains(&o.id.as_str()))
        .flat_map(|o| {
            [
                (!o.install_location.is_empty()).then(|| PathBuf::from(&o.install_location)),
                uninstaller_dir(o),
            ]
        })
        .flatten()
        .collect()
}

fn shortcuts(dir: &Path, base: &str, depth: u32, out: &mut Vec<Target>) {
    if !crate::vault::plain(dir) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !crate::vault::plain(&p) {
            continue;
        }
        if p.is_dir() && depth > 0 {
            shortcuts(&p, base, depth - 1, out)
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            && links::target(&p)
                .and_then(|t| norm(Path::new(&expand_env(&t.to_string_lossy()))))
                .is_some_and(|t| within(&t, base))
        {
            out.push(Target::File {
                path: p.to_string_lossy().into_owned(),
            });
        }
    }
}
pub fn scan(app: &App, r: &Roots) -> Vec<Target> {
    let Some(base) = norm(Path::new(&app.install_location)) else {
        return vec![];
    };
    let mut out = vec![Target::Dir {
        path: app.install_location.clone(),
    }];
    for (dir, depth) in [(r.desktops.first(), 0), (r.start_menus.first(), 3)] {
        if let Some(dir) = dir {
            shortcuts(dir, &base, depth, &mut out)
        }
    }
    for leaf in ["Run", "RunOnce"] {
        let path = format!(r"Software\Microsoft\Windows\CurrentVersion\{leaf}");
        if let Ok(k) = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(&path, KEY_READ | KEY_WOW64_64KEY)
        {
            for (name, value) in k.enum_values().flatten() {
                if cmdline::exe_of(&value.to_string())
                    .and_then(|s| norm(Path::new(s)))
                    .is_some_and(|exe| within(&exe, &base))
                {
                    out.push(Target::RegValue {
                        key: format!(r"HKCU\{path}"),
                        name,
                    });
                }
            }
        }
    }
    out
}
