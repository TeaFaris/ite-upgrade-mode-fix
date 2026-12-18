//! a zip with one file stored as is: GitHub takes .zip attachments, not .bin

/// the CRC-32 zip uses (reflected, polynomial 0xEDB88320)
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

/// path.bin -> path.zip next to it, with the file inside under its own name. gives the zip's path
pub fn zip_file(path: &str) -> std::io::Result<String> {
    let p = std::path::Path::new(path);
    let data = std::fs::read(p)?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "backup.bin".into());
    let out = p.with_extension("zip");
    let (crc, size, n) = (crc32(&data), data.len() as u32, name.len() as u16);
    // 2026-12-18 12:00 in DOS time, the date of the file doesn't matter here
    let (time, date) = (12u16 << 11, ((2026 - 1980) << 9 | 12 << 5 | 18) as u16);
    let mut z = Vec::with_capacity(data.len() + 200);
    let header = |z: &mut Vec<u8>, central: bool| {
        z.extend_from_slice(&(if central { 0x0201_4B50u32 } else { 0x0403_4B50 }).to_le_bytes());
        if central {
            z.extend_from_slice(&20u16.to_le_bytes()); // made by
        }
        for v in [20u16, 0, 0, time, date] {
            z.extend_from_slice(&v.to_le_bytes()); // version needed, flags, stored, time, date
        }
        for v in [crc, size, size] {
            z.extend_from_slice(&v.to_le_bytes());
        }
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes()); // extra field
        if central {
            for v in [0u16, 0, 0] {
                z.extend_from_slice(&v.to_le_bytes()); // comment, disk, internal attributes
            }
            z.extend_from_slice(&0u32.to_le_bytes()); // external attributes
            z.extend_from_slice(&0u32.to_le_bytes()); // where the local header is
        }
        z.extend_from_slice(name.as_bytes());
    };
    header(&mut z, false);
    z.extend_from_slice(&data);
    let cd = z.len() as u32;
    header(&mut z, true);
    let cd_size = z.len() as u32 - cd;
    z.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, 1, 1] {
        z.extend_from_slice(&v.to_le_bytes()); // disk, disk with the directory, entries here, entries
    }
    z.extend_from_slice(&cd_size.to_le_bytes());
    z.extend_from_slice(&cd.to_le_bytes());
    z.extend_from_slice(&0u16.to_le_bytes()); // comment
    std::fs::write(&out, &z)?;
    Ok(out.to_string_lossy().into_owned())
}
