//! itefix-tools: keeps the generated files of the repo in step with firmware/.
//!   cargo run -p itefix-tools -- index          firmware/index.json and the table in firmware/README.md
//!   cargo run -p itefix-tools -- pages [--check] docs/models/, one page per laptop model

use itefix::image::{chip_firmware, find_descriptor, load_image, slot_ok, FGA_HEADER};
use itefix::json::{self, quote, Json};
use itefix::sha256::sha256_hex;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const REPO: &str = "https://github.com/TeaFaris/ite-upgrade-mode-fix";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

// ------------------------------------------------------------------------------------------ index

const PACKAGES: [(&str, &str); 4] = [
    ("206", "ROGNkeyFWupdate V3.8.3.007"),
    ("315", "ROGNkeyFWupdate V3.8.3.007"),
    ("214", "ROGNkeyFWupdate V4.8.3.003"),
    ("317", "ROGNkeyFWupdate V4.8.3.003"),
];

/// where a file came from when it isn't an ASUS $INVENTEC package, by path prefix
const EXTRACTED: &[(&str, &str)] = &[
    ("asus/GA503", "ASUS ROG keyboard tool, shared in issue #2"),
    ("GA402XZ/", "dump from a real laptop (#9, #12), one leaked bit in app B fixed, booted"),
    ("GU603VV/", "dump from a real laptop (#11), one leaked bit in app B fixed, booted"),
    ("GU603ZM/", "dump from a real laptop (#13), one leaked bit in app A fixed, booted"),
    ("GX650PZ/", "dump from a real laptop (#14), one leaked bit in app A fixed, booted"),
    ("GA401QM/", "dump from a real laptop (#16), one leaked bit in app A fixed, booted"),
    ("H7606WP/", "dump from a real laptop (#3), half written app A rewritten from the official ASUS CFU payload, booted"),
];

const KEYS: [&str; 8] = ["model", "version", "file", "sha256", "boot_sha256", "source", "app_a", "app_b"];

/// every file under dir, each directory's files sorted, then its subdirectories
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            dirs.push(p);
        } else {
            files.push(p);
        }
    }
    files.sort();
    dirs.sort();
    out.extend(files);
    for d in dirs {
        walk(&d, out);
    }
}

fn index() -> i32 {
    let fw = root().join("firmware");
    let mut paths = Vec::new();
    walk(&fw, &mut paths);
    let mut entries: Vec<BTreeMap<&str, String>> = Vec::new();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with(".md") || name.ends_with(".json") {
            continue;
        }
        let rel = path.strip_prefix(&fw).unwrap().to_string_lossy().replace('\\', "/");
        let raw = fs::read(&path).unwrap();
        let (img, _) = match load_image(&path.to_string_lossy()) {
            Ok(x) => x,
            Err(e) => panic!("{rel}: {e}"),
        };
        let d = find_descriptor(&img);
        let (model, version) = chip_firmware(&img);
        let (Some(d), Some(model)) = (d, model) else {
            println!("skip {rel}: layout or name not recognized");
            continue;
        };
        let version = version.unwrap_or_default();
        let official = raw.starts_with(FGA_HEADER);
        let state = |s: (usize, usize, usize)| {
            if img[s.2..=s.1].iter().all(|&b| b == 0xFF) {
                "blank"
            } else if slot_ok(&img, s).0 {
                "OK"
            } else {
                "BAD"
            }
        };
        let source = match EXTRACTED.iter().find(|(k, _)| rel.starts_with(k)) {
            Some((_, v)) => v.to_string(),
            None if official => format!("ASUS {}", PACKAGES.iter().find(|(v, _)| *v == version).map(|x| x.1).unwrap_or("package")),
            None => "dump from a real laptop".into(),
        };
        let mut e = BTreeMap::new();
        e.insert("model", model);
        e.insert("version", version);
        e.insert("file", rel);
        e.insert("sha256", sha256_hex(&raw));
        e.insert("boot_sha256", sha256_hex(&img[..0x2000]));
        e.insert("source", source);
        e.insert("app_a", state(d.slots[0]).into());
        e.insert("app_b", state(d.slots[1]).into());
        entries.push(e);
    }
    entries.sort_by(|a, b| (&a["model"], &a["version"]).cmp(&(&b["model"], &b["version"])));

    // json.dump(indent=1) of Python
    let mut out = String::from("[");
    for (i, e) in entries.iter().enumerate() {
        out.push_str(if i == 0 { "\n {" } else { ",\n {" });
        for (k, key) in KEYS.iter().enumerate() {
            out.push_str(if k == 0 { "\n  " } else { ",\n  " });
            out.push_str(&format!("{}: {}", quote(key), quote(&e[key])));
        }
        out.push_str("\n }");
    }
    out.push_str(if entries.is_empty() { "]\n" } else { "\n]\n" });
    fs::write(fw.join("index.json"), out).unwrap();

    let mut rows = vec!["| model | firmware | file | source | app A | app B |".to_string(), "|---|---|---|---|---|---|".to_string()];
    for e in &entries {
        let short = e["file"].rsplit('/').next().unwrap();
        rows.push(format!("| {} | .{} | [{short}]({}) | {} | {} | {} |", e["model"], e["version"], e["file"], e["source"], e["app_a"], e["app_b"]));
    }
    let table = rows.join("\n");
    let readme = fw.join("README.md");
    let text = fs::read_to_string(&readme).unwrap();
    let (start, end) = ("<!-- index:start -->", "<!-- index:end -->");
    if let (Some(a), Some(b)) = (text.find(start), text.find(end)) {
        let new = format!("{}\n{table}\n{}", &text[..a + start.len()], &text[b..]);
        fs::write(&readme, new).unwrap();
    }
    let models: BTreeSet<&String> = entries.iter().map(|e| &e["model"]).collect();
    println!("{} entries, {} models", entries.len(), models.len());
    0
}

// ------------------------------------------------------------------------------------------ pages

/// model code prefix: what ASUS sells it as. longest prefix wins
const FAMILIES: [(&str, &str); 20] = [
    ("G614", "ROG Strix G16"),
    ("G615", "ROG Strix G16"),
    ("G814", "ROG Strix G18"),
    ("G815", "ROG Strix G18"),
    ("G634", "ROG Strix SCAR 16"),
    ("G635", "ROG Strix SCAR 16"),
    ("G834", "ROG Strix SCAR 18"),
    ("G835", "ROG Strix SCAR 18"),
    ("G713", "ROG Strix G17"),
    ("G733", "ROG Strix SCAR 17"),
    ("G533", "ROG Strix SCAR 15"),
    ("GA401", "ROG Zephyrus G14"),
    ("GA402", "ROG Zephyrus G14"),
    ("GA503", "ROG Zephyrus G15"),
    ("GU603Z", "ROG Zephyrus M16"),
    ("GU603V", "ROG Zephyrus G16"),
    ("GU605", "ROG Zephyrus G16"),
    ("GX650", "ROG Zephyrus Duo 16"),
    ("H7606", "ProArt P16"),
    ("", ""),
];

fn family(model: &str) -> &'static str {
    FAMILIES
        .iter()
        .filter(|(p, _)| !p.is_empty() && model.starts_with(p))
        .max_by_key(|(p, _)| p.len())
        .map(|x| x.1)
        .unwrap_or("ROG")
}

fn issue_links(nums: &[i64]) -> String {
    nums.iter().map(|n| format!("[#{n}]({REPO}/issues/{n})")).collect::<Vec<_>>().join(", ")
}

fn facts(files: &[&Json], extra: Option<&Json>) -> Vec<String> {
    let mut out = Vec::new();
    let mut clean: Vec<&Json> = files.iter().copied().filter(|e| e.s("app_a") == "OK" || e.s("app_b") == "OK").collect();
    if !clean.is_empty() {
        out.push("**clean firmware in this project.** `itefix fix` picks the right file by itself, even if the firmware on your chip is completely gone:".into());
        out.push(String::new());
        clean.sort_by(|a, b| a.s("version").cmp(b.s("version")));
        for e in clean {
            let ok: Vec<&str> = [("A", e.s("app_a")), ("B", e.s("app_b"))].iter().filter(|x| x.1 == "OK").map(|x| x.0).collect();
            let what = if ok.len() == 2 { "both copies clean".to_string() } else { format!("only app {} is clean, only that copy is used", ok[0]) };
            let src = if e.s("source").starts_with("ASUS") { "official ASUS firmware" } else { e.s("source") };
            out.push(format!("- .{}: {src}, {what} ([file]({REPO}/blob/main/firmware/{}))", e.s("version"), e.s("file")));
        }
    } else {
        out.push(format!(
            "**no clean firmware for this model in the project yet.** itefix still reads the chip first. if only one of the two copies on it leaked and the other is fine, it writes the good one back fresh, sometimes that's enough. a bit that leaked into empty space, where the firmware has only zeros, it clears by itself. if it says \"no clean dump\", nothing was written: open an issue with your backup file. the leaked bit can often be found by hand (like in [#11]({REPO}/issues/11), [#13]({REPO}/issues/13), [#14]({REPO}/issues/14))."
        ));
    }
    if let Some(x) = extra {
        out.push(String::new());
        let label = if x.s("status") == "fixed" { "fixed before" } else { "being looked at" };
        let nums: Vec<i64> = x.get("issues").map(|v| v.arr().iter().filter_map(|n| n.int()).collect()).unwrap_or_default();
        let wher = if nums.is_empty() { String::new() } else { format!(" ({})", issue_links(&nums)) };
        out.push(format!("**{label}:** {}{wher}.", x.s("note")));
    }
    out
}

fn page(model: &str, files: &[&Json], extra: Option<&Json>) -> String {
    let fam = family(model);
    let aka: Vec<&str> = extra.and_then(|x| x.get("aka")).map(|a| a.arr().iter().filter_map(|v| v.str()).collect()).unwrap_or_default();
    let names = if aka.is_empty() { model.to_string() } else { format!("{model} ({})", aka.join(", ")) };
    let title = format!("ASUS {fam} {model} keyboard not working, ITE Upgrade Mode fix");
    let desc = format!("ASUS {fam} {names} built-in keyboard dead, even in BIOS, 048D:89DB ITE Upgrade Mode in Device Manager. what I know about this model and a free tool that fixes it on Windows and Linux.");
    let exe = format!("{REPO}/releases/latest/download/itefix.exe");
    let mut lines: Vec<String> = vec![
        "---".into(),
        format!("title: \"{title}\""),
        format!("description: \"{desc}\""),
        format!("tagline: \"keyboard dead, even in BIOS? what I know about the {model} and how to fix it\""),
        "lang: en".into(),
        "---".into(),
        String::new(),
        format!("# {fam} {names}: keyboard not working"),
        String::new(),
        format!("the built-in keyboard of your {model} is dead everywhere, even in BIOS, the touchpad still works, and Device Manager shows `HID\\VID_048D&PID_89DB` (\"ITE Upgrade Mode\")? then the keyboard controller is stuck in its update mode. it often comes back by itself after about 10 minutes. why that happens is on the [main page](../)."),
        String::new(),
        format!("## what I know about the {model}"),
        String::new(),
    ];
    lines.extend(facts(files, extra));
    lines.extend([
        String::new(),
        "## fix it on Windows".into(),
        String::new(),
        "1. plug in the charger".into(),
        format!("2. download [itefix.exe]({exe}) and open it. if Windows says \"Windows protected your PC\": click **More info**, then **Run anyway** (the program isn't signed, that costs money every year)"),
        "3. the window checks the keyboard chip. click **Repair keyboard**, it saves a backup and asks before writing: click **Write**".into(),
        "4. when it's done: hold Shift, click Shut down, wait 30 s, turn on".into(),
        String::new(),
        format!("Linux and the details: [step by step guide]({REPO}/blob/main/GUIDE.md). if it doesn't work, [open an issue]({REPO}/issues), I'll help."),
        String::new(),
        "[all models](./)".into(),
        String::new(),
    ]);
    lines.join("\n")
}

fn index_page(models: &BTreeSet<String>) -> String {
    let mut lines: Vec<String> = vec![
        "---".into(),
        "title: \"ASUS ROG laptops with a dead keyboard (ITE Upgrade Mode 048D:89DB), by model\"".into(),
        "description: \"which ASUS ROG and ProArt laptops itefix knows: clean keyboard firmware in the project, models already fixed, models being looked at.\"".into(),
        "lang: en".into(),
        "---".into(),
        String::new(),
        "# models".into(),
        String::new(),
        "every laptop I know something about. if yours isn't here, run itefix anyway: it reads the chip first, says what it can do and writes nothing without asking. [main page](../)".into(),
        String::new(),
    ];
    let mut by_family: BTreeMap<&str, Vec<&String>> = BTreeMap::new();
    for m in models {
        by_family.entry(family(m)).or_default().push(m);
    }
    for (fam, ms) in by_family {
        let links: Vec<String> = ms.iter().map(|m| format!("[{m}]({m}.html)")).collect();
        lines.push(format!("**{fam}:** {}", links.join(", ")));
        lines.push(String::new());
    }
    lines.join("\n")
}

fn pages(check: bool) -> i32 {
    let r = root();
    let index = json::parse(&fs::read_to_string(r.join("firmware/index.json")).unwrap()).unwrap();
    let extra_json = json::parse(&fs::read_to_string(r.join("tools/models_extra.json")).unwrap()).unwrap();
    let extra: BTreeMap<String, &Json> = extra_json.arr().iter().map(|e| (e.s("model").to_string(), e)).collect();
    let mut files: BTreeMap<String, Vec<&Json>> = BTreeMap::new();
    for e in index.arr() {
        files.entry(e.s("model").to_string()).or_default().push(e);
    }
    let models: BTreeSet<String> = files.keys().chain(extra.keys()).cloned().collect();
    let mut out: BTreeMap<String, String> = models
        .iter()
        .map(|m| (format!("{m}.md"), page(m, files.get(m).map(|v| v.as_slice()).unwrap_or(&[]), extra.get(m).copied())))
        .collect();
    out.insert("index.md".into(), index_page(&models));

    let dir = r.join("docs/models");
    fs::create_dir_all(&dir).unwrap();
    let mut changed = Vec::new();
    for (name, text) in &out {
        let path = dir.join(name);
        if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            changed.push(name.clone());
            if !check {
                fs::write(&path, text).unwrap();
            }
        }
    }
    for e in fs::read_dir(&dir).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.ends_with(".md") && !out.contains_key(&n) {
            changed.push(n);
            if !check {
                fs::remove_file(e.path()).unwrap();
            }
        }
    }
    if check {
        if !changed.is_empty() {
            changed.sort();
            println!("would change: {}", changed.join(", "));
            return 1;
        }
        println!("{} pages up to date", out.len());
        return 0;
    }
    println!("{} pages, {} changed", out.len(), changed.len());
    0
}

/// a dump from an issue: where the leaked bits most likely are. the empty space check fix does by itself,
/// then the code around every candidate looked up in firmware/ and in the dump's own good copy
fn leak(file: Option<&String>) -> i32 {
    use itefix::leak::{rank, strong, Corpus};
    let Some(file) = file else {
        eprintln!("usage: itefix-tools leak <dump>");
        return 2;
    };
    let (img, kind) = match itefix::image::load_image(file) {
        Ok(x) => x,
        Err(_) => return 1,
    };
    let Some(d) = itefix::image::describe(&img, &format!("{file} ({kind})")) else { return 1 };
    let mut corpus = Corpus::from_dir("firmware", &[]);
    for (i, s) in d.slots.iter().enumerate() {
        if itefix::image::slot_state(&img, *s) == "ok" {
            corpus.add_bytes(&format!("your app {}", itefix::image::ab(i)), &img[s.0..=s.1]);
        }
    }
    corpus.finish();
    for (i, s) in d.slots.iter().enumerate() {
        if itefix::image::slot_state(&img, *s) != "bad" {
            continue;
        }
        let name = itefix::image::ab(i);
        let (_, stored, calc) = itefix::image::slot_ok(&img, *s);
        let extra = stored.wrapping_sub(calc);
        println!("\napp {name}: sums {extra:#x} more than it should");
        if extra == 0 || extra >= 0x100 {
            println!("  that's not a few leaked bits, nothing to rank");
            continue;
        }
        if let Some(found) = itefix::image::lone_leaks(&img, *s) {
            let spots: Vec<String> = found.iter().map(|f| format!("{:#x}:{:02x}", f.0, f.1)).collect();
            println!("  in empty space, fix repairs this by itself. by hand: itefix clear {}", spots.join(" "));
            continue;
        }
        if extra.count_ones() > 1 {
            println!("  more than one bit: each one ranked on its own, they can also sit in the same byte");
        }
        for bit in (0..8).map(|k| 1u8 << k).filter(|b| extra as u8 & b != 0) {
            let r = rank(&img, *s, bit, &corpus);
            println!("  the {bit:#04x} bit, {} places where the code around it fits elsewhere only without it:", r.len());
            for c in r.iter().take(8) {
                let mut who: Vec<&str> = c.sources.iter().map(String::as_str).take(6).collect();
                if c.sources.len() > 6 {
                    who.push("...");
                }
                println!("    {:#07x}  {:02x} -> {:02x}  {:>3} sources: {}", c.at, img[c.at], img[c.at] & !bit, c.sources.len(), who.join(", "));
                println!("             {}", c.context.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
            }
            if strong(&r) {
                println!("  the first one is far ahead: itefix clear {:#x}:{bit:02x}. still look at the code before giving it to anyone", r[0].at);
            } else if !r.is_empty() {
                println!("  nothing far ahead. look at the code around the first ones (objdump -b binary -m n1h_v3 -EB -D)");
            } else {
                println!("  nothing found");
            }
        }
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rc = match args.first().map(String::as_str) {
        Some("index") => index(),
        Some("pages") => pages(args.iter().any(|a| a == "--check")),
        Some("leak") => leak(args.get(1)),
        _ => {
            eprintln!("usage: itefix-tools index | pages [--check] | leak <dump>");
            2
        }
    };
    std::process::exit(rc);
}
