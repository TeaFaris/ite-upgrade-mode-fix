//! an in-memory model of the ISP block, to test the write logic without hardware

use crate::hid::Transport;
use crate::image::SECTOR;
use crate::sha256::Sha256;
use std::io;
use std::sync::{Arc, Mutex};

pub struct SimChip {
    pub mem: Vec<u8>,
    buf: Vec<u8>,
    reply: Vec<u8>,
    pending: Option<usize>,
    pub erased: Vec<usize>,
    pub programmed: Vec<usize>,
    /// sha256 of every report in both directions, to compare runs
    pub trace: Sha256,
    /// the device drops the program command (C0) of this sector
    pub flaky: Option<usize>,
    /// weak cells: (address, bits, reads so far). every other read shows the bits set, until the sector
    /// is erased
    pub weak: Vec<(usize, u8, usize)>,
    /// a smaller flash than the addresses go: past its end they wrap to the start again, the way a 256 KiB
    /// read of the 128 KiB ITE8291 shows it twice (#19)
    pub size: Option<usize>,
    /// bytes one erase command wipes, from the start of the block the address is in
    pub erase_size: usize,
    /// a cell somewhere else that leaks while a sector is programmed: (address, bits)
    pub leak_on_program: Option<(usize, u8)>,
}

impl SimChip {
    pub fn new(img: &[u8]) -> SimChip {
        SimChip {
            mem: img.to_vec(),
            buf: vec![0xFF; SECTOR],
            reply: Vec::new(),
            pending: None,
            erased: Vec::new(),
            programmed: Vec::new(),
            trace: Sha256::new(),
            flaky: None,
            weak: Vec::new(),
            size: None,
            erase_size: SECTOR,
            leak_on_program: None,
        }
    }

    pub fn shared(img: &[u8]) -> SharedSim {
        SharedSim(Arc::new(Mutex::new(SimChip::new(img))))
    }

    fn feature(&mut self, p: &[u8]) {
        let op = p[0];
        let a24 = || p[1] as usize | (p[2] as usize) << 8 | (p[3] as usize) << 16;
        if op == 0xD1 {
            let (a, n) = (a24(), p[4] as usize);
            let mut r = vec![0xD1, p[1], p[2], p[3], p[4]];
            match self.size {
                Some(size) => r.extend((a..a + n).map(|i| self.mem[i % size])),
                None => {
                    let lo = a.min(self.mem.len());
                    r.extend_from_slice(&self.mem[lo..(a + n).min(self.mem.len())]);
                }
            }
            for w in &mut self.weak {
                if (a..a + n).contains(&w.0) {
                    w.2 += 1;
                    if w.2 % 2 == 1 {
                        r[5 + w.0 - a] |= w.1;
                    }
                }
            }
            self.reply = r;
        } else if op == 0xC1 || op == 0xD0 || op == 0xC0 {
            let (off, n) = (p[1] as usize | (p[2] as usize) << 8, p[3] as usize);
            let src = &p[4.min(p.len())..(4 + n).min(p.len())];
            for (i, b) in src.iter().enumerate() {
                if off + i < self.buf.len() {
                    self.buf[off + i] = *b;
                }
            }
            let s = self.buf.iter().fold(0u16, |a, &b| a.wrapping_add(b as u16));
            self.reply = vec![op, (s & 0xFF) as u8, (s >> 8) as u8];
        } else if op == 0xC2 {
            let a = a24();
            let lo = self.size.map_or(a, |s| a % s) / self.erase_size * self.erase_size;
            let hi = (lo + self.erase_size).min(self.mem.len());
            for b in &mut self.mem[lo..hi] {
                *b = 0xFF;
            }
            self.erased.push(a);
            self.weak.retain(|w| !(lo..hi).contains(&w.0));
        } else if op == 0xC3 {
            self.pending = Some(a24());
        }
        if op == 0xC0 {
            let a = self.pending.unwrap_or(0);
            let a = self.size.map_or(a, |s| a % s);
            for i in 0..SECTOR {
                self.mem[a + i] &= self.buf[i];
            }
            self.programmed.push(a);
            if let Some((at, bits)) = self.leak_on_program {
                self.mem[at] |= bits;
            }
        }
    }
}

impl Transport for SimChip {
    fn set_feature(&mut self, p: &[u8]) -> io::Result<()> {
        self.trace.update(b"S");
        self.trace.update(&(p.len() as u16).to_le_bytes());
        self.trace.update(p);
        if self.flaky.is_some() && p[0] == 0xC0 && self.pending == self.flaky {
            return Ok(());
        }
        self.feature(p);
        Ok(())
    }
    fn get_feature(&mut self) -> io::Result<Vec<u8>> {
        let mut r = self.reply.clone();
        r.extend_from_slice(&[0u8; 64]);
        self.trace.update(b"G");
        self.trace.update(&(r.len() as u16).to_le_bytes());
        self.trace.update(&r);
        Ok(r)
    }
}

/// a simulated chip that stays inspectable after a Chip took it
#[derive(Clone)]
pub struct SharedSim(pub Arc<Mutex<SimChip>>);

impl SharedSim {
    pub fn transport(&self) -> Box<dyn Transport> {
        Box::new(self.clone())
    }
    pub fn lock(&self) -> std::sync::MutexGuard<'_, SimChip> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Transport for SharedSim {
    fn set_feature(&mut self, p: &[u8]) -> io::Result<()> {
        self.lock().set_feature(p)
    }
    fn get_feature(&mut self) -> io::Result<Vec<u8>> {
        self.lock().get_feature()
    }
}
