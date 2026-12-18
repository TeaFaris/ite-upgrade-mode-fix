//! what the window shows and does, without drawing it: one screen per state, one main button, the Write /
//! Cancel question before anything is written, no closing while it writes. src/win draws it on Windows,
//! the tests drive it directly.

use crate::fix::Facts;
use crate::flow::{Event, Flow};
use crate::hooks::{self, Hooks};
use crate::lang::{fill, t};
use crate::out::{self, panic_text};
use crate::VERSION;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

pub const RED: u32 = 0xc42b1c;
pub const GREEN: u32 = 0x0f7b0f;
pub const GREY: u32 = 0x8a8886;
pub const BLUE: u32 = 0x005fb8;

/// every screen the window has
pub const STATES: [&str; 13] =
    ["checking", "stuck", "unreachable", "normal", "none", "reading", "writing", "done", "no-clean", "failed", "changed", "error", "offline"];

pub enum Msg {
    Log(String),
    Event(Event),
    Confirm(Facts, Sender<bool>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Fix,
    Check,
    Close,
    Issue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// moving bar, no number
    Busy,
    Percent(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub heading: String,
    pub body: String,
    pub color: u32,
    /// the main button, or none while it works
    pub button: Option<(String, Action)>,
    pub progress: Option<Progress>,
}

/// the Write / Cancel question
pub struct Dialog {
    pub facts: Facts,
    reply: Sender<bool>,
}

pub enum Close {
    /// not now, show this warning
    Refuse(String),
    Close,
}

pub type Factory = Box<dyn Fn() -> Flow>;
pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub struct App {
    pub lang: usize,
    pub state: &'static str,
    pub outcome: Option<&'static str>,
    pub details_open: bool,
    pub facts: Facts,
    /// the first backup of this session: from before anything was written
    pub session_backup: Option<String>,
    pub log: String,
    body_override: Option<String>,
    percent: f64,
    pub dialog: Option<Dialog>,
    /// set while a fix runs (a double click on the button starts one fix only)
    fixing: Arc<AtomicBool>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    factory: Factory,
    /// answers the Write question without asking (tests, screenshots)
    pub auto_confirm: Option<Arc<dyn Fn(&Facts) -> bool + Send + Sync>>,
    /// wakes the window when a worker sent something
    pub waker: Waker,
    hooks: Hooks,
}

impl App {
    pub fn new(factory: Factory, lang: usize) -> App {
        let (tx, rx) = channel();
        let mut app = App {
            lang,
            state: "checking",
            outcome: None,
            details_open: false,
            facts: Facts::default(),
            session_backup: None,
            log: String::new(),
            body_override: None,
            percent: 0.0,
            dialog: None,
            fixing: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            factory,
            auto_confirm: None,
            waker: Arc::new(|| {}),
            hooks: hooks::get(),
        };
        app.log = format!("itefix {VERSION}\nLaptop: {}\nSystem: {}\n\n", hooks::model_name(), system_name());
        app
    }

    pub fn title(&self) -> String {
        fill(t(self.lang, "title"), &[("version", VERSION)])
    }

    pub fn text(&self, key: &str) -> &'static str {
        t(self.lang, key)
    }

    pub fn start(&mut self) {
        self.check();
    }

    pub fn check(&mut self) {
        self.show("checking", None);
        self.spawn(false);
    }

    pub fn fix(&mut self) {
        if self.fixing.load(Ordering::SeqCst) {
            return;
        }
        self.outcome = None;
        self.show("reading", None);
        self.fixing.store(true, Ordering::SeqCst);
        self.spawn(true);
    }

    pub fn fixing(&self) -> bool {
        self.fixing.load(Ordering::SeqCst)
    }

    /// the worker gets the queue and copies, never the App
    fn spawn(&mut self, fix: bool) {
        let mut flow = (self.factory)();
        let (tx, wake) = (self.tx.clone(), self.waker.clone());
        let send = move |m: Msg| {
            let _ = tx.send(m);
            wake();
        };
        let s1 = send.clone();
        flow.on = Box::new(move |ev| s1(Msg::Event(ev)));
        let s2 = send.clone();
        let auto = self.auto_confirm.clone();
        flow.confirm = Box::new(move |facts| {
            if let Some(a) = &auto {
                return a(facts);
            }
            let (rtx, rrx) = channel();
            s2(Msg::Confirm(facts.clone(), rtx));
            rrx.recv().unwrap_or(false)
        });
        let (hk, fixing) = (self.hooks.clone(), self.fixing.clone());
        std::thread::spawn(move || {
            hooks::set(hk);
            let s3 = send.clone();
            out::capture(Some(Box::new(move |_, text| s3(Msg::Log(text.to_string())))));
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if fix {
                    flow.fix();
                } else {
                    flow.check();
                }
            }));
            if let Err(p) = r {
                send(Msg::Event(Event::Result { outcome: "error", text: panic_text(p), facts: Facts::default() }));
            }
            if fix {
                fixing.store(false, Ordering::SeqCst);
            }
            send(Msg::Log(String::new()));
        });
    }

    /// handle what the workers sent. true when something changed
    pub fn pump(&mut self) -> bool {
        let mut changed = false;
        while let Ok(m) = self.rx.try_recv() {
            changed = true;
            match m {
                Msg::Log(s) => self.log.push_str(&s),
                Msg::Event(ev) => self.event(ev),
                Msg::Confirm(facts, reply) => {
                    self.dialog = Some(Dialog { facts, reply });
                }
            }
        }
        changed
    }

    fn event(&mut self, ev: Event) {
        match ev {
            Event::State(s) if STATES.contains(&s) => self.show(s, None),
            Event::State(_) => {} // a state this window doesn't know: keep the screen as it is
            Event::Progress(d, total) => self.percent = 100.0 * d as f64 / total.max(1) as f64,
            Event::Result { outcome, text, facts } => {
                if let Some(b) = &facts.backup {
                    self.session_backup.get_or_insert_with(|| b.clone());
                }
                self.facts = facts;
                self.outcome = Some(outcome);
                if !text.is_empty() {
                    self.log.push_str(&format!("\n{}\n", text.trim_end()));
                }
                if outcome == "cancelled" {
                    let c = self.text("cancelled_p").to_string();
                    self.show("stuck", Some(c));
                } else {
                    self.show(outcome, None);
                }
            }
        }
    }

    pub fn show(&mut self, state: &'static str, text: Option<String>) {
        self.state = state;
        self.body_override = text;
        self.percent = 0.0;
        if matches!(state, "unreachable" | "changed" | "error") && !self.details_open {
            self.details_open = true;
        }
    }

    pub fn busy(&self) -> bool {
        self.state == "writing"
    }

    pub fn screen(&self) -> Screen {
        let s = self.state;
        let head = match s {
            "no-clean" => "noclean_h".to_string(),
            x => format!("{x}_h"),
        };
        let backup = self.session_backup.clone().or_else(|| self.facts.backup.clone()).unwrap_or_default();
        let cut = |x: String| x.trim_end_matches([':', ' ', '\n', '\u{ff1a}']).to_string();
        let body = match &self.body_override {
            Some(b) => b.clone(),
            None => match s {
                "done" => cut(fill(self.text("done_p"), &[("backup", &backup)])),
                "no-clean" => cut(fill(self.text("noclean_p"), &[("backup", &backup)])),
                "failed" => cut(fill(self.text("failed_p"), &[("backup", &backup)])),
                "checking" => String::new(),
                x => self.text(&format!("{x}_p")).to_string(),
            },
        };
        let color = match s {
            "checking" | "reading" | "writing" => BLUE,
            "stuck" | "no-clean" | "failed" | "changed" | "error" | "offline" => RED,
            "normal" | "done" => GREEN,
            _ => GREY,
        };
        let button = match s {
            "stuck" => Some(("btn_fix", Action::Fix)),
            "unreachable" | "normal" | "none" | "error" => Some(("btn_again", Action::Check)),
            "done" => Some(("btn_close", Action::Close)),
            "no-clean" | "changed" => Some(("btn_issue", Action::Issue)),
            "failed" | "offline" => Some(("btn_retry", Action::Fix)),
            _ => None,
        }
        .map(|(k, a)| (self.text(k).to_string(), a));
        let progress = if button.is_some() {
            None
        } else if s == "writing" {
            Some(Progress::Percent(self.percent))
        } else {
            Some(Progress::Busy)
        };
        Screen { heading: self.text(&head).to_string(), body, color, button, progress }
    }

    /// the Write question: (title, text)
    pub fn dialog_text(&self) -> Option<(String, String)> {
        let d = self.dialog.as_ref()?;
        let model = d.facts.source_model.clone().or_else(|| d.facts.model.clone()).unwrap_or_else(|| "?".into());
        let lines: Vec<String> = d
            .facts
            .jobs
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|(slot, src)| {
                let key = source_key(src);
                format!("  • {}", fill(self.text(key), &[("slot", &slot.to_string()), ("model", &model)]))
            })
            .collect();
        let text = format!("{}\n{}\n\n{}", self.text("confirm_p"), lines.join("\n"), self.text("confirm_warn"));
        Some((self.text("confirm_t").to_string(), text))
    }

    /// the answer to the Write question. from a Write click on, the window refuses to close
    pub fn answer(&mut self, ok: bool) {
        if let Some(d) = self.dialog.take() {
            if ok {
                self.state = "writing";
            }
            let _ = d.reply.send(ok);
        }
    }

    pub fn on_close(&mut self) -> Close {
        if self.busy() {
            return Close::Refuse(self.text("busy_close").to_string());
        }
        if self.dialog.is_some() {
            self.answer(false); // an open Write question counts as Cancel
        }
        Close::Close
    }

    pub fn toggle_details(&mut self) {
        self.details_open = !self.details_open;
    }

    pub fn toggle_label(&self) -> String {
        format!("{}{}", if self.details_open { "▾ " } else { "▸ " }, self.text("details"))
    }

    /// Report a problem: the backup packed as a zip next to it (GitHub takes no .bin), and a link to a new
    /// issue with the title and the text filled in. (link, zip)
    pub fn report(&self) -> (String, Option<String>) {
        let backup = self.session_backup.clone().or_else(|| self.facts.backup.clone());
        let zip = backup.and_then(|b| crate::zip::zip_file(&b).ok());
        (report_url(&self.log, &self.facts, &crate::hooks::model_name(), zip.as_deref()), zip)
    }

    /// an event as if a worker sent it (tests)
    pub fn inject(&self, ev: Event) {
        let _ = self.tx.send(Msg::Event(ev));
    }

    /// text for the log from outside a worker (the window's own notes)
    pub fn note(&mut self, s: &str) {
        self.log.push_str(s);
        if !s.ends_with('\n') {
            self.log.push('\n');
        }
    }
}

/// "Windows 11 (build 22631)", "Linux 6.8.0"
pub fn system_name() -> String {
    #[cfg(windows)]
    {
        use crate::hooks::{from_wide, wide};
        use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
        let read = |name: &str| -> Option<String> {
            let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
            let val = wide(name);
            let mut buf = [0u16; 128];
            let mut size = (buf.len() * 2) as u32;
            let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), val.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size) };
            (r == 0).then(|| from_wide(&buf))
        };
        let build: u32 = read("CurrentBuild").and_then(|b| b.parse().ok()).unwrap_or(0);
        let mut name = read("ProductName").unwrap_or_else(|| "Windows".into());
        if build >= 22000 {
            name = name.replacen("Windows 10", "Windows 11", 1);
        }
        let ver = read("DisplayVersion").map(|v| format!(" {v}")).unwrap_or_default();
        format!("{name}{ver} (build {build})")
    }
    #[cfg(not(windows))]
    {
        let rel = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
        format!("{} {}", std::env::consts::OS, rel.trim())
    }
}


/// the text of the Write question for each kind of job fix plans
pub fn source_key(kind: &str) -> &'static str {
    match kind {
        "repo" => "src_repo",
        "local" => "src_local",
        "fixed" => "src_fixed",
        _ => "src_own",
    }
}

/// %XX for everything but letters, digits and -_.~
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// the user name out of the paths in a text that goes into a public issue: C:\Users\name\x is
/// %USERPROFILE%\x, /home/name/x is ~/x
fn hide_user(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    loop {
        let win = rest.find(":\\Users\\").filter(|&i| i > 0 && rest.as_bytes()[i - 1].is_ascii_alphabetic());
        let nix = rest.match_indices("/home/").map(|(i, _)| i).find(|&i| i == 0 || !rest.as_bytes()[i - 1].is_ascii_alphanumeric());
        let (start, skip, home) = match (win, nix) {
            (Some(w), n) if n.is_none_or(|n| w - 1 < n) => (w - 1, w + 8, "%USERPROFILE%"),
            (_, Some(n)) => (n, n + 6, "~"),
            _ => break,
        };
        let name_end = rest[skip..].find(['\\', '/', ' ', '\n', '"', '\'']).map_or(rest.len(), |e| skip + e);
        out.push_str(&rest[..start]);
        out.push_str(home);
        rest = &rest[name_end..];
    }
    out.push_str(rest);
    out
}

/// a new issue on GitHub with the title and the text filled in: the laptop, what itefix printed (without
/// the progress lines, cut in the middle when the link would get too long) and the zip to drag in
pub fn report_url(log: &str, facts: &Facts, laptop: &str, zip: Option<&str>) -> String {
    let model = facts.model.clone().unwrap_or_else(|| "model".into());
    let title = match &facts.version {
        Some(v) => format!("[{model}] keyboard stuck in 048D:89DB, firmware .{v}"),
        None => format!("[{model}] keyboard stuck in 048D:89DB"),
    };
    let progress = |l: &str| {
        let t = l.trim_start();
        t.starts_with(|c: char| c.is_ascii_digit()) && t.contains("failed:")
    };
    let log = hide_user(log);
    let lines: Vec<&str> = log.lines().filter(|l| !progress(l)).collect();
    let zip_name = zip.map(|z| z.rsplit(['/', '\\']).next().unwrap_or(z).to_string());
    let os = if crate::hooks::windows() { "Windows" } else { "Linux" };
    let build = |lines: &[&str]| -> String {
        let attach = match &zip_name {
            Some(n) => format!("drag {n} from the folder that opened into this box"),
            None => "(no backup was made)".to_string(),
        };
        let body = format!(
            "**laptop model**: {laptop}\n\n**OS:** {os}\n\n**what itefix {} printed:**\n```\n{}\n```\n\n**the backup file**: {attach}\n\n**does the keyboard come back after ~10 minutes?** yes / no\n\n**what you tried and what happened:**\n",
            crate::VERSION,
            lines.join("\n")
        );
        format!(
            "https://github.com/{}/issues/new?title={}&body={}",
            crate::REPO,
            url_encode(&title),
            url_encode(&body)
        )
    };
    let mut url = build(&lines);
    // too long for a link: keep the start (the chip) and the end (the error), drop lines in between
    let mut keep = lines.len();
    while url.len() > 7000 && keep > 8 {
        keep = keep * 3 / 4;
        let tail = keep / 3;
        let mut v: Vec<&str> = lines[..keep - tail].to_vec();
        v.push("[...]");
        v.extend_from_slice(&lines[lines.len() - tail..]);
        url = build(&v);
    }
    url
}
