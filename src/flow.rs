//! what the window does, without the window: check the controller, fix it with a Write click instead of
//! typing YES. events go to `on`: a new state, progress, the result

use crate::chip::Chip;
use crate::fix::{run_fix, Facts};
use crate::hid::{controller_state, find_devices, Dev};
use crate::out::{panic_text, Stop};
use crate::say;
use std::cell::{Cell, RefCell};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    State(&'static str),
    Progress(usize, usize),
    Result { outcome: &'static str, text: String, facts: Facts },
}

pub type GetFn = Arc<dyn Fn(&str) -> Result<Vec<u8>, String> + Send + Sync>;

pub struct Flow {
    pub devices: Option<Vec<Dev>>,
    pub chip: Option<Chip>,
    pub get: GetFn,
    pub backup: bool,
    pub on: Box<dyn FnMut(Event) + Send>,
    /// true only when the user clicked Write
    pub confirm: Box<dyn FnMut(&Facts) -> bool + Send>,
    pub facts: Facts,
}

pub fn verdict(state: &str) -> &'static str {
    match state {
        "stuck" => "Result: the controller is in ITE Upgrade Mode (048D:89DB) and can be repaired.",
        "unreachable" => "Result: 048D:89DB found without feature reports. itefix cannot access it.",
        "normal" => "Result: the controller works normally (ASUS N-KEY). No repair is needed.",
        _ => "Result: no ASUS N-KEY or 048D:89DB device found.",
    }
}

impl Flow {
    pub fn new(devices: Option<Vec<Dev>>, chip: Option<Chip>, get: GetFn, backup: bool) -> Flow {
        Flow { devices, chip, get, backup, on: Box::new(|_| {}), confirm: Box::new(|_| false), facts: Facts::default() }
    }

    pub fn check(&mut self) -> &'static str {
        let devs = self.devices.clone().unwrap_or_else(find_devices);
        let state = controller_state(&devs);
        say!("Checking the keyboard controller...");
        for d in &devs {
            say!("  {:04x}:{:04x}  {}", d.vid, d.pid, d.name);
        }
        say!("  {}", verdict(state));
        (self.on)(Event::State(state));
        state
    }

    pub fn fix(&mut self) -> &'static str {
        self.facts = Facts::default();
        let answers: Cell<Option<bool>> = Cell::new(None);
        let offline = Cell::new(false);
        (self.on)(Event::State("reading"));
        let chip = self.chip.take();
        let get = self.get.clone();
        let backup = self.backup;
        let get_wrap = |url: &str| {
            let r = get(url);
            if r.is_err() {
                offline.set(true);
            }
            r
        };
        let on = RefCell::new(&mut self.on);
        let confirm = &mut self.confirm;
        let mut ask = |_prompt: &str, facts: &Facts| {
            let mut f = facts.clone();
            f.offline = offline.get();
            let ok = confirm(&f);
            answers.set(Some(ok));
            if ok {
                (on.borrow_mut())(Event::State("writing"));
            }
            Some(if ok { "YES".to_string() } else { String::new() })
        };
        let mut progress = |done: usize, total: usize| (on.borrow_mut())(Event::Progress(done, total));
        let mut facts = Facts::default();
        // a bug must not take the window down with it: it ends as an error with its text in Details
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match chip.map(Ok).unwrap_or_else(Chip::open) {
            Err(e) => Err(e),
            Ok(mut chip) => run_fix(&mut chip, false, &get_wrap, backup, &mut ask, Some(&mut progress), &mut facts),
        }))
        .unwrap_or_else(|p| Err(Stop::Fail(panic_text(p))));
        drop(ask);
        facts.offline = offline.get();
        let (outcome, text) = match result {
            Ok(rc) => (
                match rc {
                    0 => "done",
                    5 => "failed",
                    6 => "changed",
                    _ => "error",
                },
                String::new(),
            ),
            Err(e @ (Stop::Exit(_) | Stop::Text(_))) => {
                if answers.get() == Some(false) {
                    ("cancelled", String::new())
                } else if facts.why == Some("no-clean") {
                    (if facts.offline { "offline" } else { "no-clean" }, String::new())
                } else {
                    ("error", if let Stop::Text(t) = e { t } else { String::new() })
                }
            }
            Err(Stop::Io(t) | Stop::Fail(t)) => ("error", t),
        };
        self.facts = facts.clone();
        (self.on)(Event::Result { outcome, text, facts });
        outcome
    }
}
