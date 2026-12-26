//! compare, write, pick the firmware, the whole repair

use crate::chip::Chip;
use crate::hooks;
use crate::image::*;
use crate::json::{self, Json};
use crate::out::{die, Stop, R};
use crate::say;
use crate::sha256::sha256_hex;
use crate::REPO;
use std::collections::BTreeSet;

pub const FW_BASE: &str = "https://raw.githubusercontent.com/TeaFaris/ite-upgrade-mode-fix/main/firmware/";

pub type Get<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, String>;

fn join<T: ToString>(v: impl IntoIterator<Item = T>, sep: &str) -> String {
    v.into_iter().map(|x| x.to_string()).collect::<Vec<_>>().join(sep)
}

fn slot_index(name: char) -> usize {
    if name == 'A' {
        0
    } else {
        1
    }
}

/// compare the chip with a reference: the sectors to write, or a refusal for anything unsafe
pub fn plan(chip: &mut Chip, reference: &[u8], d: &Descriptor, slots: &str, allow_changes: bool) -> R<Vec<usize>> {
    say!("== comparing chip with reference (read only)");
    let boot = chip.read_range(0, 0x2000)?;
    let isp = chip.read_range(ISP_BLOCK.0, ISP_BLOCK.1)?;
    let mut parts: Vec<(usize, &[u8])> = vec![(0, &boot), (ISP_BLOCK.0, &isp)];
    if isp_blank(reference) {
        // official ASUS packages carry no ISP block (it is factory programmed), so there is nothing to compare
        // it with. compensate with stricter checks on what we can compare.
        say!("  note: the reference has no ISP block (official ASUS image). Not compared, never written.");
        if !isp.windows(5).any(|w| w == b"ITE82") {
            return Err(die("the ISP block on the chip looks blank or foreign, so there would be no way back if the new app fails. Nothing written.", 4));
        }
        let tbl = d.offset;
        if chip.read_range(tbl, tbl + 0x1C)? != reference[tbl..tbl + 0x1C] {
            return Err(die(format!("the slot table at {tbl:#x} on the chip differs from the reference. Other layout or firmware generation. Nothing written."), 4));
        }
        say!("  slot table at {tbl:#x} on the chip is identical to the reference.");
        parts = vec![(0, &boot)];
    }
    let mut bad_protected = Vec::new();
    for (lo, data) in parts {
        for off in (0..data.len()).step_by(SECTOR) {
            let n = SECTOR.min(data.len() - off);
            if let Some(c) = leak_class(&data[off..off + n], &reference[lo + off..lo + off + n]) {
                bad_protected.push((lo + off, c));
            }
        }
    }
    if bad_protected.iter().any(|(_, c)| matches!(c, Diff::Other(_))) {
        return Err(die("bootloader / ISP block on the chip is different from the reference. Wrong reference (other model or other firmware build). Nothing written.", 4));
    }
    for (s, c) in &bad_protected {
        if let Diff::Leak(bits, _) = c {
            say!("  WARNING: {bits} leaked bit(s) in protected sector {s:#x}. itefix will not touch it.");
        }
    }

    let (mut sectors, mut report) = (Vec::new(), Vec::new());
    for name in slots.chars() {
        let slot = d.slots[slot_index(name)];
        if !slot_ok(reference, slot).0 {
            return Err(die(format!("app {name} in the reference has a bad checksum, can't use it as a source."), 4));
        }
        for s in slot_sectors(slot) {
            let cur = chip.read_sector(s)?;
            let c = leak_class(&cur, &reference[s..s + SECTOR]);
            match &c {
                Some(Diff::Other(_)) if !allow_changes => {
                    return Err(die(format!("sector {s:#x} differs from the reference in a way that is not a charge leak. Different firmware on chip? Nothing written. (use 'flash' if you really mean it)"), 4));
                }
                Some(Diff::Leak(b, _)) if *b > MAX_LEAK_BITS && !allow_changes => {
                    return Err(die(format!("sector {s:#x} has {b} leaked bits, too many to trust. Nothing written."), 4));
                }
                _ => {}
            }
            if let Some(c) = c {
                report.push((s, c));
            }
            sectors.push(s);
        }
    }
    let other: Vec<usize> = report.iter().filter(|(_, c)| !matches!(c, Diff::Leak(..))).map(|(s, _)| *s).collect();
    for (s, c) in &report {
        match c {
            Diff::Leak(b, _) if *b > MAX_LEAK_BITS => say!("  {s:#07x}: {b} bits set, erased or half written, not a normal leak"),
            Diff::Leak(b, w) => say!("  {s:#07x}: {b} leaked bit(s) at {}", join(w.iter().take(6).map(|i| format!("{:#x}", s + i)), ", ")),
            Diff::Other(_) if other.len() <= 6 => say!("  {s:#07x}: different content"),
            _ => {}
        }
    }
    if other.len() > 6 {
        say!("  {} sectors from {:#07x} to {:#07x}: different content (another build, or an update that didn't finish)",
             other.len(), other[0], other[other.len() - 1]);
    }
    if report.is_empty() {
        say!("  chip matches the reference (still rewriting, weak cells can read fine here and fail at boot)");
    }
    Ok(sectors)
}

fn protected(chip: &mut Chip) -> R<Vec<u8>> {
    let mut p = chip.read_range(0, 0x2000)?;
    p.extend(chip.read_range(ISP_BLOCK.0, ISP_BLOCK.1)?);
    Ok(p)
}

/// write and verify. 0 done, 5 some sectors failed (run again), 6 bootloader or ISP block changed, or on the
/// older chip (chip.verify_all) a sector that wasn't written
pub fn write(chip: &mut Chip, reference: &[u8], sectors: &[usize], mut progress: Option<&mut dyn FnMut(usize, usize)>) -> R<i32> {
    say!("== writing {} sectors", sectors.len());
    let prot0 = protected(chip)?;
    let t = hooks::now();
    let mut failed = Vec::new();
    for (i, &s) in sectors.iter().enumerate() {
        let i = i + 1;
        if !chip.write_sector(s, &reference[s..s + SECTOR])? {
            failed.push(s);
        }
        if let Some(p) = progress.as_mut() {
            p(i, sectors.len());
        }
        if i % 10 == 0 || i == sectors.len() {
            say!("  {}/{}  {:.0}s  failed: {}", i, sectors.len(), hooks::now() - t, failed.len());
        }
    }
    say!("== verify");
    let mut bad = Vec::new();
    for &s in sectors {
        if chip.read_sector(s)? != reference[s..s + SECTOR] {
            bad.push(s);
        }
    }
    let prot = protected(chip)?;
    say!("  written sectors : {}", if bad.is_empty() { "OK".to_string() } else { format!("MISMATCH {}", join(bad.iter().take(8).map(|s| format!("{s:#x}")), ", ")) });
    say!("  bootloader + ISP block untouched: {}", if prot == prot0 { "yes" } else { "NO, THEY CHANGED. Do not power off, report this." });
    if prot != prot0 {
        return Ok(6);
    }
    let older = "don't run clear again, it would read what's on the chip now. open an issue with this text and the backup, it has everything. the boot code and the ISP block are untouched, so the chip stays in upgrade mode.";
    if let Some((lo, hi)) = chip.verify_all {
        // an erase that wipes more than its 1 KiB leaves the sectors around it empty, and those weren't written.
        // a few bits off is a weak cell reading differently, that's not from this write
        let now = chip.read_range(lo, hi)?;
        let (mut wiped, mut other) = (Vec::new(), Vec::new());
        for s in (lo..hi).step_by(SECTOR).filter(|s| !sectors.contains(s)) {
            let want = &reference[s..s + SECTOR];
            match now.get(s - lo..s - lo + SECTOR) {
                Some(cur) if cur == want => {}
                Some(cur) if cur.iter().all(|&b| b == 0xFF) => wiped.push(s),
                Some(cur) => {
                    let bits: u32 = cur.iter().zip(want).map(|(a, b)| (a ^ b).count_ones()).sum();
                    if bits <= MAX_LEAK_BITS {
                        say!("  {s:#07x}: {bits} bit(s) read differently than before the write. a weak cell, that's not from this write");
                    } else {
                        other.push(s);
                    }
                }
                None => other.push(s),
            }
        }
        if !wiped.is_empty() {
            say!("  sectors erased without being written: {}", join(wiped.iter().take(8).map(|s| format!("{s:#x}")), ", "));
            say!("one erase on this chip wipes more than 1 KiB. {older}");
            return Ok(6);
        }
        if !other.is_empty() {
            say!("  sectors that changed without being written: {}", join(other.iter().take(8).map(|s| format!("{s:#x}")), ", "));
            say!("{older}");
            return Ok(6);
        }
        say!("  the rest of the app is unchanged");
    }
    if !bad.is_empty() || !failed.is_empty() {
        if chip.verify_all.is_some() {
            say!("the sector didn't take. {older}");
        } else {
            say!("some sectors failed. Run the same command again, nothing is lost while the ISP block is alive.");
        }
        return Ok(5);
    }
    say!("done. The controller loads the new app at its next restart: wait up to 10 minutes or power the laptop off and on.");
    Ok(0)
}

pub fn ref_and_layout(path: &str) -> R<(Vec<u8>, Descriptor)> {
    let (r, kind) = load_image(path)?;
    match describe(&r, &format!("reference {path} ({kind})")) {
        Some(d) => Ok((r, d)),
        None => Err(die("reference layout not recognized, refusing to write.", 4)),
    }
}

/// "type YES to continue" unless --yes
pub fn confirm(yes: bool, text: &str) -> R<()> {
    if yes {
        return Ok(());
    }
    say!("{text}");
    match hooks::input("type YES to continue: ") {
        None => Err(Stop::Fail("EOFError".into())),
        Some(a) if a.trim() != "YES" => Err(die("cancelled", 1)),
        _ => Ok(()),
    }
}

/// home of the real user, also under sudo
pub fn user_home() -> String {
    if let Some(h) = hooks::home() {
        return h;
    }
    #[cfg(unix)]
    if let Ok(u) = std::env::var("SUDO_USER") {
        if let Ok(c) = std::ffi::CString::new(u) {
            let pw = unsafe { libc::getpwnam(c.as_ptr()) };
            if !pw.is_null() {
                let dir = unsafe { std::ffi::CStr::from_ptr((*pw).pw_dir) };
                return dir.to_string_lossy().into_owned();
            }
        }
    }
    #[cfg(windows)]
    let h = std::env::var("USERPROFILE");
    #[cfg(not(windows))]
    let h = std::env::var("HOME");
    h.unwrap_or_else(|_| "~".into())
}

/// a copy of the chip in the home folder, never over an older one
pub fn save_backup(img: &[u8]) -> R<String> {
    let name = format!("itefix-backup-{}", hooks::stamp());
    let home = std::path::PathBuf::from(user_home());
    let mut path = home.join(format!("{name}.bin"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = home.join(format!("{name}_{n}.bin"));
    }
    let p = path.to_string_lossy().into_owned();
    std::fs::write(&path, img).map_err(|e| Stop::Fail(format!("{p}: {e}")))?;
    #[cfg(unix)]
    if let Ok(uid) = std::env::var("SUDO_UID") {
        let gid = std::env::var("SUDO_GID").unwrap_or_else(|_| uid.clone());
        if let (Ok(u), Ok(g)) = (uid.parse::<u32>(), gid.parse::<u32>()) {
            let _ = std::os::unix::fs::chown(&path, Some(u), Some(g));
        }
    }
    Ok(p)
}

fn version_num(e: &Json) -> i64 {
    e.s("version").parse().unwrap_or(0)
}

/// a clean firmware for this chip from firmware/index.json on GitHub: same model, same version branch as
/// the chip, same slot table place, and the bootloader + ISP block of the file must match the chip (ASUS
/// changed the bootloader between some versions), newest first. official images without an ISP block
/// (GA503) are compared on the bootloader only, plan() checks the rest.
pub fn repo_dump_for(img: &[u8], model: Option<&str>, get: Get, slot: usize) -> (Option<Vec<u8>>, Option<Json>) {
    let index = match get(&format!("{FW_BASE}index.json")).and_then(|b| json::parse(&String::from_utf8_lossy(&b))) {
        Ok(j) => j,
        Err(e) => {
            say!("  could not download the firmware list ({e}). check the internet connection.");
            return (None, None);
        }
    };
    let models: BTreeSet<String> = index.arr().iter().map(|e| e.s("model").to_uppercase()).collect();
    let mut want = model.map(|m| m.to_uppercase()).filter(|m| models.contains(m));
    if want.is_none() {
        let dmi = hooks::model_name().to_uppercase();
        let tokens: BTreeSet<&str> = dmi.split(|c: char| !(c.is_ascii_uppercase() || c.is_ascii_digit())).collect();
        let mut by_len: Vec<&String> = models.iter().collect();
        by_len.sort_by(|a, b| b.len().cmp(&a.len()));
        want = by_len.into_iter().find(|m| tokens.contains(m.as_str())).cloned();
    }
    let Some(want) = want else { return (None, None) };
    let boot = sha256_hex(&img[..0x2000]);
    let field = if slot == 0 { "app_a" } else { "app_b" };
    let mut cands: Vec<&Json> = index
        .arr()
        .iter()
        .filter(|e| e.s("model").to_uppercase() == want && e.get(field).and_then(|v| v.str()).unwrap_or("OK") == "OK")
        .collect();
    let branches = chip_branches(img);
    let first = |e: &Json| e.s("version").chars().next().unwrap_or(' ');
    if branches.len() > 1 {
        say!("  your chip has firmware names from more than one branch (.{}xx), maybe a leaked bit in a name. not guessing.",
             join(branches.iter(), "xx, ."));
        return (None, None);
    }
    if !branches.is_empty() {
        let other: Vec<&Json> = cands.iter().copied().filter(|e| !branches.contains(&first(e))).collect();
        cands.retain(|e| branches.contains(&first(e)));
        if !other.is_empty() && cands.is_empty() {
            say!("  the repo has {want} only as {}, your chip runs .{}xx. that's another branch (most likely another keyboard variant), not using it",
                 join(other.iter().map(|e| format!(".{}", e.s("version"))), ", "), join(branches.iter(), "/"));
        }
    } else {
        cands.retain(|e| e.get("boot_sha256").and_then(|v| v.str()) == Some(boot.as_str()));
        if cands.iter().map(|e| first(e)).collect::<BTreeSet<char>>().len() > 1 {
            say!("  can't read which firmware branch your chip runs, and the repo has more than one. not guessing.");
            return (None, None);
        }
    }
    cands.sort_by_key(|e| (e.get("boot_sha256").and_then(|v| v.str()) != Some(boot.as_str()), -version_num(e)));
    let mine = find_descriptor(img);
    for entry in cands {
        say!("  trying {} firmware .{} ({}) ...", entry.s("model"), entry.s("version"), entry.s("source"));
        let data = match get(&format!("{FW_BASE}{}", entry.s("file"))) {
            Ok(d) => d,
            Err(e) => {
                say!("    download failed ({e})");
                continue;
            }
        };
        if sha256_hex(&data) != entry.s("sha256") {
            say!("    downloaded file is damaged (sha256 mismatch), skipping");
            continue;
        }
        let reference = load_image_bytes(&data);
        let theirs = find_descriptor(&reference);
        match (mine, theirs) {
            (Some(m), Some(t)) if m.offset == t.offset => {}
            _ => {
                say!("    its slot table is somewhere else than on your chip, skipping");
                continue;
            }
        }
        let mut prot: Vec<usize> = (0..0x2000).step_by(SECTOR).collect();
        if !isp_blank(&reference) {
            prot.extend((ISP_BLOCK.0..ISP_BLOCK.1).step_by(SECTOR));
        }
        let bad = prot.iter().any(|&o| matches!(leak_class(&img[o..o + SECTOR], &reference[o..o + SECTOR]), Some(Diff::Other(_))));
        if bad {
            say!("    its bootloader is a different build than the one on your chip, skipping");
            continue;
        }
        say!("    bootloader matches your chip, using this one");
        return (Some(data), Some(entry.clone()));
    }
    (None, None)
}

/// what the window shows about a repair
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub backup: Option<String>,
    /// model and version were read (they can still be None)
    pub described: bool,
    pub model: Option<String>,
    pub version: Option<String>,
    /// "layout" or "no-clean" before those refusals
    pub why: Option<&'static str>,
    /// (copy, "repo" | "local" | "fixed" | "own")
    pub jobs: Option<Vec<(char, &'static str)>>,
    /// the model of the file that gets written
    pub source_model: Option<String>,
    /// a download failed
    pub offline: bool,
}

impl Facts {
    /// the same keys the Python version filled in, for the tests
    pub fn to_json(&self) -> Json {
        let s = |v: &Option<String>| v.clone().map(Json::Str).unwrap_or(Json::Null);
        let mut kv = Vec::new();
        if self.described {
            kv.push(("model".to_string(), s(&self.model)));
            kv.push(("version".to_string(), s(&self.version)));
        }
        if let Some(w) = self.why {
            kv.push(("why".to_string(), Json::Str(w.into())));
        }
        if let Some(m) = &self.source_model {
            kv.push(("source_model".to_string(), Json::Str(m.clone())));
        }
        if let Some(j) = &self.jobs {
            kv.push(("jobs".to_string(), Json::Arr(j.iter().map(|(a, b)| Json::Arr(vec![Json::Str(a.to_string()), Json::Str(b.to_string())])).collect())));
        }
        if self.offline {
            kv.push(("offline".to_string(), Json::Bool(true)));
        }
        Json::Obj(kv)
    }
}

pub type Ask<'a> = &'a mut dyn FnMut(&str, &Facts) -> Option<String>;

/// backup, pick what to write, write it. progress(done, total) after every sector
pub fn run_fix(chip: &mut Chip, yes: bool, get: Get, backup: bool, ask: Ask, mut progress: Option<&mut dyn FnMut(usize, usize)>, facts: &mut Facts) -> R<i32> {
    say!("== step 1: reading your keyboard chip (nothing is written yet)");
    let img = chip.read_range(0, CHIP_SIZE)?;
    let again = chip.read_range(0, CHIP_SIZE)?;
    // the lowest value each byte showed. a leaked bit that sometimes still reads right is cleared here
    let mut low = img.clone();
    if img != again {
        let more = [chip.read_range(0, CHIP_SIZE)?, chip.read_range(0, CHIP_SIZE)?];
        let reads = [&img, &again, &more[0], &more[1]];
        let weak: Vec<usize> = (0..CHIP_SIZE).filter(|&k| reads.iter().any(|r| r[k] != img[k])).collect();
        say!("  the reads don't agree, some cells are really weak:");
        for &k in weak.iter().take(8) {
            let mut seen: Vec<u8> = Vec::new();
            for r in &reads {
                if !seen.contains(&r[k]) {
                    seen.push(r[k]);
                }
            }
            say!("    {k:#x}: {}", join(seen.iter().map(|v| format!("{v:02x}")), " / "));
        }
        if weak.len() > 8 {
            say!("    and {} more", weak.len() - 8);
        }
        for &k in &weak {
            low[k] = reads.iter().fold(0xFF, |acc, r| acc & r[k]);
        }
        say!("  using the first read.");
    }
    if backup {
        let p = save_backup(&img)?;
        say!("  backup saved: {p}  (keep it, it's a copy of your chip)");
        facts.backup = Some(p);
    }
    let Some(d) = describe(&img, "your chip") else {
        facts.why = Some("layout");
        if old_layout(&img).is_some() {
            return Err(die("fix doesn't work on this older chip, it has one app and no slot table. nothing was written. please open an issue with the text above and the backup: if the checksum is off by a bit, it can be found by hand and cleared with itefix clear.", 4));
        }
        return Err(die("this keyboard chip has a layout itefix doesn't know (for example ITE8259 on the 2025 Flow Z13). nothing was written. please open an issue with the text above.", 4));
    };
    let (model, version) = chip_firmware(&img);
    facts.described = true;
    facts.model = model.clone();
    facts.version = version.clone();

    say!("== step 2: choosing what to write");
    // every broken copy gets repaired if there is a clean one for it. the bootloaders differ: some start the
    // other copy when one is broken (GA402XZ #9, GU603VV #11), some stay stuck until A is whole again, even
    // with B fine and selected in the table (G713QR #4, ProArt P16 #3)
    let first = (d.select & 1) as usize;
    let order = [first, 1 - first];
    let state = [slot_state(&img, d.slots[0]), slot_state(&img, d.slots[1])];
    // (copy, what gets written, "repo" | "fixed" | "own")
    let mut jobs: Vec<(usize, Option<Vec<u8>>, &'static str)> = Vec::new();
    let mut missing = Vec::new();
    for &i in &order {
        if state[i] != "bad" {
            continue;
        }
        say!("  your app {} is damaged. looking for a clean one for {} in the repo ...", ab(i), model.as_deref().unwrap_or("your model"));
        let (data, entry) = repo_dump_for(&img, model.as_deref(), get, i);
        let (Some(data), Some(entry)) = (data, entry) else {
            // the official firmware may already be on this computer (ProArt P16: the ASUS driver keeps it)
            if let Some((path, reference)) = local_official(&img, &d, model.as_deref()) {
                say!("  found the official ASUS firmware for {} on this computer: {path}", model.as_deref().unwrap_or("?"));
                jobs.push((i, Some(reference), "local"));
                facts.source_model = model.clone();
                continue;
            }
            // no clean file, but a bit that reads differently can be the leak: if the lowest value of every
            // byte that flips makes the checksum exactly right, that is the firmware as it was
            let slot = d.slots[i];
            let flips = (slot.0..=slot.1).filter(|&k| low[k] != img[k]).count();
            if 0 < flips && flips <= 8 {
                let mut fixed = img.clone();
                fixed[slot.0..=slot.1].copy_from_slice(&low[slot.0..=slot.1]);
                if slot_ok(&fixed, slot).0 {
                    say!("  app {} can be repaired without a clean file: where the reads disagree, the lower value makes its checksum exactly right", ab(i));
                    jobs.push((i, Some(fixed), "fixed"));
                    continue;
                }
            }
            // no clean file, but a leak in empty space can be undone on the chip's own firmware
            if let Some(found) = lone_leaks(&img, d.slots[i]) {
                say!("  app {} can be repaired without a clean file: the damage is in empty space, where the firmware has only zeros", ab(i));
                let mut fixed = img.clone();
                for (at, byte, before, after) in &found {
                    say!("    {at:#x}: {byte:02x}, alone between {before} and {after} zero bytes");
                    fixed[*at] = 0;
                }
                say!("  clearing {} makes the checksum exactly right. your own app {} gets written back with {} cleared.",
                     if found.len() == 1 { "it" } else { "them" }, ab(i), if found.len() == 1 { "that bit" } else { "those bits" });
                jobs.push((i, Some(fixed), "fixed"));
                continue;
            }
            missing.push(i);
            continue;
        };
        let reference = load_image_bytes(&data);
        if find_descriptor(&reference).is_none() {
            return Err(die("the downloaded dump has an unknown layout, refusing.", 4));
        }
        if Some(entry.s("version")) != version.as_deref() {
            say!("  your chip has firmware .{}, this file is .{}. app {} will be written over.",
                 version.as_deref().unwrap_or("None"), entry.s("version"), ab(i));
        }
        jobs.push((i, Some(reference), "repo"));
        facts.source_model = Some(entry.s("model").to_string());
    }
    if jobs.is_empty() {
        let good: Vec<usize> = order.iter().copied().filter(|&i| state[i] == "ok").collect();
        if good.is_empty() {
            facts.why = Some("no-clean");
            let stop = die(format!("no clean dump for {} yet. nothing was written. open an issue on https://github.com/{REPO} with the text above, maybe someone can share one.",
                                   model.as_deref().unwrap_or("this model")), 4);
            if hooks::windows() {
                asus_tool_hint(&img, &d);
            }
            return Err(stop);
        }
        let i = good[0];
        if !missing.is_empty() {
            say!("  nothing clean in the repo for app {}. your own app {} is fine, writing that one fresh instead. on some laptops the chip stays stuck while one copy is broken (#3, #4), then this won't help: open an issue with the text above.",
                 join(missing.iter().map(|&k| ab(k)), ", "), ab(i));
        } else {
            say!("  your own firmware (app {}) is still readable and its checksum is fine. writing it back fresh, that's exactly what fixed the first laptop.", ab(i));
        }
        jobs = vec![(i, None, "own")];
    } else if !missing.is_empty() {
        say!("  app {} stays as it is, nothing clean for it in the repo.", join(missing.iter().map(|&k| ab(k)), ", "));
    }

    facts.jobs = Some(jobs.iter().map(|(i, _, kind)| (ab(*i), *kind)).collect());
    let mut plans = Vec::new();
    for (i, r, kind) in &jobs {
        chip.writable = slot_sectors(d.slots[*i]).into_iter().collect();
        let reference: &[u8] = r.as_deref().unwrap_or(&img);
        // only an official or repo file may differ from the chip by more than leaked bits
        plans.push((*i, plan(chip, reference, &d, &ab(*i).to_string(), matches!(*kind, "repo" | "local"))?));
    }
    let total: usize = plans.iter().map(|p| p.1.len()).sum();
    if !yes {
        say!("\nabout to rewrite app {} of the keyboard firmware ({total} small blocks, under a minute).", join(plans.iter().map(|p| ab(p.0)), " and "));
        say!("keep the laptop on the charger and don't close the lid.");
        match ask("type YES and press Enter to continue: ", facts) {
            None => return Err(Stop::Fail("EOFError".into())),
            Some(a) if a.trim() != "YES" => return Err(die("cancelled, nothing was written", 1)),
            _ => {}
        }
    }
    say!("== step 3: writing");
    let (mut done, mut rc) = (0, 0);
    for (k, (i, sectors)) in plans.iter().enumerate() {
        chip.writable = slot_sectors(d.slots[*i]).into_iter().collect();
        say!("  app {}", ab(*i));
        let reference: &[u8] = jobs[k].1.as_deref().unwrap_or(&img);
        rc = match progress.as_mut() {
            Some(p) => {
                let base = done;
                let mut f = |kk: usize, _n: usize| p(base + kk, total);
                write(chip, reference, sectors, Some(&mut f))?
            }
            None => write(chip, reference, sectors, None)?,
        };
        done += sectors.len();
        if rc != 0 {
            break;
        }
    }
    if rc == 0 {
        say!("\nDONE. now either wait up to 10 minutes, or shut the laptop down completely and turn it on again.");
        say!("if the keyboard works after that, it's fixed.");
        if let Some(m) = &model {
            if jobs.iter().all(|j| j.2 != "repo") {
                say!("if your model ({m}) is not in https://github.com/{REPO}/tree/main/firmware yet, please share your backup file there (open an issue, 'share a dump'). it helps the next person.");
            }
        }
    }
    Ok(rc)
}

/// "0x16900" or "0x16900:20" (address : bits to clear, both hex)
fn parse_spot(s: &str) -> Option<(usize, Option<u8>)> {
    let hex = |x: &str| {
        let x = x.trim();
        let x = x.strip_prefix("0x").or_else(|| x.strip_prefix("0X")).unwrap_or(x);
        if x.is_empty() {
            None
        } else {
            usize::from_str_radix(x, 16).ok()
        }
    };
    match s.split_once(':') {
        Some((a, b)) => Some((hex(a)?, Some(u8::try_from(hex(b)?).ok()?))),
        None => Some((hex(s)?, None)),
    }
}

/// `itefix clear`: clear leaked bits at the given addresses on the chip's own firmware. each copy that gets
/// touched must have a right checksum afterwards, then it goes through the same compare, YES and write as
/// refresh. which address is the leak is not something the checksum can prove: that comes from the issue
pub fn cmd_clear(spots: &[String], yes: bool) -> R<i32> {
    if cfg!(target_os = "linux") && hooks::euid() != 0 {
        return Err(die(format!("run it with sudo:  sudo itefix clear {}", spots.join(" ")), 1));
    }
    let mut want = Vec::new();
    for s in spots {
        match parse_spot(s) {
            Some(x) => want.push(x),
            None => return Err(die(format!("can't read '{s}' as an address. write it like 0x16900, or 0x16900:20 to say which bits"), 2)),
        }
    }
    let mut chip = Chip::open()?;
    say!("== reading your keyboard chip (nothing is written yet)");
    let img = chip.read_range(0, CHIP_SIZE)?;
    // the older ITE8291 (#19) has one app and no slot table: app A twice in the Descriptor, which only goes
    // to plan below with "A". its ISP block never had a write from itefix, so only the sectors with the
    // bits get erased, not the whole app, and the whole app is read back after
    let (d, old) = match describe(&img, "your chip") {
        Some(d) => (d, false),
        None => match old_layout(&img) {
            Some(s) => (Descriptor { offset: s.2, slots: [s, s], select: 0, chip_id: 0 }, true),
            None => return Err(die("this keyboard chip has a layout itefix doesn't know. nothing was written.", 4)),
        },
    };
    let apps = if old { &d.slots[..1] } else { &d.slots[..] };
    let slot_of = |a: usize| apps.iter().position(|s| s.0 <= a && a <= s.1);
    for &(a, _) in &want {
        if slot_of(a).is_none() {
            let what = if a >= CHIP_SIZE {
                if old { "is nowhere, this chip has 128 KiB, it ends at 0x1ffff" } else { "is nowhere, the chip ends at 0x3ffff" }
            } else if old && a >= CHIP_SIZE / 2 {
                "is in the second copy a read shows. this chip has 128 KiB, it ends at 0x1ffff"
            } else if a < 0x2000 {
                if old { "is in the boot code" } else { "is in the bootloader" }
            } else if (ISP_BLOCK.0..ISP_BLOCK.1).contains(&a) {
                "is in the ISP block"
            } else if old {
                "is outside the app"
            } else {
                "is in neither app A nor app B"
            };
            let only = if old { format!("the app ({:#x}-{:#x} on this chip)", apps[0].2, apps[0].1) } else { "app A or B".to_string() };
            return Err(die(format!("{a:#x} {what}. itefix only clears bits inside {only}. nothing was written."), 4));
        }
        // a sector that was erased and never programmed, from an earlier try that didn't finish: its bytes all
        // read FF, so the bit looks set and the checksum way off. say that, not "that's not the leak"
        let s = a / SECTOR * SECTOR;
        if old && img[s..s + SECTOR].iter().all(|&b| b == 0xFF) {
            return Err(die(format!("the 1 KiB at {s:#x} is empty, an earlier write there didn't finish. nothing was written. open an issue with this text and your first backup, it has what belongs there."), 4));
        }
    }
    // the bits, where not given: only when the copy has this one address and its checksum is off by one bit.
    // with more bits off, the person may have found only one of them, and a byte that also has the others
    // set for real would come out with a checksum that adds up and the wrong value
    let mut spots: Vec<(usize, u8)> = Vec::new();
    for &(a, bits) in &want {
        let bits = match bits {
            Some(b) => b,
            None => {
                let i = slot_of(a).unwrap();
                let (_, stored, calc) = slot_ok(&img, d.slots[i]);
                let extra = stored.wrapping_sub(calc);
                if extra == 0 {
                    return Err(die(format!("app {}'s checksum is already right, there's no leaked bit in it to clear. nothing was written.", ab(i)), 2));
                }
                let alone = want.iter().filter(|w| slot_of(w.0) == Some(i)).count() == 1;
                if !(alone && extra.count_ones() == 1 && extra < 0x100 && img[a] & extra as u8 != 0) {
                    let example: Vec<String> = want
                        .iter()
                        .map(|w| match w.1 {
                            Some(b) => format!("{:#x}:{b:02x}", w.0),
                            None => format!("{:#x}:??", w.0),
                        })
                        .collect();
                    return Err(die(format!("app {} sums {extra:#x} more than it should, that doesn't say which bits to clear at {a:#x}. write them after a colon, in hex:  itefix clear {}", ab(i), example.join(" ")), 2));
                }
                extra as u8
            }
        };
        if bits == 0 {
            return Err(die(format!("{a:#x}:00 has nothing to clear. nothing was written."), 2));
        }
        if img[a] & bits != bits {
            return Err(die(format!("at {a:#x} your chip has {:02x}, bits {bits:02x} are not set there. nothing was written.", img[a]), 4));
        }
        spots.push((a, bits));
    }
    say!("== clearing");
    let mut fixed = img.clone();
    let mut touched = BTreeSet::new();
    for &(a, bits) in &spots {
        fixed[a] &= !bits;
        let i = slot_of(a).unwrap();
        touched.insert(i);
        say!("  {a:#x}: {:02x} -> {:02x} (app {})", img[a], fixed[a], ab(i));
    }
    for &i in &touched {
        let (ok, stored, calc) = slot_ok(&fixed, d.slots[i]);
        if !ok {
            return Err(die(format!("after that, app {}'s checksum still doesn't add up (stored {stored:#06x}, calc {calc:#06x}). so that's not the leak, or not all of it. nothing was written.", ab(i)), 4));
        }
        say!("  app {}: checksum OK after clearing", ab(i));
    }
    let p = save_backup(&img)?;
    say!("  backup saved: {p}  (keep it, it's a copy of your chip)");
    let slots: String = touched.iter().map(|&i| ab(i)).collect();
    let with_bits = |s: &usize| spots.iter().any(|&(a, _)| (*s..*s + SECTOR).contains(&a));
    chip.writable = touched.iter().flat_map(|&i| slot_sectors(d.slots[i])).filter(|s| !old || with_bits(s)).collect();
    let mut sectors = plan(&mut chip, &fixed, &d, &slots, false)?;
    if old {
        sectors.retain(with_bits);
        say!("  older chip: only the sector(s) with the bits get erased and written, the rest of the app stays as it is");
    }
    let what = if old {
        format!("erase and rewrite {} KiB ({})", sectors.len(), join(sectors.iter().map(|s| format!("{s:#x}")), ", "))
    } else {
        format!("rewrite app {}", join(slots.chars(), " and "))
    };
    let n = if old { String::new() } else { format!(" ({} sectors)", sectors.len()) };
    confirm(yes, &format!("\nabout to {what} with those bits cleared{n}. Laptop on AC power, don't close the lid."))?;
    if old {
        chip.verify_all = Some((0x2000, ISP_BLOCK.0));
    }
    let rc = write(&mut chip, &fixed, &sectors, None)?;
    if rc == 0 {
        say!("\nDONE. now either wait up to 10 minutes, or shut the laptop down completely and turn it on again.");
        say!("if the keyboard works after that, it's fixed.");
    }
    Ok(rc)
}

/// the official firmware for this model that Windows keeps in the driver store, as a reference for this
/// chip: (path, image). the file name must name the model, the firmware inside must be the same model
/// and branch, and both copies must fit this chip's layout with right checksums
pub fn local_official(img: &[u8], d: &Descriptor, model: Option<&str>) -> Option<(String, Vec<u8>)> {
    let model = model?.to_uppercase();
    let want = format!("{}_REG.PAYLOAD.BIN", model);
    let mut found = Vec::new();
    let mut walk: Vec<(std::path::PathBuf, u32)> = hooks::local_dirs().into_iter().map(|d| (d.into(), 0)).collect();
    while let Some((dir, depth)) = walk.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                if depth < 2 {
                    walk.push((p, depth + 1));
                }
            } else if e.file_name().to_string_lossy().to_uppercase() == want {
                found.push(p);
            }
        }
    }
    found.sort();
    let branches = chip_branches(img);
    for p in found {
        let path = p.to_string_lossy().into_owned();
        let Some(flat) = std::fs::read(&p).ok().and_then(|data| cfu_payload(&data)) else {
            say!("  {path}: not a firmware file itefix can read, skipping");
            continue;
        };
        let (m, _) = chip_firmware(&flat);
        if m.as_deref().map(|x| x.to_uppercase()) != Some(model.clone()) {
            say!("  {path}: the firmware inside is for {}, skipping", m.as_deref().unwrap_or("an unknown model"));
            continue;
        }
        let theirs = chip_branches(&flat);
        if !branches.is_empty() && branches.is_disjoint(&theirs) {
            say!("  {path}: another firmware branch than your chip, skipping");
            continue;
        }
        match from_payload(img, d, &flat) {
            Some(r) => return Some((path, r)),
            None => say!("  {path}: doesn't fit your chip's layout or its checksums don't add up, skipping"),
        }
    }
    None
}

/// ASUS's own "ROG Keyboard Firmware Update" has firmware for some models the repo doesn't (#2, #5). in
/// update mode it can't ask the keyboard for its version and quits ("GetASUSDevice fail") unless the
/// version is in the registry. the version the chip runs, from the copy it boots first
fn asus_tool_hint(img: &[u8], d: &Descriptor) {
    let first = d.slots[(d.select & 1) as usize];
    let names = |lo: usize, hi: usize| -> Vec<String> {
        strings_at(&img[lo..hi], b"FGA").into_iter().map(|(_, n)| n.trim().to_string()).filter(|n| n.matches('.').count() == 2).collect()
    };
    let mut found = names(first.2, first.1 + 1);
    if found.is_empty() {
        found = names(0, CHIP_SIZE);
    }
    let Some(version) = found.first() else { return };
    say!("\none more thing to try: ASUS's own keyboard tool, \"ROG Keyboard Firmware Update\" from the support page of your model");
    say!("(look in the Windows 10 drivers too, that's where the keyboard hotfix was in #5). with the keyboard stuck like this it quits");
    say!("unless the firmware version is in the registry (#2). in PowerShell as administrator:");
    say!("    reg add \"HKLM\\SOFTWARE\\ASUS\\Nkey_info\" /v \"FW version\" /t REG_SZ /d \"{version}\" /f /reg:64");
    say!("then run the ASUS tool again.");
}
