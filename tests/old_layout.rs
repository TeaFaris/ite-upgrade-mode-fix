//! the older ITE8291 chips (GX531GW, issue #19): 128 KiB that a read shows twice, one app with its own
//! header at 0x2000 and no slot table. itefix only clears a leaked bit on them, nothing else writes there

use itefix::chip::Chip;
use itefix::cli;
use itefix::fix::{run_fix, Facts};
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop};
use itefix::sim::{SharedSim, SimChip};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const END: usize = 0x1BFFF;
const LEAK: (usize, u8) = (0x3ADF, 0x08);

/// a made-up chip with the layout of the #19 dump: vectors, the app header, code, a data block past the
/// end of the sum and the ISP block, all 128 KiB, then the same again
fn flash() -> Vec<u8> {
    let mut f = vec![0xFFu8; 0x20000];
    for i in (0..0x100).step_by(4) {
        f[i..i + 4].copy_from_slice(&[0x48, 0x00, 0x04, 0x00]);
    }
    f[0x8E..0x8E + 18].copy_from_slice(b"UUITE8291-Ver-1.00");
    f[0x1FE0..0x2000].copy_from_slice(b"829x BBK:I.01.00OEM  BBK:x.00.00");
    let mut x: u32 = 0x1234_5678;
    for b in &mut f[0x2040..=END] {
        x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
        *b = (x >> 16) as u8;
    }
    f[0x2002..0x2004].copy_from_slice(&[0, 0]);
    f[0x2004..0x2008].copy_from_slice(&0x2000u32.to_le_bytes());
    f[0x2008..0x200C].copy_from_slice(&(END as u32).to_le_bytes());
    f[0x200C..0x2040].fill(0);
    f[0x2010..0x2024].copy_from_slice(b"F0NK1100.GX531GW.201");
    f[0x1C000..0x1C400].fill(0x00);
    f[0x1C001] = 0x03;
    f[0x1E000..0x1E080].fill(0x5A);
    f[0x1E080..0x1E0A1].copy_from_slice(b"ITE8291-BBK-V0.11080-08-20161003F");
    f[LEAK.0] &= !LEAK.1;
    let sum: u64 = f[0x2002..=END].iter().map(|&b| b as u64).sum();
    f[0x2000..0x2002].copy_from_slice(&(sum as u16).wrapping_neg().to_be_bytes());
    f
}

fn read_twice(f: &[u8]) -> Vec<u8> {
    let mut img = f.to_vec();
    img.extend_from_slice(f);
    img
}

fn stuck() -> Vec<u8> {
    let mut f = flash();
    f[LEAK.0] |= LEAK.1;
    f
}

struct Run {
    rc: Result<i32, Stop>,
    flash: Vec<u8>,
    text: String,
    backups: usize,
    erased: Vec<usize>,
    programmed: Vec<usize>,
    /// what the backups in the home folder hold afterwards, oldest first
    saved: Vec<Vec<u8>>,
}

static RUNS: AtomicUsize = AtomicUsize::new(0);

/// `itefix <args>` against a simulated 128 KiB chip, `setup` changes how the simulator behaves
fn run(f: &[u8], setup: impl FnOnce(&mut SimChip), args: &[&str], answers: &[&str]) -> Run {
    run_with(f, setup, &[], args, answers)
}

/// the same, with these backups from earlier runs in the home folder, oldest first
fn run_with(f: &[u8], setup: impl FnOnce(&mut SimChip), backups: &[Vec<u8>], args: &[&str], answers: &[&str]) -> Run {
    let files: Vec<(String, Vec<u8>)> = backups.iter().enumerate().map(|(i, b)| (format!("itefix-backup-2026122{i}-100000.bin"), b.clone())).collect();
    run_files(f, setup, &files, args, answers)
}

/// the same, with these files in the home folder
fn run_files(f: &[u8], setup: impl FnOnce(&mut SimChip), files: &[(String, Vec<u8>)], args: &[&str], answers: &[&str]) -> Run {
    let backups = files;
    let tmp = std::env::temp_dir().join(format!("itefix-old-{}-{}", std::process::id(), RUNS.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    for (name, b) in backups {
        std::fs::write(tmp.join(name), b).unwrap();
    }
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let sim: SharedSim = SimChip::shared(f);
    sim.lock().size = Some(f.len());
    setup(&mut sim.lock());
    let s2 = sim.clone();
    let answers = Arc::new(Mutex::new(answers.iter().map(|a| a.to_string()).collect::<Vec<_>>()));
    let old = hooks::set(Hooks {
        no_sleep: true,
        stamp: Some("20261226-120000".into()),
        home: Some(tmp.to_string_lossy().into()),
        opener: Some(Arc::new(move || s2.transport())),
        euid: Some(0),
        input: Some(Arc::new(move |_: &str| {
            let mut a = answers.lock().unwrap();
            Some(if a.is_empty() { String::new() } else { a.remove(0) })
        })),
        ..Hooks::default()
    });
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let rc = cli::run(&args);
    hooks::set(old);
    out::capture(None);
    let s = sim.lock();
    let mut names: Vec<_> = std::fs::read_dir(&tmp).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    let saved: Vec<Vec<u8>> = names.iter().map(|p| std::fs::read(p).unwrap()).collect();
    let backups = saved.len() - backups.len();
    let _ = std::fs::remove_dir_all(&tmp);
    let t = text.borrow().clone();
    Run { rc, flash: s.mem.clone(), text: t, backups, erased: s.erased.clone(), programmed: s.programmed.clone(), saved }
}

fn said(f: impl FnOnce()) -> String {
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    f();
    out::capture(None);
    let t = text.borrow().clone();
    t
}

#[test]
fn the_older_layout_is_found_on_a_128k_chip_with_its_header() {
    let img = read_twice(&stuck());
    assert_eq!(old_layout(&img), Some((0x2002, END, 0x2000)));
    assert_eq!(find_descriptor(&img), None, "it has no slot table, so fix and the rest still don't know it");
}

#[test]
fn the_older_layout_wants_the_second_copy_the_header_and_the_isp_block() {
    let f = stuck();
    let mut halves = read_twice(&f);
    halves[0x20000..0x40000].copy_from_slice(&load_image("firmware/GA401QM/FGA01200.GA401QM.005.bin").unwrap().0[0x20000..]);
    assert_eq!(old_layout(&halves), None, "a real 256 KiB chip has different halves");
    let mut start = f.clone();
    start[0x2005] = 0x30;
    assert_eq!(old_layout(&read_twice(&start)), None, "start must be 0x2000");
    let mut end = f.clone();
    end[0x2008..0x200C].copy_from_slice(&0x1E000u32.to_le_bytes());
    assert_eq!(old_layout(&read_twice(&end)), None, "the app can't run into the ISP block");
    let mut isp = f.clone();
    isp[0x1E080..0x1E0A1].fill(0xFF);
    assert_eq!(old_layout(&read_twice(&isp)), None, "the ISP block must be the ITE8291 one");
}

#[test]
fn a_weak_bit_that_reads_differently_in_the_two_halves_doesnt_hide_the_layout() {
    let mut img = read_twice(&stuck());
    img[0x29000] |= 0x40;
    img[0x9001] |= 0x01;
    assert_eq!(old_layout(&img), Some((0x2002, END, 0x2000)));
}

#[test]
fn a_128k_file_from_another_tool_is_the_older_layout_too() {
    let img = load_image_bytes(&stuck());
    assert_eq!(img.len(), CHIP_SIZE, "padded with FF");
    assert_eq!(old_layout(&img), Some((0x2002, END, 0x2000)));
}

#[test]
fn no_file_in_the_repo_looks_like_the_older_layout() {
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if !p.extension().is_some_and(|x| x == "md" || x == "json") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(std::path::Path::new("firmware"), &mut files);
    assert!(files.len() > 100, "{} files", files.len());
    for p in files {
        assert_eq!(old_layout(&load_image(p.to_str().unwrap()).unwrap().0), None, "{}", p.display());
    }
}

#[test]
fn info_shows_the_older_layout_and_what_the_checksum_is_off_by() {
    let img = read_twice(&stuck());
    let t = said(|| assert_eq!(describe(&img, "your chip"), None));
    assert!(t.contains("firmware   : F0NK1100.GX531GW.201"), "{t}");
    assert!(t.contains("older ITE8291 layout"), "{t}");
    assert!(t.contains("app A      : 0x02000-0x1bfff  checksum BAD"), "{t}");
    assert!(t.contains("sums 0x8 more than it should"), "{t}");
    assert!(t.contains("itefix clear"), "{t}");
    assert!(!t.contains("itefix will not write to this chip"), "{t}");
}

#[test]
fn clear_on_the_older_chip_erases_and_writes_only_the_sector_with_the_bit() {
    let r = run(&stuck(), |_| {}, &["clear", "0x3adf:08"], &["YES"]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert_eq!(r.erased, vec![0x3800], "{}", r.text);
    assert_eq!(r.programmed, vec![0x3800], "{}", r.text);
    assert_eq!(r.backups, 1, "a backup comes first");
    let (was, is) = (stuck()[LEAK.0], flash()[LEAK.0]);
    assert!(r.text.contains(&format!("0x3adf: {was:02x} -> {is:02x}")), "{}", r.text);
    assert!(r.text.contains("app A: checksum OK after clearing"), "{}", r.text);
    assert!(r.text.contains("the rest of the app is unchanged"), "{}", r.text);
    assert!(r.text.contains("about to erase and rewrite 1 KiB (0x3800)"), "{}", r.text);
    assert!(!r.text.contains("sectors)"), "{}", r.text);
}

#[test]
fn clear_on_the_older_chip_with_bits_in_two_sectors_one_of_them_the_header_sector() {
    let clean = flash();
    let unset = |b: u8| (0..8).map(|i| 1u8 << i).find(|m| b & m == 0).unwrap();
    let (b1, b2) = (unset(clean[0x2100]), unset(clean[0x9001]));
    let mut f = clean.clone();
    f[0x2100] |= b1;
    f[0x9001] |= b2;
    let r = run(&f, |_| {}, &["clear", &format!("0x2100:{b1:02x}"), &format!("0x9001:{b2:02x}"), "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == clean, "{}", r.text);
    assert_eq!(r.erased, vec![0x2000, 0x9000], "{}", r.text);
}

#[test]
fn a_sector_that_didnt_take_on_the_older_chip_is_finished_by_running_it_again() {
    let r = run(&stuck(), |s| s.flaky = Some(0x3800), &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Ok(5)), "{}", r.text);
    assert!(r.text.contains("run the same command again"), "{}", r.text);
    // run again, with the backup that first run saved: it finishes the job
    let again = run_with(&r.flash, |_| {}, &r.saved, &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(again.rc.as_ref().ok(), Some(&0), "{}", again.text);
    assert!(again.flash == flash(), "{}", again.text);
    // without any backup it says what happened instead of "that's not the leak"
    let alone = run(&r.flash, |_| {}, &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(alone.rc, Err(Stop::Exit(4))), "{}", alone.text);
    assert!(alone.text.contains("0x3800 is empty"), "{}", alone.text);
    assert!(!alone.text.contains("not the leak"), "{}", alone.text);
    assert!(alone.erased.is_empty(), "{}", alone.text);
}

#[test]
fn a_cell_that_leaks_elsewhere_during_the_write_is_not_taken_for_a_wide_erase() {
    let bit = (0..8).map(|i| 1u8 << i).find(|m| flash()[0x9001] & m == 0).unwrap();
    let r = run(&stuck(), |s| s.leak_on_program = Some((0x9001, bit)), &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.text.contains("0x09000: 1 bit(s) read differently"), "{}", r.text);
    assert!(!r.text.contains("wipes more than"), "{}", r.text);
    assert!(r.text.contains("DONE"), "{}", r.text);
}

#[test]
fn clear_on_the_older_chip_finds_the_bit_when_the_checksum_says_which() {
    let r = run(&stuck(), |_| {}, &["clear", "3adf", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
}

#[test]
fn clear_on_the_older_chip_stays_inside_the_app() {
    let f = stuck();
    for (spot, what) in [
        ("0x1c001:01", "0x1c001 is outside the app. itefix only clears bits inside the app (0x2000-0x1bfff on this chip)"),
        ("0x2001:01", "0x2001 is outside the app"),
        ("0x23adf:08", "128 KiB"),
        ("0x1e080:01", "is in the ISP block"),
        ("0x8e:01", "is in the boot code"),
        ("0x50000:01", "is nowhere"),
    ] {
        let r = run(&f, |_| {}, &["clear", spot, "-y"], &[]);
        assert!(matches!(r.rc, Err(Stop::Exit(4))), "{spot}: {}", r.text);
        assert!(r.text.contains(what), "{spot}: {}", r.text);
        assert!(r.erased.is_empty() && r.flash == f, "{spot}: nothing written");
    }
}

#[test]
fn a_wide_erase_on_the_older_chip_is_put_back_in_the_same_run() {
    for (erase, what) in [(0x800, "2 KiB"), (0x1000, "4 KiB"), (0x2000, "8 KiB, the app header too")] {
        let r = run(&stuck(), |s| s.erase_size = erase, &["clear", "0x3adf:08", "-y"], &[]);
        assert_eq!(r.rc.as_ref().ok(), Some(&0), "{what}: {}", r.text);
        assert!(r.flash == flash(), "{what}: {}", r.text);
        assert_eq!(r.erased, vec![0x3800], "{what}: nothing is erased a second time: {}", r.text);
        assert!(r.text.contains("wipes more than 1 KiB"), "{what}: {}", r.text);
        assert!(r.text.contains("put back, all of them read back right"), "{what}: {}", r.text);
        assert!(r.text.contains("DONE"), "{what}: {}", r.text);
    }
}

#[test]
fn a_16k_erase_that_takes_the_boot_code_is_put_back_before_the_chip_resets() {
    let r = run(&stuck(), |s| s.erase_size = 0x4000, &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert_eq!(r.erased, vec![0x3800], "{}", r.text);
    assert!(r.text.contains("boot code"), "{}", r.text);
}

#[test]
fn an_erase_that_takes_the_isp_block_stops_there() {
    let r = run(&stuck(), |s| s.erase_size = 0x20000, &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Ok(6)), "{}", r.text);
    assert!(r.text.contains("Do not power off"), "{}", r.text);
    assert_eq!(r.programmed, vec![0x3800], "nothing put back without the ISP block: {}", r.text);
}

#[test]
fn a_clear_cut_off_after_the_erase_is_finished_from_the_backup() {
    let mut half = stuck();
    half[0x3800..0x3C00].fill(0xFF);
    let r = run_with(&half, |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert!(r.erased.is_empty(), "a blank sector is only programmed: {}", r.text);
    assert_eq!(r.programmed, vec![0x3800], "{}", r.text);
    assert!(r.text.contains("itefix-backup-20261220-100000.bin"), "{}", r.text);
}

#[test]
fn a_clear_cut_off_halfway_through_programming_is_finished_from_the_backup() {
    let mut half = stuck();
    half[0x3800..0x3B00].copy_from_slice(&flash()[0x3800..0x3B00]);
    half[0x3B00..0x3C00].fill(0xFF);
    assert!(half[0x3800..0x3B00] != stuck()[0x3800..0x3B00], "the cleared bit is in the programmed part");
    let r = run_with(&half, |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert_eq!(r.erased, vec![0x3800], "a half written sector is erased and written again: {}", r.text);
}

#[test]
fn neighbours_an_earlier_run_left_blank_are_put_back_from_the_backup() {
    let mut f = flash();
    for s in [0x3000, 0x3400, 0x3C00] {
        f[s..s + SECTOR].fill(0xFF);
    }
    let r = run_with(&f, |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert!(r.erased.is_empty(), "{}", r.text);
    assert_eq!(r.programmed, vec![0x3000, 0x3400, 0x3C00], "{}", r.text);
}

#[test]
fn a_backup_that_doesnt_fit_the_chip_is_not_used() {
    let mut half = stuck();
    half[0x3800..0x3C00].fill(0xFF);
    let mut other = stuck();
    other[0x5000..0x5010].copy_from_slice(&[0u8; 16]);
    other[0x9000..0x9010].fill(0x00);
    let r = run_with(&half, |_| {}, &[read_twice(&other)], &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Err(Stop::Exit(4))), "{}", r.text);
    assert!(r.text.contains("0x3800 is empty"), "{}", r.text);
    assert!(r.programmed.is_empty() && r.erased.is_empty(), "{}", r.text);
}

#[test]
fn putting_a_sector_back_is_only_for_blank_sectors_of_the_older_chip() {
    let f = stuck();
    let sim = SimChip::shared(&f);
    sim.lock().size = Some(f.len());
    let mut chip = Chip::new(sim.transport());
    let back = f[0x5000..0x5400].to_vec();
    sim.lock().mem[0x5000..0x5400].fill(0xFF);
    assert!(chip.fill(0x5000, &back).is_err(), "not on a chip that isn't the older one");
    chip.verify_all = Some((0x2000, ISP_BLOCK.0));
    assert_eq!(chip.fill(0x3800, &[0xFF; SECTOR]).ok(), Some(false), "not over a bit that's cleared");
    assert!(sim.lock().programmed.is_empty());
    assert!(chip.fill(0x1E000, &back).is_err(), "never the ISP block");
    assert!(chip.fill(0x20000, &back).is_err(), "never the second copy");
    assert_eq!(chip.fill(0x5000, &back).ok(), Some(true));
    assert!(sim.lock().mem == f && sim.lock().erased.is_empty());
    chip.writable.insert(0x20000);
    assert!(chip.write_sector(0x20000, &back).is_err(), "normal writes stay inside the app range too");
}

#[test]
fn fix_still_doesnt_write_to_the_older_chip_and_says_what_can() {
    let f = stuck();
    let sim = SimChip::shared(&f);
    sim.lock().size = Some(f.len());
    let offline = |_: &str| -> Result<Vec<u8>, String> { Err("no network".into()) };
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    let old = hooks::set(Hooks { no_sleep: true, windows: Some(false), local_dirs: Some(vec![]), ..Hooks::default() });
    let mut rc = None;
    let t = said(|| rc = Some(run_fix(&mut Chip::new(sim.transport()), true, &offline, false, &mut ask, None, &mut Facts::default())));
    hooks::set(old);
    assert!(matches!(rc, Some(Err(Stop::Exit(4)))), "{t}");
    let err = t.lines().find(|l| l.starts_with("error:")).unwrap_or_default();
    assert!(err.contains("itefix clear") && err.contains("issue"), "the error itself says what's left: {t}");
    assert!(!err.contains("no clean firmware"), "a clean dump wouldn't make fix work here: {t}");
    assert!(!t.contains("a layout itefix doesn't know"), "{t}");
    assert!(sim.lock().erased.is_empty(), "{t}");
}

#[test]
fn a_run_cut_off_after_an_erase_that_took_the_header_is_finished_from_the_backup() {
    // the header sector at 0x2000 is what says it's the older chip, the backup still has it
    for (lo, what) in [(0x2000, "8 KiB, the header"), (0x0, "16 KiB, the boot code too")] {
        let mut f = stuck();
        f[lo..0x4000].fill(0xFF);
        let r = run_with(&read_twice(&f)[..0x20000], |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
        assert_eq!(r.rc.as_ref().ok(), Some(&0), "{what}: {}", r.text);
        assert!(r.flash == flash(), "{what}: {}", r.text);
        assert!(r.erased.is_empty(), "{what}: {}", r.text);
        let blank: Vec<usize> = (lo..0x4000).step_by(SECTOR).filter(|&s| flash()[s..s + SECTOR].iter().any(|&b| b != 0xFF)).collect();
        assert_eq!(r.programmed, blank, "{what}: {}", r.text);
    }
}

#[test]
fn a_rerun_with_a_wide_erase_erases_first_and_puts_the_rest_back_after() {
    // review C1: a 16 KiB erase unit, and the earlier run was cut off while programming 0x3800
    let mut f = stuck();
    f[0x0..0x3800].fill(0xFF);
    f[0x3800..0x3B00].copy_from_slice(&flash()[0x3800..0x3B00]);
    f[0x3B00..0x4000].fill(0xFF);
    let r = run_with(&f, |s| s.erase_size = 0x4000, &[read_twice(&stuck())], &["clear", "0x3adf:08"], &["YES"]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert_eq!(r.erased, vec![0x3800], "{}", r.text);
    assert!(r.text.contains("half written, the boot code among them, without erasing"), "the confirm says the boot code gets written: {}", r.text);
}

#[test]
fn a_put_back_cut_off_halfway_is_finished_on_the_next_run() {
    // review I1: boot code sector 0x0 half programmed by a put back that was cut off
    let mut f = flash();
    f[0x0..0x4000].fill(0xFF);
    f[0x3800..0x3C00].copy_from_slice(&flash()[0x3800..0x3C00]);
    f[0x0..0x80].copy_from_slice(&flash()[0x0..0x80]);
    let r = run_with(&f, |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "boot: {}", r.text);
    assert!(r.flash == flash(), "boot: {}", r.text);
    assert!(r.erased.is_empty(), "the boot code is never erased: {}", r.text);
    // and an app sector next to it, half programmed: that one is erased and written
    let mut f = flash();
    f[0x3E00..0x4000].fill(0xFF);
    let r = run_with(&f, |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "app: {}", r.text);
    assert!(r.flash == flash(), "app: {}", r.text);
    assert_eq!(r.erased, vec![0x3C00], "app: {}", r.text);
}

#[test]
fn a_newer_backup_of_a_half_written_chip_is_passed_over() {
    // review I2: the GUI saved a backup while 0x3800 was half programmed, then another try erased it again
    let mut h = stuck();
    h[0x3A00..0x3C00].fill(0xFF);
    let mut chip = stuck();
    chip[0x3800..0x3C00].fill(0xFF);
    let r = run_with(&chip, |_| {}, &[read_twice(&stuck()), read_twice(&h)], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.flash == flash(), "{}", r.text);
    assert!(r.text.contains("itefix-backup-20261220-100000.bin"), "{}", r.text);
}

#[test]
fn a_weak_bit_elsewhere_doesnt_keep_the_backup_from_being_used() {
    // review I3: a cell at 0x9001 that reads set every other time
    let mut chip = stuck();
    chip[0x3800..0x3C00].fill(0xFF);
    let bit = (0..8).map(|i| 1u8 << i).find(|b| stuck()[0x9001] & b == 0).unwrap();
    let r = run_with(&chip, |s| s.weak.push((0x9001, bit, 0)), &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert_eq!(r.programmed, vec![0x3800], "the sector with the weak cell isn't written: {}", r.text);
}

#[test]
fn a_backup_with_a_fine_chip_changes_nothing_about_a_normal_clear() {
    let r = run_with(&stuck(), |_| {}, &[read_twice(&stuck())], &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(!r.text.contains("didn't finish"), "{}", r.text);
    assert_eq!(r.backups, 1, "a new backup is saved: {}", r.text);
    assert_eq!(r.erased, vec![0x3800], "{}", r.text);
}

#[test]
fn backups_are_taken_newest_first_with_10_after_2() {
    // review minor 6: itefix-backup-..._10.bin is newer than ..._2.bin
    let mut chip = stuck();
    chip[0x3800..0x3C00].fill(0xFF);
    let files: Vec<(String, Vec<u8>)> = ["_2", "_10"].iter().map(|k| (format!("itefix-backup-20261226-120000{k}.bin"), read_twice(&stuck()))).collect();
    let r = run_files(&chip, |_| {}, &files, &["clear", "0x3adf:08", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.text.contains("120000_10.bin"), "{}", r.text);
}

#[test]
fn a_blank_boot_code_without_a_backup_is_not_written_over() {
    let mut chip = stuck();
    chip[0x0..0x400].fill(0xFF);
    let r = run(&chip, |_| {}, &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Err(Stop::Exit(4))), "{}", r.text);
    assert!(r.text.contains("boot code at 0x0 reads blank") && r.text.contains("Do not power off"), "{}", r.text);
    assert!(r.erased.is_empty() && r.programmed.is_empty(), "{}", r.text);
}
