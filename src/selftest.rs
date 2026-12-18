//! itefix selftest: the write logic on a simulated chip, no hardware. the same checks as the Python
//! version had, plus the window's logic (without drawing it), so the Windows build checks itself on CI

use crate::app::{Action, App, Close};
use crate::chip::Chip;
use crate::cli::{double_click_mode, report};
use crate::fix::{plan, repo_dump_for, run_fix, save_backup, write, Facts, Get};
use crate::flow::{Event, Flow, GetFn};
use crate::hid::{Dev, Transport};
use crate::hooks::{self, Hooks};
use crate::image::*;
use crate::lang::{self, t};
use crate::out::{self, Stop, R};
use crate::say;
use crate::sha256::sha256_hex;
use crate::sim::{SharedSim, SimChip};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

macro_rules! ensure {
    ($c:expr) => {
        if !$c {
            return Err(Stop::Fail(format!("selftest failed at {}:{}: {}", file!(), line!(), stringify!($c))));
        }
    };
}

/// xorshift64*: the same "random" chip on every run
struct Rng(u64);

impl Rng {
    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 56) as u8
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.byte()).collect()
    }
}

fn put_u32s(img: &mut [u8], at: usize, v: &[u32]) {
    for (i, x) in v.iter().enumerate() {
        img[at + 4 * i..at + 4 * i + 4].copy_from_slice(&x.to_le_bytes());
    }
}

fn put_u16(img: &mut [u8], at: usize, v: u16) {
    img[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn checksum(img: &mut [u8], base: usize, end: usize) {
    img[base] = 0;
    img[base + 1] = 0;
    let s = img[base + 2..=end].iter().fold(0u16, |a, &b| a.wrapping_add(b as u16)).wrapping_neg();
    img[base] = (s >> 8) as u8;
    img[base + 1] = (s & 0xFF) as u8;
}

/// a charge leak: one bit that was 0 reads 1
fn leak(img: &mut [u8], at: usize) {
    let b = img[at];
    assert!(b != 0xFF, "no bit left to leak at {at:#x}");
    img[at] = b | (!b & b.wrapping_add(1));
}

/// run f with everything it prints kept, give back what it said
fn quiet<T>(f: impl FnOnce() -> T) -> (T, String) {
    let said = Rc::new(RefCell::new(String::new()));
    let s2 = said.clone();
    let old = out::capture(Some(Box::new(move |_, t| s2.borrow_mut().push_str(t))));
    let r = f();
    out::capture(old);
    let s = said.borrow().clone();
    (r, s)
}

fn chip(sim: &SharedSim) -> Chip {
    Chip::new(sim.transport())
}

fn erased(sim: &SharedSim) -> Vec<usize> {
    sim.lock().erased.clone()
}

fn untouched(sim: &SharedSim) -> bool {
    let s = sim.lock();
    s.erased.is_empty() && s.programmed.is_empty()
}

fn mem(sim: &SharedSim, lo: usize, hi: usize) -> Vec<u8> {
    sim.lock().mem[lo..hi].to_vec()
}

fn index(entries: &[(&str, &str, &str, &str, &str, &[u8], &[u8])]) -> Vec<u8> {
    // (model, version, file, app_a, app_b, boot of the chip, file content)
    let mut v = Vec::new();
    for (model, version, file, a, b, boot, data) in entries {
        let mut e = format!(
            "{{\"model\": \"{model}\", \"version\": \"{version}\", \"file\": \"{file}\", \"boot_sha256\": \"{}\", \"sha256\": \"{}\"",
            sha256_hex(&boot[..0x2000]),
            sha256_hex(data)
        );
        if !a.is_empty() {
            e.push_str(&format!(", \"app_a\": \"{a}\", \"app_b\": \"{b}\""));
        }
        e.push('}');
        v.push(e);
    }
    format!("[{}]", v.join(", ")).into_bytes()
}

fn repo(idx: Vec<u8>, files: Vec<(&str, Vec<u8>)>) -> GetFn {
    let files: Vec<(String, Vec<u8>)> = files.into_iter().map(|(n, d)| (n.to_string(), d)).collect();
    Arc::new(move |url: &str| {
        if url.ends_with("index.json") {
            return Ok(idx.clone());
        }
        let name = url.split_once("firmware/").map(|x| x.1).unwrap_or("");
        files.iter().find(|(n, _)| n == name || files.len() == 1).map(|(_, d)| d.clone()).ok_or_else(|| "404".into())
    })
}

fn fix(c: &mut Chip, get: Get) -> R<i32> {
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    run_fix(c, true, get, false, &mut ask, None, &mut Facts::default())
}

/// answers typed in order, then empty lines; and the prompts that were shown
fn script(answers: &[&str]) -> (impl FnMut(&str) -> Option<String>, Rc<RefCell<Vec<String>>>) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let a2 = asked.clone();
    let answers: Vec<String> = answers.iter().map(|s| s.to_string()).collect();
    let f = move |p: &str| {
        let mut v = a2.borrow_mut();
        v.push(p.to_string());
        Some(answers.get(v.len() - 1).cloned().unwrap_or_default())
    };
    (f, asked)
}

fn dev(vid: u16, pid: u16, name: &str) -> Dev {
    Dev { vid, pid, path: "p".into(), name: name.into() }
}

/// a device that crashes the program on the first report: a bug must not lose the text on screen
struct Boom;

impl Transport for Boom {
    fn set_feature(&mut self, _: &[u8]) -> std::io::Result<()> {
        panic!("KeyError: 'app_a'")
    }
    fn get_feature(&mut self) -> std::io::Result<Vec<u8>> {
        panic!("KeyError: 'app_a'")
    }
    fn close(&mut self) {}
}

fn wait(app: &mut App, until: impl Fn(&App) -> bool) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !until(app) && std::time::Instant::now() < end {
        if !app.pump() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    until(app)
}

pub fn run() -> R<i32> {
    let old = hooks::set(Hooks { no_sleep: true, ..hooks::get() }); // the simulated chip needs no hardware pauses
    let quiet_panics = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {})); // the crash tests below panic on purpose
    let r = checks();
    std::panic::set_hook(quiet_panics);
    hooks::set(old);
    let window = r?;
    say!("selftest OK: leaks repaired, bootloader and ISP block never touched, foreign data refused, fix works both ways, 0x3FC00 layout and ISP-less images, stays on the chip branch, repairs every broken copy it has a clean source for, ProArt P16 layout, double-click mode, {window}");
    Ok(0)
}

fn checks() -> R<&'static str> {
    let mut rnd = Rng(0x1D7FF_3C030);
    let mut img = rnd.bytes(CHIP_SIZE);
    img[0x3C000..].fill(0xFF);
    put_u32s(&mut img, 0x3C030, &[0x2002, 0x1D7FF, 0x2000, 0x20002, 0x3B7FF, 0x20000]);
    img[0x3C048] = 0;
    put_u16(&mut img, 0x3C04A, 0x8252);
    checksum(&mut img, 0x2000, 0x1D7FF);
    checksum(&mut img, 0x20000, 0x3B7FF);
    let rf = img.clone();
    let d = find_descriptor(&rf).unwrap();
    ensure!(d.offset == 0x3C030 && d.slots.iter().all(|&s| slot_ok(&rf, s).0));

    // two charge leaks, like on my laptop: repaired, bootloader and ISP block never touched
    let mut chip_img = rf.clone();
    leak(&mut chip_img, 0x2C4E);
    leak(&mut chip_img, 0x11418);
    let sim = SimChip::shared(&chip_img);
    let mut c = chip(&sim);
    c.writable = slot_sectors(d.slots[0]).into_iter().collect();
    let (rc, _) = quiet(|| -> R<i32> {
        let sectors = plan(&mut c, &rf, &d, "A", false)?;
        write(&mut c, &rf, &sectors, None)
    });
    ensure!(rc? == 0 && mem(&sim, 0x2000, 0x1D800) == rf[0x2000..0x1D800]);
    {
        let s = sim.lock();
        ensure!(!s.erased.iter().chain(&s.programmed).any(|&x| x < 0x2000 || (ISP_BLOCK.0..ISP_BLOCK.1).contains(&x)));
    }
    ensure!(matches!(c.guard(0x1000), Err(Stop::Text(_))));

    // not a leak: refused
    let sim2 = SimChip::shared(&chip_img);
    sim2.lock().mem[0x5000] ^= 0xFF;
    let mut c2 = chip(&sim2);
    c2.writable = slot_sectors(d.slots[0]).into_iter().collect();
    ensure!(matches!(quiet(|| plan(&mut c2, &rf, &d, "A", false)).0, Err(Stop::Exit(4))));

    // 'fix' path 1: own app A still fine, refreshed from the chip's own read
    let none: GetFn = Arc::new(|_: &str| Err("not needed".into()));
    let sim3 = SimChip::shared(&rf);
    ensure!(quiet(|| fix(&mut chip(&sim3), &*none)).0? == 0);
    ensure!(mem(&sim3, 0x2000, 0x1D800) == rf[0x2000..0x1D800]);

    // 'fix' path 2: own app A broken, a clean dump of the same model from the repo index. a newer
    // version with a different bootloader build is skipped
    let mut broken = rf.clone();
    broken[0x2010..0x2024].copy_from_slice(b"FGA00000.TEST  .415\0");
    let mut ref2 = broken.clone();
    checksum(&mut ref2, 0x2000, 0x1D7FF);
    leak(&mut broken, 0x9000);
    broken[0x2000..0x2002].copy_from_slice(&ref2[0x2000..0x2002]);
    let mut other_boot = ref2.clone();
    other_boot[0x900] ^= 0x5A;
    other_boot[0x5000] ^= 0x33; // its app differs too, so writing it would show
    checksum(&mut other_boot, 0x2000, 0x1D7FF);
    let idx = index(&[("TEST", "499", "TEST/new.bin", "", "", &broken, &other_boot), ("TEST", "415", "TEST/x.bin", "", "", &broken, &ref2)]);
    let get = repo(idx, vec![("TEST/new.bin", other_boot.clone()), ("TEST/x.bin", ref2.clone())]);
    let sim4 = SimChip::shared(&broken);
    let (rc, said) = quiet(|| fix(&mut chip(&sim4), &*get));
    ensure!(rc? == 0);
    ensure!(!said.contains("share your backup")); // the repo already had it, don't ask for it
    ensure!(said.contains("bootloader is a different build"));
    ensure!(mem(&sim4, 0x2000, 0x1D800) == ref2[0x2000..0x1D800]);
    ensure!(mem(&sim4, 0, 0x2000) == broken[..0x2000]);

    // 'fix' path 3: Zephyrus 2021-22 layout, table at 0x3FC00, app B blank. the repo has official
    // images without an ISP block, .009 and a newer .409 with the same bootloader: must stay on .0xx
    let zeph = |version: &str, seed: u64| {
        let mut z = rf.clone();
        z[0x20000..].fill(0xFF);
        let mut r = Rng(seed);
        z[0x3000..0x1D000].copy_from_slice(&r.bytes(0x1A000));
        z[0x1E100..0x1E10B].copy_from_slice(b"ITE8297-BBK");
        let name = format!("FGA01200.TESTQ.{version}\0");
        z[0x2010..0x2010 + name.len()].copy_from_slice(name.as_bytes());
        z[0x3C000..0x3C000 + name.len()].copy_from_slice(name.as_bytes());
        put_u32s(&mut z, 0x3FC00, &[0x2002, 0x1DFFF, 0x2000, 0x20002, 0x3BFFF, 0x20000]);
        z[0x3FC18] = 0;
        put_u16(&mut z, 0x3FC1A, 0x19B6);
        checksum(&mut z, 0x2000, 0x1DFFF);
        z
    };
    let mut chip_z = zeph("009", 7);
    let d_z = find_descriptor(&chip_z).unwrap();
    ensure!(d_z.offset == 0x3FC00 && slot_ok(&chip_z, d_z.slots[0]).0);
    let mut o009 = zeph("009", 8);
    o009[ISP_BLOCK.0..ISP_BLOCK.1].fill(0xFF);
    let mut o409 = zeph("409", 9);
    o409[ISP_BLOCK.0..ISP_BLOCK.1].fill(0xFF);
    leak(&mut chip_z, 0x7000); // app A now broken
    let zidx = index(&[("TESTQ", "409", "TESTQ/409.bin", "", "", &chip_z, &o409), ("TESTQ", "009", "TESTQ/009.bin", "", "", &chip_z, &o009)]);
    let zget = repo(zidx, vec![("TESTQ/409.bin", o409.clone()), ("TESTQ/009.bin", o009.clone())]);
    let mut two = chip_z.clone();
    two[0x3C00F] = b'4'; // name record .009 -> .409, like a leaked bit
    ensure!(quiet(|| repo_dump_for(&two, Some("TESTQ"), &*zget, 0)).0 == (None, None));
    let sim5 = SimChip::shared(&chip_z);
    ensure!(quiet(|| fix(&mut chip(&sim5), &*zget)).0? == 0);
    ensure!(mem(&sim5, 0x2000, 0x1E000) == o009[0x2000..0x1E000]);
    ensure!(mem(&sim5, 0, 0x2000) == chip_z[..0x2000]);
    ensure!(mem(&sim5, ISP_BLOCK.0, ISP_BLOCK.1) == chip_z[ISP_BLOCK.0..ISP_BLOCK.1]);
    // same image, but the chip has no ISP block left: no way back, must refuse
    let mut no_isp = chip_z.clone();
    no_isp[ISP_BLOCK.0..ISP_BLOCK.1].fill(0xFF);
    let sim_ni = SimChip::shared(&no_isp);
    ensure!(matches!(quiet(|| plan(&mut chip(&sim_ni), &o009, &d_z, "A", true)).0, Err(Stop::Exit(4))));

    // 'fix' path 4: the chip starts app B (GA402XZ, GU603VV), B has a leak, A is broken for good. the repo
    // has a dump of the same model with A bad and B good: B gets written, A is left alone
    let mut b_lib = rf.clone();
    b_lib[0x2010..0x2024].copy_from_slice(b"FGA00000.TESTB .415\0");
    b_lib[0x20010..0x20024].copy_from_slice(b"FGA00000.TESTB .415\0");
    b_lib[0x3C048] = 1; // starts B first
    checksum(&mut b_lib, 0x2000, 0x1D7FF);
    checksum(&mut b_lib, 0x20000, 0x3B7FF);
    b_lib[0x6000..0x6010].fill(0); // app A broken in the library file too
    let d_b = find_descriptor(&b_lib).unwrap();
    ensure!(d_b.select == 1 && !slot_ok(&b_lib, d_b.slots[0]).0 && slot_ok(&b_lib, d_b.slots[1]).0);
    let mut chip_b = b_lib.clone();
    leak(&mut chip_b, 0x30000); // leak in B
    let bget = repo(index(&[("TESTB", "415", "TESTB/b.bin", "BAD", "OK", &b_lib, &b_lib)]), vec![("TESTB/b.bin", b_lib.clone())]);
    let sim6 = SimChip::shared(&chip_b);
    ensure!(quiet(|| fix(&mut chip(&sim6), &*bget)).0? == 0);
    ensure!(mem(&sim6, 0x20000, 0x3B800) == b_lib[0x20000..0x3B800]);
    ensure!(mem(&sim6, 0x2000, 0x1E000) == chip_b[0x2000..0x1E000]); // A not touched
    ensure!(!erased(&sim6).iter().any(|&x| x < 0x20000));
    // same chip, but the library only has a file with both copies bad: nothing written
    let bget2 = repo(index(&[("TESTB", "415", "TESTB/b.bin", "BAD", "BAD", &b_lib, &b_lib)]), vec![("TESTB/b.bin", b_lib.clone())]);
    let sim7 = SimChip::shared(&chip_b);
    ensure!(matches!(quiet(|| fix(&mut chip(&sim7), &*bget2)).0, Err(Stop::Exit(4))) && untouched(&sim7));

    // 'fix' path 5: ProArt P16 layout (#3). table at 0x31830 after app B, a copy of it inside the app code.
    // A half written (32 bytes, then FF), B fine and selected: A has to be written from the repo, B left alone
    let mut p = rnd.bytes(CHIP_SIZE);
    p[0x13800..0x1E000].fill(0xFF);
    p[0x31800..].fill(0xFF);
    let tbl = [0x2002, 0x137FF, 0x2000, 0x20002, 0x317FF, 0x20000];
    put_u32s(&mut p, 0x30000, &tbl); // decoy inside app B
    p[0x31800..0x31814].copy_from_slice(b"FGA00000.TESTP.004\0\0");
    put_u32s(&mut p, 0x31830, &tbl);
    p[0x31848] = 1;
    put_u16(&mut p, 0x3184A, 0x8252);
    for (base, end) in [(0x2000, 0x137FF), (0x20000, 0x317FF)] {
        p[base + 0x10..base + 0x24].copy_from_slice(b"FGA00000.TESTP.005\0\0");
        checksum(&mut p, base, end);
    }
    let d_p = find_descriptor(&p).unwrap();
    ensure!(d_p.offset == 0x31830 && d_p.select == 1 && d_p.slots.iter().all(|&x| slot_ok(&p, x).0));
    let mut chip_p = p.clone();
    chip_p[0x2020..0x2400].fill(0xFF);
    ensure!(chip_firmware(&chip_p) == (Some("TESTP".into()), Some("005".into())));
    let pget = repo(index(&[("TESTP", "005", "TESTP/p.bin", "OK", "OK", &p, &p)]), vec![("TESTP/p.bin", p.clone())]);
    let sim8 = SimChip::shared(&chip_p);
    ensure!(quiet(|| fix(&mut chip(&sim8), &*pget)).0? == 0);
    ensure!(sim8.lock().mem == p); // A whole again, nothing else changed
    ensure!(!erased(&sim8).is_empty() && !erased(&sim8).iter().any(|&x| x >= 0x13800)); // B not touched
    // nothing for TESTP in the repo: only B gets refreshed, A stays as it is (and fix says it may not help)
    let empty = repo(b"[]".to_vec(), vec![("x", p.clone())]);
    let sim9 = SimChip::shared(&chip_p);
    let (rc, said) = quiet(|| fix(&mut chip(&sim9), &*empty));
    ensure!(rc? == 0 && said.contains("share your backup")); // not in the repo yet: ask for the dump
    ensure!(sim9.lock().mem == chip_p && !erased(&sim9).iter().any(|&x| x < 0x20000));

    // double click on itefix-cli.exe: talks plainly, never closes the window on its own, writes only after YES
    let nkey = vec![dev(ASUS_VID, 0x19B6, "N-KEY Device")];
    let stuck = vec![dev(ITE_VID, ITE_PID, "ITE Upgrade Mode")];
    let nofeat = vec![dev(ITE_VID, ITE_PID, "ITE Upgrade Mode (no feature reports)")];
    let last_close = |a: &Rc<RefCell<Vec<String>>>| a.borrow().last().is_some_and(|x| x.contains("close"));
    let sim_a = SimChip::shared(&rf); // (a) controller fine: nothing to do
    let (mut inp, asked) = script(&[]);
    ensure!(quiet(|| double_click_mode(Some(nkey.clone()), Some(chip(&sim_a)), &*get, &mut inp, false)).0 == 0);
    ensure!(untouched(&sim_a) && last_close(&asked));
    let sim_b = SimChip::shared(&broken); // (b) stuck, user types YES: repaired
    let (mut inp, asked) = script(&["YES"]);
    let (rc, said) = quiet(|| double_click_mode(Some(stuck.clone()), Some(chip(&sim_b)), &*get, &mut inp, false));
    ensure!(rc == 0 && said.contains("Shift")); // Fast Startup keeps the chip from resetting (#11)
    ensure!(mem(&sim_b, 0x2000, 0x1D800) == ref2[0x2000..0x1D800] && last_close(&asked));
    let (mut inp, asked) = script(&[]); // (c) no keyboard controller at all
    ensure!(quiet(|| double_click_mode(Some(vec![]), None, &*get, &mut inp, false)).0 != 0 && last_close(&asked));
    let sim_d = SimChip::shared(&broken); // (d) stuck, user types something else
    let (mut inp, asked) = script(&["no"]);
    ensure!(quiet(|| double_click_mode(Some(stuck.clone()), Some(chip(&sim_d)), &*get, &mut inp, false)).0 != 0);
    ensure!(untouched(&sim_d) && last_close(&asked));
    let mut eof = |_: &str| None; // (e) no console input at all (stdin closed)
    ensure!(quiet(|| double_click_mode(Some(vec![]), None, &*get, &mut eof, false)).0 != 0);
    let (mut inp, asked) = script(&[]); // (f) 89DB without feature reports: not the fixable case
    let (rc, said) = quiet(|| double_click_mode(Some(nofeat.clone()), None, &*get, &mut inp, false));
    ensure!(rc != 0 && !said.contains("exactly what") && last_close(&asked));
    let (mut inp, _) = script(&[]); // (g) a crash: the whole error stays on screen
    let (rc, said) = quiet(|| double_click_mode(Some(stuck.clone()), Some(Chip::new(Box::new(Boom))), &*get, &mut inp, false));
    ensure!(rc != 0 && said.contains("KeyError"));
    let (rc, said) = quiet(|| report(Err(Stop::Text("refusing to touch sector 0x1000".into())))); // (h) a refusal: its text
    ensure!(rc != 0 && said.contains("refusing to touch"));

    // the window's flow: the same fix, a Write click instead of YES, progress and facts for the screen
    let events = Arc::new(Mutex::new(Vec::new()));
    let flow = |devs: &Vec<Dev>, c: Option<Chip>, g: &GetFn, yes: bool| {
        let mut f = Flow::new(Some(devs.clone()), c, g.clone(), false);
        let e2 = events.clone();
        f.on = Box::new(move |ev| e2.lock().unwrap().push(ev));
        f.confirm = Box::new(move |_| yes);
        f
    };
    let sim_f = SimChip::shared(&broken);
    let mut fl = flow(&stuck, Some(chip(&sim_f)), &get, true);
    let (r, _) = quiet(|| (fl.check(), fl.fix()));
    ensure!(r == ("stuck", "done"));
    let prog: Vec<(usize, usize)> = events.lock().unwrap().iter().filter_map(|e| if let Event::Progress(d, t) = e { Some((*d, *t)) } else { None }).collect();
    ensure!(prog.last().is_some_and(|&(d, t)| d == t && t > 0));
    ensure!(fl.facts.jobs == Some(vec![('A', "repo")]) && fl.facts.model.as_deref() == Some("TEST"));
    ensure!(fl.facts.source_model.as_deref() == Some("TEST")); // the Write dialog names the file's model
    ensure!(events.lock().unwrap().contains(&Event::State("writing")));
    ensure!(mem(&sim_f, 0x2000, 0x1D800) == ref2[0x2000..0x1D800]);
    let sim_c = SimChip::shared(&broken); // Cancel: nothing written
    ensure!(quiet(|| flow(&stuck, Some(chip(&sim_c)), &get, false).fix()).0 == "cancelled" && untouched(&sim_c));
    events.lock().unwrap().clear(); // a crash keeps its text
    ensure!(quiet(|| flow(&stuck, Some(Chip::new(Box::new(Boom))), &get, true).fix()).0 == "error");
    ensure!(events.lock().unwrap().iter().any(|e| matches!(e, Event::Result { text, .. } if text.contains("KeyError"))));
    let mut both = broken.clone(); // A and B broken, nothing in the repo
    both[0x21000] ^= 0x10;
    let sim_n = SimChip::shared(&both);
    ensure!(quiet(|| flow(&stuck, Some(chip(&sim_n)), &empty, true).fix()).0 == "no-clean" && untouched(&sim_n));
    let offline: GetFn = Arc::new(|_: &str| Err("no network".into())); // no internet: its own screen
    ensure!(quiet(|| flow(&stuck, Some(Chip::new(SimChip::shared(&both).transport())), &offline, true).fix()).0 == "offline");
    let (_, said) = quiet(|| flow(&nofeat, None, &none, true).check()); // Details says what the check found
    ensure!(said.contains("048d:89db") && said.contains("cannot access"));
    for (devs, st) in [(&stuck, "stuck"), (&nkey, "normal"), (&vec![], "none"), (&nofeat, "unreachable")] {
        ensure!(quiet(|| flow(devs, None, &none, true).check()).0 == st);
    }

    // two backups in the same second: two files
    let home = std::env::temp_dir().join(format!("itefix-selftest-{}", std::process::id()));
    std::fs::create_dir_all(&home).map_err(|e| Stop::Fail(e.to_string()))?;
    let home_s = home.to_string_lossy().into_owned();
    let saved = hooks::set(Hooks { home: Some(home_s.clone()), stamp: Some("same".into()), ..hooks::get() });
    let r = (|| -> R<()> {
        let (b1, b2) = (save_backup(b"first")?, save_backup(b"second")?);
        ensure!(b1 != b2 && std::fs::read(&b1).ok().as_deref() == Some(&b"first"[..]) && std::fs::read(&b2).ok().as_deref() == Some(&b"second"[..]));
        Ok(())
    })();
    hooks::set(saved);
    r?;

    // every language has every text, ITEFIX_LANG picks one, anything unknown is English
    for l in 0..lang::LANGS.len() {
        for k in lang::KEYS {
            ensure!(!t(l, k).contains('\u{2014}'));
        }
    }
    let env = std::env::var("ITEFIX_LANG").ok();
    std::env::set_var("ITEFIX_LANG", "xx");
    let xx = lang::detect_lang();
    std::env::set_var("ITEFIX_LANG", "ru_RU");
    let ru = lang::detect_lang();
    match env {
        Some(v) => std::env::set_var("ITEFIX_LANG", v),
        None => std::env::remove_var("ITEFIX_LANG"),
    }
    ensure!(xx == 0 && ru == 1);

    // the window, without drawing it
    let sim_w = SimChip::shared(&broken); // stuck, Fix, Write: done, in russian
    let (s, g) = (sim_w.clone(), get.clone());
    let st = stuck.clone();
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), false)), 1);
    w.auto_confirm = Some(Arc::new(|_| true));
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck") && w.screen().button == Some((t(1, "btn_fix").into(), Action::Fix)));
    w.fix();
    ensure!(wait(&mut w, |w| w.state == "done") && w.screen().heading == t(1, "done_h"));
    ensure!(mem(&sim_w, 0x2000, 0x1D800) == ref2[0x2000..0x1D800]);
    w.state = "writing"; // refuses to close while it writes
    ensure!(matches!(w.on_close(), Close::Refuse(_)));
    w.state = "done";
    ensure!(matches!(w.on_close(), Close::Close));

    let sim_x = SimChip::shared(&broken); // Cancel: back to stuck, nothing written
    let (s, g, st) = (sim_x.clone(), get.clone(), stuck.clone());
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), false)), 0);
    w.auto_confirm = Some(Arc::new(|_| false));
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    w.fix();
    ensure!(wait(&mut w, |w| w.outcome == Some("cancelled")) && w.state == "stuck");
    ensure!(w.screen().body == t(0, "cancelled_p") && untouched(&sim_x));

    let (g, st) = (get.clone(), stuck.clone()); // a crash: error screen, details open
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(Chip::new(Box::new(Boom))), g.clone(), false)), 0);
    w.auto_confirm = Some(Arc::new(|_| true));
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    w.fix();
    ensure!(wait(&mut w, |w| w.state == "error") && w.details_open && w.log.contains("KeyError"));

    let g = none.clone(); // nothing found: says so, can retry
    let mut w = App::new(Box::new(move || Flow::new(Some(vec![]), None, g.clone(), false)), 4);
    w.start();
    ensure!(wait(&mut w, |w| w.state == "none") && w.screen().heading == t(4, "none_h"));
    ensure!(w.screen().button.map(|b| b.1) == Some(Action::Check));

    let sim_y = SimChip::shared(&broken); // the real Write question, main window closed while it is open: Cancel
    let (s, g, st) = (sim_y.clone(), get.clone(), stuck.clone());
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), false)), 0);
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    w.fix();
    ensure!(wait(&mut w, |w| w.dialog.is_some()));
    let (title, text) = w.dialog_text().unwrap();
    ensure!(title == t(0, "confirm_t") && text.contains("TEST") && text.contains(t(0, "confirm_warn")));
    ensure!(matches!(w.on_close(), Close::Close));
    ensure!(wait(&mut w, |w| !w.fixing()) && untouched(&sim_y));

    // a leaked bit in empty space and nothing in the repo: the Write question says the controller's own
    // firmware gets repaired, after Write the chip is exactly the clean one
    let mut gap = broken.clone();
    gap[0x10000..0x18000].fill(0);
    checksum(&mut gap, 0x2000, 0x1D7FF);
    let mut gap_bad = gap.clone();
    gap_bad[0x14000] = 0x08;
    let sim_g = SimChip::shared(&gap_bad);
    let (s, g, st) = (sim_g.clone(), none.clone(), stuck.clone());
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), false)), 1);
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    w.fix();
    ensure!(wait(&mut w, |w| w.dialog.is_some()));
    let (_, text) = w.dialog_text().unwrap();
    ensure!(text.contains(&lang::fill(t(1, "src_fixed"), &[("slot", "A")])) && !text.contains(t(1, "src_own").split(':').nth(1).unwrap_or("?")));
    w.answer(true);
    ensure!(wait(&mut w, |w| w.state == "done") && mem(&sim_g, 0, CHIP_SIZE) == gap);

    let made = Arc::new(Mutex::new(0)); // a double click on Fix starts one fix, not two
    let (m2, g, st, br) = (made.clone(), get.clone(), stuck.clone(), broken.clone());
    let mut w = App::new(
        Box::new(move || {
            *m2.lock().unwrap() += 1;
            Flow::new(Some(st.clone()), Some(Chip::new(SimChip::shared(&br).transport())), g.clone(), false)
        }),
        0,
    );
    w.auto_confirm = Some(Arc::new(|_| true));
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    let n = *made.lock().unwrap();
    w.fix();
    w.fix();
    ensure!(*made.lock().unwrap() == n + 1 && wait(&mut w, |w| w.state == "done"));

    let sim_z = SimChip::shared(&broken); // Write click: "writing" at once, no gap to close in
    let (s, g, st) = (sim_z.clone(), get.clone(), stuck.clone());
    let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), false)), 0);
    w.start();
    ensure!(wait(&mut w, |w| w.state == "stuck"));
    w.fix();
    ensure!(wait(&mut w, |w| w.dialog.is_some()));
    w.answer(true);
    ensure!(w.state == "writing" && matches!(w.on_close(), Close::Refuse(_)));
    ensure!(wait(&mut w, |w| w.state == "done"));

    let g = none.clone(); // a state the window doesn't know doesn't stop it
    let mut w = App::new(Box::new(move || Flow::new(Some(vec![]), None, g.clone(), false)), 0);
    w.start();
    ensure!(wait(&mut w, |w| w.state == "none"));
    w.inject(Event::State("nope"));
    w.inject(Event::State("normal"));
    ensure!(wait(&mut w, |w| w.state == "normal"));

    // the device drops while one sector is programmed: failed, the backup from before the write is
    // named; Try again with A half written: still that first backup
    let mut own = rf.clone(); // A fine, B broken, nothing in the repo
    own[0x21000] ^= 0x10;
    let flaky = SimChip::shared(&own);
    flaky.lock().flaky = Some(0x8000);
    let saved = hooks::set(Hooks { home: Some(home_s.clone()), stamp: None, ..hooks::get() });
    let r = (|| -> R<()> {
        let (s, g, st) = (flaky.clone(), empty.clone(), stuck.clone());
        let mut w = App::new(Box::new(move || Flow::new(Some(st.clone()), Some(chip(&s)), g.clone(), true)), 0);
        w.auto_confirm = Some(Arc::new(|_| true));
        w.start();
        ensure!(wait(&mut w, |w| w.state == "stuck"));
        w.fix();
        ensure!(wait(&mut w, |w| w.state == "failed"));
        let first = w.session_backup.clone().unwrap_or_default();
        ensure!(!first.is_empty() && w.screen().body.contains(&first));
        ensure!(w.screen().button.map(|b| b.1) == Some(Action::Fix));
        flaky.lock().flaky = None;
        w.fix(); // Try again: A is half written now
        ensure!(wait(&mut w, |w| w.state == "no-clean"));
        ensure!(w.screen().body.contains(&first)); // still the backup from before the write
        let saved_img = std::fs::read(&first).map_err(|e| Stop::Fail(e.to_string()))?;
        ensure!(slot_state(&saved_img, d.slots[0]) == "ok");
        Ok(())
    })();
    hooks::set(saved);
    let _ = std::fs::remove_dir_all(&home);
    r?;
    Ok("window")
}

#[cfg(test)]
mod tests {
    #[test]
    fn selftest_passes() {
        let (r, said) = super::quiet(super::run);
        assert_eq!(r.map_err(|e| e.to_string()), Ok(0), "{said}");
        assert!(said.starts_with("selftest OK"));
    }
}

/// itefix.exe --demo: the window on a simulated controller stuck in ITE Upgrade Mode (app B broken,
/// app A fine, nothing in the repo), to see every screen on a computer without the problem
pub fn demo_flow() -> Flow {
    let mut rnd = Rng(0x1D7FF_3C030);
    let mut img = rnd.bytes(CHIP_SIZE);
    img[0x3C000..].fill(0xFF);
    put_u32s(&mut img, 0x3C030, &[0x2002, 0x1D7FF, 0x2000, 0x20002, 0x3B7FF, 0x20000]);
    img[0x3C048] = 0;
    put_u16(&mut img, 0x3C04A, 0x8252);
    img[0x2010..0x2024].copy_from_slice(b"FGA00000.DEMO  .415\0");
    checksum(&mut img, 0x2000, 0x1D7FF);
    checksum(&mut img, 0x20000, 0x3B7FF);
    img[0x21000] ^= 0x10;
    let get: GetFn = Arc::new(|u: &str| if u.ends_with("index.json") { Ok(b"[]".to_vec()) } else { Err("404".into()) });
    Flow::new(Some(vec![dev(ITE_VID, ITE_PID, "ITE Upgrade Mode")]), Some(Chip::new(SimChip::shared(&img).transport())), get, true)
}
