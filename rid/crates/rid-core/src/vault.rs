//! Per-user records. One durable intent per item before touching the original.
//! No recursive moves, batch deletion, delayed reboot actions or elevated restore.
use crate::{
    cmdline,
    inventory::{self, App},
    links, policy, procs,
    safety::{self, Roots, norm, within},
    scan::{self, Target},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use winreg::{RegKey, enums::*};
fn guard(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other("Unsafe, changed or shared item"))
    }
}
pub(crate) fn plain(p: &Path) -> bool {
    norm(p).is_some()
        && p.ancestors().all(|a| match fs::symlink_metadata(a) {
            Ok(m) => m.file_attributes() & 1024 == 0,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        })
}
fn under(p: &Path, dir: &Path) -> bool {
    norm(p)
        .zip(norm(dir))
        .is_some_and(|(p, d)| p != d && within(&p, &d))
}
fn run(key: &str, write: bool) -> io::Result<RegKey> {
    guard(policy::run_key(key))?;
    RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        &key[5..],
        KEY_READ | KEY_WOW64_64KEY | if write { KEY_SET_VALUE } else { 0 },
    )
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Item {
    pub target: Target,
    proof: String,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Record {
    pub app: String,
    pub created: u64,
    pub item: Item,
    pub id: String,
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn root() -> io::Result<PathBuf> {
    let r = Roots::from_system();
    let p = r.local.join("WinApril-RID").join("history");
    guard(under(&p, &r.profile) && plain(&p))?;
    Ok(p)
}
fn directory(id: &str) -> io::Result<PathBuf> {
    guard(!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))?;
    let p = root()?.join(id);
    guard(plain(&p) && plain(&p.join("record.json")) && plain(&p.join("payload")))?;
    Ok(p)
}
fn read(id: &str) -> io::Result<Record> {
    let p = directory(id)?.join("record.json");
    guard(p.metadata()?.len() < 1024 * 1024)?;
    let rec: Record = serde_json::from_slice(&fs::read(p)?)?;
    guard(rec.id == id)?;
    Ok(rec)
}
pub fn history() -> io::Result<Vec<Record>> {
    let p = root()?;
    if !p.try_exists()? {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(p)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if directory(&id)?.join("record.json").try_exists()? {
            out.push(read(&id)?)
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.created));
    Ok(out)
}
fn permitted(p: &Path, r: &Roots, dir: bool) -> bool {
    if !plain(p) || !under(p, &r.profile) || !under(p, &r.local) && dir {
        return false;
    }
    if dir {
        return under(p, &r.local.join("Programs")) && !policy::protected(&p.to_string_lossy());
    }
    let shortcut = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        && [r.desktops.first(), r.start_menus.first()]
            .into_iter()
            .flatten()
            .any(|d| {
                under(p, d)
                    && p.strip_prefix(d).is_ok_and(|tail| {
                        !policy::protected(&tail.to_string_lossy())
                            && !tail.to_string_lossy().to_lowercase().contains("startup")
                    })
            });
    shortcut
}
fn proof(t: &Target, base: &Path, r: &Roots, others: &[PathBuf]) -> io::Result<String> {
    match t {
        Target::File { path } | Target::Dir { path } => {
            let p = Path::new(path);
            let dir = matches!(t, Target::Dir { .. });
            guard(permitted(p, r, dir) && safety::check_path(p, r, others).is_ok())?;
            if dir {
                guard(norm(p) == norm(base) && fs::read_dir(p)?.next().is_none())?;
                return Ok(String::new());
            }
            guard(
                p.is_file()
                    && p.metadata()?.len() < 1_048_576
                    && links::target(p).is_some_and(|exe| under(&exe, base) && plain(&exe)),
            )?;
            Ok(format!("{:x}", Sha256::digest(fs::read(p)?)))
        }
        Target::RegValue { key, name } => {
            guard(!name.is_empty() && !policy::protected(name))?;
            let k = run(key, false)?;
            guard(k.get_raw_value(name)?.vtype == REG_SZ)?;
            let cmd: String = k.get_value(name)?;
            guard(!cmd.contains(char::is_control) && cmd.len() < 32768)?;
            guard(
                cmdline::exe_of(&cmd)
                    .is_some_and(|e| under(Path::new(e), base) && plain(Path::new(e))),
            )?;
            Ok(cmd)
        }
    }
}
pub fn review(app: &App) -> io::Result<Vec<Item>> {
    let _com = links::Com::init();
    let inv = inventory::list_full();
    guard(
        inv.warnings.is_empty()
            && !inv
                .apps
                .iter()
                .any(|a| a.id == app.id || a.name.eq_ignore_ascii_case(&app.name)),
    )?;
    let roots = Roots::from_system();
    let base = Path::new(&app.install_location);
    let others = scan::other_program_dirs(&[], &inv.apps);
    guard(
        plain(base)
            && !policy::protected(&app.install_location)
            && (under(base, &roots.local.join("Programs"))
                || roots.program_files.iter().any(|d| under(base, d)))
            && safety::check_path(base, &roots, &others).is_ok()
            && !others.iter().any(|o| under(base, o))
            && procs::running_in(base)?.is_empty(),
    )?;
    Ok(scan::scan(app, &roots)
        .into_iter()
        .filter_map(|target| {
            let proof = proof(&target, base, &roots, &others).ok()?;
            Some(Item { target, proof })
        })
        .collect())
}
pub fn save(app: &App, items: &[Item]) -> io::Result<usize> {
    guard(!items.is_empty())?;
    let fresh = review(app)?;
    guard(items.iter().all(|i| fresh.contains(i)))?;
    let _com = links::Com::init();
    let roots = Roots::from_system();
    let base = Path::new(&app.install_location);
    fs::create_dir_all(root()?)?;
    for item in items {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
            .to_string();
        let d = directory(&id)?;

        let rec = Record {
            app: app.name.clone(),
            created: now(),
            item: item.clone(),
            id,
        };
        crate::journal::transfer(&d, &serde_json::to_vec(&rec)?, || {
            guard(
                plain(base)
                    && procs::running_in(base)?.is_empty()
                    && proof(&item.target, base, &roots, &[])? == item.proof,
            )?;
            match &item.target {
                Target::File { path } | Target::Dir { path } => fs::rename(path, d.join("payload")),
                Target::RegValue { key, name } => run(key, true)?.delete_value(name),
            }
        })?;
    }
    Ok(items.len())
}
/// Caller confirms the exact record. Expiry never invokes this operation.
pub fn finish(rec: &Record, purge: bool) -> io::Result<()> {
    guard(read(&rec.id)? == *rec)?;
    let d = directory(&rec.id)?;
    let payload = d.join("payload");
    match &rec.item.target {
        Target::File { path } | Target::Dir { path } => {
            let dir = matches!(rec.item.target, Target::Dir { .. });
            if purge {
                if payload.try_exists()? {
                    if dir {
                        fs::remove_dir(&payload)?
                    } else {
                        fs::remove_file(&payload)?
                    }
                }
            } else {
                let p = Path::new(path);
                guard(
                    permitted(p, &Roots::from_system(), dir)
                        && !p.try_exists()?
                        && payload.is_dir() == dir,
                )?;
                if dir {
                    guard(fs::read_dir(&payload)?.next().is_none())?
                } else {
                    guard(
                        payload.metadata()?.len() < 1_048_576
                            && format!("{:x}", Sha256::digest(fs::read(&payload)?))
                                == rec.item.proof,
                    )?
                }
                crate::journal::restore_file(&payload, p)?;
            }
        }
        Target::RegValue { key, name } => {
            if !purge {
                let k = run(key, true)?;
                match k.get_raw_value(name) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        k.set_value(name, &rec.item.proof)?
                    }
                    _ => return Err(io::Error::other("Registry conflict")),
                }
            }
        }
    }
    fs::remove_file(d.join("record.json"))?;
    fs::remove_dir(d)
}
