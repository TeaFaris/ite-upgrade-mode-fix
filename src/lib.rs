//! itefix: dump, check and repair the ITE keyboard controller of ASUS ROG laptops that got stuck in
//! "ITE Upgrade Mode" (USB 048D:89DB, keyboard dead even in BIOS).
//!
//! The flash protocol is the one used by the official ASUS "ROG Keyboard Firmware Update" tool (figured
//! out by fosfuchs/kbfw). It never erases or writes the bootloader (0x0000-0x1FFF) or the ISP block
//! (0x1E000-0x1FFFF). As long as those two are alive the controller always comes back in 048D:89DB mode
//! and can be flashed again.

pub mod app;
pub mod chip;
pub mod cli;
pub mod fix;
pub mod flow;
pub mod hid;
pub mod hooks;
pub mod image;
pub mod json;
pub mod lang;
pub mod leak;
pub mod net;
pub mod out;
pub mod selftest;
pub mod sha256;
pub mod sim;
pub mod zip;
#[cfg(windows)]
pub mod win;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO: &str = "TeaFaris/ite-upgrade-mode-fix";
