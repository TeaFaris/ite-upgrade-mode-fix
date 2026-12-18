//! no clean firmware on Windows: ASUS's own keyboard tool can still have it (#2, #5). in update mode it
//! quits unless the firmware version is in the registry, so fix prints the exact command for this chip

use itefix::chip::Chip;
use itefix::fix::{run_fix, Facts};
use itefix::hooks::{self, Hooks};
use itefix::image::*;
use itefix::out::{self, Stop};
use itefix::sim::SimChip;
use std::cell::RefCell;
use std::rc::Rc;

fn fix_on(windows: bool) -> (Result<i32, Stop>, String) {
    let mut stuck = load_image("firmware/GX650PZ/FGA01400.GX650PZ.304.bin").unwrap().0;
    stuck[0x1038D] |= 0x10; // in code: nothing in itefix can repair it without a file
    let text = Rc::new(RefCell::new(String::new()));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |_, s| t2.borrow_mut().push_str(s))));
    let old = hooks::set(Hooks { no_sleep: true, windows: Some(windows), local_dirs: Some(vec![]), ..Hooks::default() });
    let sim = SimChip::shared(&stuck);
    let offline = |_: &str| -> Result<Vec<u8>, String> { Err("no network".into()) };
    let mut ask = |_: &str, _: &Facts| Some("YES".to_string());
    let r = run_fix(&mut Chip::new(sim.transport()), false, &offline, false, &mut ask, None, &mut Facts::default());
    hooks::set(old);
    out::capture(None);
    let t = text.borrow().clone();
    (r, t)
}

#[test]
fn on_windows_the_registry_command_for_the_asus_tool_is_printed() {
    let (r, said) = fix_on(true);
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(said.contains(r#"reg add "HKLM\SOFTWARE\ASUS\Nkey_info" /v "FW version" /t REG_SZ /d "FGA01400.GX650PZ.304" /f /reg:64"#), "{said}");
    assert!(said.contains("ROG Keyboard Firmware Update"), "{said}");
}

#[test]
fn elsewhere_it_is_not() {
    let (r, said) = fix_on(false);
    assert!(matches!(r, Err(Stop::Exit(4))), "{said}");
    assert!(!said.contains("reg add"), "{said}");
}
