//! finding a leaked bit in code by the code around it: with the bit cleared, the 16 bytes around it are
//! in other models' firmware, as they are they are nowhere. checked on the two code leaks people had,
//! with that model's own files left out, as if the repo never had them

use itefix::image::*;
use itefix::leak::{rank, strong, Corpus};

fn corpus_without(model: &str) -> Corpus {
    let mut c = Corpus::from_dir("firmware", &[model]);
    c.finish();
    c
}

fn broken(file: &str, at: usize, bit: u8) -> (Vec<u8>, Slot) {
    let mut img = load_image(&format!("firmware/{file}")).unwrap().0;
    assert_eq!(img[at] & bit, 0);
    img[at] |= bit;
    let slot = *find_descriptor(&img).unwrap().slots.iter().find(|s| s.0 <= at && at <= s.1).unwrap();
    (img, slot)
}

#[test]
fn the_gu603vv_leak_from_11_comes_first_and_clearly() {
    let c = corpus_without("GU603VV");
    let (img, slot) = broken("GU603VV/FGA00000.GU603VV.419.bin", 0x272FF, 0x20);
    let r = rank(&img, slot, 0x20, &c);
    assert_eq!(r[0].at, 0x272FF);
    assert!(r[0].sources.len() >= 50 && r[0].sources.len() >= 3 * r[1].sources.len(), "{} {}", r[0].sources.len(), r[1].sources.len());
    assert!(strong(&r));
    assert_eq!(r[0].context.len(), 16);
    assert!(!r[0].sources.iter().any(|s| s == "GU603VV"));
}

#[test]
fn the_gx650pz_leak_from_14_comes_first_but_not_clearly_enough_to_say_so() {
    let c = corpus_without("GX650PZ");
    let (img, slot) = broken("GX650PZ/FGA01400.GX650PZ.304.bin", 0x1038D, 0x10);
    let r = rank(&img, slot, 0x10, &c);
    assert_eq!(r[0].at, 0x1038D);
    assert!(!strong(&r), "second place has too many models for a blind answer");
}

#[test]
fn the_chips_own_other_copy_counts_as_a_source() {
    // H7606WP keeps both copies of the same build: a leak in B is found by its own A alone
    let mut img = load_image("firmware/H7606WP/FGA00000.H7606WP.005.bin").unwrap().0;
    let d = find_descriptor(&img).unwrap();
    let (a, b) = (d.slots[0], d.slots[1]);
    let own_a = img[a.0..=a.1].to_vec();
    let p = (b.0 + 0x4000..b.1 - 0x100)
        .find(|&p| img[p] != 0 && img[p] & 0x08 == 0 && own_a.windows(16).any(|w| w == &img[p - 8..p + 8]))
        .unwrap();
    img[p] |= 0x08;
    let mut own = Corpus::default();
    own.add_bytes("your app A", &own_a);
    own.finish();
    let r = rank(&img, b, 0x08, &own);
    assert_eq!(r[0].at, p);
    assert_eq!(r[0].sources, vec!["your app A".to_string()]);
}
