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
}

static RUNS: AtomicUsize = AtomicUsize::new(0);

/// `itefix <args>` against a simulated 128 KiB chip, `setup` changes how the simulator behaves
fn run(f: &[u8], setup: impl FnOnce(&mut SimChip), args: &[&str], answers: &[&str]) -> Run {
    let tmp = std::env::temp_dir().join(format!("itefix-old-{}-{}", std::process::id(), RUNS.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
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
    let backups = std::fs::read_dir(&tmp).unwrap().count();
    let _ = std::fs::remove_dir_all(&tmp);
    let t = text.borrow().clone();
    Run { rc, flash: s.mem.clone(), text: t, backups, erased: s.erased.clone(), programmed: s.programmed.clone() }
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
fn a_sector_that_didnt_take_on_the_older_chip_says_not_to_run_it_again() {
    let r = run(&stuck(), |s| s.flaky = Some(0x3800), &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Ok(5)), "{}", r.text);
    assert!(!r.text.contains("Run the same command again"), "{}", r.text);
    assert!(r.text.contains("don't run clear again"), "{}", r.text);
    // and if it's run again anyway, it says what happened instead of "that's not the leak"
    let again = run(&r.flash, |_| {}, &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(again.rc, Err(Stop::Exit(4))), "{}", again.text);
    assert!(again.text.contains("0x3800 is empty"), "{}", again.text);
    assert!(!again.text.contains("not the leak"), "{}", again.text);
    assert!(again.erased.is_empty(), "{}", again.text);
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
fn clear_on_the_older_chip_stops_when_one_erase_wipes_more_than_a_sector() {
    let r = run(&stuck(), |s| s.erase_size = 0x1000, &["clear", "0x3adf:08", "-y"], &[]);
    assert!(matches!(r.rc, Ok(6)), "{}", r.text);
    assert!(r.text.contains("0x3000"), "the wiped sectors are named: {}", r.text);
    assert!(r.text.contains("wipes more than 1 KiB"), "{}", r.text);
    assert!(r.text.contains("don't run clear again"), "{}", r.text);
    assert!(!r.text.contains("DONE") && !r.text.contains("done."), "{}", r.text);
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
