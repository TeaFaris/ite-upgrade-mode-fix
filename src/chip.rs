//! the ITE ISP block (048D:89DB) with the ASUS updater protocol: D1 read 56 bytes, C2 erase one 1 KiB
//! sector, C1/D0 fill the staging buffer (D0 replies with its 16 bit sum), C3+C0 program the staged sector

use crate::hid::{self, OpenError, Transport};
use crate::hooks;
use crate::image::{BLOCK, ISP_BLOCK, SECTOR};
use crate::out::{die, Stop, R};
use crate::say;
use std::collections::BTreeSet;
use std::io;

pub struct Chip {
    pub dev: Box<dyn Transport>,
    pub writable: BTreeSet<usize>,
    /// write reads this whole range back too, not only the sectors it wrote (the older ITE8291, #19)
    pub verify_all: Option<(usize, usize)>,
}

fn addr3(a: usize) -> [u8; 3] {
    [(a & 0xFF) as u8, ((a >> 8) & 0xFF) as u8, ((a >> 16) & 0xFF) as u8]
}

fn chunk(op: u8, off: usize, data: &[u8]) -> Vec<u8> {
    let mut v = vec![op, (off & 0xFF) as u8, (off >> 8) as u8, data.len() as u8];
    v.extend_from_slice(data);
    v
}

fn part(d: &[u8], from: usize, n: usize) -> &[u8] {
    let a = from.min(d.len());
    &d[a..(from + n).min(d.len())]
}

impl Chip {
    pub fn new(dev: Box<dyn Transport>) -> Chip {
        Chip { dev, writable: BTreeSet::new(), verify_all: None }
    }

    /// waits up to 30 s for the controller in ITE Upgrade Mode
    pub fn open() -> R<Chip> {
        Ok(Chip::new(open_dev(30.0)?))
    }

    pub fn reopen(&mut self) -> R<()> {
        self.dev.close();
        say!("  device dropped off (the ISP block restarts itself every few minutes), waiting for it ...");
        self.dev = open_dev(120.0)?;
        Ok(())
    }

    fn try_read(&mut self, addr: usize, n: usize) -> io::Result<Vec<u8>> {
        let a = addr3(addr);
        self.dev.set_feature(&[0xD1, a[0], a[1], a[2], n as u8])?;
        hooks::sleep(0.004);
        self.dev.get_feature()
    }

    pub fn read_block(&mut self, addr: usize, n: usize) -> R<Vec<u8>> {
        let a = addr3(addr);
        for _ in 0..3 {
            match self.try_read(addr, n) {
                Err(_) => {
                    hooks::sleep(0.05);
                    continue;
                }
                Ok(r) => {
                    if r.len() >= 4 && r[0] == 0xD1 && r[1..4] == a {
                        return Ok(part(&r, 5, n).to_vec());
                    }
                    hooks::sleep(0.05);
                }
            }
        }
        Err(Stop::Io(format!("read failed at {addr:#x}")))
    }

    pub fn read_range(&mut self, lo: usize, hi: usize) -> R<Vec<u8>> {
        let mut out = Vec::with_capacity(hi.saturating_sub(lo) + BLOCK);
        let mut a = lo;
        while a < hi {
            match self.read_block(a, BLOCK) {
                Ok(b) => out.extend_from_slice(&b),
                Err(Stop::Io(_)) => {
                    self.reopen()?;
                    out.extend_from_slice(&self.read_block(a, BLOCK)?);
                }
                Err(e) => return Err(e),
            }
            a += BLOCK;
        }
        out.truncate(hi - lo);
        Ok(out)
    }

    pub fn read_sector(&mut self, s: usize) -> R<Vec<u8>> {
        self.read_range(s, s + SECTOR)
    }

    pub fn guard(&self, s: usize) -> R<()> {
        if s % SECTOR != 0 || !self.writable.contains(&s) || s < 0x2000 || (ISP_BLOCK.0..ISP_BLOCK.1).contains(&s) {
            return Err(Stop::Text(format!("refusing to touch sector {s:#x}")));
        }
        Ok(())
    }

    fn erase(&mut self, s: usize) -> R<bool> {
        self.guard(s)?;
        let a = addr3(s);
        self.dev.set_feature(&[0xC2, a[0], a[1], a[2], 0x01, 0x00])?;
        hooks::sleep(0.03);
        for _ in 0..40 {
            match self.read_sector(s) {
                Ok(d) => {
                    if d.len() == SECTOR && d.iter().all(|&b| b == 0xFF) {
                        return Ok(true);
                    }
                }
                Err(Stop::Io(_)) => {}
                Err(e) => return Err(e),
            }
            hooks::sleep(0.04);
        }
        Ok(false)
    }

    fn stage(&mut self, d: &[u8]) -> R<u16> {
        for i in 0..18 {
            let (off, n) = (i * 57, if i < 17 { 57 } else { 55 });
            self.dev.set_feature(&chunk(0xC1, off, part(d, off, n)))?;
            hooks::sleep(0.005);
        }
        self.dev.set_feature(&chunk(0xD0, 0x2AC, part(d, 0x2AC, 57)))?;
        hooks::sleep(0.008);
        let r = self.dev.get_feature()?;
        if r.len() < 3 {
            return Err(Stop::Fail("IndexError: short staging reply".into()));
        }
        Ok(r[1] as u16 | (r[2] as u16) << 8)
    }

    fn program(&mut self, s: usize, d: &[u8]) -> R<()> {
        self.guard(s)?;
        let a = addr3(s);
        self.dev.set_feature(&[0xC3, a[0], a[1], a[2], 0x00, 0x04])?;
        hooks::sleep(0.005);
        self.dev.set_feature(&chunk(0xC0, 0x72, part(d, 0x72, 57)))?;
        hooks::sleep(0.008);
        self.dev.get_feature()?;
        Ok(())
    }

    fn attempt(&mut self, s: usize, d: &[u8], attempt: usize) -> R<bool> {
        if !self.erase(s)? {
            say!("  {s:#07x}: erase not confirmed (try {attempt})");
            return Ok(false);
        }
        let sum = d.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
        if self.stage(d)? != sum {
            say!("  {s:#07x}: staging checksum mismatch (try {attempt})");
            return Ok(false);
        }
        self.program(s, d)?;
        hooks::sleep(0.05);
        if self.read_sector(s)? == d {
            return Ok(true);
        }
        say!("  {s:#07x}: read-back mismatch (try {attempt})");
        Ok(false)
    }

    pub fn write_sector(&mut self, s: usize, d: &[u8]) -> R<bool> {
        self.guard(s)?;
        for attempt in 1..5 {
            match self.attempt(s, d, attempt) {
                Ok(true) => return Ok(true),
                Ok(false) => {}
                Err(Stop::Io(_)) => self.reopen()?,
                Err(e) => return Err(e),
            }
        }
        Ok(false)
    }
}

fn open_dev(wait: f64) -> R<Box<dyn Transport>> {
    if let Some(o) = hooks::opener() {
        return Ok(o());
    }
    let t = hooks::now();
    loop {
        if let Some(p) = hid::isp_path() {
            match hid::open(&p) {
                Ok(d) => return Ok(d),
                Err(OpenError::Permission) => {
                    return Err(die("no permission to open the device. Run as root (Linux: sudo itefix ...).", 1))
                }
                Err(OpenError::Other(_)) => {}
            }
        }
        if hooks::now() - t > wait {
            return Err(die("keyboard controller is not in ITE Upgrade Mode (048D:89DB), see 'itefix status'", 1));
        }
        hooks::sleep(0.5);
    }
}
