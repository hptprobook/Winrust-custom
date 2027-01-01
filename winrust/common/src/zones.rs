//! Percent coordinates, independent of monitor DPI and desktop origin.
pub type Box4 = [i32; 4];

pub fn parse(text: &str) -> Option<Vec<Box4>> {
    let mut out = Vec::<Box4>::new();
    for part in text.split(';') {
        let [x,y,w,h]: Box4 = part.split(',').map(|s| s.trim().parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()?;
        if out.len() >= 16 || !(0..100).contains(&x) || !(0..100).contains(&y)
            || !(5..=100-x).contains(&w) || !(5..=100-y).contains(&h)
            || out.iter().any(|&[l,t,r,b]| l < x+w && x < r && t < y+h && y < b) { return None; }
        out.push([x,y,x+w,y+h]);
    }
    Some(out)
}

pub fn scale([l,t,r,b]: Box4, [x,y,u,v]: Box4) -> Box4 {
    [l+(r-l)*x/100,t+(b-t)*y/100,l+(r-l)*u/100,t+(b-t)*v/100]
}

#[cfg(windows)]
// The handle is only passed to Windows queries, never read through.
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn ordinary(w: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle, Security::*, System::Threading::*, UI::WindowsAndMessaging::*};
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() { return false; }
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() { return false; }
        let mut token = std::ptr::null_mut();
        let ok = OpenProcessToken(p, TOKEN_QUERY, &mut token);
        CloseHandle(p);
        if ok == 0 { return false; }
        let mut info = TOKEN_ELEVATION::default();
        let mut bytes = 0;
        let ok = GetTokenInformation(token, TokenElevation, (&mut info as *mut TOKEN_ELEVATION).cast(), size_of_val(&info) as _, &mut bytes);
        CloseHandle(token);
        ok != 0 && info.TokenIsElevated == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractional_monitor() {
        let a = parse("0,0,33,100;33,0,67,100").unwrap();
        assert_eq!(scale([-1920,50,0,1080],a[1]),[-1287,50,0,1080]);
        for bad in ["", "0,0,101,20","0,0,60,60;50,50,50,50","99,0,2147483647,20"] { assert!(parse(bad).is_none()); }
    }
}
