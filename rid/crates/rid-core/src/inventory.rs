//! Installed programs, read from the Uninstall registry keys and the current user's AppX packages.

use serde::{Deserialize, Serialize};
use windows::ApplicationModel::{Package, PackageSignatureKind};
use windows::Management::Deployment::PackageManager;
use windows::core::HSTRING;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
use winreg::RegKey;

use crate::safety::{self, Roots};
use crate::{cmdline, msi};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_WOW: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    #[default]
    Apps,
    System,
    Hidden,
    Store,
    /// Installed by a package manager (Scoop, Chocolatey).
    Packages,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The Windows installed-programs list.
    #[default]
    Registry,
    Store,
    Steam,
    Scoop,
    Chocolatey,
    /// Also listed by the Windows installed-programs list; WinGet is only the one that updates it.
    Winget,
    Npm,
    Pip,
    Cargo,
    Dotnet,
    Vcpkg,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct App {
    /// Stable across runs: `HKLM:64:<key>`, `HKCU:32:<key>`, `APPX:<package full name>`,
    /// `STEAM:<app id>`, `SCOOP:<name>` or `CHOCO:<package id>`.
    pub id: String,
    pub source: Source,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub category: Category,
    /// Id of the program this entry is an update of.
    pub parent: Option<String>,
    /// `YYYY-MM-DD`.
    pub install_date: Option<String>,
    pub size_kb: Option<u64>,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub modify_path: String,
    pub icon: String,
    pub url: String,
    pub reg_path: String,
    pub is_msi: bool,
    pub is_32bit: bool,
    /// An install recording exists for this program. Set by the caller from `traced::list`.
    pub traced: bool,
    /// A newer version the package manager offers. Set by the caller from `updates::attach`.
    pub update: Option<String>,
    /// The entry points at an uninstaller and folder that are both gone: a stale list entry.
    pub broken: bool,
}

#[derive(Serialize, Default)]
pub struct Inventory {
    pub apps: Vec<App>,
    /// Sources that could not be read; the list is still usable without them.
    pub warnings: Vec<String>,
}

/// Runs `work`, reporting how long it took when RID_TIMING is set (for performance work).
fn timed<T>(what: &str, work: impl FnOnce() -> T) -> T {
    let started = std::time::Instant::now();
    let result = work();
    if std::env::var_os("RID_TIMING").is_some() {
        eprintln!("{what}: {} ms", started.elapsed().as_millis());
    }
    result
}

pub(crate) fn registry_apps() -> (Vec<App>, Vec<String>) {
    let (mut apps, mut warnings) = (Vec::new(), Vec::new());
    let (user_hive, user_prefix) = crate::elevation::current_user_hive();
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let roots: [(&RegKey, &str, &str, u32, &str, bool); 4] = [
        (&machine, "", "HKLM", KEY_WOW64_64KEY, UNINSTALL, false),
        (&machine, "", "HKLM", KEY_WOW64_32KEY, UNINSTALL, true),
        (&user_hive, &user_prefix, "HKCU", 0, UNINSTALL, false),
        (&user_hive, &user_prefix, "HKCU", 0, UNINSTALL_WOW, true),
    ];
    for (hive, prefix, hive_name, view, path, is_32bit) in roots {
        if crate::elevation::acting_for().is_some() && hive_name != "HKLM" { continue; }
        // A missing root (HKCU WOW6432Node usually is) just means no programs there.
        let root = match hive.open_subkey_with_flags(format!("{prefix}{path}"), KEY_READ | view) {
            Ok(root) => root,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => { warnings.push(format!("{hive_name}: {e}")); continue; }
        };
        for key_name in root.enum_keys().flatten() {
            match root.open_subkey_with_flags(&key_name, KEY_READ | view) {
                Ok(key) => apps.extend(registry_app(&key, hive_name, &key_name, is_32bit)),
                Err(e) => warnings.push(format!("{hive_name}\\{path}\\{key_name}: {e}")),
            }
        }
    }
    (apps, warnings)
}

type ComponentFiles = std::collections::HashMap<String, Vec<String>>;

/// The Windows Installer component table, read once and shared. Reading it is by far the
/// slowest part of taking inventory and only removal needs it, so the list does not wait for it.
static COMPONENTS: Mutex<Option<Arc<OnceLock<ComponentFiles>>>> = Mutex::new(None);

fn components() -> Arc<OnceLock<ComponentFiles>> {
    COMPONENTS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Arc::default).clone()
}

/// Starts reading the component table again in the background (at start, and after anything
/// was installed or removed).
pub fn warm_up() {
    let fresh: Arc<OnceLock<ComponentFiles>> = Arc::default();
    *COMPONENTS.lock().unwrap_or_else(|e| e.into_inner()) = Some(fresh.clone());
    std::thread::spawn(move || {
        fresh.get_or_init(|| timed("msi components", msi::component_files));
    });
}

/// [`list`] plus the install locations Windows Installer knows but the list entries lack.
/// Waits for the component table; this is what scanning and removal work from.
pub fn list_full() -> Inventory {
    let mut inv = list();
    complete(&mut inv.apps);
    inv
}

/// Fills in the install locations that [`list`] leaves out. Waits for the component table.
pub fn complete(apps: &mut [App]) {
    if apps.iter().any(|a| a.is_msi && a.install_location.is_empty()) {
        fill_msi_locations(apps, components().get_or_init(msi::component_files));
    }
}

/// The installed programs, as fast as they can be read.
pub fn list() -> Inventory {
    // The sources do not depend on each other, so they are read side by side.
    let ((mut apps, mut warnings), appx, extra) = std::thread::scope(|s| {
        let appx = s.spawn(|| timed("appx", appx_apps));
        let extra = s.spawn(|| timed("steam/scoop/chocolatey", crate::sources::list));
        let registry = timed("registry", registry_apps);
        (registry, appx.join(), extra.join())
    });
    match appx {
        Ok(Ok(found)) => apps.extend(found),
        Ok(Err(e)) => warnings.push(format!("AppX: {e}")),
        Err(_) => warnings.push("AppX: the reader stopped unexpectedly".into()),
    }
    merge_extra_apps(&mut apps, extra.unwrap_or_default());
    apps.sort_by_cached_key(|a| a.name.to_lowercase());
    Inventory { apps, warnings }
}

fn merge_extra_apps(apps: &mut Vec<App>, extra: Vec<App>) {
    for app in extra {
        // Keep the Windows entry for games it already lists, with Steam's icon and location as fallbacks.
        let Some(appid) = app.id.strip_prefix("STEAM:") else {
            apps.push(app);
            continue;
        };
        let key = format!("Steam App {appid}");
        let mut matched = false;
        for registered in apps.iter_mut().filter(|registered| {
            registered.source == Source::Steam && registered.id.rsplit(':').next() == Some(key.as_str())
        }) {
            matched = true;
            if registered.icon.is_empty() {
                registered.icon.clone_from(&app.icon);
            }
            if registered.install_location.is_empty() {
                registered.install_location.clone_from(&app.install_location);
            }
        }
        if !matched {
            apps.push(app);
        }
    }
}

fn steam_display_icon(shown: String) -> String {
    let game_icon = crate::icons::source_path(&shown).is_some_and(|(path, _)| {
        path.file_name().is_some_and(|name| !name.eq_ignore_ascii_case("steam.exe")) && path.is_file()
    });
    if game_icon { shown } else { String::new() }
}
/// Many MSI packages do not register an install location. Windows Installer still knows
/// every file it installed for the product, and the folder they share is the answer.
fn fill_msi_locations(apps: &mut [App], files: &ComponentFiles) {
    let roots = Roots::from_system();
    let shared: Vec<String> = [&roots.windows]
        .into_iter()
        .cloned()
        .chain(roots.program_files.iter().map(|pf| pf.join("Common Files")))
        .filter_map(|d| safety::norm(&d))
        .collect();
    for app in apps.iter_mut().filter(|a| a.is_msi && a.install_location.is_empty()) {
        let Some(code) = app.id.rsplit(':').next().and_then(msi::packed_product_code) else { continue };
        // Files placed in Windows or Common Files are shared runtime parts, not the program's home.
        let own: Vec<String> = files
            .get(&code)
            .into_iter()
            .flatten()
            .filter(|f| safety::norm(Path::new(f)).is_some_and(|p| !shared.iter().any(|s| safety::within(&p, s))))
            .cloned()
            .collect();
        if let Some(dir) = msi::common_dir(&own).filter(|d| d.is_dir() && safety::check_path(d, &roots, &[]).is_ok()) {
            app.install_location = dir.to_string_lossy().into_owned();
        }
    }
}

/// A text value as Windows itself shows it: up to the first NUL. Some installers write their whole
/// buffer, and what follows the NUL is not part of the text.
pub(crate) fn reg_text(key: &RegKey, name: &str) -> String {
    let raw: String = key.get_value(name).unwrap_or_default();
    raw.split('\0').next().unwrap_or_default().trim().to_string()
}

/// A name that is still a reference to a package's resource (`@{Vendor.App_1.0.0.0_x64__id?ms-resource://...}`)
/// says nothing to the user; the package's own name does. `None` when there is none in it.
fn plain_name(name: &str) -> Option<String> {
    if !name.to_ascii_lowercase().contains("ms-resource:") {
        return Some(name.to_string());
    }
    let package = name.strip_prefix("@{")?.split(['_', '?']).next()?.trim();
    (!package.is_empty() && !package.to_ascii_lowercase().contains("ms-resource:")).then(|| package.to_string())
}

fn registry_app(key: &RegKey, hive: &str, key_name: &str, is_32bit: bool) -> Option<App> {
    let text = |name: &str| reg_text(key, name);
    let flag = |name: &str| key.get_value::<u32, _>(name).unwrap_or(0) != 0;

    let shown = text("DisplayName");
    if shown.is_empty() {
        return None;
    }
    let name = plain_name(&shown).unwrap_or_else(|| key_name.to_string());
    let bits = if is_32bit { "32" } else { "64" };
    let parent_key = text("ParentKeyName");
    let is_msi = flag("WindowsInstaller");
    let (uninstall_string, modify_path) = if is_msi {
        // Installer ignores UninstallString for MSI products; the key name is the product code.
        (format!("MsiExec.exe /X{key_name}"), format!("MsiExec.exe /I{key_name}"))
    } else {
        (text("UninstallString"), text("ModifyPath"))
    };
    let url = [text("URLInfoAbout"), text("HelpLink")].into_iter().find(|u| !u.is_empty()).unwrap_or_default();

    Some(App {
        id: format!("{hive}:{bits}:{key_name}"),
        name,
        version: text("DisplayVersion"),
        publisher: text("Publisher"),
        category: classify(flag("SystemComponent"), &parent_key, &text("ReleaseType")),
        // "OperatingSystem" marks a Windows update, which has no parent entry in the list.
        parent: (!parent_key.is_empty() && parent_key != "OperatingSystem")
            .then(|| format!("{hive}:{bits}:{parent_key}")),
        install_date: parse_install_date(&text("InstallDate")).or_else(|| {
            let t = key.query_info().ok()?.get_last_write_time_system();
            Some(format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay))
        }),
        size_kb: key.get_value::<u32, _>("EstimatedSize").ok().filter(|&kb| kb > 0).map(u64::from),
        install_location: text("InstallLocation").trim_matches('"').to_string(),
        uninstall_string,
        quiet_uninstall_string: text("QuietUninstallString"),
        modify_path: if flag("NoModify") { String::new() } else { modify_path },
        icon: {
            let shown = text("DisplayIcon");
            // Without one, an MSI product's icon is the one Installer keeps; any other program's is its uninstaller's.
            let fallback = || match is_msi {
                true => msi::product_icon(key_name),
                false => cmdline::exe_of(&text("UninstallString")).map(|exe| exe.to_string()),
            };
            if key_name.starts_with("Steam App ") {
                steam_display_icon(shown)
            } else {
                let shown = shown.trim_matches('"');
                if shown.is_empty() { fallback().unwrap_or_default() } else { shown.to_string() }
            }
        },
        url,
        reg_path: format!(
            "{}\\{}\\{key_name}",
            if hive == "HKLM" { "HKEY_LOCAL_MACHINE" } else { "HKEY_CURRENT_USER" },
            if is_32bit { UNINSTALL_WOW } else { UNINSTALL }
        ),
        is_msi,
        is_32bit,
        source: if key_name.starts_with("Steam App ") { Source::Steam } else { Source::Registry },
        traced: false,
        update: None,
        broken: !is_msi && is_stale(&text("UninstallString"), text("InstallLocation").trim_matches('"')),
    })
}

/// Stale when the uninstaller the entry names is missing and so is its folder (if it names one).
/// An entry that names neither is not stale, just incomplete.
fn is_stale(uninstall_string: &str, install_location: &str) -> bool {
    let Some(uninstaller) = cmdline::exe_of(uninstall_string).map(Path::new) else { return false };
    // Bare names like "MsiExec.exe" are found through the search path, not at a fixed place.
    uninstaller.is_absolute() && !uninstaller.exists() && (install_location.is_empty() || !Path::new(install_location).exists())
}

// shortcut: the semantics of Windows' own Add/Remove Programs, refine when real entries show a need.
fn classify(system_component: bool, parent_key: &str, release_type: &str) -> Category {
    let release = release_type.to_ascii_lowercase();
    if system_component {
        Category::Hidden
    } else if !parent_key.is_empty() || release.contains("update") || release.contains("hotfix") {
        Category::System
    } else {
        Category::Apps
    }
}

/// Accepts the documented `YYYYMMDD` form only; installers also write garbage here.
fn parse_install_date(raw: &str) -> Option<String> {
    if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d): (u32, u32, u32) = (raw[..4].parse().ok()?, raw[4..6].parse().ok()?, raw[6..].parse().ok()?);
    ((1980..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d))
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

fn appx_apps() -> windows::core::Result<Vec<App>> {
    let mut apps = Vec::new();
    for pkg in PackageManager::new()?.FindPackagesByUserSecurityId(&HSTRING::new())? {
        // One broken package must not hide the rest.
        if let Ok(Some(app)) = appx_app(&pkg) {
            apps.push(app);
        }
    }
    Ok(apps)
}

fn appx_app(pkg: &Package) -> windows::core::Result<Option<App>> {
    // Frameworks and resource packs are dependencies; system-signed packages cannot be removed.
    if pkg.IsFramework()? || pkg.IsResourcePackage()? || pkg.SignatureKind()? == PackageSignatureKind::System {
        return Ok(None);
    }
    let id = pkg.Id()?;
    let full_name = id.FullName()?.to_string();
    let v = id.Version()?;
    let text = |r: windows::core::Result<HSTRING>| r.map(|s| s.to_string()).unwrap_or_default();
    let display = text(pkg.DisplayName());
    Ok(Some(App {
        id: format!("APPX:{full_name}"),
        name: match plain_name(&display).filter(|name| !name.is_empty()) {
            Some(name) => name,
            None => id.Name()?.to_string(),
        },
        version: format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision),
        publisher: text(pkg.PublisherDisplayName()),
        category: Category::Store,
        parent: None,
        install_date: pkg.InstalledDate().ok().map(|t| date_from_filetime_ticks(t.UniversalTime)),
        size_kb: None,
        install_location: text(pkg.InstalledPath()),
        uninstall_string: String::new(),
        quiet_uninstall_string: String::new(),
        modify_path: String::new(),
        icon: text(pkg.Logo().and_then(|u| u.RawUri())),
        url: String::new(),
        reg_path: String::new(),
        is_msi: false,
        is_32bit: false,
        source: Source::Store,
        traced: false,
        update: None,
        broken: false,
    }))
}

/// Seconds since 1970-01-01 (UTC) to `YYYY-MM-DD`.
pub(crate) fn date_from_unix(secs: u64) -> String {
    date_from_filetime_ticks(secs as i64 * 10_000_000 + 116_444_736_000_000_000)
}

/// 100 ns ticks since 1601-01-01 (UTC) to `YYYY-MM-DD`.
fn date_from_filetime_ticks(ticks: i64) -> String {
    // Days from 1601-01-01 to 1970-01-01, then the standard civil-from-days conversion.
    let z = ticks.div_euclid(864_000_000_000) - 134_774 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn text_after_a_nul_is_not_part_of_a_name() {
        let path = format!(r"Software\RidTest\nul-{}", std::process::id());
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(&path).unwrap();
        let bytes = |text: &str| text.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        let set = |name: &str, text: &str| {
            key.set_raw_value(name, &winreg::RegValue { bytes: bytes(text).into(), vtype: winreg::enums::REG_SZ }).unwrap();
        };
        set("DisplayName", "游戏加加\0GamePlusPlus_UninstallMutex\0GamePP.exe\0");
        set("UninstallString", "\"C:\\G\\un.exe\" /S\0/rest\0");
        set("Publisher", " Plain \0");
        let app = registry_app(&key, "HKCU", "GamePP", false);
        let empty = reg_text(&key, "Missing");
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&path);
        let app = app.unwrap();
        assert_eq!(app.name, "游戏加加");
        assert_eq!(app.uninstall_string, "\"C:\\G\\un.exe\" /S");
        assert_eq!(app.publisher, "Plain");
        assert_eq!(empty, "");
    }

    #[test]
    fn an_unresolved_resource_is_not_a_name() {
        let photos = "@{Microsoft.OneDrivePhotos_26.218.1108.6_neutral__8wekyb3d8bbwe?ms-resource://Microsoft.OneDrivePhotos/Resources/PhotosDisplayName}";
        assert_eq!(plain_name(photos).as_deref(), Some("Microsoft.OneDrivePhotos"));
        assert_eq!(plain_name("ms-resource:AppDisplayName"), None);
        assert_eq!(plain_name("@{ms-resource:AppDisplayName}"), None);
        assert_eq!(plain_name("7-Zip 26.02 (x64)").as_deref(), Some("7-Zip 26.02 (x64)"));
        assert_eq!(plain_name("").as_deref(), Some(""));
    }

    #[test]
    fn steam_manifest_fills_missing_icon_and_location_on_registry_entries() {
        let sandbox = crate::testutil::Sandbox::new("steam-registry-icons");
        let launcher = sandbox.file("Steam.EXE");
        let game_icon = sandbox.file("game.ico");
        let launcher_source = format!("\"{}\",0", launcher.display());
        let game_source = format!("\"{}\",0", game_icon.display());
        assert!(steam_display_icon(launcher_source).is_empty());
        assert!(steam_display_icon(sandbox.0.join("missing.ico").to_string_lossy().into_owned()).is_empty());
        assert_eq!(steam_display_icon(game_source.clone()), game_source);

        let mut apps = vec![
            App { id: "HKLM:64:Steam App 42".into(), source: Source::Steam, ..App::default() },
            App { id: "HKLM:64:Steam App 43".into(), source: Source::Steam, icon: game_source.clone(), ..App::default() },
        ];
        merge_extra_apps(&mut apps, vec![
            App { id: "STEAM:42".into(), icon: "Shortcut.ico".into(), install_location: "Game folder".into(), ..App::default() },
            App { id: "STEAM:43".into(), icon: "Other.ico".into(), ..App::default() },
            App { id: "STEAM:44".into(), ..App::default() },
        ]);
        assert_eq!(apps.len(), 3);
        assert_eq!(apps[0].id, "HKLM:64:Steam App 42");
        assert_eq!(apps[0].icon, "Shortcut.ico");
        assert_eq!(apps[0].install_location, "Game folder");
        assert_eq!(apps[1].icon, game_source);
        assert_eq!(apps[2].id, "STEAM:44");
    }

    #[test]
    fn install_date_rejects_garbage() {
        assert_eq!(parse_install_date("20240131").as_deref(), Some("2024-01-31"));
        for bad in ["", "2024-01-31", "20241301", "20240100", "00000000", "1/31/2024"] {
            assert_eq!(parse_install_date(bad), None, "{bad}");
        }
    }

    #[test]
    fn filetime_ticks_to_date() {
        assert_eq!(date_from_filetime_ticks(0), "1601-01-01");
        assert_eq!(date_from_filetime_ticks(116_444_736_000_000_000), "1970-01-01");
        // 2024-02-29T12:00:00Z
        assert_eq!(date_from_filetime_ticks(133_536_816_000_000_000), "2024-02-29");
    }

    #[test]
    fn stale_entries() {
        let cmd = r"C:\Windows\System32\cmd.exe";
        assert!(is_stale(r#""C:\RidNoSuchFolder\unins000.exe" /S"#, ""));
        assert!(is_stale(r"C:\RidNoSuchFolder\unins000.exe", r"C:\RidNoSuchFolder"));
        assert!(!is_stale(r"C:\RidNoSuchFolder\unins000.exe", r"C:\Windows"), "the folder is still there");
        assert!(!is_stale(cmd, ""), "the uninstaller exists");
        assert!(!is_stale("MsiExec.exe /X{GUID}", ""), "found through the search path");
        assert!(!is_stale("", ""), "names nothing");
    }

    #[test]
    fn classification() {
        assert_eq!(classify(false, "", ""), Category::Apps);
        assert_eq!(classify(true, "", ""), Category::Hidden);
        assert_eq!(classify(true, "Parent", "Update"), Category::Hidden);
        assert_eq!(classify(false, "Parent", ""), Category::System);
        assert_eq!(classify(false, "", "Security Update"), Category::System);
    }
}
