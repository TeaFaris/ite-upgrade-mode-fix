//! the commands

use crate::chip::Chip;
use crate::fix::{cmd_clear, confirm, plan, ref_and_layout, run_fix, write, Facts, Get};
use crate::hid::{controller_state, find_devices, isp_path, Dev};
use crate::hooks;
use crate::image::*;
use crate::out::{die, write as out_write, Stop, Stream, R};
use crate::sha256::sha256_hex;
use crate::{say, REPO, VERSION};

pub fn cmd_status() -> R<i32> {
    say!("itefix {VERSION}, laptop: {}", hooks::model_name());
    let devs = find_devices();
    let isp = devs.iter().any(|d| (d.vid, d.pid) == (ITE_VID, ITE_PID));
    let nkey = devs.iter().any(|d| d.vid == ASUS_VID);
    for d in &devs {
        say!("  {:04x}:{:04x}  {}  {}", d.vid, d.pid, d.path, d.name);
    }
    if nkey && !isp {
        say!("keyboard controller runs normally. Nothing to fix.");
        return Ok(0);
    }
    if isp {
        say!("keyboard controller is stuck in ITE Upgrade Mode (048D:89DB).");
        say!("next step: 'itefix dump' (read only), then 'itefix info <dump>'.");
        return Ok(3);
    }
    if cfg!(target_os = "linux") && hooks::euid() != 0 {
        say!("nothing found. Try again with sudo.");
    } else {
        say!("no ASUS N-KEY or ITE Upgrade Mode device found.");
    }
    Ok(1)
}

pub fn cmd_dump(output: Option<&str>, passes: usize) -> R<i32> {
    let mut chip = Chip::open()?;
    let mut all: Vec<Vec<u8>> = Vec::new();
    for p in 1..=passes {
        let t = hooks::now();
        let img = chip.read_range(0, CHIP_SIZE)?;
        say!("  pass {p}: {:.0}s sha256 {}...", hooks::now() - t, short_sha(&img));
        all.push(img);
    }
    let stable = all.iter().all(|x| *x == all[0]);
    let out = output.map(String::from).unwrap_or_else(|| format!("kbd-dump-{}.bin", hooks::stamp()));
    std::fs::write(&out, &all[0]).map_err(|e| Stop::Fail(format!("{out}: {e}")))?;
    say!("saved {out}  sha256 {}", sha256_hex(&all[0]));
    if !stable {
        say!("WARNING: passes differ. Some cells read unstable. Run dump again, compare, keep the copy with valid checksums.");
    }
    describe(&all[0], &out);
    say!("keep this file somewhere safe (cloud, phone). It is your clean copy for 'itefix refresh'.");
    Ok(if stable { 0 } else { 2 })
}

pub fn cmd_info(file: &str) -> R<i32> {
    if let Some(flat) = std::fs::read(file).ok().as_deref().and_then(cfu_payload) {
        let records = std::fs::metadata(file).map(|m| m.len() / 37).unwrap_or(0);
        say!("== {file} (ASUS CFU payload, {records} records, sha256 {}...)", short_sha(&flat));
        let names: std::collections::BTreeSet<String> =
            strings_at(&flat, b"FGA").into_iter().map(|(_, n)| n.trim().to_string()).filter(|n| n.matches('.').count() == 2).collect();
        let names: Vec<String> = names.into_iter().collect();
        say!("  firmware   : {}", if names.is_empty() { "no FGA name found".to_string() } else { names.join(", ") });
        say!("  apps       : {:#x} bytes, app A then app B. where one ends depends on the chip's layout, fix checks both checksums against it", flat.len());
        return Ok(0);
    }
    let (img, kind) = load_image(file)?;
    describe(&img, &format!("{file} ({kind}, sha256 {}...)", short_sha(&img)));
    Ok(0)
}

fn writable(d: &Descriptor, slots: &str) -> std::collections::BTreeSet<usize> {
    slots.chars().flat_map(|n| slot_sectors(d.slots[if n == 'A' { 0 } else { 1 }])).collect()
}

pub fn cmd_refresh(reference: &str, slots: &str, yes: bool) -> R<i32> {
    let (r, d) = ref_and_layout(reference)?;
    let slots = slots.to_uppercase();
    let mut chip = Chip::open()?;
    chip.writable = writable(&d, &slots);
    let sectors = plan(&mut chip, &r, &d, &slots, false)?;
    let names: Vec<String> = slots.chars().map(String::from).collect();
    confirm(yes, &format!("about to erase and rewrite app {} ({} sectors) from the reference. Laptop on AC power, don't close the lid.", names.join(", "), sectors.len()))?;
    write(&mut chip, &r, &sectors, None)
}

pub fn cmd_flash(image: &str, slots: &str, yes: bool) -> R<i32> {
    let (r, d) = ref_and_layout(image)?;
    let slots = slots.to_uppercase();
    let mut chip = Chip::open()?;
    chip.writable = writable(&d, &slots);
    let sectors = plan(&mut chip, &r, &d, &slots, true)?;
    confirm(yes, "flash writes app code that is DIFFERENT from what is on the chip. Only use an official ASUS image for your exact model. Bootloader and ISP block matched, so the layout fits.")?;
    write(&mut chip, &r, &sectors, None)
}

pub fn cmd_check(reference: &str) -> R<i32> {
    let (r, d) = ref_and_layout(reference)?;
    let mut chip = Chip::open()?;
    plan(&mut chip, &r, &d, "A", true)?;
    Ok(0)
}

/// for udev / scheduled task: refresh from the stored reference if the controller is stuck
pub fn cmd_auto(reference: &str) -> R<i32> {
    if isp_path().is_none() {
        say!("controller is not in ITE Upgrade Mode, nothing to do");
        return Ok(0);
    }
    cmd_refresh(reference, "A", true)
}

pub fn cmd_fix(yes: bool) -> R<i32> {
    if cfg!(target_os = "linux") && hooks::euid() != 0 {
        return Err(die("run it with sudo:  sudo itefix fix", 1));
    }
    let devs = find_devices();
    if isp_path().is_none() {
        if devs.iter().any(|d| d.vid == ASUS_VID) {
            say!("your keyboard controller works normally right now (0B05 N-KEY). nothing to fix.");
            say!("if the keyboard still doesn't type, it's something else (keys, cable, settings).");
            return Ok(0);
        }
        return Err(die("keyboard controller not found at all. this tool only helps when it shows up as 048D:89DB \"ITE Upgrade Mode\".", 1));
    }
    let mut chip = Chip::open()?;
    let get = |u: &str| hooks::fetch(u);
    let mut ask = |p: &str, _: &Facts| hooks::input(p);
    run_fix(&mut chip, yes, &get, true, &mut ask, None, &mut Facts::default())
}

const UDEV: &str = "ACTION==\"add\", SUBSYSTEM==\"hidraw\", ATTRS{idVendor}==\"048d\", ATTRS{idProduct}==\"89db\", TAG+=\"systemd\", ENV{SYSTEMD_WANTS}+=\"itefix-auto.service\"\n";

pub fn cmd_install_auto(reference: &str) -> R<i32> {
    if !cfg!(target_os = "linux") {
        return Err(die("install-auto is Linux only for now. On Windows run 'itefix refresh' by hand.", 1));
    }
    if hooks::euid() != 0 {
        return Err(die("run as root", 1));
    }
    let (r, d) = ref_and_layout(reference)?;
    if !slot_ok(&r, d.slots[0]).0 {
        return Err(die("app A in this reference has a bad checksum, it can't be used for auto repair", 1));
    }
    let fail = |e: std::io::Error| Stop::Fail(e.to_string());
    std::fs::create_dir_all("/var/lib/itefix").map_err(fail)?;
    let dst = "/var/lib/itefix/reference.bin";
    let _ = std::fs::remove_file(dst);
    std::fs::write(dst, &r).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o444)).map_err(fail)?;
    }
    let exe = std::env::current_exe().and_then(|p| p.canonicalize()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "/usr/local/bin/itefix".into());
    let unit = format!("[Unit]\nDescription=itefix: repair the ASUS keyboard controller stuck in ITE Upgrade Mode\n\n[Service]\nType=oneshot\nExecStart={exe} auto --ref {dst}\nTimeoutStartSec=15min\n");
    std::fs::write("/etc/systemd/system/itefix-auto.service", unit).map_err(fail)?;
    std::fs::write("/etc/udev/rules.d/99-itefix.rules", UDEV).map_err(fail)?;
    let _ = std::process::Command::new("sh").arg("-c").arg("systemctl daemon-reload; udevadm control --reload").status();
    say!("installed. When the controller shows up as 048D:89DB, {exe} refreshes app A from {dst}.");
    say!("log: journalctl -u itefix-auto");
    Ok(0)
}

/// itefix-cli.exe started with a double click: no terminal knowledge needed. checks, explains, runs the
/// normal fix (which still asks for YES) and never closes the window by itself, so the text can be read.
pub fn double_click_mode(devices: Option<Vec<Dev>>, chip: Option<Chip>, get: Get, inp: &mut dyn FnMut(&str) -> Option<String>, backup: bool) -> i32 {
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| double_click_inner(devices, chip, get, &mut *inp, backup)))
        .unwrap_or_else(|p| Err(Stop::Fail(crate::out::panic_text(p))));
    let rc = report(r);
    if rc != 0 {
        say!("\nif you're stuck: copy everything in this window and open an issue, I'll help:");
        say!("  https://github.com/{REPO}/issues");
    }
    let _ = inp("\npress Enter to close this window ");
    rc
}

/// what stopped the double click mode, said in the window
pub fn report(r: R<i32>) -> i32 {
    match r {
        Ok(c) => c,
        Err(Stop::Exit(c)) => c,
        Err(Stop::Text(t)) => {
            say!("\n{t}");
            1
        }
        Err(Stop::Io(t) | Stop::Fail(t)) => {
            say!("\nsomething went wrong:\n{t}");
            1
        }
    }
}

fn double_click_inner(devices: Option<Vec<Dev>>, chip: Option<Chip>, get: Get, inp: &mut dyn FnMut(&str) -> Option<String>, backup: bool) -> R<i32> {
    say!("itefix {VERSION}: repairs the built-in keyboard of ASUS ROG laptops stuck in \"ITE Upgrade Mode\".");
    say!("you need a USB keyboard plugged in (you'll have to type), and keep the charger in.\n");
    say!("checking the keyboard controller ...");
    let devs = devices.unwrap_or_else(find_devices);
    match controller_state(&devs) {
        "stuck" => {
            say!("  it's stuck in ITE Upgrade Mode (048D:89DB). that's exactly what this program fixes.\n");
            let mut c = match chip {
                Some(c) => c,
                None => Chip::open()?,
            };
            let mut ask = |p: &str, _: &Facts| inp(p);
            let rc = run_fix(&mut c, false, get, backup, &mut ask, None, &mut Facts::default())?;
            if rc == 0 {
                say!("\non Windows a normal Shut down doesn't really turn things off (Fast Startup). hold Shift");
                say!("while you click Shut down, wait 30 seconds, then turn the laptop on.");
            }
            Ok(rc)
        }
        "unreachable" => {
            say!("  it shows up as 048D:89DB \"ITE Upgrade Mode\", but without the part this program talks to");
            say!("  (no feature reports). nothing was written.");
            Ok(1)
        }
        "normal" => {
            say!("  it works normally right now. nothing to fix.");
            say!("  if the keyboard still doesn't type, it's something else (the keys, the cable inside, settings).");
            say!("  this program can't help with that.");
            Ok(0)
        }
        _ => {
            say!("  keyboard controller not found, neither working nor stuck. this program only helps ASUS ROG");
            say!("  laptops whose keyboard chip shows up as 048D:89DB \"ITE Upgrade Mode\" (in Device Manager:");
            say!("  HID\\VID_048D&PID_89DB). if you see that there, open an issue with the text in this window.");
            Ok(1)
        }
    }
}

// ----------------------------------------------------------------------------- arguments

pub const COMMANDS: [&str; 12] = ["status", "fix", "dump", "info", "check", "refresh", "clear", "flash", "auto", "install-auto", "selftest", "gui"];

// the help texts argparse printed in 0.6.0 (80 columns)
const USAGE: &str = "usage: itefix [-h] [--version]\n              {status,fix,dump,info,check,refresh,clear,flash,auto,install-auto,selftest,gui} ...\n";

const HELP: &str = "usage: itefix [-h] [--version]\n              {status,fix,dump,info,check,refresh,clear,flash,auto,install-auto,selftest,gui} ...\n\nASUS ROG keyboard stuck in ITE Upgrade Mode (048D:89DB): dump, check, repair.\n\npositional arguments:\n  {status,fix,dump,info,check,refresh,clear,flash,auto,install-auto,selftest,gui}\n    status              what the keyboard controller shows up as right now\n    fix                 the easy way: backup, pick the right firmware, repair\n                        (asks before writing)\n    dump                read the whole 256 KiB flash (read only, safe)\n    info                show what is inside a dump or an ASUS FGA image\n                        (offline)\n    check               compare the chip with a reference dump (read only)\n    refresh             rewrite app sectors from your own good dump (fixes\n                        leaked bits)\n    clear               clear leaked bits at the given addresses on the chip\n                        (asks before writing)\n    flash               write app sectors from an official ASUS image of the\n                        SAME model\n    auto                non interactive refresh, for udev/systemd\n    install-auto        Linux: repair automatically whenever 048D:89DB shows\n                        up\n    selftest            test the write logic on a simulated chip (no hardware)\n    gui                 the window, same as double clicking itefix.exe\n\noptions:\n  -h, --help            show this help message and exit\n  --version             show program's version number and exit\n";

fn cmd_help(cmd: &str) -> &'static str {
    match cmd {
        "status" => "usage: itefix status [-h]\n\noptions:\n  -h, --help  show this help message and exit\n",
        "fix" => "usage: itefix fix [-h] [-y]\n\noptions:\n  -h, --help  show this help message and exit\n  -y, --yes\n",
        "dump" => "usage: itefix dump [-h] [-o OUTPUT] [--passes PASSES]\n\noptions:\n  -h, --help           show this help message and exit\n  -o, --output OUTPUT\n  --passes PASSES\n",
        "info" => "usage: itefix info [-h] file\n\npositional arguments:\n  file\n\noptions:\n  -h, --help  show this help message and exit\n",
        "check" => "usage: itefix check [-h] --ref REF\n\noptions:\n  -h, --help  show this help message and exit\n  --ref REF\n",
        "refresh" => "usage: itefix refresh [-h] --ref REF [--slots {A,B,AB,a,b,ab}] [-y]\n\noptions:\n  -h, --help            show this help message and exit\n  --ref REF\n  --slots {A,B,AB,a,b,ab}\n  -y, --yes\n",
        "clear" => "usage: itefix clear [-h] [-y] spot [spot ...]\n\npositional arguments:\n  spot        where a bit leaked: 0x16900, or 0x16900:20 with the bits to clear\n\noptions:\n  -h, --help  show this help message and exit\n  -y, --yes\n",
        "flash" => "usage: itefix flash [-h] [--slots {A,B,AB,a,b,ab}] [-y] image\n\npositional arguments:\n  image\n\noptions:\n  -h, --help            show this help message and exit\n  --slots {A,B,AB,a,b,ab}\n  -y, --yes\n",
        "auto" => "usage: itefix auto [-h] --ref REF\n\noptions:\n  -h, --help  show this help message and exit\n  --ref REF\n",
        "install-auto" => "usage: itefix install-auto [-h] --ref REF\n\noptions:\n  -h, --help  show this help message and exit\n  --ref REF\n",
        "selftest" => "usage: itefix selftest [-h]\n\noptions:\n  -h, --help  show this help message and exit\n",
        "gui" => "usage: itefix gui [-h]\n\noptions:\n  -h, --help  show this help message and exit\n",
        _ => "",
    }
}

fn cmd_usage(cmd: &str) -> &'static str {
    cmd_help(cmd).split("\n\n").next().unwrap_or("")
}

fn arg_error(cmd: Option<&str>, msg: &str) -> Stop {
    let text = match cmd {
        Some(c) => format!("{}\nitefix {c}: error: {msg}\n", cmd_usage(c)),
        None => format!("{USAGE}itefix: error: {msg}\n"),
    };
    out_write(Stream::Err, &text);
    Stop::Exit(2)
}

#[derive(Default)]
struct Args {
    yes: bool,
    output: Option<String>,
    passes: usize,
    reference: Option<String>,
    slots: String,
    pos: Vec<String>,
}

fn parse(cmd: &str, rest: &[String]) -> R<Args> {
    let mut a = Args { passes: 2, slots: "A".into(), ..Default::default() };
    let takes = |o: &str| -> bool {
        matches!((cmd, o), ("fix" | "refresh" | "clear" | "flash", "-y" | "--yes"))
    };
    let mut i = 0;
    while i < rest.len() {
        let arg = rest[i].as_str();
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) if k.starts_with("--") || k == "-y" => (k, Some(v.to_string())),
            _ => (arg, None),
        };
        if let (true, Some(v)) = (takes(key), &inline) {
            // a switch takes no value: "--yes=no" must not mean yes
            return Err(arg_error(Some(cmd), &format!("argument -y/--yes: ignored explicit argument '{v}'")));
        }
        let mut value = |name: &str| -> R<String> {
            if let Some(v) = inline.clone() {
                return Ok(v);
            }
            i += 1;
            rest.get(i).cloned().ok_or_else(|| arg_error(Some(cmd), &format!("argument {name}: expected one argument")))
        };
        match key {
            "-h" | "--help" => {
                out_write(Stream::Out, cmd_help(cmd));
                return Err(Stop::Exit(0));
            }
            k if takes(k) => a.yes = true,
            "-o" | "--output" if cmd == "dump" => a.output = Some(value("-o/--output")?),
            "--passes" if cmd == "dump" => {
                let v = value("--passes")?;
                a.passes = v.parse().map_err(|_| arg_error(Some(cmd), &format!("argument --passes: invalid int value: '{v}'")))?;
            }
            "--ref" if matches!(cmd, "check" | "refresh" | "auto" | "install-auto") => a.reference = Some(value("--ref")?),
            "--slots" if matches!(cmd, "refresh" | "flash") => {
                let v = value("--slots")?;
                if !["A", "B", "AB", "a", "b", "ab"].contains(&v.as_str()) {
                    return Err(arg_error(Some(cmd), &format!("argument --slots: invalid choice: '{v}' (choose from 'A', 'B', 'AB', 'a', 'b', 'ab')")));
                }
                a.slots = v;
            }
            k if k.starts_with('-') && k.len() > 1 => {
                return Err(arg_error(None, &format!("unrecognized arguments: {arg}")));
            }
            _ => a.pos.push(arg.to_string()),
        }
        i += 1;
    }
    let want_pos = usize::from(matches!(cmd, "info" | "flash" | "clear"));
    if a.pos.len() < want_pos {
        let name = match cmd {
            "info" => "file",
            "clear" => "spot",
            _ => "image",
        };
        return Err(arg_error(Some(cmd), &format!("the following arguments are required: {name}")));
    }
    if a.pos.len() > want_pos && cmd != "clear" {
        return Err(arg_error(None, &format!("unrecognized arguments: {}", a.pos[want_pos..].join(" "))));
    }
    if matches!(cmd, "check" | "refresh" | "auto" | "install-auto") && a.reference.is_none() {
        return Err(arg_error(Some(cmd), "the following arguments are required: --ref"));
    }
    Ok(a)
}

pub fn run(args: &[String]) -> R<i32> {
    let Some(first) = args.first() else {
        out_write(Stream::Out, HELP);
        return Ok(0);
    };
    match first.as_str() {
        "-h" | "--help" => {
            out_write(Stream::Out, HELP);
            return Ok(0);
        }
        "--version" => {
            say!("{VERSION}");
            return Ok(0);
        }
        _ => {}
    }
    let cmd = first.as_str();
    if !COMMANDS.contains(&cmd) {
        let names: Vec<String> = COMMANDS.iter().map(|c| format!("'{c}'")).collect();
        return Err(arg_error(None, &format!("argument cmd: invalid choice: '{cmd}' (choose from {})", names.join(", "))));
    }
    let a = parse(cmd, &args[1..])?;
    let r = a.reference.as_deref().unwrap_or("");
    match cmd {
        "status" => cmd_status(),
        "fix" => cmd_fix(a.yes),
        "dump" => cmd_dump(a.output.as_deref(), a.passes),
        "info" => cmd_info(&a.pos[0]),
        "check" => cmd_check(r),
        "refresh" => cmd_refresh(r, &a.slots, a.yes),
        "clear" => cmd_clear(&a.pos, a.yes),
        "flash" => cmd_flash(&a.pos[0], &a.slots, a.yes),
        "auto" => cmd_auto(r),
        "install-auto" => cmd_install_auto(r),
        "selftest" => crate::selftest::run(),
        "gui" => gui(),
        _ => unreachable!(),
    }
}

#[cfg(windows)]
fn gui() -> R<i32> {
    Ok(crate::win::run(None, false))
}

#[cfg(not(windows))]
fn gui() -> R<i32> {
    Err(die("the window is part of itefix.exe on Windows. here every command works in the terminal: sudo itefix fix", 1))
}

/// run a command line, print what stopped it, give the exit code
pub fn main(args: &[String]) -> i32 {
    match run(args) {
        Ok(c) => c,
        Err(Stop::Exit(c)) => c,
        Err(Stop::Text(t)) => {
            out_write(Stream::Err, &format!("{t}\n"));
            1
        }
        Err(Stop::Io(t) | Stop::Fail(t)) => {
            out_write(Stream::Err, &format!("error: {t}\n"));
            1
        }
    }
}

pub fn fetch_get() -> impl Fn(&str) -> Result<Vec<u8>, String> {
    |u: &str| hooks::fetch(u)
}


#[cfg(test)]
mod tests {
    use super::main;
    use crate::out::{capture, Stream};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn run(args: &[&str]) -> (i32, String) {
        let err = Rc::new(RefCell::new(String::new()));
        let e2 = err.clone();
        capture(Some(Box::new(move |s, t| {
            if s == Stream::Err {
                e2.borrow_mut().push_str(t)
            }
        })));
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let rc = main(&args);
        capture(None);
        let e = err.borrow().clone();
        (rc, e)
    }

    #[test]
    fn yes_with_a_value_is_refused_like_argparse() {
        // "--yes=no" must never mean yes: argparse stopped with exit 2 before anything ran
        for (args, cmd, value) in [
            (&["fix", "--yes=no"][..], "fix", "no"),
            (&["fix", "-y=1"][..], "fix", "1"),
            (&["refresh", "--ref", "x.bin", "--yes=0"][..], "refresh", "0"),
            (&["flash", "--yes=", "img"][..], "flash", ""),
        ] {
            let (rc, err) = run(args);
            assert_eq!(rc, 2, "{args:?}");
            assert!(err.starts_with(&format!("usage: itefix {cmd} ")), "{err}");
            assert!(err.ends_with(&format!("itefix {cmd}: error: argument -y/--yes: ignored explicit argument '{value}'\n")), "{err}");
        }
    }
}
