//! `update::Http` on WinHTTP: Windows' certificates and proxy, no redirects followed here.

use super::sys::wide;
use std::{io::Write, ptr::null};
use windows_sys::Win32::Networking::WinHttp::*;
use winapril::update::{Http, Request, Response};

pub struct WinHttp;

struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn failed(step: &str) -> String {
    format!("{step}: {}", std::io::Error::last_os_error())
}

impl Http for WinHttp {
    fn send(&self, request: &Request, out: &mut dyn Write) -> Result<Response, String> {
        let rest = request.url.strip_prefix("https://").ok_or("https only")?;
        let (server, path) = rest.find(['/', '?']).map_or((rest, "/"), |i| rest.split_at(i));
        let headers: String = request.headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        let headers = wide(headers);
        unsafe {
            let agent = wide("WinApril");
            let mut session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0);
            if session.is_null() {
                session = WinHttpOpen(agent.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, null(), null(), 0);
            }
            if session.is_null() {
                return Err(failed("WinHttpOpen"));
            }
            let session = Handle(session);
            WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
            let connect = WinHttpConnect(session.0, wide(server).as_ptr(), 443, 0);
            if connect.is_null() {
                return Err(failed("WinHttpConnect"));
            }
            let connect = Handle(connect);
            let handle = WinHttpOpenRequest(connect.0, wide(request.method).as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE);
            if handle.is_null() {
                return Err(failed("WinHttpOpenRequest"));
            }
            let handle = Handle(handle);
            // redirects are the caller's: it drops the token on the way to another host
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            if WinHttpSetOption(handle.0, WINHTTP_OPTION_REDIRECT_POLICY, (&raw const policy).cast(), 4) == 0 {
                return Err(failed("redirect policy"));
            }
            let body = request.body.as_bytes();
            let data = if body.is_empty() { null() } else { body.as_ptr().cast() };
            if WinHttpSendRequest(handle.0, headers.as_ptr(), u32::MAX, data, body.len() as u32, body.len() as u32, 0) == 0
                || WinHttpReceiveResponse(handle.0, std::ptr::null_mut()) == 0
            {
                return Err(failed("request"));
            }
            let (mut status, mut size) = (0u32, 4u32);
            if WinHttpQueryHeaders(handle.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut size, std::ptr::null_mut()) == 0 {
                return Err(failed("status"));
            }
            let mut location = [0u16; 4096];
            let mut size = (location.len() * 2) as u32;
            let location = (WinHttpQueryHeaders(handle.0, WINHTTP_QUERY_LOCATION, null(), location.as_mut_ptr().cast(), &mut size, std::ptr::null_mut()) != 0)
                .then(|| String::from_utf16_lossy(&location[..size as usize / 2]));
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let mut read = 0;
                if WinHttpReadData(handle.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read) == 0 {
                    return Err(failed("download"));
                }
                if read == 0 {
                    break;
                }
                out.write_all(&buffer[..read as usize]).map_err(|e| e.to_string())?;
            }
            Ok(Response { status: status as u16, location })
        }
    }
}
