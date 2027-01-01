//! Runs a program's own uninstaller and waits for everything it starts.

use std::io;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::Management::Deployment::PackageManager;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
    QueryInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW, TerminateProcess,
    WaitForSingleObject,
};
use windows::core::{HSTRING, PWSTR};

use crate::inventory::App;

#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub exit_code: u32,
    pub cancelled: bool,
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful create call and is closed exactly once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn active_processes(job: HANDLE) -> Option<u32> {
    let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
    // SAFETY: `info` is the structure this information class fills, with its exact size.
    unsafe {
        QueryInformationJobObject(
            Some(job),
            JobObjectBasicAccountingInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            None,
        )
        .ok()?;
    }
    Some(info.ActiveProcesses)
}

/// Starts `command` exactly as written in the registry (Windows resolves unquoted paths the
/// same way "Apps & features" does) and returns once it and every process it started have
/// exited. Uninstallers routinely copy themselves elsewhere and exit, so waiting for the
/// first process alone would return too early. Setting `cancel` terminates the whole tree.
pub fn run(command: &str, cancel: &AtomicBool) -> io::Result<Outcome> {
    let mut cmd: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut info = PROCESS_INFORMATION::default();
    // SAFETY: `cmd` is a writable NUL-terminated buffer as CreateProcessW requires; the returned
    // handles are owned by `Handle` values below. The job is assigned before the process runs.
    unsafe {
        CreateProcessW(None, Some(PWSTR(cmd.as_mut_ptr())), None, None, false, CREATE_SUSPENDED, None, None, &startup, &mut info)
            .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
        let (process, thread) = (Handle(info.hProcess), Handle(info.hThread));
        let job = CreateJobObjectW(None, None).ok().map(Handle);
        let in_job = job.as_ref().is_some_and(|j| AssignProcessToJobObject(j.0, process.0).is_ok());
        ResumeThread(thread.0);

        let mut cancelled = false;
        loop {
            let done = match (&job, in_job) {
                (Some(job), true) => active_processes(job.0).is_none_or(|n| n == 0),
                // Not in a job (refused by the system): the first process is all that can be watched.
                _ => WaitForSingleObject(process.0, 0) != WAIT_TIMEOUT,
            };
            if done {
                break;
            }
            if cancel.load(Ordering::Relaxed) && !cancelled {
                cancelled = true;
                match (&job, in_job) {
                    (Some(job), true) => drop(TerminateJobObject(job.0, 1)),
                    _ => drop(TerminateProcess(process.0, 1)),
                }
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let mut exit_code = 0;
        GetExitCodeProcess(process.0, &mut exit_code).map_err(io::Error::other)?;
        Ok(Outcome { exit_code, cancelled })
    }
}

fn remove_package(full_name: &str) -> io::Result<Outcome> {
    let result = PackageManager::new()
        .and_then(|pm| pm.RemovePackageAsync(&HSTRING::from(full_name)))
        .and_then(|op| op.join())
        .map_err(io::Error::other)?;
    let code = result.ExtendedErrorCode().map_err(io::Error::other)?;
    if code.is_ok() {
        Ok(Outcome { exit_code: 0, cancelled: false })
    } else {
        Err(io::Error::other(result.ErrorText().map(|t| t.to_string()).unwrap_or_else(|_| code.message())))
    }
}

pub(crate) fn uninstall(app:&App,cancel:&AtomicBool)->io::Result<Outcome>{
 match app.id.strip_prefix("APPX:"){Some(name)=>remove_package(name),None=>run(&app.uninstall_string,cancel)}
}
