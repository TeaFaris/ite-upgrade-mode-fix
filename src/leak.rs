//! finding a leaked bit in code without a clean dump of the model (what took hours by hand in #11 and
//! #14): for every byte that has the leaked bit set, clear it and look up the 16 bytes around it in other
//! firmware. the leak is where the cleared bytes are common and the bytes as they are exist nowhere.
//! a ranking for a person to check, never a reason to write by itself: on random leaks the first place
//! is right about 94% of the time, not always

use crate::image::*;

const W: usize = 16;

fn hash(w: &[u8]) -> u64 {
    let mut x: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in w {
        x ^= b as u64;
        x = x.wrapping_mul(0x100_0000_01b3);
    }
    x
}

fn empty(w: &[u8]) -> bool {
    w.iter().all(|&b| b == 0) || w.iter().all(|&b| b == 0xFF)
}

/// every 16 byte window of known good firmware, with where it is from
#[derive(Default)]
pub struct Corpus {
    v: Vec<(u64, u16)>,
    names: Vec<String>,
}

impl Corpus {
    /// every image under `dir` (the repo's firmware/), the good copies only, named after the model folder.
    /// models in `skip` are left out
    pub fn from_dir(dir: &str, skip: &[&str]) -> Corpus {
        let mut c = Corpus::default();
        let mut files = Vec::new();
        let mut todo = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    todo.push(p);
                } else if !matches!(p.extension().and_then(|x| x.to_str()), Some("md" | "json")) {
                    files.push(p);
                }
            }
        }
        files.sort();
        for p in files {
            let model = p.parent().and_then(|x| x.file_name()).map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
            if skip.contains(&model.as_str()) {
                continue;
            }
            let Ok((img, _)) = load_image(&p.to_string_lossy()) else { continue };
            let Some(d) = find_descriptor(&img) else { continue };
            for s in d.slots {
                if slot_state(&img, s) == "ok" {
                    c.add_bytes(&model, &img[s.0..=s.1]);
                }
            }
        }
        c
    }

    pub fn add_bytes(&mut self, name: &str, data: &[u8]) {
        let id = match self.names.iter().position(|n| n == name) {
            Some(i) => i,
            None => {
                self.names.push(name.to_string());
                self.names.len() - 1
            }
        } as u16;
        for w in data.windows(W) {
            if !empty(w) {
                self.v.push((hash(w), id));
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.v.is_empty()
    }

    /// sort, ready for lookups
    pub fn finish(&mut self) {
        self.v.sort_unstable();
        self.v.dedup();
    }

    fn sources(&self, h: u64) -> Vec<u16> {
        let i = self.v.partition_point(|e| e.0 < h);
        self.v[i..].iter().take_while(|e| e.0 == h).map(|e| e.1).collect()
    }
}

pub struct Candidate {
    pub at: usize,
    pub bit: u8,
    /// where the 16 bytes around it are found with the bit cleared (model folders, "your app A" ...)
    pub sources: Vec<String>,
    /// the 16 bytes as they are on the chip, from at - 8
    pub context: Vec<u8>,
}

/// every place in `slot` where clearing `bit` gives bytes that exist elsewhere while the bytes as they are
/// exist nowhere, the most sources first
pub fn rank(img: &[u8], slot: Slot, bit: u8, c: &Corpus) -> Vec<Candidate> {
    let mut out = Vec::new();
    for p in slot.0..=slot.1 {
        if img[p] & bit == 0 {
            continue;
        }
        let (mut cleared, mut as_is): (Vec<u16>, bool) = (Vec::new(), false);
        for s in (p + 1).saturating_sub(W)..=p {
            if s < slot.0 || s + W > slot.1 + 1 {
                continue;
            }
            let mut w = img[s..s + W].to_vec();
            if empty(&w) {
                continue;
            }
            if !c.sources(hash(&w)).is_empty() {
                as_is = true;
                break;
            }
            w[p - s] &= !bit;
            for id in c.sources(hash(&w)) {
                if !cleared.contains(&id) {
                    cleared.push(id);
                }
            }
        }
        if !as_is && !cleared.is_empty() {
            let lo = p.saturating_sub(8).max(slot.0);
            out.push(Candidate {
                at: p,
                bit,
                sources: cleared.iter().map(|&i| c.names[i as usize].clone()).collect(),
                context: img[lo..(lo + W).min(slot.1 + 1)].to_vec(),
            });
        }
    }
    out.sort_by(|a, b| b.sources.len().cmp(&a.sources.len()).then(a.at.cmp(&b.at)));
    out
}

/// the first place is far enough ahead to say so: at least 20 sources and 3 times the second. on 630
/// random leaks in code, the model's own files left out, that picked 452 and was wrong 3 times, so it
/// still needs a look at the code
pub fn strong(r: &[Candidate]) -> bool {
    let first = r.first().map_or(0, |c| c.sources.len());
    let second = r.get(1).map_or(0, |c| c.sources.len());
    first >= 20 && first >= 3 * second
}
