//! the official ASUS firmware that Windows keeps for the ProArt P16 (`H7606xx_REG.payload.bin`, the
//! Component Firmware Update driver): read it, and use it in fix when the repo has nothing

use itefix::chip::Chip;
use itefix::fix::{run_fix, Facts};
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop};
use itefix::sim::SimChip;
use std::cell::RefCell;
use std::rc::Rc;

fn clean() -> Vec<u8> {
    load_image("firmware/H7606WP/FGA00000.H7606WP.005.bin").unwrap().0
}

/// app A then app B, each from its base to its end: what the payload carries
fn flat(img: &[u8]) -> Vec<u8> {
    let d = find_descriptor(img).unwrap();
    let mut v = img[d.slots[0].2..=d.slots[0].1].to_vec();
    v.extend_from_slice(&img[d.slots[1].2..=d.slots[1].1]);
    v
}

/// the payload format: records of u32 address (LE), u8 length 0x20, 32 data bytes
fn payload(flat: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (k, chunk) in flat.chunks(0x20).enumerate() {
        out.extend_from_slice(&((k * 0x20) as u32).to_le_bytes());
        out.push(0x20);
        out.extend_from_slice(chunk);
    }
    out
}

#[test]
fn a_payload_reads_back_as_the_two_copies() {
    let f = flat(&clean());
    assert_eq!(f.len(), 0x23000);
    assert_eq!(cfu_payload(&payload(&f)), Some(f.clone()));
    let mut bad = payload(&f);
    bad[4] = 0x10; // a record that isn't 32 bytes
    assert_eq!(cfu_payload(&bad), None);
    assert_eq!(cfu_payload(&payload(&f)[..37 * 10 + 3]), None);
    assert_eq!(cfu_payload(b"$INVENTEC not a payload"), None);
}

/// a ProArt with a half written app A and a fine B, like #3: (result, chip after, facts, text)
fn fix_with_files(files: &[(&str, Vec<u8>)]) -> (Result<i32, Stop>, Vec<u8>, Vec<u8>, Facts, String) {
    let tmp = std::env::temp_dir().join(format!("itefix-cfu-{}-{}", std::process::id(), files.iter().map(|f| f.0.replace('/', "-")).collect::<Vec<_>>().join("_")));
    let _ = std::fs::remove_dir_all(&tmp);
    for (name, data) in files {
        let p = tmp.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    std::fs::create_dir_all(&tmp).unwrap();
    let good = clean();
    let mut stuck = good.clone();
    stuck[0x2020..0x2400].fill(0xFF); // the first sector of A stopped after 32 bytes
    for b in &mut stuck[0x5000..0x5400] {
        *b ^= 0x5A; // and the rest of A is another build
    }
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let old = hooks::set(Hooks {
        no_sleep: true,
        model_name: Some("ProArt P16 H7606WP".into()),
        local_dirs: Some(vec![tmp.to_string_lossy().into()]),
        ..Hooks::default()
    });
    let sim = SimChip::shared(&stuck);
    let mut chip = Chip::new(sim.transport());
    let offline = |_: &str| -> Result<Vec<u8>, String> { Err("no network".into()) };
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    let mut facts = Facts::default();
    let r = run_fix(&mut chip, false, &offline, false, &mut ask, None, &mut facts);
    hooks::set(old);
    out::capture(None);
    let _ = std::fs::remove_dir_all(&tmp);
    let mem = sim.lock().mem.clone();
    let t = text.borrow().clone();
    (r, mem, stuck, facts, t)
}

#[test]
fn fix_takes_the_official_payload_found_on_the_computer() {
    let good = clean();
    let p = payload(&flat(&good));
    let (r, mem, _, facts, said) = fix_with_files(&[("itemcufirmwareupdate.inf_amd64_0123/H7606WP_REG.payload.bin", p)]);
    assert_eq!(r.ok(), Some(0), "{said}");
    assert!(mem == good, "{said}");
    assert_eq!(facts.jobs, Some(vec![('A', "local")]));
    assert_eq!(facts.source_model.as_deref(), Some("H7606WP"));
    assert!(said.contains("H7606WP_REG.payload.bin"), "{said}");
}

#[test]
fn a_payload_of_another_model_or_a_broken_one_is_not_used() {
    let good = clean();
    let mut broken = flat(&good);
    broken[0x100] ^= 0x01; // checksum of A no longer adds up
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("pkg/H7606WM_REG.payload.bin", payload(&flat(&good))), // the name says another model
        ("pkg/H7606WP_REG.payload.bin", payload(&broken)),
        ("pkg/H7606WP_REG.payload.bin", payload(&flat(&good)[..0x20000])), // too short for this layout
    ];
    for (name, data) in cases {
        let (_, mem, stuck, facts, said) = fix_with_files(&[(name, data)]);
        // without a source for A, fix falls back to writing its own B fresh, A stays as it was
        assert_eq!(facts.jobs, Some(vec![('B', "own")]), "{name}: {said}");
        assert!(mem[0x2000..0x13800] == stuck[0x2000..0x13800], "{name}");
    }
}

#[test]
fn the_window_names_the_official_file_on_this_computer() {
    use itefix::app::source_key;
    use itefix::lang::{t, LANGS};
    assert_eq!(source_key("local"), "src_local");
    assert_eq!(source_key("repo"), "src_repo");
    assert_eq!(source_key("fixed"), "src_fixed");
    assert_eq!(source_key("own"), "src_own");
    for l in 0..LANGS.len() {
        assert!(t(l, "src_local").contains("{slot}") && t(l, "src_local").contains("{model}"));
    }
}

#[test]
fn info_shows_what_is_in_a_payload() {
    use itefix::cli;
    let p = std::env::temp_dir().join(format!("itefix-info-{}-H7606WP_REG.payload.bin", std::process::id()));
    std::fs::write(&p, payload(&flat(&clean()))).unwrap();
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let rc = cli::run(&["info".to_string(), p.to_string_lossy().into()]);
    out::capture(None);
    let _ = std::fs::remove_file(&p);
    let said = text.borrow().clone();
    assert_eq!(rc.ok(), Some(0), "{said}");
    assert!(said.contains("ASUS CFU payload, 4480 records") && said.contains("FGA00000.H7606WP.005"), "{said}");
}
