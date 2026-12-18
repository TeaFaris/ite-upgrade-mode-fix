//! Report a problem in the window: the backup gets packed as a zip next to it (GitHub doesn't take .bin)
//! and the issue opens with the title and the text filled in

use itefix::app::report_url;
use itefix::fix::Facts;
use itefix::zip::{crc32, zip_file};

fn u16le(b: &[u8], o: usize) -> usize {
    u16::from_le_bytes([b[o], b[o + 1]]) as usize
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[test]
fn crc32_is_the_zip_one() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b""), 0);
}

#[test]
fn the_backup_becomes_a_zip_with_the_file_inside() {
    let dir = std::env::temp_dir().join(format!("itefix-zip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = dir.join("itefix-backup-20261218-120000.bin");
    let data: Vec<u8> = (0..0x40000u32).map(|i| (i * 7 % 251) as u8).collect();
    std::fs::write(&bin, &data).unwrap();
    let z = zip_file(bin.to_str().unwrap()).unwrap();
    assert!(z.ends_with("itefix-backup-20261218-120000.zip"), "{z}");
    let b = std::fs::read(&z).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let name = b"itefix-backup-20261218-120000.bin";
    // local header, the data stored as is
    assert_eq!(u32le(&b, 0), 0x0403_4B50);
    assert_eq!(u16le(&b, 8), 0, "stored");
    assert_eq!(u32le(&b, 14), crc32(&data));
    assert_eq!(u32le(&b, 18) as usize, data.len());
    assert_eq!(u32le(&b, 22) as usize, data.len());
    assert_eq!(u16le(&b, 26), name.len());
    assert_eq!(&b[30..30 + name.len()], name);
    let start = 30 + name.len() + u16le(&b, 28);
    assert!(b[start..start + data.len()] == data[..]);
    // the end record points at a central directory entry for the same file
    let eocd = b.len() - 22;
    assert_eq!(u32le(&b, eocd), 0x0605_4B50);
    assert_eq!(u16le(&b, eocd + 10), 1);
    let cd = u32le(&b, eocd + 16) as usize;
    assert_eq!(u32le(&b, cd), 0x0201_4B50);
    assert_eq!(u32le(&b, cd + 16), crc32(&data));
    assert_eq!(&b[cd + 46..cd + 46 + name.len()], name);
    assert_eq!(u32le(&b, cd + 42), 0, "local header at the start");
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

fn param(url: &str, key: &str) -> String {
    let q = url.split_once('?').unwrap().1;
    decode(q.split('&').find_map(|kv| kv.strip_prefix(&format!("{key}="))).unwrap())
}

fn facts() -> Facts {
    Facts { model: Some("GA401QM".into()), version: Some("005".into()), described: true, why: Some("no-clean"), ..Facts::default() }
}

const LOG: &str = "== step 1: reading your keyboard chip (nothing is written yet)
  backup saved: C:\\Users\\me\\itefix-backup-20261218-120000.bin  (keep it, it's a copy of your chip)
== your chip
  bootloader : IT8297-BOOT-V1.1
  firmware   : FGA01200.GA401QM.005
  app A      : 0x02000-0x1dfff  checksum BAD (stored 0x77f0, calc 0x77d0)
== writing 112 sectors
  10/112  0s  failed: 0
  20/112  0s  failed: 0
error: no clean dump for GA401QM yet. nothing was written.
";

#[test]
fn the_report_opens_filled_in() {
    let url = report_url(LOG, &facts(), "ROG Zephyrus G14 GA401QM_GA401QM", Some("C:\\Users\\me\\itefix-backup-20261218-120000.zip"));
    // no template=: GitHub doesn't say which wins when both it and body are given, and the body has the
    // template's questions anyway
    assert!(url.starts_with("https://github.com/TeaFaris/ite-upgrade-mode-fix/issues/new?title="), "{url}");
    assert!(!url.contains("template="), "{url}");
    assert!(url.chars().all(|c| c.is_ascii_graphic()), "{url}");
    assert_eq!(param(&url, "title"), "[GA401QM] keyboard stuck in 048D:89DB, firmware .005");
    let body = param(&url, "body");
    assert!(body.contains("ROG Zephyrus G14 GA401QM_GA401QM"), "{body}");
    assert!(body.contains("checksum BAD (stored 0x77f0, calc 0x77d0)"), "{body}");
    assert!(body.contains("error: no clean dump for GA401QM yet"), "{body}");
    assert!(body.contains("itefix-backup-20261218-120000.zip"), "{body}");
    assert!(!body.contains("10/112"), "progress lines are noise: {body}");
    // the issue is public: the Windows user name in the paths stays out of it
    assert!(!body.contains("Users\\me"), "{body}");
    assert!(body.contains("backup saved: %USERPROFILE%\\itefix-backup-20261218-120000.bin"), "{body}");
}

#[test]
fn the_user_name_stays_out_of_linux_paths_too() {
    let log = "  backup saved: /home/someone/itefix-backup-20261218-120000.bin  (keep it)\n  also /root/x and /homework/y\n";
    let body = param(&report_url(log, &facts(), "laptop", None), "body");
    assert!(body.contains("backup saved: ~/itefix-backup-20261218-120000.bin") && !body.contains("someone"), "{body}");
    assert!(body.contains("/root/x and /homework/y"), "{body}");
}

#[test]
fn a_long_log_is_cut_in_the_middle_to_fit_a_link() {
    let mut log = String::from(LOG);
    for k in 0..3000 {
        log.push_str(&format!("  some line number {k} that the chip printed\n"));
    }
    log.push_str("error: the last line\n");
    let url = report_url(&log, &facts(), "laptop", None);
    assert!(url.len() <= 7000, "{}", url.len());
    let body = param(&url, "body");
    assert!(body.contains("== your chip") && body.contains("error: the last line"), "{body}");
    assert!(body.contains("[...]"), "{body}");
}

#[test]
fn the_window_button_packs_the_backup_and_links_it() {
    use itefix::app::App;
    use itefix::flow::Flow;
    let dir = std::env::temp_dir().join(format!("itefix-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = dir.join("itefix-backup-20261218-120000.bin");
    std::fs::write(&bin, vec![0x5Au8; 0x40000]).unwrap();
    let mut app = App::new(Box::new(|| -> Flow { unreachable!() }), 0);
    app.facts = Facts { backup: Some(bin.to_string_lossy().into()), ..facts() };
    app.log = LOG.to_string();
    let (url, zip) = app.report();
    let zip = zip.expect("a zip");
    assert!(std::path::Path::new(&zip).exists() && zip.ends_with(".zip"), "{zip}");
    assert!(param(&url, "body").contains("itefix-backup-20261218-120000.zip"));
    let _ = std::fs::remove_dir_all(&dir);
    // no backup (nothing was read): still a report, without a zip
    app.facts = facts();
    let (url, zip) = app.report();
    assert!(zip.is_none() && param(&url, "body").contains("no backup"));
}

#[test]
fn the_no_clean_screen_names_the_buttons_it_talks_about() {
    use itefix::lang::{t, LANGS};
    for (l, name) in LANGS.iter().enumerate() {
        let p = t(l, "noclean_p");
        assert!(p.contains(t(l, "btn_issue")) && p.contains(t(l, "details")) && p.contains("ZIP"), "{name}: {p}");
        assert!(p.ends_with("{backup}"));
    }
}
