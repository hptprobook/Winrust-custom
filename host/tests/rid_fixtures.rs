//! Pure policy and private filesystem fixtures. No installed-app or registry APIs.
#[path = "../../rid/crates/rid-core/src/cmdline.rs"]
mod cmdline;
#[path = "../../rid/crates/rid-core/src/journal.rs"]
mod journal;
#[path = "../../rid/crates/rid-core/src/policy.rs"]
mod policy;
use policy::*;
use std::{fs, io, path::PathBuf};
struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("winapril-rid-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap()
    }
}
#[test]
fn duplicate_names_distinct_keys() {
    let inventory = [
        ("Editor", "HKLM:64:XYZ"),
        ("Editor", "HKCU:32:XYZ"),
        ("Store", "APPX:store_1"),
    ];
    assert!(unique(inventory.iter().filter(|a| a.0 == "Editor")).is_none());
    assert_eq!(
        unique(inventory.iter().filter(|a| a.1 == "HKCU:32:XYZ")),
        Some(&inventory[1])
    );
    assert_eq!(route(inventory[0].1), Some(Route::Machine));
    assert_eq!(route(inventory[1].1), Some(Route::User));
    assert_eq!(route(inventory[2].1), Some(Route::Package));
    for id in [
        "APPX:",
        "HKLM:64:",
        "HKCU:31:x",
        "SCOOP:tool",
        "HKLM:64:x\\child",
    ] {
        assert_eq!(route(id), None)
    }
}
#[test]
fn only_interactive_registered_commands() {
    assert!(product("{12345678-1234-1234-1234-1234567890ab}"));
    assert!(!product("{12345678-1234-1234-1234-1234567890ab} /qn"));
    let cmd = r#""C:\Program Files\Demo\uninstall.exe" /uninstall"#;
    assert_eq!(
        cmdline::exe_of(cmd),
        Some(r"C:\Program Files\Demo\uninstall.exe")
    );
    assert!(interactive(cmdline::args_of(cmd)));
    for a in ["/S", "/quiet", "/VERYSILENT", "\"/qn\"", "--silent"] {
        assert!(!interactive(a))
    }
}
#[test]
fn uninstall_states() {
    for c in [1602, 1223] {
        assert_eq!(result(c, false, true), Status::Cancelled)
    }
    assert_eq!(result(0, true, false), Status::Cancelled);
    for c in [3010, 1641] {
        assert_eq!(result(c, false, false), Status::Reboot)
    }
    assert_eq!(result(1603, false, true), Status::Failed);
    assert_eq!(result(0, false, true), Status::StillInstalled);
    assert_eq!(result(0, false, false), Status::Removed)
}
#[test]
fn shared_and_sensitive() {
    for p in [
        r"C:\Apps\Credentials",
        r"C:\Windows",
        r"D:\Common Files\Demo",
        r"D:\demo\..\private",
        r"C:\Apps\Passwords",
        r"C:\Apps\shared",
    ] {
        assert!(protected(p))
    }
    assert!(!protected(r"C:\Program Files\Demo"));
    assert!(run_key(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run"
    ));
    assert!(!run_key(
        r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run"
    ));
    assert!(!run_key(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\other"
    ))
}
#[test]
fn locked_file_failure() {
    let f = Fixture::new("locked");
    let d = f.0.join("record");
    let failure = journal::transfer(&d, b"intent", || {
        Err(io::Error::from(io::ErrorKind::PermissionDenied))
    });
    assert!(failure.is_err());
    assert!(!d.exists())
}
#[test]
fn recovery_after_interruption_and_conflict() {
    let f = Fixture::new("crash");
    let d = f.0.join("record");
    let file = f.0.join("sample.lnk");
    let payload = d.join("payload");
    fs::write(&file, b"original").unwrap();
    let interrupted = std::panic::catch_unwind(|| {
        journal::transfer(&d, b"intent", || {
            fs::rename(&file, &payload)?;
            panic!("fixture interruption")
        })
    });
    assert!(interrupted.is_err());
    assert_eq!(fs::read(d.join("record.json")).unwrap(), b"intent");
    fs::write(&file, b"new").unwrap();
    assert!(journal::restore_file(&payload, &file).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"new");
    fs::remove_file(&file).unwrap();
    journal::restore_file(&payload, &file).unwrap();
    assert_eq!(fs::read(file).unwrap(), b"original")
}
#[test]
fn thirty_days_is_only_a_label() {
    let f = Fixture::new("age");
    let d = f.0.join("record");
    journal::transfer(&d, b"backup", || Ok(())).unwrap();
    assert!(!expired(100, 99));
    assert!(!expired(100, 100 + RETENTION - 1));
    assert!(expired(100, 100 + 30 * 86400));
    assert_eq!(fs::read(d.join("record.json")).unwrap(), b"backup")
}

#[test]
fn localized_entry_points_in_five_themes() {
    use winapril::{
        text::Lang,
        theme::ACCENTS,
        ui::{Cmd, Page, View, page_items, tray_items},
    };
    for accent in ACCENTS {
        for lang in [Lang::En, Lang::Vi] {
            let mut view = View::default();
            view.settings.language = lang;
            view.settings.accent = accent;
            let label = lang.pick("Quản lý ứng dụng", "Manage apps");
            let sidebar = lang.pick("Quản lý ứng dụng ↗", "Manage apps ↗");
            for (entries, mut expected) in [
                (tray_items(&view).0, vec![label]),
                (page_items(&view, Page::Components), vec![label, sidebar]),
            ] {
                let mut labels: Vec<_> = entries.iter()
                    .filter(|i| i.cmd == Some(Cmd::ManageApps))
                    .map(|i| i.text.as_str())
                    .collect();
                labels.sort_unstable();
                expected.sort_unstable();
                assert_eq!(labels, expected);
            }
        }
    }
}
