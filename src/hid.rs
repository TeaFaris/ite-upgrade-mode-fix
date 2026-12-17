//! the keyboard controller over HID: Linux hidraw, Windows hid.dll

use crate::hooks;
use crate::image::{ASUS_VID, ITE_PID, ITE_VID, NKEY_PIDS};
use std::io;

#[derive(Clone, Debug, PartialEq)]
pub struct Dev {
    pub vid: u16,
    pub pid: u16,
    pub path: String,
    pub name: String,
}

/// feature reports to and from the device (report id 0 in front, not part of what is passed here)
pub trait Transport: Send {
    fn set_feature(&mut self, payload: &[u8]) -> io::Result<()>;
    fn get_feature(&mut self) -> io::Result<Vec<u8>>;
    fn close(&mut self) {}
}

pub enum OpenError {
    Permission,
    Other(String),
}

/// the ITE Upgrade Mode device and the ASUS N-KEY keyboards
pub fn find_devices() -> Vec<Dev> {
    if let Some(d) = hooks::devices() {
        return d;
    }
    enumerate()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| (d.vid, d.pid) == (ITE_VID, ITE_PID) || (d.vid == ASUS_VID && NKEY_PIDS.iter().any(|p| p.0 == d.pid)))
        .collect()
}

/// stuck: 89DB with the interface the ISP protocol uses, unreachable: 89DB without it,
/// normal: the ASUS N-KEY device, none: neither
pub fn controller_state(devs: &[Dev]) -> &'static str {
    let ite: Vec<&Dev> = devs.iter().filter(|d| (d.vid, d.pid) == (ITE_VID, ITE_PID)).collect();
    if ite.iter().any(|d| !d.name.contains("no feature")) {
        return "stuck";
    }
    if !ite.is_empty() {
        return "unreachable";
    }
    if devs.iter().any(|d| d.vid == ASUS_VID) {
        "normal"
    } else {
        "none"
    }
}

pub fn isp_path() -> Option<String> {
    find_devices()
        .into_iter()
        .find(|d| (d.vid, d.pid) == (ITE_VID, ITE_PID) && !d.name.contains("no feature"))
        .map(|d| d.path)
}

// ----------------------------------------------------------------------------- Linux

#[cfg(unix)]
pub use linux::{enumerate, open};

#[cfg(unix)]
mod linux {
    use super::{Dev, OpenError, Transport};
    use std::io;
    use std::os::fd::AsRawFd;

    pub struct LinuxHid {
        f: std::fs::File,
        flen: usize,
    }

    fn ioc(nr: u64, size: usize) -> libc::c_ulong {
        ((3u64 << 30) | ((size as u64) << 16) | ((b'H' as u64) << 8) | nr) as libc::c_ulong
    }

    fn ioctl(f: &std::fs::File, req: libc::c_ulong, buf: &mut [u8]) -> io::Result<()> {
        let r = unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) };
        if r < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    pub fn open(path: &str) -> Result<Box<dyn Transport>, OpenError> {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| {
            if e.kind() == io::ErrorKind::PermissionDenied {
                OpenError::Permission
            } else {
                OpenError::Other(e.to_string())
            }
        })?;
        for n in [65usize, 64, 66, 33, 129, 256] {
            let mut buf = vec![0u8; n];
            if ioctl(&f, ioc(7, n), &mut buf).is_ok() {
                return Ok(Box::new(LinuxHid { f, flen: n }));
            }
        }
        Err(OpenError::Other("cannot get a feature report from the device".into()))
    }

    impl Transport for LinuxHid {
        fn set_feature(&mut self, payload: &[u8]) -> io::Result<()> {
            let mut buf = vec![0u8; self.flen];
            let n = payload.len().min(self.flen - 1);
            buf[1..1 + n].copy_from_slice(&payload[..n]);
            ioctl(&self.f, ioc(6, self.flen), &mut buf)
        }
        fn get_feature(&mut self) -> io::Result<Vec<u8>> {
            let mut buf = vec![0u8; self.flen];
            ioctl(&self.f, ioc(7, self.flen), &mut buf)?;
            Ok(buf[1..].to_vec())
        }
    }

    /// (vid, pid, /dev/hidrawN, name) of every hidraw device, from sysfs
    pub fn enumerate() -> io::Result<Vec<Dev>> {
        let mut paths: Vec<String> = Vec::new();
        for e in std::fs::read_dir("/sys/class/hidraw")?.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("hidraw") {
                let p = format!("/sys/class/hidraw/{n}/device/uevent");
                if std::path::Path::new(&p).exists() {
                    paths.push(p);
                }
            }
        }
        paths.sort();
        let mut out = Vec::new();
        for p in paths {
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let (mut vid, mut pid, mut name) = (None, 0u16, String::new());
            for line in text.lines() {
                let line = line.trim();
                if let Some(id) = line.strip_prefix("HID_ID=") {
                    let parts: Vec<&str> = id.split(':').collect();
                    if parts.len() == 3 {
                        if let (Ok(v), Ok(d)) = (u32::from_str_radix(parts[1], 16), u32::from_str_radix(parts[2], 16)) {
                            vid = Some(v as u16);
                            pid = d as u16;
                        }
                    }
                } else if let Some(n) = line.strip_prefix("HID_NAME=") {
                    name = n.to_string();
                }
            }
            if let Some(v) = vid {
                let node = p.split('/').nth(4).unwrap_or("");
                out.push(Dev { vid: v, pid, path: format!("/dev/{node}"), name });
            }
        }
        Ok(out)
    }
}

// ----------------------------------------------------------------------------- Windows

#[cfg(windows)]
pub use windows::{enumerate, open};

#[cfg(windows)]
mod windows {
    use super::{Dev, OpenError, Transport};
    use crate::hooks::{from_wide, wide};
    use std::io;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    };
    use windows_sys::Win32::Devices::HumanInterfaceDevice::{
        HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData,
        HidD_GetProductString, HidD_SetFeature, HidP_GetCaps, HIDD_ATTRIBUTES, HIDP_CAPS,
    };
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};

    pub struct WindowsHid {
        h: HANDLE,
        flen: usize,
    }

    // the handle is only used by the thread that owns the Chip
    unsafe impl Send for WindowsHid {}

    fn create(path: &str, access: u32) -> HANDLE {
        let w = wide(path);
        unsafe {
            CreateFileW(w.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0,
                        std::ptr::null_mut())
        }
    }

    fn feature_len(h: HANDLE) -> io::Result<usize> {
        unsafe {
            let mut pp = std::mem::zeroed();
            if HidD_GetPreparsedData(h, &mut pp) == 0 {
                return Err(io::Error::other("HidD_GetPreparsedData failed"));
            }
            let mut caps: HIDP_CAPS = std::mem::zeroed();
            let r = HidP_GetCaps(pp, &mut caps);
            HidD_FreePreparsedData(pp);
            if r != 0x00110000 {
                return Err(io::Error::other("HidP_GetCaps failed"));
            }
            Ok(caps.FeatureReportByteLength as usize)
        }
    }

    pub fn open(path: &str) -> Result<Box<dyn Transport>, OpenError> {
        let h = create(path, GENERIC_READ | GENERIC_WRITE);
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return Err(OpenError::Other(format!("cannot open device (error {})", unsafe { GetLastError() })));
        }
        match feature_len(h) {
            Ok(n) => Ok(Box::new(WindowsHid { h, flen: if n == 0 { 65 } else { n } })),
            Err(e) => {
                unsafe { CloseHandle(h) };
                Err(OpenError::Other(e.to_string()))
            }
        }
    }

    impl Transport for WindowsHid {
        fn set_feature(&mut self, payload: &[u8]) -> io::Result<()> {
            let mut buf = vec![0u8; self.flen];
            for (i, b) in payload.iter().take(self.flen - 1).enumerate() {
                buf[1 + i] = *b;
            }
            if unsafe { HidD_SetFeature(self.h, buf.as_ptr().cast(), self.flen as u32) } == 0 {
                return Err(io::Error::other(format!("HidD_SetFeature failed ({})", unsafe { GetLastError() })));
            }
            Ok(())
        }
        fn get_feature(&mut self) -> io::Result<Vec<u8>> {
            let mut buf = vec![0u8; self.flen];
            if unsafe { HidD_GetFeature(self.h, buf.as_mut_ptr().cast(), self.flen as u32) } == 0 {
                return Err(io::Error::other(format!("HidD_GetFeature failed ({})", unsafe { GetLastError() })));
            }
            Ok(buf[1..].to_vec())
        }
        fn close(&mut self) {
            unsafe { CloseHandle(self.h) };
        }
    }

    pub fn enumerate() -> io::Result<Vec<Dev>> {
        let mut out = Vec::new();
        unsafe {
            let mut guid = std::mem::zeroed();
            HidD_GetHidGuid(&mut guid);
            let hdev = SetupDiGetClassDevsW(&guid, std::ptr::null(), std::ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if hdev as isize == 0 || hdev as isize == -1 {
                return Ok(out);
            }
            let mut i = 0u32;
            loop {
                let mut ifd: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
                ifd.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
                if SetupDiEnumDeviceInterfaces(hdev, std::ptr::null(), &guid, i, &mut ifd) == 0 {
                    break;
                }
                i += 1;
                let mut need = 0u32;
                SetupDiGetDeviceInterfaceDetailW(hdev, &ifd, std::ptr::null_mut(), 0, &mut need, std::ptr::null_mut());
                if need == 0 {
                    continue;
                }
                let mut buf = vec![0u64; (need as usize).div_ceil(8)];
                let p = buf.as_mut_ptr() as *mut u8;
                // cbSize of SP_DEVICE_INTERFACE_DETAIL_DATA_W: 8 on 64 bit, 6 on 32 bit
                *(p as *mut u32) = if std::mem::size_of::<usize>() == 8 { 8 } else { 6 };
                if SetupDiGetDeviceInterfaceDetailW(hdev, &ifd, p.cast(), need, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                    continue;
                }
                let words = std::slice::from_raw_parts(p.add(4) as *const u16, (need as usize - 4) / 2);
                let path = from_wide(words);
                let h = create(&path, 0);
                if h == INVALID_HANDLE_VALUE || h.is_null() {
                    continue;
                }
                let mut attr: HIDD_ATTRIBUTES = std::mem::zeroed();
                attr.Size = std::mem::size_of::<HIDD_ATTRIBUTES>() as u32;
                if HidD_GetAttributes(h, &mut attr) != 0 {
                    let mut name = [0u16; 128];
                    HidD_GetProductString(h, name.as_mut_ptr().cast(), 256);
                    let flen = feature_len(h).unwrap_or(0);
                    let mut n = from_wide(&name);
                    if flen == 0 {
                        n.push_str(" (no feature reports)");
                    }
                    out.push(Dev { vid: attr.VendorID, pid: attr.ProductID, path, name: n });
                }
                CloseHandle(h);
            }
            SetupDiDestroyDeviceInfoList(hdev);
        }
        Ok(out)
    }
}
