//! what the program asks the system: time, pauses, the laptop model, the home folder, the devices, the
//! keyboard (typed answers), the internet. the tests and the window replace these per thread.

use crate::hid::{Dev, Transport};
use crate::out::{write, Stream};
use std::cell::RefCell;
use std::sync::Arc;

pub type Fetch = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;
pub type Input = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
pub type Opener = Arc<dyn Fn() -> Box<dyn Transport> + Send + Sync>;

#[derive(Clone, Default)]
pub struct Hooks {
    /// skip the hardware pauses (simulated chip)
    pub no_sleep: bool,
    /// a frozen clock, seconds
    pub clock: Option<f64>,
    /// a frozen "%Y%m%d-%H%M%S"
    pub stamp: Option<String>,
    pub model_name: Option<String>,
    pub home: Option<String>,
    pub devices: Option<Vec<Dev>>,
    /// opens "the" keyboard controller instead of looking for it
    pub opener: Option<Opener>,
    pub euid: Option<u32>,
    pub input: Option<Input>,
    pub fetch: Option<Fetch>,
    /// folders searched for official ASUS firmware (`*_REG.payload.bin`). None: the Windows driver store
    pub local_dirs: Option<Vec<String>>,
    /// pretend to run on Windows or not (the hints that only make sense there)
    pub windows: Option<bool>,
}

thread_local! {
    static H: RefCell<Hooks> = RefCell::new(Hooks::default());
}

/// install hooks for this thread, gives back the old ones
pub fn set(h: Hooks) -> Hooks {
    H.with(|x| std::mem::replace(&mut *x.borrow_mut(), h))
}

/// the hooks of this thread, to hand to a worker thread
pub fn get() -> Hooks {
    H.with(|x| x.borrow().clone())
}

fn with<T>(f: impl FnOnce(&Hooks) -> T) -> T {
    H.with(|x| f(&x.borrow()))
}

pub fn sleep(secs: f64) {
    if !with(|h| h.no_sleep) {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
    }
}

pub fn now() -> f64 {
    with(|h| h.clock).unwrap_or_else(|| {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
    })
}

/// local time as "%Y%m%d-%H%M%S"
pub fn stamp() -> String {
    if let Some(s) = with(|h| h.stamp.clone()) {
        return s;
    }
    let (y, mo, d, h, mi, s) = local_time();
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

#[cfg(unix)]
fn local_time() -> (i32, i32, i32, i32, i32, i32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

#[cfg(windows)]
fn local_time() -> (i32, i32, i32, i32, i32, i32) {
    unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        (st.wYear as i32, st.wMonth as i32, st.wDay as i32, st.wHour as i32, st.wMinute as i32, st.wSecond as i32)
    }
}

pub fn model_name() -> String {
    if let Some(m) = with(|h| h.model_name.clone()) {
        return m;
    }
    platform_model().map(|s| s.trim().to_string()).unwrap_or_else(|| "unknown".into())
}

#[cfg(unix)]
fn platform_model() -> Option<String> {
    std::fs::read_to_string("/sys/class/dmi/id/product_name").ok()
}

#[cfg(windows)]
fn platform_model() -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key = wide(r"HARDWARE\DESCRIPTION\System\BIOS");
    let val = wide("SystemProductName");
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(),
                     buf.as_mut_ptr().cast(), &mut size)
    };
    if r != 0 {
        return None;
    }
    Some(from_wide(&buf))
}

#[cfg(windows)]
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
pub fn from_wide(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

pub fn euid() -> u32 {
    if let Some(e) = with(|h| h.euid) {
        return e;
    }
    #[cfg(unix)]
    unsafe {
        libc::geteuid()
    }
    #[cfg(not(unix))]
    0
}

/// input(prompt): the prompt goes out like print without a newline. None: no keyboard (EOF)
pub fn input(prompt: &str) -> Option<String> {
    write(Stream::Out, prompt);
    if let Some(f) = with(|h| h.input.clone()) {
        return f(prompt);
    }
    let mut line = String::new();
    match std::io::stdin().read_line(&mut line) {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim_end_matches(['\n', '\r']).to_string()),
    }
}

pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    if let Some(f) = with(|h| h.fetch.clone()) {
        return f(url);
    }
    crate::net::fetch(url)
}

pub fn devices() -> Option<Vec<Dev>> {
    with(|h| h.devices.clone())
}

pub fn opener() -> Option<Opener> {
    with(|h| h.opener.clone())
}

pub fn home() -> Option<String> {
    with(|h| h.home.clone())
}

pub fn windows() -> bool {
    with(|h| h.windows).unwrap_or(cfg!(windows))
}

/// where Windows keeps the files of installed drivers, among them the ASUS Component Firmware Update
/// package with the official keyboard firmware of the ProArt P16
pub fn local_dirs() -> Vec<String> {
    if let Some(d) = with(|h| h.local_dirs.clone()) {
        return d;
    }
    if cfg!(windows) {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
        return vec![format!("{root}\\System32\\DriverStore\\FileRepository")];
    }
    Vec::new()
}
