//! firmware image parsing: raw 256 KiB dumps and official ASUS FGA images

use crate::out::{die, R};
use crate::say;
use crate::sha256::sha256_hex;
use std::collections::BTreeSet;

pub const ITE_VID: u16 = 0x048D;
pub const ITE_PID: u16 = 0x89DB;
pub const ASUS_VID: u16 = 0x0B05;
pub const NKEY_PIDS: [(u16, &str); 6] = [
    (0x19B6, "N-KEY Device"),
    (0x1A30, "N-KEY Device (Flow Z13)"),
    (0x1866, "N-KEY Device"),
    (0x1869, "N-KEY Device"),
    (0x1854, "N-KEY Device"),
    (0x1A0E, "N-KEY Device"),
];

pub const CHIP_SIZE: usize = 0x40000;
pub const SECTOR: usize = 0x400;
pub const BLOCK: usize = 56;
pub const ISP_BLOCK: (usize, usize) = (0x1E000, 0x20000);
pub const FGA_HEADER: &[u8] = b"$INVENTEC";
pub const MAX_LEAK_BITS: u32 = 8;

/// one app copy: first byte summed, last byte, base (where the 2 byte checksum sits)
pub type Slot = (usize, usize, usize);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Descriptor {
    pub offset: usize,
    pub slots: [Slot; 2],
    pub select: u8,
    pub chip_id: u16,
}

fn u32le(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize
}

/// a raw 256 KiB chip dump or an official ASUS FGA image ($INVENTEC header + chip data)
pub fn load_image(path: &str) -> R<(Vec<u8>, &'static str)> {
    let data = std::fs::read(path).map_err(|e| crate::out::Stop::Fail(format!("{path}: {e}")))?;
    let (chip, kind) = if data.starts_with(FGA_HEADER) {
        (data.get(0x100..).unwrap_or(&[]).to_vec(), "ASUS FGA image")
    } else {
        (data, "raw dump")
    };
    if chip.len() > CHIP_SIZE {
        return Err(die(format!("{path}: too big for a 256 KiB chip ({} bytes)", chip.len()), 1));
    }
    Ok((pad(chip), kind))
}

pub fn load_image_bytes(data: &[u8]) -> Vec<u8> {
    let d = if data.starts_with(FGA_HEADER) { data.get(0x100..).unwrap_or(&[]) } else { data };
    pad(d.to_vec())
}

fn pad(mut chip: Vec<u8>) -> Vec<u8> {
    if chip.len() < CHIP_SIZE {
        chip.resize(CHIP_SIZE, 0xFF);
    }
    chip
}

/// App slot table: 2 x [start, end, base] (LE u32), then u8 slot select, u8, u16 chip id.
/// Seen at 0x3C030 (GU605 .415), 0x3C400 (Strix G614 images), 0x3FC00 (Zephyrus 2021-2022: GA401QC, GA503,
/// GU603ZW, app B blank, issue #6) and 0x31830 (ProArt P16 H7606, app B ends at 0x317FF, issue #3). always
/// after the end of app B, so a copy of the table inside the app code is never taken for the real one.
pub fn find_descriptor(img: &[u8]) -> Option<Descriptor> {
    let mut off = 0x22000;
    while off < CHIP_SIZE - 0x18 {
        let (s0, e0, b0) = (u32le(img, off), u32le(img, off + 4), u32le(img, off + 8));
        let (s1, e1, b1) = (u32le(img, off + 12), u32le(img, off + 16), u32le(img, off + 20));
        if b0 == 0x2000 && s0 == b0 + 2 && b1 == 0x20000 && s1 == b1 + 2
            && 0x4000 < e0 && e0 < ISP_BLOCK.0 && 0x22000 < e1 && e1 < 0x3C000 && off > e1
        {
            let chip_id = u16::from_le_bytes([*img.get(off + 0x1A).unwrap_or(&0), *img.get(off + 0x1B).unwrap_or(&0)]);
            return Some(Descriptor { offset: off, slots: [(s0, e0, b0), (s1, e1, b1)], select: img[off + 0x18], chip_id });
        }
        off += 2;
    }
    None
}

/// the older ITE8291 chips (GX531GW 2018, F0NK1100 firmware, issue #19): 128 KiB of flash, so a 256 KiB read
/// shows it twice, one app and no slot table. the app starts with its own header at 0x2000: checksum (BE,
/// the same sum as a slot), two zero bytes, start and end (LE u32). the ISP block is at 0x1E000 like on the
/// newer chips, its ITE8291-BBK string is what says this is that chip. the two halves of a read are the same
/// cells read twice, so a weak cell can differ between them. a 128 KiB file gets padded with FF instead
pub fn old_layout(img: &[u8]) -> Option<Slot> {
    if img.len() < CHIP_SIZE {
        return None;
    }
    let (lo, hi) = img[..CHIP_SIZE].split_at(CHIP_SIZE / 2);
    let differ: u32 = lo.iter().zip(hi).map(|(a, b)| (a ^ b).count_ones()).sum();
    if differ > MAX_LEAK_BITS && hi.iter().any(|&b| b != 0xFF) {
        return None;
    }
    let (start, end) = (u32le(img, 0x2004), u32le(img, 0x2008));
    if start != 0x2000 || !(0x4000 < end && end < ISP_BLOCK.0) || find(&img[ISP_BLOCK.0..ISP_BLOCK.1], b"ITE8291-BBK", 0).is_none() {
        return None;
    }
    Some((0x2002, end, 0x2000))
}

/// (ok, stored, calculated)
pub fn slot_ok(img: &[u8], slot: Slot) -> (bool, u16, u16) {
    let (start, end, base) = slot;
    let stored = ((img[base] as u16) << 8) | img[base + 1] as u16;
    let sum: u64 = img[start..=end].iter().map(|&b| b as u64).sum();
    let calc = (sum as u16).wrapping_neg();
    (stored == calc, stored, calc)
}

/// "ok", "bad" or "blank" (all FF: the 2021-22 Zephyrus chips never use app B)
pub fn slot_state(img: &[u8], slot: Slot) -> &'static str {
    let (_, end, base) = slot;
    if img[base..=end].iter().all(|&b| b == 0xFF) {
        return "blank";
    }
    if slot_ok(img, slot).0 {
        "ok"
    } else {
        "bad"
    }
}

fn find(img: &[u8], pat: &[u8], from: usize) -> Option<usize> {
    if from > img.len() {
        return None;
    }
    img[from..].windows(pat.len()).position(|w| w == pat).map(|p| p + from)
}

/// printable ASCII strings that start with prefix: (offset, text)
pub fn strings_at(img: &[u8], prefix: &[u8]) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut i = find(img, prefix, 0);
    while let Some(start) = i {
        let mut j = start;
        while j < img.len() && (32..127).contains(&img[j]) {
            j += 1;
        }
        out.push((start, String::from_utf8_lossy(&img[start..j]).into_owned()));
        i = find(img, prefix, j);
    }
    out
}

pub fn slot_sectors(slot: Slot) -> Vec<usize> {
    let (_, end, base) = slot;
    let stop = (end + 1 + SECTOR - 1) / SECTOR * SECTOR;
    (base..stop).step_by(SECTOR).collect()
}

/// print what is inside an image, gives the parsed slot table
pub fn describe(img: &[u8], label: &str) -> Option<Descriptor> {
    say!("== {label}");
    let boot = strings_at(&img[..0x2000], b"IT8");
    let fw = strings_at(img, b"FGA");
    say!("  bootloader : {}", boot.first().map(|b| b.1.as_str()).unwrap_or("not recognized"));
    let names: BTreeSet<String> =
        fw.iter().filter(|(_, n)| n.matches('.').count() == 2).map(|(_, n)| n.trim().to_string()).collect();
    let names: Vec<String> = names.into_iter().collect();
    let old = find_descriptor(img).is_none().then(|| old_layout(img)).flatten();
    let names = match (names.is_empty(), old) {
        // F0NK1100.GX531GW.201 right after the header
        (true, Some(_)) => {
            let n: String = img[0x2010..0x2040].iter().take_while(|&&c| (32..127).contains(&c)).map(|&c| c as char).collect();
            if n.matches('.').count() == 2 { vec![n] } else { vec![] }
        }
        _ => names,
    };
    say!("  firmware   : {}", if names.is_empty() { "no FGA name found".to_string() } else { names.join(", ") });
    let chips: BTreeSet<String> = strings_at(img, b"ITE82").into_iter().map(|(_, n)| n).collect();
    if !chips.is_empty() {
        say!("  chip       : {}", chips.into_iter().collect::<Vec<_>>().join(", "));
    }
    let Some(d) = find_descriptor(img) else {
        if let Some(slot) = old {
            say!("  slot table : none, older ITE8291 layout: 128 KiB (a read shows it twice), one app, ISP block at {:#x}", ISP_BLOCK.0);
            say_app(img, 0, slot);
            say!("  on this chip itefix only clears leaked bits (itefix clear), fix and the rest don't write to it");
            return None;
        }
        say!("  slot table : not found (unknown layout, itefix will not write to this chip)");
        return None;
    };
    say!("  slot table : at {:#x}, chip id {:#06x}, boots slot {} first", d.offset, d.chip_id, ab(d.select as usize & 1));
    for (i, slot) in d.slots.iter().enumerate() {
        say_app(img, i, *slot);
    }
    Some(d)
}

fn say_app(img: &[u8], i: usize, slot: Slot) {
    let (ok, stored, calc) = slot_ok(img, slot);
    let blank = slot_state(img, slot) == "blank";
    let state = if blank {
        "blank".to_string()
    } else if ok {
        "checksum OK".to_string()
    } else {
        format!("checksum BAD (stored {stored:#06x}, calc {calc:#06x})")
    };
    say!("  app {}      : {:#07x}-{:#07x}  {}", ab(i), slot.2, slot.1, state);
    if !blank && !ok {
        let extra = stored.wrapping_sub(calc);
        if 0 < extra && extra < 0x100 {
            say!("               sums {:#x} more than it should. leaks (0 -> 1) only ever add, so that looks like {} leaked bit(s), not a different firmware", extra, extra.count_ones());
        }
    }
}

pub fn ab(i: usize) -> char {
    if i == 0 {
        'A'
    } else {
        'B'
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Diff {
    /// only 0 -> 1 flips: number of bits, offsets of the changed bytes
    Leak(u32, Vec<usize>),
    /// anything else, first offset
    Other(usize),
}

/// compare one sector: None = equal
pub fn leak_class(cur: &[u8], reference: &[u8]) -> Option<Diff> {
    if cur == reference {
        return None;
    }
    let (mut bits, mut wh) = (0, Vec::new());
    for (i, (&c, &r)) in cur.iter().zip(reference).enumerate() {
        if c != r {
            if r & !c != 0 {
                return Some(Diff::Other(i));
            }
            bits += (c & !r).count_ones();
            wh.push(i);
        }
    }
    Some(Diff::Leak(bits, wh))
}

/// ("GU605", "415") from the FGA name stored in the chip. some 2021 Strix store "$8252$" instead of the
/// model name: then (None, "316")
pub fn chip_firmware(img: &[u8]) -> (Option<String>, Option<String>) {
    let mut version = None;
    for (_, name) in strings_at(img, b"FGA") {
        let parts: Vec<&str> = name.split('.').map(|p| p.trim()).collect();
        if parts.len() == 3 && !parts[1].is_empty() && parts[2].len() == 3 && is_digits(parts[2]) {
            if parts[1].chars().all(|c| c.is_ascii_alphanumeric()) {
                return (Some(parts[1].to_string()), Some(parts[2].to_string()));
            }
            version = version.or(Some(parts[2].to_string()));
        }
    }
    (None, version)
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

/// first digit of every FGA version on the chip ('0' for .009, '4' for .409). ASUS ships .0xx and .4xx of
/// the same model side by side with the same bootloader. versions go up inside a branch, so a branch looks
/// like a keyboard variant, not an older or newer build.
pub fn chip_branches(img: &[u8]) -> BTreeSet<char> {
    let mut out = BTreeSet::new();
    for (_, name) in strings_at(img, b"FGA") {
        let parts: Vec<&str> = name.split('.').map(|p| p.trim()).collect();
        if parts.len() == 3 && parts[2].len() == 3 && is_digits(parts[2]) {
            out.insert(parts[2].chars().next().unwrap());
        }
    }
    out
}

pub fn isp_blank(img: &[u8]) -> bool {
    img[ISP_BLOCK.0..ISP_BLOCK.1].iter().all(|&b| b == 0xFF)
}

pub fn short_sha(img: &[u8]) -> String {
    sha256_hex(img)[..16].to_string()
}

/// zeros a byte needs on each side to count as alone in empty space. a real byte of a clean copy has at
/// most 39 on its shorter side (a GA503 key table), the leaks people had at least 10887. a real byte that
/// passed for a leak would get cleared while the actual leak stays, so the margin is wide
pub const LONE_RUN: usize = 1024;

/// leaked bits in empty space, the one kind of damage that can be undone without a clean dump: lone
/// non-zero bytes in long runs of zeros, one bit each, adding up exactly to what the checksum is off by.
/// a clean copy has no such bytes (checked on every file in firmware/), zeros only ever leak into ones,
/// so clearing them gives back the original. (offset, byte, zeros before, zeros after), or None when the
/// copy is fine or the picture is anything less clear than that
pub fn lone_leaks(img: &[u8], slot: Slot) -> Option<Vec<(usize, u8, usize, usize)>> {
    let (start, end, _) = slot;
    let (ok, stored, calc) = slot_ok(img, slot);
    if ok || slot_state(img, slot) == "blank" {
        return None;
    }
    let extra = stored.wrapping_sub(calc);
    let nonzero: Vec<usize> = (start..=end).filter(|&i| img[i] != 0).collect();
    let mut found = Vec::new();
    for (k, &at) in nonzero.iter().enumerate() {
        let before = at - if k == 0 { start } else { nonzero[k - 1] + 1 };
        let after = if k + 1 < nonzero.len() { nonzero[k + 1] } else { end + 1 } - at - 1;
        if before >= LONE_RUN && after >= LONE_RUN {
            found.push((at, img[at], before, after));
        }
    }
    let one_bit_each = found.iter().all(|f| f.1.count_ones() == 1);
    let sum = found.iter().map(|f| f.1 as u16).fold(0u16, u16::wrapping_add);
    if found.is_empty() || found.len() > MAX_LONE || !one_bit_each || sum != extra {
        return None;
    }
    Some(found)
}

/// more lone bytes than this is not a few leaks any more
pub const MAX_LONE: usize = 4;

/// the official ASUS firmware of the Component Firmware Update driver (`H7606WP_REG.payload.bin`):
/// records of u32 address (LE), u8 length 0x20, 32 data bytes. gives app A followed by app B, each from
/// its base to its end, as one block. None for anything that isn't exactly that
pub fn cfu_payload(data: &[u8]) -> Option<Vec<u8>> {
    const REC: usize = 4 + 1 + 0x20;
    if data.is_empty() || !data.len().is_multiple_of(REC) {
        return None;
    }
    let mut out: Vec<u8> = Vec::new();
    for rec in data.chunks(REC) {
        let addr = u32le(rec, 0);
        if rec[4] != 0x20 || !addr.is_multiple_of(0x20) || addr + 0x20 > CHIP_SIZE {
            return None;
        }
        if out.len() < addr + 0x20 {
            out.resize(addr + 0x20, 0xFF);
        }
        out[addr..addr + 0x20].copy_from_slice(&rec[5..]);
    }
    Some(out)
}

/// the chip's own image with both copies taken from a payload: only if the payload has exactly the size
/// of the two copies on this chip and both checksums come out right
pub fn from_payload(chip: &[u8], d: &Descriptor, flat: &[u8]) -> Option<Vec<u8>> {
    let size = |s: Slot| s.1 + 1 - s.2;
    let (a, b) = (d.slots[0], d.slots[1]);
    if flat.len() != size(a) + size(b) {
        return None;
    }
    let mut img = chip.to_vec();
    img[a.2..=a.1].copy_from_slice(&flat[..size(a)]);
    img[b.2..=b.1].copy_from_slice(&flat[size(a)..]);
    (slot_ok(&img, a).0 && slot_ok(&img, b).0).then_some(img)
}
