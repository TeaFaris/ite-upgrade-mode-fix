//! a leaked bit in empty space gets repaired without a clean dump of the model. checked on the real
//! firmware files in firmware/: the leaks people had, and random leaks in every file

use itefix::chip::Chip;
use itefix::fix::{run_fix, Facts};
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop, Stream};
use itefix::sim::SimChip;
use std::cell::RefCell;
use std::rc::Rc;

/// every file in firmware/ that loads as a chip image, with its name
fn files() -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &str, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(p.to_str().unwrap(), out);
            } else {
                out.push(p.to_str().unwrap().to_string());
            }
        }
    }
    let mut names = Vec::new();
    walk("firmware", &mut names);
    names.sort();
    names
        .into_iter()
        .filter(|n| !n.ends_with(".md") && !n.ends_with(".json"))
        .filter_map(|n| load_image(&n).ok().map(|(img, _)| (n, img)))
        .collect()
}

fn load(name: &str) -> Vec<u8> {
    load_image(&format!("firmware/{name}")).unwrap().0
}

/// zeros right before and right after `at`, inside the slot. written here on its own, not taken from
/// the code under test
fn zeros_around(img: &[u8], slot: Slot, at: usize) -> (usize, usize) {
    let (start, end, _) = slot;
    let before = (start..at).rev().take_while(|&i| img[i] == 0).count();
    let after = (at + 1..=end).take_while(|&i| img[i] == 0).count();
    (before, after)
}

fn slot_of(img: &[u8], at: usize) -> Slot {
    let d = find_descriptor(img).unwrap();
    *d.slots.iter().find(|s| s.0 <= at && at <= s.1).unwrap()
}

#[test]
fn the_leaks_people_had_in_empty_space_are_found_the_ones_in_code_are_not() {
    // (file, leak, bit, in empty space)
    let cases = [
        ("GA401QM/FGA01200.GA401QM.005.bin", 0x16900, 0x20, true),  // #16
        ("GU603ZM/FGA01300.GU603ZM.404.bin", 0x1918E, 0x04, true),  // #13
        ("GA402XZ/FGA00000.GA402XZ.019.bin", 0x36C19, 0x20, true),  // #9
        ("GU603VV/FGA00000.GU603VV.419.bin", 0x272FF, 0x20, false), // #11, a register number in code
        ("GX650PZ/FGA01400.GX650PZ.304.bin", 0x1038D, 0x10, false), // #14, an address in code
    ];
    for (name, at, bit, empty) in cases {
        let mut img = load(name);
        assert_eq!(img[at] & bit, 0, "{name}");
        img[at] |= bit;
        let slot = slot_of(&img, at);
        let got = lone_leaks(&img, slot);
        if empty {
            let (before, after) = zeros_around(&img, slot, at);
            assert_eq!(got, Some(vec![(at, bit, before, after)]), "{name}");
        } else {
            assert_eq!(got, None, "{name}");
        }
    }
}

#[test]
fn a_random_leak_is_found_exactly_where_it_is_or_not_at_all() {
    let mut x: u64 = 0x1D7FF_16900;
    let mut rnd = move |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    let (mut found, mut refused, mut empty_slots) = (0, 0, 0);
    for (name, img) in files() {
        let Some(d) = find_descriptor(&img) else { continue };
        for slot in d.slots {
            if slot_state(&img, slot) != "ok" {
                continue;
            }
            // a clean copy has no lone bytes in its empty space, so nothing to confuse a leak with. counted
            // here byte by byte, not with the code under test (that one stops early on a fine checksum)
            let lone = (slot.0..=slot.1).filter(|&i| img[i] != 0 && {
                let (b, a) = zeros_around(&img, slot, i);
                b >= LONE_RUN && a >= LONE_RUN
            });
            assert_eq!(lone.collect::<Vec<_>>(), Vec::<usize>::new(), "{name}");
            empty_slots += 1;
            for _ in 0..40 {
                let at = slot.0 + rnd(slot.1 - slot.0 + 1);
                let clear: Vec<u8> = (0..8).map(|k| 1u8 << k).filter(|b| img[at] & b == 0).collect();
                if clear.is_empty() {
                    continue;
                }
                let bit = clear[rnd(clear.len())];
                let mut bad = img.clone();
                bad[at] |= bit;
                let (before, after) = zeros_around(&img, slot, at);
                let in_empty = img[at] == 0 && before >= LONE_RUN && after >= LONE_RUN;
                let got = lone_leaks(&bad, slot);
                if in_empty {
                    assert_eq!(got, Some(vec![(at, bit, before, after)]), "{name} {at:#x}");
                    found += 1;
                } else {
                    assert_eq!(got, None, "{name} {at:#x} {bit:#x}");
                    refused += 1;
                }
            }
        }
    }
    // the check means something only if both cases happened often
    assert!(empty_slots > 100 && found > 300 && refused > 1000, "{empty_slots} {found} {refused}");
}

/// run the whole fix on a simulated chip, offline: (result, chip after, facts, printed text)
fn fix_offline(img: &[u8], model: &str) -> (Result<i32, Stop>, Vec<u8>, Facts, String) {
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |st, s| {
        if st == Stream::Out || st == Stream::Err {
            t2.borrow_mut().push_str(s)
        }
    })));
    let old = hooks::set(Hooks { no_sleep: true, model_name: Some(model.into()), local_dirs: Some(vec![]), ..Hooks::default() });
    let sim = SimChip::shared(img);
    let mut chip = Chip::new(sim.transport());
    let offline = |_: &str| -> Result<Vec<u8>, String> { Err("no network".into()) };
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    let mut facts = Facts::default();
    let r = run_fix(&mut chip, false, &offline, false, &mut ask, None, &mut facts);
    hooks::set(old);
    out::capture(None);
    let mem = sim.lock().mem.clone();
    let t = text.borrow().clone();
    (r, mem, facts, t)
}

#[test]
fn fix_repairs_the_ga401qm_from_16_offline_and_without_a_clean_dump() {
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let mut stuck = clean.clone();
    stuck[0x16900] |= 0x20;
    let (r, mem, facts, said) = fix_offline(&stuck, "ROG Zephyrus G14 GA401QM_GA401QM");
    assert_eq!(r.ok(), Some(0), "{said}");
    assert!(mem == clean, "the chip must end up exactly as the clean file");
    assert_eq!(facts.jobs, Some(vec![('A', "fixed")]));
    assert!(said.contains("0x16900: 20, alone between 10887 and 29439 zero bytes"), "{said}");
}

#[test]
fn fix_writes_nothing_when_the_empty_space_does_not_explain_the_whole_checksum() {
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let mut stuck = clean.clone();
    stuck[0x16900] |= 0x20;
    // one more leak, in code: the empty space explains only part of the checksum now
    let at = (0x9000..0x10000).find(|&i| stuck[i] != 0 && stuck[i] & 0x02 == 0).unwrap();
    stuck[at] |= 0x02;
    let (r, mem, facts, said) = fix_offline(&stuck, "ROG Zephyrus G14 GA401QM_GA401QM");
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(mem == stuck, "nothing may be written");
    assert_eq!(facts.why, Some("no-clean"));
}

fn fix_checksum(img: &mut [u8], slot: Slot) {
    let sum: u64 = img[slot.0..=slot.1].iter().map(|&b| b as u64).sum();
    let c = (sum as u16).wrapping_neg();
    img[slot.2..slot.2 + 2].copy_from_slice(&c.to_be_bytes());
}

#[test]
fn a_real_lone_byte_does_not_pass_for_a_leak_that_sits_in_code() {
    // the GA401QM key table has a real 01 at 0x11edd with 75 zeros before it. on a sibling build where
    // the three bytes after it are zero too, it stands alone. a leak of the same value in code must not
    // make itefix clear that byte instead
    let mut sibling = load("GA401QM/FGA01200.GA401QM.005.bin");
    assert_eq!(sibling[0x11edd], 0x01);
    sibling[0x11ef1..0x11ef4].fill(0);
    let slot = slot_of(&sibling, 0x11edd);
    fix_checksum(&mut sibling, slot);
    assert!(slot_ok(&sibling, slot).0);
    let mut stuck = sibling.clone();
    assert_eq!(stuck[0x9000] & 0x01, 0);
    stuck[0x9000] |= 0x01;
    let (r, mem, _, said) = fix_offline(&stuck, "ROG Zephyrus G14 GA401QM_GA401QM");
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(mem == stuck, "nothing may be written");
}

#[test]
fn several_leaks_in_empty_space_are_repaired_five_are_too_many() {
    let clean = load("GA401QM/FGA01200.GA401QM.005.bin");
    let spots = [(0x14800, 0x40), (0x16900, 0x20), (0x18000, 0x02), (0x19000, 0x80), (0x15800, 0x04)];
    for n in [2, 4, 5] {
        let mut stuck = clean.clone();
        for &(at, bit) in &spots[..n] {
            assert_eq!(stuck[at], 0);
            stuck[at] = bit;
        }
        let (r, mem, _, said) = fix_offline(&stuck, "ROG Zephyrus G14 GA401QM_GA401QM");
        if n <= MAX_LONE {
            assert_eq!(r.ok(), Some(0), "{n}: {said}");
            assert!(mem == clean, "{n}");
        } else {
            assert!(matches!(r, Err(Stop::Exit(4))), "{n}: {said}");
            assert!(mem == stuck, "{n}");
        }
    }
}
