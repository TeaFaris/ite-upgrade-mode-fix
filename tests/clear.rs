//! `itefix clear ADDR[:BITS]`: clears leaked bits on the chip's own firmware, the one command I give
//! people once the bit is found, instead of a patch script and `refresh --ref`

use itefix::cli;
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop};
use itefix::sim::{SharedSim, SimChip};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

fn load(name: &str) -> Vec<u8> {
    load_image(&format!("firmware/{name}")).unwrap().0
}

struct Run {
    rc: Result<i32, Stop>,
    chip: Vec<u8>,
    text: String,
    backups: usize,
    writes: usize,
}

/// `itefix <args>` against a simulated chip, `answers` typed at the YES prompt
fn run(img: &[u8], args: &[&str], answers: &[&str]) -> Run {
    let tmp = std::env::temp_dir().join(format!("itefix-clear-{}-{}", std::process::id(), args.join("_").replace(['/', ':'], "-")));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let sim: SharedSim = SimChip::shared(img);
    let s2 = sim.clone();
    let answers = Arc::new(Mutex::new(answers.iter().map(|a| a.to_string()).collect::<Vec<_>>()));
    let old = hooks::set(Hooks {
        no_sleep: true,
        stamp: Some("20261218-120000".into()),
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
    Run { rc, chip: s.mem.clone(), text: t, backups, writes: s.programmed.len() }
}

fn ga401qm() -> (Vec<u8>, Vec<u8>) {
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let mut stuck = clean.clone();
    stuck[0x16900] |= 0x20;
    (clean, stuck)
}

#[test]
fn clear_with_the_bit_given_repairs_the_copy_after_yes() {
    let (clean, stuck) = ga401qm();
    let r = run(&stuck, &["clear", "0x16900:20"], &["YES"]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.chip == clean, "{}", r.text);
    assert_eq!(r.backups, 1, "a backup comes first");
    assert!(r.text.contains("0x16900: 20 -> 00"), "{}", r.text);
}

#[test]
fn clear_finds_the_bit_itself_when_the_checksum_says_which() {
    let (clean, stuck) = ga401qm();
    let r = run(&stuck, &["clear", "16900", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.chip == clean);
}

#[test]
fn clear_refuses_and_writes_nothing() {
    let (_, stuck) = ga401qm();
    let code = (0x9000..0x10000).find(|&i| stuck[i] & 0x01 != 0).unwrap();
    let cases: Vec<(Vec<u8>, Vec<String>, &str)> = vec![
        (stuck.clone(), vec!["0x16900:10".into()], "not set"),            // that bit isn't set there
        (stuck.clone(), vec!["0x1000:01".into()], "bootloader"),          // not inside a copy
        (stuck.clone(), vec!["0x16901:00".into()], "nothing to clear"),   // no bits
        (stuck.clone(), vec!["0x16900:20".into(), format!("{code:#x}:01")], "checksum"), // too much cleared
        (stuck.clone(), vec!["0x1g900".into()], "address"),               // typo
        (stuck.clone(), vec!["0x16900:30".into()], "not set"),            // 0x10 isn't set
    ];
    for (img, spots, why) in cases {
        let mut args = vec!["clear"];
        args.extend(spots.iter().map(|s| s.as_str()));
        args.push("-y");
        let r = run(&img, &args, &[]);
        assert!(matches!(r.rc, Err(Stop::Exit(_))), "{spots:?}: {}", r.text);
        assert!(r.chip == img && r.writes == 0, "{spots:?}");
        assert!(r.text.to_lowercase().contains(why), "{spots:?} should say {why}: {}", r.text);
    }
}

#[test]
fn clear_without_yes_typed_writes_nothing() {
    let (_, stuck) = ga401qm();
    let r = run(&stuck, &["clear", "0x16900"], &["no"]);
    assert!(matches!(r.rc, Err(Stop::Exit(1))), "{}", r.text);
    assert!(r.chip == stuck && r.writes == 0);
}

#[test]
fn clear_needs_the_bits_when_the_checksum_cant_tell() {
    // two leaks in one copy: which bit is where can't be read from the checksum
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let mut stuck = clean.clone();
    stuck[0x16900] |= 0x20;
    stuck[0x18000] |= 0x02;
    let r = run(&stuck, &["clear", "0x16900", "0x18000", "-y"], &[]);
    assert!(matches!(r.rc, Err(Stop::Exit(_))) && r.chip == stuck, "{}", r.text);
    // the example leaves the bits for the person to fill in: the byte's value is not the leak
    assert!(r.text.contains("itefix clear 0x16900:?? 0x18000:??"), "should show how to write it: {}", r.text);
    let r = run(&stuck, &["clear", "0x16900:20", "0x18000:02", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.chip == clean);
}

#[test]
fn clear_wants_the_bits_when_more_than_one_leaked() {
    // the checksum off by 0x12 at one address: maybe both bits are there, maybe one is elsewhere and this
    // byte has the other set for real. clearing both would add up and be wrong, so the person says which
    let clean = load("GX650PZ/FGA01400.GX650PZ.304.bin");
    let mut stuck = clean.clone();
    stuck[0x1038D] |= 0x12;
    let r = run(&stuck, &["clear", "0x1038d", "-y"], &[]);
    assert!(matches!(r.rc, Err(Stop::Exit(_))) && r.writes == 0, "{}", r.text);
    assert!(r.text.contains("sums 0x12 more") && r.text.contains("itefix clear 0x1038d:??") && !r.text.contains(":5b"), "{}", r.text);
    let r = run(&stuck, &["clear", "0x1038d:12", "-y"], &[]);
    assert_eq!(r.rc.as_ref().ok(), Some(&0), "{}", r.text);
    assert!(r.chip == clean && r.text.contains("0x1038d: 5b -> 49"), "{}", r.text);
}

#[test]
fn clear_says_so_when_the_copy_is_fine_already() {
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let at = (0x9000..0x10000).find(|&i| clean[i] & 0x01 != 0).unwrap();
    let r = run(&clean, &["clear", &format!("{at:#x}"), "-y"], &[]);
    assert!(matches!(r.rc, Err(Stop::Exit(_))) && r.writes == 0, "{}", r.text);
    assert!(r.text.contains("app A's checksum is already right"), "{}", r.text);
}
