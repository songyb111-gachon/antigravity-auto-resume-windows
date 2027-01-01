//! Row 16 end to end with real files: `read_relay_seen`, `write_relay_seen` and `RelaySeen`.
use antigravity_io::{
    files::Fault,
    nonce,
    relay::seen::{RelaySeen, read_relay_seen, write_relay_seen},
};
use app_antigravity::relay::seen::{Kept, SEEN_MAX_BYTES};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
}

fn golden() -> Value {
    let raw = fs::read(repo().join("rust/crates/app-antigravity/tests/golden/plugin_relay.json"))
        .unwrap();
    serde_json::from_slice(&raw).unwrap()
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let root = repo()
            .join("rust/target/scratch")
            .join(format!("{tag}-{}", nonce().unwrap()));
        fs::create_dir_all(&root).unwrap();
        Self(antigravity_io::home::resolved(&root).unwrap())
    }
    fn python(&self, flag: &str) -> Command {
        let mut cmd = Command::new(include!("../../python.in"));
        for key in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            cmd.env(key, &self.0);
        }
        cmd.creation_flags(0x0800_0000)
            .env("PYTHONUTF8", "1")
            .env(
                "PYTHONPATH",
                std::env::join_paths([repo().join("src"), repo().join("advanced/src")]).unwrap(),
            )
            .arg("-B")
            .arg(repo().join("rust/crates/app-antigravity/golden/export_plugin_relay.py"))
            .arg(flag)
            .arg(&self.0);
        cmd
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn junction(link: &Path, to: &Path) {
    // cmd reads a forward slash as a switch.
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(plain(link))
        .arg(plain(to))
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink /J failed: {made:?}");
}

#[test]
fn relay_seen_reads_and_reproduces_all_published_fixtures_byte_for_byte() {
    let s = Scratch::new("seen-pub");
    for version in ["0.1.0", "0.1.1", "0.1.2", "0.1.3", "0.1.4"] {
        let fixture = repo().join(format!(
            "rust/fixtures/published/v{version}/home-config/relay-seen.json"
        ));
        let raw = fs::read(&fixture).unwrap();
        let kept = read_relay_seen(&fixture).unwrap_or_else(|| panic!("read {version}"));
        assert_eq!(kept.code_version.as_deref(), Some(version));
        assert_eq!(kept.last_seen_version.as_deref(), Some(version));
        assert_eq!(kept.updated_from, None);
        assert!(!kept.unseen_after_update);

        let copy = s.0.join(format!("out-{version}.json"));
        write_relay_seen(&copy, &kept).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), raw, "byte mismatch on v{version}");

        let mut tracker = RelaySeen::open(&copy, Some(version));
        assert!(tracker.seen_current());
        assert_eq!(tracker.updated_from(), None);
        let (said, wrote) =
            tracker.look_checked(Some(true), Some(true), |_| panic!("unexpected log"));
        assert_eq!(said, None);
        assert_eq!(wrote, Ok(false));
    }
}

#[test]
fn relay_seen_matches_python_golden_reads_and_flows() {
    let data = golden();
    let s = Scratch::new("seen-gold");
    let valid = Kept {
        code_version: Some("0.1.2".into()),
        last_seen_version: Some("0.1.1".into()),
        updated_from: Some("0.1.0".into()),
        unseen_after_update: true,
    }
    .encode()
    .unwrap();
    for item in data["relay_seen"]["reads"].as_array().unwrap() {
        let name = item["case"].as_str().unwrap();
        let path = s.0.join(format!("r_{name}.json"));
        if name != "missing" {
            let bytes = match item["raw_hex"].as_str() {
                Some(hex) => (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                    .collect(),
                None => {
                    let size = item["size"].as_u64().unwrap() as usize;
                    let mut padded = valid.clone();
                    padded.resize(size, b' ');
                    padded
                }
            };
            fs::write(&path, bytes).unwrap();
        }
        let got = read_relay_seen(&path);
        if item["expected"].is_null() {
            assert_eq!(got, None, "read case {name}");
        } else {
            let got = got.unwrap_or_else(|| panic!("expected Some for {name}"));
            assert_eq!(got.document(), item["expected"], "read case {name}");
        }
    }

    for flow in data["relay_seen"]["flows"].as_array().unwrap() {
        let name = flow["case"].as_str().unwrap();
        let path = s.0.join(format!("flow_{name}.json"));
        if let Some(init) = flow["initial"].as_str() {
            fs::write(&path, init).unwrap();
        }
        for run in flow["runs"].as_array().unwrap() {
            let mut tracker = RelaySeen::open(&path, run["version"].as_str());
            for step in run["steps"].as_array().unwrap() {
                let mut logs = Vec::new();
                let (said, wrote) = tracker.look_checked(
                    step["relay_on"].as_bool(),
                    step["desktop_open"].as_bool(),
                    |msg| logs.push(msg.to_owned()),
                );
                assert_eq!(said.as_deref(), step["said"].as_str(), "{name}");
                assert_eq!(wrote, Ok(step["wrote"].as_bool().unwrap()), "{name}");
                let want_logs: Vec<&str> = step["logged"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap())
                    .collect();
                assert_eq!(logs, want_logs, "{name}");
                let disk = fs::read_to_string(&path).ok();
                assert_eq!(disk.as_deref(), step["disk"].as_str(), "{name}");
            }
            assert_eq!(
                tracker.seen_current(),
                run["seen_current"].as_bool().unwrap(),
                "{name}"
            );
            assert_eq!(
                tracker.updated_from(),
                run["updated_from"].as_str(),
                "{name}"
            );
        }
    }
}

#[test]
fn relay_seen_atomic_write_link_refusal_and_bounds() {
    let s = Scratch::new("seen-safe");
    let path = s.0.join("nested/relay-seen.json");
    let first = Kept {
        code_version: Some("0.1.1".into()),
        last_seen_version: Some("0.1.1".into()),
        updated_from: None,
        unseen_after_update: false,
    };
    write_relay_seen(&path, &first).unwrap();
    let saved = fs::read(&path).unwrap();

    let held = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let second = Kept {
        code_version: Some("0.1.2".into()),
        last_seen_version: Some("0.1.1".into()),
        updated_from: Some("0.1.1".into()),
        unseen_after_update: true,
    };
    assert!(write_relay_seen(&path, &second).is_err());
    assert_eq!(fs::read(&path).unwrap(), saved);
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    drop(held);

    write_relay_seen(&path, &second).unwrap();
    assert_eq!(read_relay_seen(&path), Some(second));

    let dir_target = s.0.join("is_dir");
    fs::create_dir(&dir_target).unwrap();
    assert_eq!(read_relay_seen(&dir_target), None);
    assert_eq!(write_relay_seen(&dir_target, &first), Err(Fault::NotPlain));

    let padded_path = s.0.join("padded.json");
    let mut padded = first.encode().unwrap();
    padded.resize(SEEN_MAX_BYTES, b' ');
    fs::write(&padded_path, &padded).unwrap();
    assert_eq!(read_relay_seen(&padded_path), Some(first));
    padded.push(b' ');
    fs::write(&padded_path, &padded).unwrap();
    assert_eq!(read_relay_seen(&padded_path), None);
}

#[test]
fn relay_seen_refuses_junction_destination() {
    let s = Scratch::new("seen-junc");
    let first = Kept {
        code_version: Some("0.1.1".into()),
        last_seen_version: Some("0.1.1".into()),
        updated_from: None,
        unseen_after_update: false,
    };
    let outside = s.0.join("outside");
    fs::create_dir(&outside).unwrap();
    let link_target = s.0.join("linked_dir");
    junction(&link_target, &outside);
    assert_eq!(read_relay_seen(&link_target), None);
    assert_eq!(write_relay_seen(&link_target, &first), Err(Fault::NotPlain));
    assert!(link_target.exists());
    fs::remove_dir(&link_target).unwrap();
}

#[test]
fn relay_seen_bidirectional_exchange_with_python() {
    let s = Scratch::new("seen-xchg");
    let fresh_path = s.0.join("rust_fresh.json");
    let mut fresh = RelaySeen::open(&fresh_path, Some("0.1.2"));
    assert_eq!(
        fresh.look_checked(Some(false), Some(false), |_| {}),
        (None, Ok(true))
    );

    let unseen_path = s.0.join("rust_unseen.json");
    fs::copy(
        repo().join("rust/fixtures/published/v0.1.1/home-config/relay-seen.json"),
        &unseen_path,
    )
    .unwrap();
    let mut unseen = RelaySeen::open(&unseen_path, Some("0.1.2"));
    assert_eq!(
        unseen.look_checked(Some(false), Some(true), |_| {}),
        (Some("0.1.1".into()), Ok(true))
    );

    let seen_path = s.0.join("rust_seen.json");
    let mut seen = RelaySeen::open(&seen_path, Some("0.1.2"));
    assert_eq!(
        seen.look_checked(Some(true), Some(true), |_| {}),
        (None, Ok(true))
    );

    let out = s.python("--exchange-seen").output().unwrap();
    assert!(
        out.status.success(),
        "python --exchange-seen failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let py_seen_bytes = fs::read(s.0.join("python_seen.json")).unwrap();
    assert_eq!(py_seen_bytes, fs::read(&seen_path).unwrap());
    let py_unseen_bytes = fs::read(s.0.join("python_unseen.json")).unwrap();
    assert_eq!(py_unseen_bytes, fs::read(&unseen_path).unwrap());

    let mut from_py = RelaySeen::open(s.0.join("python_unseen.json"), Some("0.1.2"));
    assert!(!from_py.seen_current());
    assert_eq!(from_py.updated_from(), Some("0.1.1"));
    let mut logged = false;
    assert_eq!(
        from_py.look_checked(Some(false), Some(true), |_| logged = true),
        (Some("0.1.1".into()), Ok(false))
    );
    assert!(!logged);
    assert_eq!(
        from_py.look_checked(Some(true), Some(true), |_| logged = true),
        (None, Ok(true))
    );
    assert_eq!(
        fs::read(s.0.join("python_unseen.json")).unwrap(),
        py_seen_bytes
    );
}
