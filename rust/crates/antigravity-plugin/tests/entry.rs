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
        let files = payload::payload(&product, &target, edition, &relay, &stop).unwrap();
        assert_eq!(files.len(), python.len() + 2);
        for name in ["plugin.json", "mcp_config.json", "mcp/run_mcp.py"] {
            assert!(files[name] == python[name]);
        }
        let json = |name: &str| serde_json::from_slice::<serde_json::Value>(&files[name]).unwrap();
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
        let original = payload::original(&product, &target, edition).unwrap();
        site.with_originals(
            Action::Install {
                files: &files,
                force: false,
            },
            None,
            &[original],
        )
        .unwrap();
        assert!(fs::read(target.join("sidecars/relay/relay.exe")).unwrap() == relay);
        assert!(fs::read(target.join("scripts/on_stop.exe")).unwrap() == stop);
        for bad in ["bad%name", "bad!name", "bad\"name", "bad\nname"] {
            assert!(payload::python(&product.join(bad), &target, edition).is_none());
        }
    }
}

#[test]
fn both_entry_points_are_windowless() {
    for image in [STOP, RELAY] {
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
        "override",
        "blocked",
    ] {
        let mut cmd = test.command(STOP);
        cmd.arg("source");
        match mode {
            "first launch" | "missing" => (),
            "blocked" => {
                // A directory at the destination makes replacement impossible.
                fs::create_dir_all(root.join("relay/stop.json")).unwrap();
                cmd.arg(root);
            }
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
            if start.elapsed() > Duration::from_secs(5) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("hook hung");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let elapsed = start.elapsed();
        drop(held);
        if let Some(writer) = sender {
            writer.join().unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        assert_eq!(out.stdout, br#"{"decision":"stop"}"#);
        eprintln!("{mode} {elapsed:?} including spawn {spawned:?}");
        // Report first launch separately. Scanning a just-linked binary
        // can hold CreateProcess itself for over a second on a busy PC.
        if mode != "first launch" {
            assert!(elapsed < Duration::from_secs(1));
        }
        if !matches!(mode, "first launch" | "missing" | "unwritable" | "blocked") {
            let hint = antigravity_plugin::read_stop(root).unwrap();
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
    }
}
