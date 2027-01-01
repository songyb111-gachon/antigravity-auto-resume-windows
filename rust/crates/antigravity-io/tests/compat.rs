use antigravity_io::compat::*;
use app_antigravity::readiness::{
    compat::{Executable, Refreshed, Refusal, Verdict},
    reported::State,
};
use serde_json::json;
use std::{
    fs::{self, OpenOptions},
    os::windows::{
        fs::{OpenOptionsExt, symlink_file},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join("scratch")
            .join(format!("compat-{}", antigravity_io::nonce().unwrap()));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn paths(&self) -> (PathBuf, PathBuf, PathBuf) {
        (
            self.0.join("bundle.json"),
            self.0.join("new/cache.json"),
            self.0.join("input.JSON"),
        )
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn data(n: u32) -> String {
    format!(
        r#"{{ "versions":{{"9.8.7":"FAILED_HERE","1.2.3":"CHECKED"}}, "sequence":{n},"published":"2000-02-29","default":"UNKNOWN","format":"antigravity-auto-resume-desktop-compat/1" }}"#
    )
}
#[test]
fn reads() {
    let s = Scratch::new();
    let (bundle, cache, source) = s.paths();
    assert_eq!(desktop_data(&bundle, &cache).refreshed, Refreshed::Absent);
    assert_eq!(read_desktop_data(&s.0).unwrap_err(), Refusal::Unreadable);
    fs::write(&bundle, vec![255; 262145]).unwrap();
    assert_eq!(read_desktop_data(&bundle).unwrap_err(), Refusal::TooLarge);
    assert_eq!(
        import_desktop_data(&bundle, &cache, &source).reason,
        Some(Refusal::Unreadable)
    );
    assert_eq!(
        import_desktop_data(&bundle, &cache, &s.0.join("input.txt")).reason,
        Some(Refusal::NotAJsonFile)
    );
    fs::write(&source, data(7)).unwrap();
    let link = s.0.join("linked.json");
    match symlink_file(&source, &link) {
        Ok(()) => assert_eq!(read_desktop_data(&link).unwrap_err(), Refusal::Unreadable),
        Err(e) if matches!(e.raw_os_error(), Some(1314 | 5)) => {
            eprintln!("link creation denied: {e}")
        }
        Err(e) => panic!("{e}"),
    }
}
#[test]
#[ignore = "needs permission to create a local junction"]
fn local_junction() {
    let s = Scratch::new();
    let target = s.0.join("relocated");
    fs::create_dir(&target).unwrap();
    let link = s.0.join("alias");
    let made = Command::new("cmd")
        .creation_flags(0x08000000)
        .args(["/c", "mklink", "/J"])
        .arg(&link)
        .arg(&target)
        .output()
        .unwrap();
    assert!(made.status.success(), "{:?}", made.stderr);
    fs::write(target.join("bundle.json"), data(7)).unwrap();
    let selected = desktop_data(&link.join("bundle.json"), &link.join("missing"));
    assert_eq!(selected.verdict(Some("9.8.7")), Verdict::FailedHere);
    assert_eq!(read_desktop_data(&link).unwrap_err(), Refusal::Unreadable);
}
#[test]
fn whole_or_unchanged() {
    let s = Scratch::new();
    let (bundle, cache, source) = s.paths();
    fs::write(&bundle, data(6)).unwrap();
    fs::write(&source, data(7)).unwrap();
    assert!(import_desktop_data(&bundle, &cache, &source).imported());
    let saved = fs::read(&cache).unwrap();
    assert_eq!(saved,br#"{"default":"UNKNOWN","format":"antigravity-auto-resume-desktop-compat/1","published":"2000-02-29","sequence":7,"versions":{"1.2.3":"CHECKED","9.8.7":"FAILED_HERE"}}"#);
    for (n, reason) in [(6, Refusal::Rollback), (107, Refusal::InvalidField)] {
        fs::write(&source, data(n)).unwrap();
        assert_eq!(
            import_desktop_data(&bundle, &cache, &source),
            Import {
                reason: Some(reason),
                sequence: Some(n)
            }
        );
        assert_eq!(fs::read(&cache).unwrap(), saved);
    }
    let held = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&cache)
        .unwrap();
    fs::write(&source, data(8)).unwrap();
    assert_eq!(
        import_desktop_data(&bundle, &cache, &source).reason,
        Some(Refusal::WriteFailed)
    );
    assert_eq!(fs::read(&cache).unwrap(), saved);
    assert_eq!(fs::read_dir(cache.parent().unwrap()).unwrap().count(), 1);
    drop(held);
    assert!(import_desktop_data(&bundle, &cache, &source).imported());
    assert_eq!(desktop_data(&bundle, &cache).sequence(), Some(8));
}

#[test]
fn importing_bundled_sequence_keeps_bundled_source_and_extension_rules() {
    let s = Scratch::new();
    let (bundle, cache, _) = s.paths();
    fs::write(&bundle, data(6)).unwrap();
    let answer = import_desktop_data(&bundle, &cache, &bundle);
    assert!(answer.imported());
    assert_eq!(answer.sequence, Some(6));
    let selected = desktop_data(&bundle, &cache);
    assert_eq!(selected.source.as_str(), "bundled");
    for bad in [
        s.0.join("download"),
        s.0.join("download.txt"),
        PathBuf::new(),
    ] {
        assert_eq!(
            import_desktop_data(&bundle, &cache, &bad).reason,
            Some(Refusal::NotAJsonFile),
            "{bad:?}"
        );
    }
}

#[test]
fn counts() {
    let s = Scratch::new();
    let file = s.0.join("reports.json");
    let mut view = Reports::default();
    let version = Some("Antigravity 1.2.3");
    assert_eq!(view.lookup(&file, version).0, State::Unavailable);
    fs::write(&file, b"{}").unwrap();
    assert_eq!(view.lookup(&file, version).0, State::Rejected);
    assert_eq!(view.lookup(&file, None).0, State::Unavailable);
    let entry = json!({"version":"1.2.3","reports":1,"worked":1,"failed":0,"neither":0,"both":0});
    let mut bytes = json!({"format":"antigravity-auto-resume-reported/1","versions":[entry]})
        .to_string()
        .into_bytes();
    fs::write(&file, &bytes).unwrap();
    assert_eq!(view.lookup(&file, version).1.worked, 1);
    assert_eq!(view.lookup(&file, Some("0.0.0")).0, State::NoneYet);
    bytes.resize(131072, b' ');
    fs::write(&file, &bytes).unwrap();
    assert_eq!(view.lookup(&file, version).0, State::Reported);
    bytes.resize(131073, b' ');
    fs::write(&file, bytes).unwrap();
    assert_eq!(view.lookup(&file, version).0, State::Rejected);
}

#[test]
fn watcher() {
    let s = Scratch::new();
    let (bundle, cache, program) = s.paths();
    fs::write(&program, "one").unwrap();
    fs::write(&bundle, data(7)).unwrap();
    let mut watcher = DesktopVerdict::new(&bundle, &cache);
    let mut logs = Vec::new();
    let mut log = |msg: &str| logs.push(msg.to_owned());
    let found = Some((program.as_path(), Executable::Running));
    let read = || Some("1.2.3".to_owned());
    assert_eq!(watcher.word(found, read, &mut log), Verdict::Checked);
    fs::write(&bundle, data(6)).unwrap();
    assert_eq!(
        watcher
            .word(found, || panic!("unchanged"), &mut log)
            .gate_word(),
        "checked"
    );
    fs::write(&bundle, data(7)).unwrap();
    fs::write(&program, "two!").unwrap();
    let mut reads = 0;
    watcher.word(
        found,
        || {
            reads += 1;
            read()
        },
        &mut log,
    );
    assert_eq!(reads, 1);
    let other = s.0.join("elsewhere.exe");
    fs::write(&other, "two!").unwrap();
    let other_found = Some((other.as_path(), Executable::DefaultFolder));
    assert_eq!(
        watcher.word(other_found, || Some("9.8.7".into()), &mut log),
        Verdict::FailedHere
    );
    fs::create_dir(cache.parent().unwrap()).unwrap();
    fs::write(&cache, data(8)).unwrap();
    watcher.word(found, read, &mut log);
    fs::write(&cache, "{").unwrap();
    watcher.word(found, || Some("private/path".into()), &mut log);
    watcher.word(found, || panic!("unchanged damaged file"), &mut log);
    fs::write(&cache, "{{").unwrap();
    watcher.word(found, || None, &mut log);
    assert_eq!(
        logs,
        [
            "compatibility: CHECKED for Desktop 1.2.3 (running app; data bundled #7)",
            "compatibility: FAILED_HERE for Desktop 9.8.7 (default folder; data bundled #7)",
            "compatibility: CHECKED for Desktop 1.2.3 (running app; data cache #8)",
            "compatibility: the refreshed data could not be used (not_json); it is ignored",
            "compatibility: UNKNOWN for Desktop unknown (running app; data bundled #7)",
        ]
    );
    let mut lines = vec![];
    let mut empty = DesktopVerdict::new(&other, &s.0.join("missing"));
    assert_eq!(
        empty.word(None, || panic!(), |line| lines.push(line.to_owned())),
        Verdict::Unknown
    );
    assert_eq!(
        lines,
        ["compatibility: UNKNOWN for Desktop unknown (not found; data none #-)"]
    );
}

#[test]
#[ignore = "needs the Python 0.1.2 reference"]
fn exchange() {
    let s = Scratch::new();
    let (bundle, _, source) = s.paths();
    fs::write(&source, data(7)).unwrap();
    let rust = s.0.join("rust.json");
    assert!(import_desktop_data(&bundle, &rust, &source).imported());
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let mut python = Command::new(include!("../../python.in"));
    for name in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
        python.env(name, &s.0);
    }
    let status = python
        .creation_flags(0x08000000)
        .env("PYTHONUTF8", "1")
        .env(
            "PYTHONPATH",
            std::env::join_paths([root.join("src"), root.join("advanced/src")]).unwrap(),
        )
        .arg("-B")
        .arg(root.join("rust/crates/app-antigravity/golden/export_compat.py"))
        .arg("--exchange")
        .arg(&s.0)
        .status()
        .unwrap();
    assert!(status.success());
    let python = s.0.join("cache.json");
    assert_eq!(read_desktop_data(&python).unwrap().sequence(), 7);
    assert_eq!(fs::read(python).unwrap(), fs::read(rust).unwrap());
}
