mod support;
use std::{
    fs,
    io::{Read, Write},
    process::Stdio,
    thread,
};
use support::*;

const MCP: &str = env!("CARGO_BIN_EXE_mcp");

#[test]
fn only_the_supplied_home_and_an_ordinary_program() {
    let test = Scratch::new();
    let bin = test.0.join(r"app\bin");
    fs::create_dir_all(&bin).unwrap();
    let core = bin.join("antigravity-auto-resume.exe");
    let rejected = |args: &[&str]| {
        let out = test
            .command(MCP)
            .env(HOME, &test.0)
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert_eq!(String::from_utf8(out.stderr).unwrap().lines().count(), 1);
    };
    let home = test.0.to_str().unwrap();
    rejected(&[home]);
    fs::copy(STOP, &core).unwrap();
    rejected(&[]);
    rejected(&["."]);
    rejected(&[home, home]);
    rejected(&[r"\\example.invalid\share"]);
}

#[test]
fn the_program_cannot_be_a_hard_link() {
    let test = Scratch::new();
    let core = test.0.join("core.exe");
    let source = test.0.join("file");
    fs::write(&source, b"test").unwrap();
    fs::hard_link(source, &core).unwrap();
    assert!(plug_inst::pin_program(&core).is_err());
}

#[test]
fn server_streams_and_lifetimes() {
    let test = Scratch::new();
    let home = test.0.join("test home 한글");
    let bin = home.join(r"app\bin");
    fs::create_dir_all(&bin).unwrap();
    let program = bin.join("antigravity-auto-resume.exe");
    assert!(
        hidden("rustc")
            .arg("--edition=2024")
            .arg("tests/support/core.rs")
            .arg("-o")
            .arg(&program)
            .env("TMP", &test.0)
            .env("TEMP", &test.0)
            .status()
            .unwrap()
            .success()
    );
    let start = |mode| {
        test.command(MCP)
            .arg(&home)
            .env(HOME, &test.0)
            .env("CODEX_AUTO_RESUME_HOME", &test.0)
            .env("TEST_MODE", mode)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };

    let mut child = start("flood");
    let data: Vec<_> = (0..=255u8).cycle().take(1024 * 1024).collect();
    let mut input = child.stdin.take().unwrap();
    let send = thread::spawn(move || {
        input.write_all(&data).unwrap();
        data
    });
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(37));
    assert!(out.stdout == send.join().unwrap());
    assert!(out.stderr == vec![0xfe; 1024 * 1024]);

    let mut child = start("early");
    let _open = child.stdin.take().unwrap();
    until(|| child.try_wait().unwrap().is_some());
    assert_eq!(child.wait().unwrap().code(), Some(42));
    for kill in [false, true] {
        let mut child = start("echo");
        let mut input = child.stdin.take().unwrap();
        input.write_all(b"abc").unwrap();
        let mut reply = [0; 3];
        child.stdout.take().unwrap().read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b"abc");
        if kill {
            child.kill().unwrap();
            child.wait().unwrap();
        } else {
            drop(input);
            assert_eq!(child.wait().unwrap().code(), Some(37));
        }
        let eof = home.join("eof");
        until(|| fs::read(&eof).is_ok_and(|b| b == b"closed"));
        fs::remove_file(eof).unwrap();
    }
    // An uncooperative child is not in a job tied to the starter.
    let mut child = start("wait");
    until(|| home.join("ready").exists());
    child.kill().unwrap();
    child.wait().unwrap();
    fs::write(home.join("release"), b"").unwrap();
    until(|| home.join("survived").exists());
}
