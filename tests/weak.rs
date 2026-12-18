//! a weak cell: the chip gives a different byte on different reads. when the reads disagree inside a
//! broken copy and the lower value makes its checksum exactly right, that is the leak

use itefix::chip::Chip;
use itefix::fix::{run_fix, Facts};
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop};
use itefix::sim::SimChip;
use std::cell::RefCell;
use std::rc::Rc;

fn load(name: &str) -> Vec<u8> {
    load_image(&format!("firmware/{name}")).unwrap().0
}

/// the whole fix offline on a chip with weak cells: (result, chip after, weak cells left, facts, text)
fn fix_weak(img: &[u8], weak: &[(usize, u8)]) -> (Result<i32, Stop>, Vec<u8>, usize, Facts, String) {
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let old = hooks::set(Hooks { no_sleep: true, model_name: Some("ASUS TEST LAPTOP".into()), local_dirs: Some(vec![]), ..Hooks::default() });
    let sim = SimChip::shared(img);
    sim.lock().weak = weak.iter().map(|&(a, b)| (a, b, 0)).collect();
    let mut chip = Chip::new(sim.transport());
    let offline = |_: &str| -> Result<Vec<u8>, String> { Err("no network".into()) };
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    let mut facts = Facts::default();
    let r = run_fix(&mut chip, false, &offline, false, &mut ask, None, &mut facts);
    hooks::set(old);
    out::capture(None);
    let s = sim.lock();
    let t = text.borrow().clone();
    (r, s.mem.clone(), s.weak.len(), facts, t)
}

#[test]
fn a_leak_in_code_that_reads_differently_is_repaired_without_a_clean_dump() {
    // GX650PZ from #14: the leak at 0x1038d is in code, nothing else finds it. a weak cell shows it
    let clean = load("GX650PZ/FGA01400.GX650PZ.304.bin");
    let (r, mem, left, facts, said) = fix_weak(&clean, &[(0x1038D, 0x10)]);
    assert_eq!(r.ok(), Some(0), "{said}");
    assert!(mem == clean, "{said}");
    assert_eq!(left, 0, "the sector got rewritten, the cell is fresh");
    assert_eq!(facts.jobs, Some(vec![('A', "fixed")]));
    assert!(said.contains("0x1038d: 59 / 49"), "{said}");
}

#[test]
fn a_weak_cell_that_is_not_the_whole_leak_changes_nothing() {
    // a stable leak in code plus a weak cell somewhere else: the reads disagree, but the lower value
    // still leaves the checksum off, so nothing is written
    let clean = load("GX650PZ/FGA01400.GX650PZ.304.bin");
    let mut stuck = clean.clone();
    stuck[0x1038D] |= 0x10;
    let weak_at = (0x9000..0x10000).find(|&i| stuck[i] & 0x04 == 0).unwrap();
    let (r, mem, _, facts, said) = fix_weak(&stuck, &[(weak_at, 0x04)]);
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(mem == stuck, "nothing may be written");
    assert_eq!(facts.why, Some("no-clean"));
    assert!(said.contains("don't agree"), "{said}");
}

#[test]
fn reads_that_agree_change_nothing() {
    let clean = load("GX650PZ/FGA01400.GX650PZ.304.bin");
    let mut stuck = clean.clone();
    stuck[0x1038D] |= 0x10;
    let (r, mem, _, _, said) = fix_weak(&stuck, &[]);
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(mem == stuck);
    assert!(!said.contains("agree"), "{said}");
}
