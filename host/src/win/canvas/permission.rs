//! The right to measure frame rates. Windows asks an administrator once; WinApril then runs itself
//! that one time to give this account the right on its own trace session and on the two DirectX event
//! sources, which counts at once. It also puts the account in "Performance Log Users", which counts
//! from the next sign in, in case the first is not enough.

use super::{super::sys::wide, fps};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        NetworkManagement::NetManagement::*,
        Security::{Authorization::*, *},
        System::{Diagnostics::Etw::*, Registry::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::SW_HIDE},
    },
    core::GUID,
};

/// The argument of the run that has the administrator's rights; the account's SID follows.
pub const SWITCH: &str = "--allow-fps";
/// Windows' own list of who may use an event source, one value for each.
const SECURITY_KEY: &str = r"SYSTEM\CurrentControlSet\Control\WMI\Security";
/// What a source without a value of its own takes.
const DEFAULT_SECURITY: GUID = GUID::from_u128(0x0811c1af_7a07_4a06_82ed_869455cdf713);
/// "Performance Log Users", in every language.
const LOG_USERS: &str = "S-1-5-32-559";

static ASKING: AtomicBool = AtomicBool::new(false);

/// Runs WinApril again as administrator, and measures again when that ends well.
pub fn ask() {
    if ASKING.swap(true, Ordering::SeqCst) {
        return;
    }
    let process = own_sid().and_then(|sid| run_as_administrator(&format!("{SWITCH} {sid}")));
    let Some(process) = process else {
        ASKING.store(false, Ordering::SeqCst);
        return;
    };
    let process = process as usize;
    std::thread::spawn(move || {
        let process = process as HANDLE;
        let mut code = 1;
        unsafe {
            WaitForSingleObject(process, INFINITE);
            GetExitCodeProcess(process, &mut code);
            CloseHandle(process);
        }
        if code == 0 {
            fps::allowed();
        }
        ASKING.store(false, Ordering::SeqCst);
    });
}

fn own_sid() -> Option<String> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut data = [0u64; 32];
        let mut length = 0;
        let read = GetTokenInformation(token, TokenUser, data.as_mut_ptr().cast(), size_of_val(&data) as u32, &mut length);
        CloseHandle(token);
        if read == 0 {
            return None;
        }
        let mut text = null_mut();
        if ConvertSidToStringSidW((*data.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text) == 0 {
            return None;
        }
        let mut end = 0;
        while *text.add(end) != 0 {
            end += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, end));
        LocalFree(text.cast());
        Some(sid)
    }
}

/// `None` when the administrator says no.
fn run_as_administrator(arguments: &str) -> Option<HANDLE> {
    let program = wide(std::env::current_exe().ok()?);
    let (verb, arguments) = (wide("runas"), wide(arguments));
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOCLOSEPROCESS;
    info.lpVerb = verb.as_ptr();
    info.lpFile = program.as_ptr();
    info.lpParameters = arguments.as_ptr();
    info.nShow = SW_HIDE;
    let started = unsafe { ShellExecuteExW(&mut info) };
    (started != 0 && !info.hProcess.is_null()).then_some(info.hProcess)
}

/// A SID held by Windows' allocator.
struct Sid(PSID);

impl Sid {
    fn new(text: &str) -> Option<Sid> {
        let mut sid = null_mut();
        let read = unsafe { ConvertStringSidToSidW(wide(text).as_ptr(), &mut sid) };
        (read != 0).then_some(Sid(sid))
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

/// The run with the administrator's rights. 0 when the account got the right in either way.
pub fn grant(args: &[String]) -> i32 {
    // only a person's account: never a group such as "Everyone"
    let person = |s: &&String| s.starts_with("S-1-5-21-") || s.starts_with("S-1-12-1-");
    let Some(sid) = args.first().filter(person).and_then(|text| Sid::new(text)) else { return 1 };
    let now = allow_now(&sid);
    let later = join_log_users(&sid);
    i32::from(!(now || later))
}

/// The right on the session and on the event sources themselves.
fn allow_now(sid: &Sid) -> bool {
    let session = WMIGUID_QUERY
        | WMIGUID_NOTIFICATION
        | TRACELOG_CREATE_REALTIME
        | TRACELOG_CREATE_ONDISK
        | TRACELOG_GUID_ENABLE
        | TRACELOG_LOG_EVENT
        | TRACELOG_ACCESS_REALTIME
        | TRACELOG_REGISTER_GUIDS;
    let source = WMIGUID_QUERY | TRACELOG_GUID_ENABLE;
    add(&fps::SESSION_GUID, sid, session) && add(&fps::DXGI, sid, source) && add(&fps::D3D9, sid, source)
}

/// Adds one account to who may use `guid`, and keeps everyone who could before.
fn add(guid: &GUID, sid: &Sid, rights: u32) -> bool {
    let set = |operation, sid: PSID, rights, allow| unsafe { EventAccessControl(guid, operation, sid, rights, allow) == ERROR_SUCCESS };
    let Some(own) = has_value(guid) else { return false };
    if own {
        return set(EventSecurityAddDACL as u32, sid.0, rights, true);
    }
    // Without a value of its own Windows is not documented to start from the default when one is
    // added, so the default is copied first. Nothing is written when it cannot be read.
    let Some(default) = Descriptor::default_one() else { return false };
    let Some(mut entries) = default.entries() else { return false };
    entries.push((sid.0, rights, true));
    let mut operation = EventSecuritySetDACL as u32;
    for (who, what, allow) in entries {
        if !set(operation, who, what, allow) {
            unsafe { EventAccessRemove(guid) };
            return false;
        }
        operation = EventSecurityAddDACL as u32;
    }
    true
}

/// Whether `guid` has a value of its own. `None` when that cannot be told.
fn has_value(guid: &GUID) -> Option<bool> {
    let name = format!(
        "{:08x}-{:04x}-{:04x}-{}-{}",
        guid.data1,
        guid.data2,
        guid.data3,
        guid.data4[..2].iter().map(|b| format!("{b:02x}")).collect::<String>(),
        guid.data4[2..].iter().map(|b| format!("{b:02x}")).collect::<String>(),
    );
    let mut size = 0;
    let code = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, wide(SECURITY_KEY).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_BINARY, null_mut(), null_mut::<c_void>(), &mut size)
    };
    match code {
        ERROR_SUCCESS => Some(true),
        ERROR_FILE_NOT_FOUND => Some(false),
        _ => None,
    }
}

/// A security descriptor, aligned as Windows wants it.
struct Descriptor(Vec<u64>);

impl Descriptor {
    fn default_one() -> Option<Descriptor> {
        if !has_value(&DEFAULT_SECURITY)? {
            return None;
        }
        let mut size = 0;
        unsafe { EventAccessQuery(&DEFAULT_SECURITY, null_mut(), &mut size) };
        if size == 0 {
            return None;
        }
        let mut held = vec![0u64; (size as usize).div_ceil(8)];
        let code = unsafe { EventAccessQuery(&DEFAULT_SECURITY, held.as_mut_ptr().cast(), &mut size) };
        (code == ERROR_SUCCESS).then_some(Descriptor(held))
    }

    /// Who may do what: account, rights, and whether they are given or refused. `None` for an entry
    /// of another kind, which could not be copied.
    fn entries(&self) -> Option<Vec<(PSID, u32, bool)>> {
        let (mut present, mut defaulted, mut list) = (0, 0, null_mut::<ACL>());
        let read = unsafe { GetSecurityDescriptorDacl(self.0.as_ptr() as PSECURITY_DESCRIPTOR, &mut present, &mut list, &mut defaulted) };
        if read == 0 || present == 0 || list.is_null() {
            return None;
        }
        let mut entries = Vec::new();
        for i in 0..u32::from(unsafe { (*list).AceCount }) {
            let mut entry: *mut c_void = null_mut();
            if unsafe { GetAce(list, i, &mut entry) } == 0 {
                return None;
            }
            // allowed (0) and refused (1) entries have the same shape
            let entry = entry.cast::<ACCESS_ALLOWED_ACE>();
            let kind = unsafe { (*entry).Header.AceType };
            if kind > 1 {
                return None;
            }
            let who = unsafe { (&raw mut (*entry).SidStart).cast::<c_void>() };
            entries.push((who, unsafe { (*entry).Mask }, kind == 0));
        }
        (!entries.is_empty()).then_some(entries)
    }
}

/// Puts the account in "Performance Log Users"; also true when it is there.
fn join_log_users(sid: &Sid) -> bool {
    let Some(group) = Sid::new(LOG_USERS) else { return false };
    let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
    let (mut name_length, mut domain_length, mut kind) = (name.len() as u32, domain.len() as u32, 0);
    let found = unsafe { LookupAccountSidW(null(), group.0, name.as_mut_ptr(), &mut name_length, domain.as_mut_ptr(), &mut domain_length, &mut kind) };
    if found == 0 {
        return false;
    }
    let member = LOCALGROUP_MEMBERS_INFO_0 { lgrmi0_sid: sid.0 };
    let code = unsafe { NetLocalGroupAddMembers(null(), name.as_ptr(), 0, (&raw const member).cast(), 1) };
    code == ERROR_SUCCESS || code == ERROR_MEMBER_IN_ALIAS
}
