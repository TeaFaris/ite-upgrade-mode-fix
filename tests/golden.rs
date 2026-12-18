//! replays tests/scenarios.json and compares with tests/golden.json, recorded from itefix 0.6.0 (Python):
//! every report sent to the chip and back (sha256 of the stream), the printed text, the exit code and the
//! final chip content must be the same.

use itefix::chip::Chip;
use itefix::cli;
use itefix::fix::{run_fix, Facts};
use itefix::flow::{Event, Flow};
use itefix::hid::Dev;
use itefix::hooks::{self, Hooks};
use itefix::image::load_image;
use itefix::json::{self, Json};
use itefix::out::{self, Stop, Stream};
use itefix::sha256::sha256_hex;
use itefix::sim::{SharedSim, SimChip};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

fn build_chip(spec: &Json) -> Vec<u8> {
    let (mut img, _) = load_image(spec.s("file")).unwrap();
    for e in spec.get("edits").unwrap().arr() {
        let a = e.arr();
        let n = |i: usize| a[i].int().unwrap() as usize;
        match a[0].str().unwrap() {
            "or" => img[n(1)] |= n(2) as u8,
            "xor" => img[n(1)] ^= n(2) as u8,
            "fill" => img[n(1)..n(2)].fill(n(3) as u8),
            "bytes" => {
                let h = a[2].str().unwrap();
                for k in 0..h.len() / 2 {
                    img[n(1) + k] = u8::from_str_radix(&h[2 * k..2 * k + 2], 16).unwrap();
                }
            }
            x => panic!("edit {x}"),
        }
    }
    img
}

type GetFn = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

fn make_get(repo: &str) -> GetFn {
    let repo = repo.to_string();
    Arc::new(move |url: &str| {
        if repo == "offline" {
            return Err("no network".into());
        }
        let name = url.split_once("/firmware/").unwrap().1;
        if name == "index.json" {
            if repo == "empty" {
                return Ok(b"[]".to_vec());
            }
            // the list as it was when 0.6.0 recorded the runs: a dump added later must not change them
            return Ok(std::fs::read("tests/index-0.6.0.json").unwrap());
        }
        std::fs::read(format!("firmware/{name}")).map_err(|e| e.to_string())
    })
}

fn devices(s: &Json) -> Vec<Dev> {
    s.get("devices")
        .map(|d| d.arr().iter().map(|x| {
            let a = x.arr();
            Dev { vid: a[0].int().unwrap() as u16, pid: a[1].int().unwrap() as u16, path: a[2].str().unwrap().into(), name: a[3].str().unwrap().into() }
        }).collect())
        .unwrap_or_default()
}

fn stop_json(e: Stop) -> Json {
    match e {
        Stop::Exit(c) => Json::Num(c as f64),
        Stop::Text(t) => Json::Str(t),
        Stop::Io(t) | Stop::Fail(t) => Json::Str(format!("EXCEPTION {t}")),
    }
}

fn run(s: &Json, tmp: &str) -> Vec<(String, Json)> {
    let _ = std::fs::remove_dir_all(tmp);
    std::fs::create_dir_all(tmp).unwrap();
    let mut res: Vec<(String, Json)> = Vec::new();
    let text = Rc::new(RefCell::new((String::new(), String::new())));
    let t2 = text.clone();
    out::capture(Some(Box::new(move |st, s| {
        let mut t = t2.borrow_mut();
        if st == Stream::Out { t.0.push_str(s) } else { t.1.push_str(s) }
    })));
    let sim: Option<SharedSim> = s.get("chip").map(|c| {
        let sim = SimChip::shared(&build_chip(c));
        sim.lock().flaky = s.get("flaky").and_then(|f| f.int()).map(|f| f as usize);
        sim
    });
    let answers = Arc::new(Mutex::new(s.get("answers").map(|a| a.arr().iter().map(|x| x.str().unwrap().to_string()).collect::<Vec<_>>()).unwrap_or_default()));
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let get = make_get(s.get("repo").and_then(|r| r.str()).unwrap_or("real"));
    let devs = devices(s);
    let (a2, k2) = (answers.clone(), asked.clone());
    let sim2 = sim.clone();
    let g2 = get.clone();
    hooks::set(Hooks {
        no_sleep: true,
        clock: Some(1000.0),
        stamp: Some("20261217-120000".into()),
        model_name: Some(s.get("model_name").and_then(|m| m.str()).unwrap_or("ASUS TEST LAPTOP").into()),
        home: Some(tmp.into()),
        devices: Some(devs.clone()),
        opener: sim2.map(|x| Arc::new(move || x.transport()) as hooks::Opener),
        euid: Some(if s.get("root").and_then(|r| r.bool()).unwrap_or(true) { 0 } else { 1000 }),
        input: Some(Arc::new(move |p: &str| {
            k2.lock().unwrap().push(p.to_string());
            let mut a = a2.lock().unwrap();
            Some(if a.is_empty() { String::new() } else { a.remove(0) })
        })),
        fetch: Some(Arc::new(move |u: &str| g2(u))),
        // 0.6.0 never looked for files on the computer: nothing there, also on the Windows runner
        local_dirs: Some(vec![]),
        windows: Some(false),
    });
    let chip = || Chip::new(sim.as_ref().unwrap().transport());
    let yes = s.get("yes").and_then(|y| y.bool()).unwrap_or(false);
    let r: Option<Result<i32, Stop>> = match s.s("kind") {
        "info" => Some(cli::cmd_info(s.s("file"))),
        "fix" => {
            let mut facts = Facts::default();
            let prog = Rc::new(RefCell::new(Vec::new()));
            let p2 = prog.clone();
            let mut pf = move |d: usize, t: usize| p2.borrow_mut().push(Json::Arr(vec![Json::Num(d as f64), Json::Num(t as f64)]));
            let mut ask = |p: &str, _: &Facts| hooks::input(p);
            let progress: Option<&mut dyn FnMut(usize, usize)> = if s.get("progress").and_then(|p| p.bool()).unwrap_or(false) { Some(&mut pf) } else { None };
            let g = get.clone();
            let r = run_fix(&mut chip(), yes, &move |u: &str| g(u), false, &mut ask, progress, &mut facts);
            res.push(("progress".into(), Json::Arr(prog.borrow().clone())));
            res.push(("facts".into(), facts.to_json()));
            Some(r)
        }
        "refresh" => Some(cli::cmd_refresh(s.s("ref"), s.s("slots"), yes)),
        "flash" => Some(cli::cmd_flash(s.s("ref"), s.s("slots"), yes)),
        "check" => Some(cli::cmd_check(s.s("ref"))),
        "auto" => Some(cli::cmd_auto(s.s("ref"))),
        "cmdfix" => Some(cli::cmd_fix(yes)),
        "status" => Some(cli::cmd_status()),
        "dump" => {
            let out = format!("{tmp}/dump.bin");
            let r = cli::cmd_dump(Some(&out), s.get("passes").unwrap().int().unwrap() as usize);
            res.push(("file".into(), Json::Str(sha256_hex(&std::fs::read(&out).unwrap_or_default()))));
            Some(r)
        }
        "double_click" => {
            let g = get.clone();
            let mut inp = |p: &str| hooks::input(p);
            Some(Ok(cli::double_click_mode(Some(devs.clone()), Some(chip()), &move |u: &str| g(u), &mut inp, false)))
        }
        "flow" => {
            let events = Arc::new(Mutex::new(Vec::new()));
            let seen = Arc::new(Mutex::new(Vec::new()));
            let txt = Arc::new(Mutex::new(String::new()));
            let mut fl = Flow::new(Some(devs.clone()), Some(chip()), get.clone(), false);
            let (e2, x2) = (events.clone(), txt.clone());
            fl.on = Box::new(move |ev| {
                let line = match ev {
                    Event::State(st) => format!("state {st}"),
                    Event::Progress(d, t) => format!("progress {d}/{t}"),
                    Event::Result { outcome, text, .. } => {
                        *x2.lock().unwrap() = text;
                        format!("result {outcome}")
                    }
                };
                e2.lock().unwrap().push(Json::Str(line));
            });
            let (s2, conf) = (seen.clone(), s.get("confirm").unwrap().bool().unwrap());
            fl.confirm = Box::new(move |f| {
                s2.lock().unwrap().push(f.to_json());
                conf
            });
            let outcome = fl.fix();
            res.push(("outcome".into(), Json::Str(outcome.into())));
            res.push(("events".into(), Json::Arr(events.lock().unwrap().clone())));
            res.push(("confirm_facts".into(), Json::Arr(seen.lock().unwrap().clone())));
            res.push(("facts".into(), fl.facts.to_json()));
            res.push(("text".into(), Json::Str(txt.lock().unwrap().clone())));
            None
        }
        "flow_check" => {
            let events = Arc::new(Mutex::new(Vec::new()));
            let mut fl = Flow::new(Some(devs.clone()), None, get.clone(), false);
            let e2 = events.clone();
            fl.on = Box::new(move |ev| {
                if let Event::State(st) = ev {
                    e2.lock().unwrap().push(Json::Str(format!("state {st}")));
                }
            });
            let outcome = fl.check();
            res.push(("outcome".into(), Json::Str(outcome.into())));
            res.push(("events".into(), Json::Arr(events.lock().unwrap().clone())));
            None
        }
        k => panic!("kind {k}"),
    };
    out::capture(None);
    hooks::set(Hooks::default());
    let (rc, exit) = match r {
        None => (Json::Null, Json::Null),
        Some(Ok(c)) => (Json::Num(c as f64), Json::Null),
        Some(Err(e)) => (Json::Null, stop_json(e)),
    };
    let norm = |t: &str| t.replace(tmp, "<TMP>").replace("<TMP>\\", "<TMP>/");
    let (o, e) = text.borrow().clone();
    res.push(("out".into(), Json::Str(norm(&o))));
    res.push(("err".into(), Json::Str(norm(&e))));
    res.push(("rc".into(), rc));
    res.push(("exit".into(), exit));
    res.push(("asked".into(), Json::Arr(asked.lock().unwrap().iter().map(|a| Json::Str(a.clone())).collect())));
    if let Some(sim) = sim {
        let sc = sim.lock();
        res.push(("trace".into(), Json::Str(sc.trace.clone().hexdigest())));
        res.push(("mem".into(), Json::Str(sha256_hex(&sc.mem))));
    }
    let _ = std::fs::remove_dir_all(tmp);
    res
}

fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Obj(x), Json::Obj(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.iter().any(|(k2, v2)| k == k2 && same(v, v2))),
        (Json::Arr(x), Json::Arr(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        _ => a == b,
    }
}

fn first_diff(a: &str, b: &str) -> String {
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    for i in 0..la.len().max(lb.len()) {
        if la.get(i) != lb.get(i) {
            return format!("line {i}:\n   rust:   {:?}\n   python: {:?}", la.get(i), lb.get(i));
        }
    }
    "(only whitespace at the end)".into()
}

#[test]
fn same_as_python() {
    let sc = json::parse(&std::fs::read_to_string("tests/scenarios.json").unwrap()).unwrap();
    let gold = json::parse(&std::fs::read_to_string("tests/golden.json").unwrap()).unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    let pairs: Vec<(Json, Json)> = sc.arr().iter().cloned().zip(gold.arr().iter().cloned())
        .filter(|(s, _)| only.is_empty() || s.s("name").contains(&only))
        // "run it with sudo" exists on Linux only
        .filter(|(s, _)| cfg!(target_os = "linux") || s.get("root").and_then(|r| r.bool()) != Some(false))
        .collect();
    let n = std::thread::available_parallelism().map(|x| x.get()).unwrap_or(4);
    let chunks: Vec<Vec<(Json, Json)>> = pairs.chunks(pairs.len().div_ceil(n).max(1)).map(|c| c.to_vec()).collect();
    let version = format!("itefix {}", itefix::VERSION);
    let handles: Vec<_> = chunks.into_iter().enumerate().map(|(ti, chunk)| {
        let version = version.clone();
        std::thread::spawn(move || {
            let tmp = std::env::temp_dir().join(format!("itefix-golden-{}-{ti}", std::process::id())).to_string_lossy().into_owned();
            let mut bad = Vec::new();
            for (s, g) in &chunk {
                assert_eq!(s.s("name"), g.s("name"));
                let r = run(s, &tmp);
                for (k, v) in &r {
                    let want = match g.get(k) {
                        Some(Json::Str(x)) => Json::Str(x.replace("itefix 0.6.0", &version)),
                        Some(x) => x.clone(),
                        None => Json::Null,
                    };
                    if !same(v, &want) {
                        let detail = match (v, &want) {
                            (Json::Str(a), Json::Str(b)) => first_diff(a, b),
                            _ => format!("rust {v:?}\n   python {want:?}"),
                        };
                        bad.push(format!("{} [{k}] {detail}", s.s("name")));
                    }
                }
            }
            (chunk.len(), bad)
        })
    }).collect();
    let (mut total, mut bad) = (0, Vec::new());
    for h in handles {
        let (n, b) = h.join().unwrap();
        total += n;
        bad.extend(b);
    }
    for b in bad.iter().take(12) {
        eprintln!("MISMATCH {b}");
    }
    assert!(bad.is_empty(), "{} mismatches in {total} scenarios", bad.len());
    eprintln!("{total} scenarios identical to itefix 0.6.0");
}
