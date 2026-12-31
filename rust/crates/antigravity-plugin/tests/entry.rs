mod support;
use antigravity_plugin::payload::{self, Edition};
use plug_inst::{Action, Product, Site};
use std::{
    fs,
    io::Write,
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};
use support::*;

#[test]
fn native_requires_three_programs_and_checks_the_installed_bytes() {
    let test = Scratch::new();
    let site = Site {
        product: Product::Antigravity,
        parent: test.0.join("plugins"),
        state: test.0.join("state"),
        settings: None,
    };
    fs::create_dir(&site.parent).unwrap();
    fs::create_dir(&site.state).unwrap();
    let target = site.target();
    let render =
        |mcp: &[u8]| payload::payload(&test.0, &target, Edition::Standard, b"r", b"s", mcp);
    assert!(render(&[]).is_none());
    let files = render(b"first").unwrap();
    assert!(files.keys().all(|n| !n.ends_with(".py")));
    let server = serde_json::from_slice::<serde_json::Value>(&files["mcp_config.json"]).unwrap();
    assert_eq!(
        server["mcpServers"]["resume"]["args"],
        serde_json::json!([test.0])
    );
    let apply = |files: &plug_inst::Payload| {
        site.apply(
            Action::Install {
                files,
                force: false,
            },
            None,
        )
    };
    for file in [
        "scripts/on_stop.exe",
        "sidecars/relay/relay.exe",
        "mcp/run_mcp.exe",
    ] {
        let mut partial = files.clone();
        partial.remove(file);
        assert!(apply(&partial).is_err());
    }
    apply(&files).unwrap();
    let next = render(b"second").unwrap();
    apply(&next).unwrap();
    let path = target.join("mcp/run_mcp.exe");
    assert_eq!(fs::read(&path).unwrap(), b"second");
    fs::write(&path, b"third").unwrap();
    assert!(apply(&files).is_err());
    assert_eq!(fs::read(path).unwrap(), b"third");
}

fn file_count(path: &Path) -> usize {
    fs::read_dir(path)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            if p.is_dir() { file_count(&p) } else { 1 }
        })
        .sum()
}

#[test]
fn installer_bytes_and_upgrade() {
    for (role, edition) in [
        ("standard", Edition::Standard),
        ("advanced", Edition::Advanced),
    ] {
        let test = Scratch::new();
        let product = test.0.join("한글 application's home 🚀");
        let site = Site {
            product: Product::Antigravity,
            parent: test.0.join("앱's folder").join("plugins"),
            state: test.0.join("private"),
            settings: None,
        };
        fs::create_dir(&product).unwrap();
        fs::create_dir(&site.state).unwrap();
        let target = site.target();
        assert!(
            test.reference(role)
                .arg(&product)
                .arg(&target)
                .status()
                .unwrap()
                .success()
        );
        let python = payload::python(&product, &target, edition).unwrap();
        assert_eq!(python.len(), file_count(&target));
        for (file, bytes) in &python {
            assert!(
                *bytes == fs::read(target.join(file)).unwrap(),
                "different bytes in {file}"
            );
        }
        let relay = fs::read(RELAY).unwrap();
        let stop = fs::read(STOP).unwrap();
        let mcp = fs::read(env!("CARGO_BIN_EXE_mcp")).unwrap();
        let files = payload::payload(&product, &target, edition, &relay, &stop, &mcp).unwrap();
        assert_eq!(files.len(), python.len());
        assert!(files.keys().all(|name| !name.ends_with(".py")));
        assert_eq!(files["plugin.json"], python["plugin.json"]);
        assert!(files["mcp/run_mcp.exe"] == mcp);
        let json = |name: &str| serde_json::from_slice::<serde_json::Value>(&files[name]).unwrap();
        let server = &json("mcp_config.json")["mcpServers"]["resume"];
        assert_eq!(
            server["command"],
            target.join(r"mcp\run_mcp.exe").to_str().unwrap()
        );
        assert_eq!(server["args"], serde_json::json!([product]));
        assert_eq!(server["cwd"], product.to_str().unwrap());
        let side = json("sidecars/relay/sidecar.json");
        assert_eq!(
            side["command"],
            target.join(r"sidecars\relay\relay.exe").to_str().unwrap()
        );
        assert_eq!(side["args"], serde_json::json!([product.join(r"app\src")]));
        assert_eq!(side["env"][FALLBACK], product.to_str().unwrap());
        assert_eq!(side["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION"], role);
        let hook = json("hooks.json");
        assert_eq!(
            hook["antigravity-auto-resume-passive-stop"]["Stop"][0]["command"],
            format!(
                r#""{}\scripts\on_stop.exe" "{}\app\src" "{}""#,
                target.display(),
                product.display(),
                product.display()
            )
        );
        let originals = payload::originals(&product, &target).unwrap();
        site.with_originals(
            Action::Install {
                files: &files,
                force: false,
            },
            None,
            &originals,
        )
        .unwrap();
        assert!(fs::read(target.join("sidecars/relay/relay.exe")).unwrap() == relay);
        assert!(fs::read(target.join("scripts/on_stop.exe")).unwrap() == stop);
        let again = || {
            site.apply(
                Action::Install {
                    files: &files,
                    force: false,
                },
                None,
            )
        };
        assert!(again().unwrap().archive.is_none());
        let exe = target.join("mcp/run_mcp.exe");
        fs::write(&exe, b"edited").unwrap();
        assert_eq!(
            plug_inst::cause(&again().unwrap_err()),
            plug_inst::Cause::Foreign
        );
        assert_eq!(fs::read(exe).unwrap(), b"edited");
        for bad in ["bad%name", "bad!name", "bad\"name", "bad\nname"] {
            assert!(payload::python(&product.join(bad), &target, edition).is_none());
        }
    }
}

#[test]
fn all_entry_points_are_windowless() {
    for image in [STOP, RELAY, env!("CARGO_BIN_EXE_mcp")] {
        let data = fs::read(image).unwrap();
        let pe = u32::from_le_bytes(data[60..64].try_into().unwrap()) as usize;
        assert_eq!(&data[pe..pe + 4], b"PE\0\0");
        // Subsystem lies 68 bytes into the PE optional header.
        assert_eq!(&data[pe + 92..pe + 94], &2u16.to_le_bytes());
    }
}

#[test]
fn missing_product_exits_quietly() {
    let test = Scratch::new();
    let bad = test
        .command(RELAY)
        .env(HOME, &test.0)
        .args(["a", "b"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty() && bad.stderr.is_empty());
    let out = test.command(RELAY).arg("source").output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
}

#[test]
fn hook_never_waits_for_eof() {
    let test = Scratch::new();
    let root = &test.0;
    let bad = root.join("plain-file");
    fs::write(&bad, b"x").unwrap();
    for mode in [
        "first launch",
        "closed",
        "held",
        "huge",
        "missing",
        "unwritable",
        "blocked",
        "override",
    ] {
        if mode == "blocked" {
            // A directory at the destination makes replacement impossible.
            fs::create_dir_all(root.join("relay/stop.json")).unwrap();
        }
        let writes_hint = !matches!(mode, "first launch" | "missing" | "unwritable" | "blocked");
        let max_tries = if mode == "first launch" { 1 } else { 3 };
        let mut quick = false;
        let mut last = Duration::ZERO;
        for attempt in 1..=max_tries {
            let mut cmd = test.command(STOP);
            cmd.arg("source");
            match mode {
                "first launch" | "missing" => (),
                "unwritable" => {
                    cmd.arg(&bad);
                }
                "override" => {
                    cmd.arg(&bad).env(HOME, root);
                }
                _ => {
                    cmd.arg(root);
                }
            }
            if matches!(mode, "held" | "huge") {
                cmd.stdin(Stdio::piped());
            }
            let start = Instant::now();
            let mut child = cmd
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let spawned = start.elapsed();
            let ran = Instant::now();
            let mut held = child.stdin.take();
            let sender = if mode == "huge" {
                let mut writer = held.take().unwrap();
                Some(std::thread::spawn(move || {
                    let _ = writer.write_all(&vec![0; 8 * 1024 * 1024]);
                }))
            } else {
                None
            };
            while child.try_wait().unwrap().is_none() {
                if ran.elapsed() > Duration::from_secs(5) {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    panic!("hook hung in mode {mode}");
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let elapsed = ran.elapsed();
            drop(held);
            if let Some(writer) = sender {
                writer.join().unwrap();
            }
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success() && out.stderr.is_empty());
            assert_eq!(out.stdout, br#"{"decision":"stop"}"#);
            eprintln!("{mode} try {attempt}/{max_tries} ran {elapsed:?} (spawn {spawned:?})");
            last = elapsed;
            // stop_hook caps record() at 1 s: in `blocked` mode a busy PC's 24 rename retries can
            // reach that cap plus process overhead, so allow 2 s there and 1 s everywhere else.
            let limit = if mode == "blocked" {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(1)
            };
            let fast = mode == "first launch" || elapsed < limit;
            if writes_hint {
                let hint = antigravity_plugin::read_stop(root);
                if (!fast || hint.is_none()) && attempt < max_tries {
                    let _ = fs::remove_file(root.join("relay/stop.json"));
                    continue;
                }
                let hint = hint.expect("hook did not write stop.json");
                let py = test.reference("hint").output().unwrap();
                assert!(py.status.success());
                let next: f64 = String::from_utf8(py.stdout)
                    .unwrap()
                    .trim()
                    .parse()
                    .unwrap();
                assert!(next > hint);
                assert_eq!(antigravity_plugin::read_stop(root), Some(next));
                fs::remove_file(root.join("relay/stop.json")).unwrap();
            }
            if fast {
                quick = true;
                break;
            }
        }
        assert!(
            quick,
            "mode {mode} stayed slow across {max_tries} tries (last {last:?})"
        );
        if mode == "blocked" {
            fs::remove_dir(root.join("relay/stop.json")).unwrap();
        }
    }
}
