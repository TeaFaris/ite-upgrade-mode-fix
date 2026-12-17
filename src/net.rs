//! downloads from GitHub: WinHTTP on Windows (the system's TLS and proxy), curl or wget on Linux

use crate::VERSION;

#[cfg(unix)]
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use std::process::Command;
    let ua = format!("itefix/{VERSION}");
    let tries: [(&str, Vec<&str>); 2] = [
        // 60 s without a byte is a timeout, like urllib's timeout=60 (a slow but moving download is fine)
        ("curl", vec!["-fsSL", "--connect-timeout", "60", "--speed-time", "60", "--speed-limit", "1", "-A", &ua, url]),
        ("wget", vec!["-q", "-T", "60", "-U", &ua, "-O", "-", url]),
    ];
    let mut last = String::from("neither curl nor wget found");
    for (prog, args) in tries {
        match Command::new(prog).args(&args).output() {
            Ok(o) if o.status.success() => return Ok(o.stdout),
            Ok(o) => {
                let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
                return Err(if e.is_empty() { format!("{prog} failed ({})", o.status) } else { e });
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

#[cfg(windows)]
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use crate::hooks::wide;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::*;

    struct H(*mut core::ffi::c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let err = |what: &str| format!("{what} failed (error {})", unsafe { GetLastError() });

    let rest = url.strip_prefix("https://").ok_or("only https links")?;
    let (host, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    unsafe {
        let ua = wide(&format!("itefix/{VERSION}"));
        let s = H(WinHttpOpen(ua.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, std::ptr::null(), std::ptr::null(), 0));
        if s.0.is_null() {
            return Err(err("WinHttpOpen"));
        }
        WinHttpSetTimeouts(s.0, 60_000, 60_000, 60_000, 60_000);
        let h = wide(host);
        let c = H(WinHttpConnect(s.0, h.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT as u16, 0));
        if c.0.is_null() {
            return Err(err("connect"));
        }
        let p = wide(&path);
        let get = wide("GET");
        let r = H(WinHttpOpenRequest(c.0, get.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if r.0.is_null() {
            return Err(err("request"));
        }
        if WinHttpSendRequest(r.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0 {
            return Err(err("send"));
        }
        if WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0 {
            return Err(err("receive"));
        }
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, std::ptr::null(),
                            (&mut status as *mut u32).cast(), &mut len, std::ptr::null_mut());
        if status != 200 {
            return Err(format!("HTTP Error {status}"));
        }
        let mut out = Vec::new();
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(r.0, &mut avail) == 0 {
                return Err(err("read"));
            }
            if avail == 0 {
                break;
            }
            let mut buf = vec![0u8; avail as usize];
            let mut got = 0u32;
            if WinHttpReadData(r.0, buf.as_mut_ptr().cast(), avail, &mut got) == 0 {
                return Err(err("read"));
            }
            out.extend_from_slice(&buf[..got as usize]);
        }
        Ok(out)
    }
}
