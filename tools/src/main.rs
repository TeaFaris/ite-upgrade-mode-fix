//! itefix-tools: keeps the generated files of the repo in step with firmware/.
//!   cargo run -p itefix-tools -- index          firmware/index.json and the table in firmware/README.md
//!   cargo run -p itefix-tools -- pages [--check] docs/models/, one page per laptop model (and the README counts)
//!   cargo run -p itefix-tools -- leak <dump>      where a leaked bit in code most likely is
//!   cargo run -p itefix-tools -- add <dump> --issue N --note TEXT
//!                                               a dump that brought a laptop back into firmware/ and all of the above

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

/// where a file came from when it isn't an ASUS $INVENTEC package: tools/sources.json, the first path prefix
/// that fits
fn sources(r: &Path) -> Vec<(String, String)> {
    let j = json::parse(&fs::read_to_string(r.join("tools/sources.json")).unwrap()).unwrap();
    j.arr().iter().map(|e| (e.s("path").to_string(), e.s("source").to_string())).collect()
}

fn index(r: &Path) -> i32 {
    let fw = r.join("firmware");
    let extracted = sources(r);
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
        let source = match extracted.iter().find(|(k, _)| rel.starts_with(k.as_str())) {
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
const FAMILIES: [(&str, &str); 21] = [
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
    ("GV601", "ROG Flow X16"),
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

fn pages(r: &Path, check: bool) -> i32 {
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
        let readme = readme_check(r);
        if !changed.is_empty() || !readme.is_empty() {
            changed.sort();
            if !changed.is_empty() {
                println!("would change: {}", changed.join(", "));
            }
            for l in readme {
                println!("{l}");
            }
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
fn leak_lines(r: &Path, file: &str) -> Result<Vec<String>, String> {
    use itefix::leak::{rank, strong, Corpus};
    let (img, kind) = itefix::image::load_image(file).map_err(|e| e.to_string())?;
    let d = itefix::image::describe(&img, &format!("{file} ({kind})")).ok_or("no slot table where itefix looks for one")?;
    let mut corpus = Corpus::from_dir(&r.join("firmware").to_string_lossy(), &[]);
    if corpus.is_empty() {
        return Err(format!("no clean firmware in {} to compare with", r.join("firmware").display()));
    }
    for (i, s) in d.slots.iter().enumerate() {
        if itefix::image::slot_state(&img, *s) == "ok" {
            corpus.add_bytes(&format!("your app {}", itefix::image::ab(i)), &img[s.0..=s.1]);
        }
    }
    corpus.finish();
    let mut out = Vec::new();
    for (i, s) in d.slots.iter().enumerate() {
        if itefix::image::slot_state(&img, *s) != "bad" {
            continue;
        }
        let name = itefix::image::ab(i);
        let (_, stored, calc) = itefix::image::slot_ok(&img, *s);
        let extra = stored.wrapping_sub(calc);
        out.push(format!("\napp {name}: sums {extra:#x} more than it should"));
        if extra == 0 || extra >= 0x100 {
            out.push("  that's not a few leaked bits, nothing to rank".into());
            continue;
        }
        if let Some(found) = itefix::image::lone_leaks(&img, *s) {
            let spots: Vec<String> = found.iter().map(|f| format!("{:#x}:{:02x}", f.0, f.1)).collect();
            out.push(format!("  in empty space, fix repairs this by itself. by hand: itefix clear {}", spots.join(" ")));
            continue;
        }
        if extra.count_ones() > 1 {
            out.push("  more than one bit: each one ranked on its own, they can also sit in the same byte".into());
        }
        for bit in (0..8).map(|k| 1u8 << k).filter(|b| extra as u8 & b != 0) {
            let r = rank(&img, *s, bit, &corpus);
            out.push(format!("  the {bit:#04x} bit, {} places where the code around it fits elsewhere only without it:", r.len()));
            for c in r.iter().take(8) {
                let mut who: Vec<&str> = c.sources.iter().map(String::as_str).take(6).collect();
                if c.sources.len() > 6 {
                    who.push("...");
                }
                out.push(format!("    {:#07x}  {:02x} -> {:02x}  {:>3} sources: {}", c.at, img[c.at], img[c.at] & !bit, c.sources.len(), who.join(", ")));
                out.push(format!("             {}", c.context.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")));
            }
            out.push(if strong(&r) {
                format!("  the first one is far ahead: itefix clear {:#x}:{bit:02x}. still look at the code before giving it to anyone", r[0].at)
            } else if !r.is_empty() {
                "  nothing far ahead. look at the code around the first ones (objdump -b binary -m n1h_v3 -EB -D)".into()
            } else {
                "  nothing found".into()
            });
        }
    }
    Ok(out)
}

fn leak(file: Option<&String>) -> i32 {
    let Some(file) = file else {
        eprintln!("usage: itefix-tools leak <dump>");
        return 2;
    };
    match leak_lines(&root(), file) {
        Ok(lines) => {
            println!("{}", lines.join("\n"));
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

// ------------------------------------------------------------------------------------------ add

/// how many files firmware/ has, as the README paragraph about it says it: (file, the paragraph's start, count)
type CountSpot = (&'static str, &'static str, fn(usize) -> String);
const README_COUNTS: [CountSpot; 2] =
    [("README.md", "[firmware/](firmware/) has", files_en), ("README.ru.md", "в [firmware/](firmware/) лежат", files_ru)];

fn files_en(n: usize) -> String {
    format!("{n} files")
}

fn files_ru(n: usize) -> String {
    let w = if n % 10 == 1 && n % 100 != 11 {
        "файл"
    } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
        "файла"
    } else {
        "файлов"
    };
    format!("{n} {w}")
}

/// where the count sits in the paragraph: the part between the last ", " and ", `itefix fix`"
fn count_spot(text: &str, para: &str) -> Option<(usize, usize)> {
    let l = text.find(para)?;
    let line_end = text[l..].find('\n').map_or(text.len(), |e| l + e);
    let m = l + text[l..line_end].find(", `itefix fix`")?;
    let s = l + text[l..m].rfind(", ")? + 2;
    Some((s, m))
}

fn index_len(r: &Path) -> usize {
    json::parse(&fs::read_to_string(r.join("firmware/index.json")).unwrap()).unwrap().arr().len()
}

/// the README counts that don't match firmware/index.json
fn readme_check(r: &Path) -> Vec<String> {
    let n = index_len(r);
    let mut bad = Vec::new();
    for (file, para, says) in README_COUNTS {
        let text = fs::read_to_string(r.join(file)).unwrap_or_default();
        match count_spot(&text, para) {
            Some((s, e)) if text[s..e] == says(n) => {}
            Some((s, e)) => bad.push(format!("{file}: says \"{}\", firmware/index.json has {n}", &text[s..e])),
            None => bad.push(format!("{file}: the paragraph about firmware/ with the file count isn't there")),
        }
    }
    bad
}

/// the counts set from firmware/index.json, and `label` ("GA401QM .006") put in the list of dumps before it
fn readme_update(r: &Path, label: Option<&str>) {
    let n = index_len(r);
    for (file, para, says) in README_COUNTS {
        let path = r.join(file);
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let Some((s, e)) = count_spot(&text, para) else { continue };
        let new = match label {
            Some(l) => format!("{l}, {}", says(n)),
            None => says(n),
        };
        fs::write(&path, format!("{}{new}{}", &text[..s], &text[e..])).unwrap();
    }
}

struct Add {
    dump: String,
    issues: Vec<i64>,
    note: Option<String>,
    source: Option<String>,
}

/// where the JSON object that starts at `from` ends (after its closing brace)
fn object_end(text: &str, from: usize) -> usize {
    let (mut depth, mut in_str, mut esc) = (0, false, false);
    for (i, c) in text[from..].char_indices() {
        match c {
            _ if esc => esc = false,
            '\\' if in_str => esc = true,
            '"' => in_str = !in_str,
            '{' if !in_str => depth += 1,
            '}' if !in_str => {
                depth -= 1;
                if depth == 0 {
                    return from + i + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

fn extra_line(model: &str, issues: &[i64], status: &str, aka: &[String], note: &str) -> String {
    let nums: Vec<String> = issues.iter().map(|n| n.to_string()).collect();
    let mut s = format!("{{\"model\": {}, \"issues\": [{}], \"status\": {}", quote(model), nums.join(", "), quote(status));
    if !aka.is_empty() {
        let names: Vec<String> = aka.iter().map(|a| quote(a)).collect();
        s.push_str(&format!(", \"aka\": [{}]", names.join(", ")));
    }
    s.push_str(&format!(", \"note\": {}}}", quote(note)));
    s
}

/// a dump that brought a laptop back, from an issue, into firmware/ and everything made from it: the source
/// line, the model's note, firmware/index.json, the model pages and the README counts. what's written by hand
/// (the README tables, the GUIDE) comes back as a list
fn add(r: &Path, a: &Add) -> Result<Vec<String>, String> {
    let raw = fs::read(&a.dump).map_err(|e| format!("{}: {e}", a.dump))?;
    if raw.starts_with(FGA_HEADER) {
        return Err("that's an ASUS package file, not a dump of a chip. those go in firmware/asus/ by hand".into());
    }
    if raw.len() != itefix::image::CHIP_SIZE {
        return Err(format!("{}: {} bytes, a dump of the chip has 262144", a.dump, raw.len()));
    }
    let d = find_descriptor(&raw).ok_or("no slot table where itefix looks for one, so fix couldn't use this file")?;
    let (Some(model), Some(version)) = chip_firmware(&raw) else {
        return Err("no FGA name with the model in it".into());
    };
    let states: Vec<&str> = d.slots.iter().map(|&s| itefix::image::slot_state(&raw, s)).collect();
    if !states.contains(&"ok") {
        return Err("neither copy's checksum adds up, that's not a clean dump yet. itefix-tools leak shows where the leaked bit most likely is".into());
    }
    let known_files = json::parse(&fs::read_to_string(r.join("firmware/index.json")).unwrap()).unwrap();
    let sha = sha256_hex(&raw);
    if let Some(e) = known_files.arr().iter().find(|e| e.s("sha256") == sha) {
        return Err(format!("already in the repo: firmware/{}", e.s("file")));
    }
    let name = itefix::image::strings_at(&raw, b"FGA")
        .into_iter()
        .map(|(_, n)| n.trim().to_string())
        .find(|n| n.split('.').map(str::trim).eq(n.split('.').take(1).chain([model.as_str(), version.as_str()])))
        .unwrap_or_else(|| format!("FGA00000.{model}.{version}"));
    let rel = format!("{model}/{name}.bin");
    let dest = r.join("firmware").join(&rel);
    if dest.exists() {
        return Err(format!("firmware/{rel} is there already, with other bytes. compare the two before replacing anything"));
    }
    let extra_path = r.join("tools/models_extra.json");
    let extra_text = fs::read_to_string(&extra_path).unwrap();
    let extra = json::parse(&extra_text).map_err(|e| format!("tools/models_extra.json: {e}"))?;
    let known = extra.arr().iter().find(|e| e.s("model") == model);
    if known.is_none() && a.note.is_none() {
        return Err(format!("{model} is new here: --note says what was wrong and what fixed it, it goes on the model page"));
    }

    // every new text worked out first: past this point nothing can fail halfway
    let mut src = sources(r);
    let refs: Vec<String> = a.issues.iter().map(|n| format!("#{n}")).collect();
    let text = a.source.clone().unwrap_or_else(|| {
        if refs.is_empty() { "dump from a real laptop, booted".into() } else { format!("dump from a real laptop ({}), booted", refs.join(", ")) }
    });
    // a file of its own goes before a folder that would also fit it: the first that fits wins
    let at = src.iter().position(|(p, _)| rel.starts_with(p.as_str())).unwrap_or(src.len());
    src.insert(at, (rel.clone(), text));
    let lines: Vec<String> = src.iter().map(|(p, s)| format!(" {{\"path\": {}, \"source\": {}}}", quote(p), quote(s))).collect();
    let new_sources = format!("[\n{}\n]\n", lines.join(",\n"));

    let new_extra = match known {
        Some(e) => {
            let mut issues: Vec<i64> = e.get("issues").map(|v| v.arr().iter().filter_map(|n| n.int()).collect()).unwrap_or_default();
            issues.extend(&a.issues);
            issues.sort_unstable();
            issues.dedup();
            let aka: Vec<String> = e.get("aka").map(|v| v.arr().iter().filter_map(|x| x.str().map(String::from)).collect()).unwrap_or_default();
            let note = a.note.clone().unwrap_or_else(|| e.s("note").to_string());
            let start = extra_text
                .find(&format!("{{\"model\": {}", quote(&model)))
                .ok_or(format!("tools/models_extra.json: the {model} entry isn't written the usual way, add the issue to it by hand"))?;
            let end = object_end(&extra_text, start);
            format!("{}{}{}", &extra_text[..start], extra_line(&model, &issues, "fixed", &aka, &note), &extra_text[end..])
        }
        None => {
            let body = extra_text.trim_end().strip_suffix(']').ok_or("tools/models_extra.json doesn't end with ]")?.trim_end();
            format!("{body},\n {}\n]\n", extra_line(&model, &a.issues, "fixed", &[], a.note.as_deref().unwrap_or_default()))
        }
    };
    json::parse(&new_extra).map_err(|e| format!("tools/models_extra.json would not be valid JSON after the change ({e}), nothing written"))?;

    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(&dest, &raw).unwrap();
    fs::write(r.join("tools/sources.json"), new_sources).unwrap();
    fs::write(&extra_path, new_extra).unwrap();

    index(r);
    pages(r, false);
    readme_update(r, Some(&format!("{model} .{version}")));

    let mut todo = vec![
        format!("added firmware/{rel}: app A {}, app B {}", states[0], states[1]),
        "by hand, in English and Russian:".into(),
        "  README.md, README.ru.md: \"fixed with itefix by other people\" and the table under \"laptops with the same 048D:89DB symptom\"".into(),
    ];
    if known.is_none() {
        todo.push("  GUIDE.md, GUIDE.ru.md, step 2: the models there is a clean file for".into());
    }
    todo.push("then thank them in the issue and close it".into());
    Ok(todo)
}

fn add_cmd(args: &[String]) -> i32 {
    let usage = "usage: itefix-tools add <dump> [--issue N]... [--note TEXT] [--source TEXT]";
    let mut a = Add { dump: String::new(), issues: Vec::new(), note: None, source: None };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--issue" => match it.next().and_then(|n| n.trim_start_matches('#').parse().ok()) {
                Some(n) => a.issues.push(n),
                None => {
                    eprintln!("{usage}");
                    return 2;
                }
            },
            "--note" => a.note = it.next().cloned(),
            "--source" => a.source = it.next().cloned(),
            f if a.dump.is_empty() && !f.starts_with("--") => a.dump = f.to_string(),
            _ => {
                eprintln!("{usage}");
                return 2;
            }
        }
    }
    if a.dump.is_empty() {
        eprintln!("{usage}");
        return 2;
    }
    match add(&root(), &a) {
        Ok(todo) => {
            println!("{}", todo.join("\n"));
            0
        }
        Err(e) => {
            eprintln!("{e}. nothing was changed");
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rc = match args.first().map(String::as_str) {
        Some("index") => index(&root()),
        Some("pages") => pages(&root(), args.iter().any(|a| a == "--check")),
        Some("leak") => leak(args.get(1)),
        Some("add") => add_cmd(&args[1..]),
        _ => {
            eprintln!("usage: itefix-tools index | pages [--check] | leak <dump> | add <dump> [--issue N]... [--note TEXT]");
            2
        }
    };
    std::process::exit(rc);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the parts of the repo add and pages touch, copied to a folder of their own
    fn repo_copy(name: &str) -> PathBuf {
        let to = std::env::temp_dir().join(format!("itefix-tools-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&to);
        let from = root();
        let mut files = Vec::new();
        walk(&from.join("firmware"), &mut files);
        for f in files {
            let dst = to.join(f.strip_prefix(&from).unwrap());
            fs::create_dir_all(dst.parent().unwrap()).unwrap();
            fs::copy(&f, &dst).unwrap();
        }
        fs::create_dir_all(to.join("tools")).unwrap();
        for f in ["tools/models_extra.json", "tools/sources.json", "README.md", "README.ru.md"] {
            fs::copy(from.join(f), to.join(f)).unwrap();
        }
        to
    }

    /// the GA401QM dump from #16 with its FGA name changed, checksums made right again
    fn dump(dir: &Path, from: &str, to: &str, broken: bool) -> String {
        let mut img = fs::read(root().join("firmware/GA401QM/FGA01200.GA401QM.005.bin")).unwrap();
        let (a, b) = (from.as_bytes(), to.as_bytes());
        let mut k = 0;
        while k + a.len() <= img.len() {
            if &img[k..k + a.len()] == a {
                img[k..k + a.len()].copy_from_slice(b);
            }
            k += 1;
        }
        let d = find_descriptor(&img).unwrap();
        for s in d.slots {
            if itefix::image::slot_state(&img, s) != "blank" {
                let calc = slot_ok(&img, s).2;
                img[s.2..s.2 + 2].copy_from_slice(&calc.to_be_bytes());
            }
        }
        if broken {
            img[d.slots[0].0 + 0x100] ^= 0x01;
        }
        let p = dir.join(format!("{}.bin", to.replace('.', "-")));
        fs::write(&p, &img).unwrap();
        p.to_string_lossy().into_owned()
    }

    fn args(dump: &str, issues: &[i64], note: Option<&str>) -> Add {
        Add { dump: dump.into(), issues: issues.to_vec(), note: note.map(String::from), source: None }
    }

    /// files in the copy's index now, so a dump added to the repo doesn't break these tests
    fn files_in(r: &Path) -> usize {
        json::parse(&fs::read_to_string(r.join("firmware/index.json")).unwrap()).unwrap().arr().len()
    }

    fn entry<'a>(index: &'a Json, file: &str) -> &'a Json {
        index.arr().iter().find(|e| e.s("file") == file).unwrap()
    }

    #[test]
    fn a_new_version_of_a_known_model_goes_in_everywhere() {
        let r = repo_copy("version");
        let n = files_in(&r) + 1;
        let d = dump(&r, "GA401QM.005", "GA401QM.006", false);
        let todo = add(&r, &args(&d, &[20], None)).unwrap();
        let file = r.join("firmware/GA401QM/FGA01200.GA401QM.006.bin");
        assert_eq!(fs::read(&file).unwrap(), fs::read(&d).unwrap());
        let index = json::parse(&fs::read_to_string(r.join("firmware/index.json")).unwrap()).unwrap();
        assert_eq!(index.arr().len(), n);
        let e = entry(&index, "GA401QM/FGA01200.GA401QM.006.bin");
        assert_eq!((e.s("version"), e.s("source"), e.s("app_a"), e.s("app_b")), ("006", "dump from a real laptop (#20), booted", "OK", "blank"));
        assert!(entry(&index, "GA401QM/FGA01200.GA401QM.005.bin").s("source").contains("(#16)"));
        let extra = fs::read_to_string(r.join("tools/models_extra.json")).unwrap();
        assert!(extra.contains(r#"{"model": "GA401QM", "issues": [15, 16, 20], "status": "fixed", "note": "one leaked bit in app A at 0x16900 cleared, a lone byte in empty space"}"#), "{extra}");
        assert!(fs::read_to_string(r.join("README.md")).unwrap().contains(&format!("H7606WP .005, GA401QM .006, {}, `itefix fix`", files_en(n))));
        assert!(fs::read_to_string(r.join("README.ru.md")).unwrap().contains(&format!("H7606WP .005, GA401QM .006, {}, `itefix fix`", files_ru(n))));
        assert!(fs::read_to_string(r.join("docs/models/GA401QM.md")).unwrap().contains("- .006: dump from a real laptop (#20), booted"));
        assert!(fs::read_to_string(r.join("firmware/README.md")).unwrap().contains("FGA01200.GA401QM.006.bin"));
        assert!(readme_check(&r).is_empty());
        assert!(todo.iter().any(|l| l.contains("048D:89DB symptom")), "{todo:?}");
        // the same file again
        let again = add(&r, &args(&d, &[20], None)).unwrap_err();
        assert!(again.contains("already") && again.contains("FGA01200.GA401QM.006.bin"), "{again}");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_dump_without_a_clean_copy_is_refused_and_nothing_changes() {
        let r = repo_copy("broken");
        let before = fs::read_to_string(r.join("firmware/index.json")).unwrap();
        let d = dump(&r, "GA401QM.005", "GA401QM.006", true);
        let e = add(&r, &args(&d, &[20], None)).unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        assert!(!r.join("firmware/GA401QM/FGA01200.GA401QM.006.bin").exists());
        assert_eq!(fs::read_to_string(r.join("firmware/index.json")).unwrap(), before);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_failure_late_in_add_leaves_the_repo_as_it_was() {
        // an entry in models_extra.json written by hand some other way: add can't rewrite it in place
        let r = repo_copy("late");
        let p = r.join("tools/models_extra.json");
        fs::write(&p, fs::read_to_string(&p).unwrap().replace(r#"{"model": "GA401QM""#, r#"{"model":"GA401QM""#)).unwrap();
        let before: Vec<String> = ["tools/sources.json", "tools/models_extra.json", "firmware/index.json", "README.md"]
            .iter()
            .map(|f| fs::read_to_string(r.join(f)).unwrap())
            .collect();
        let d = dump(&r, "GA401QM.005", "GA401QM.006", false);
        let e = add(&r, &args(&d, &[20], None)).unwrap_err();
        assert!(e.contains("models_extra.json"), "{e}");
        assert!(!r.join("firmware/GA401QM/FGA01200.GA401QM.006.bin").exists());
        let after: Vec<String> = ["tools/sources.json", "tools/models_extra.json", "firmware/index.json", "README.md"]
            .iter()
            .map(|f| fs::read_to_string(r.join(f)).unwrap())
            .collect();
        assert!(before == after);
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn a_new_model_needs_a_note_and_gets_its_page() {
        let r = repo_copy("model");
        let d = dump(&r, "GA401QM", "GA401QX", false);
        let e = add(&r, &args(&d, &[21], None)).unwrap_err();
        assert!(e.contains("--note"), "{e}");
        assert!(!r.join("firmware/GA401QX").exists());
        add(&r, &args(&d, &[21], Some("one leaked bit in app A cleared with itefix clear"))).unwrap();
        let extra = fs::read_to_string(r.join("tools/models_extra.json")).unwrap();
        assert!(extra.ends_with(" {\"model\": \"GA401QX\", \"issues\": [21], \"status\": \"fixed\", \"note\": \"one leaked bit in app A cleared with itefix clear\"}\n]\n"), "{extra}");
        assert!(json::parse(&extra).is_ok());
        let page = fs::read_to_string(r.join("docs/models/GA401QX.md")).unwrap();
        assert!(page.contains("# ROG Zephyrus G14 GA401QX") && page.contains("**fixed before:** one leaked bit in app A cleared with itefix clear"), "{page}");
        assert!(fs::read_to_string(r.join("docs/models/index.md")).unwrap().contains("[GA401QX](GA401QX.html)"));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn pages_check_notices_a_count_in_the_readme_that_is_off() {
        let r = repo_copy("count");
        assert!(readme_check(&r).is_empty(), "{:?}", readme_check(&r));
        let n = files_in(&r);
        let p = r.join("README.ru.md");
        fs::write(&p, fs::read_to_string(&p).unwrap().replace(&files_ru(n), &files_ru(n - 1))).unwrap();
        let bad = readme_check(&r);
        assert!(bad.len() == 1 && bad[0].contains("README.ru.md") && bad[0].contains(&n.to_string()), "{bad:?}");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn leak_finds_the_bit_from_11_wherever_it_is_run_from() {
        // cargo runs these tests in tools/, not in the repo root
        let dir = std::env::temp_dir().join(format!("itefix-tools-leak-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut img = fs::read(root().join("firmware/GU603VV/FGA00000.GU603VV.419.bin")).unwrap();
        img[0x272FF] |= 0x20;
        let dump = dir.join("dump.bin");
        fs::write(&dump, &img).unwrap();
        let lines = leak_lines(&root(), &dump.to_string_lossy()).unwrap();
        let _ = fs::remove_dir_all(&dir);
        let text = lines.join("\n");
        assert!(text.contains("    0x272ff  ") && text.contains("itefix clear 0x272ff:20"), "{text}");
    }

    #[test]
    fn leak_says_why_when_it_cant_look() {
        let e = leak_lines(&root(), "/nonexistent/dump.bin").unwrap_err();
        assert!(e.contains("/nonexistent/dump.bin"), "{e}");
        let empty = std::env::temp_dir().join(format!("itefix-tools-empty-{}", std::process::id()));
        fs::create_dir_all(&empty).unwrap();
        let e = leak_lines(&empty, &root().join("firmware/GU603VV/FGA00000.GU603VV.419.bin").to_string_lossy()).unwrap_err();
        let _ = fs::remove_dir_all(&empty);
        assert!(e.contains("firmware"), "{e}");
    }

    #[test]
    fn russian_counts() {
        let got: Vec<String> = [1, 2, 5, 11, 21, 22, 104, 106, 111, 112].iter().map(|&n| files_ru(n)).collect();
        assert_eq!(got, ["1 файл", "2 файла", "5 файлов", "11 файлов", "21 файл", "22 файла", "104 файла", "106 файлов", "111 файлов", "112 файлов"]);
    }
}
