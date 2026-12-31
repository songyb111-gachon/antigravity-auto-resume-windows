//! The MCP launcher relay starts the core as gui/McpLauncher.cs's `Process.Start` did at v0.6.26: .NET hands the child
//! every inheritable handle of the launcher (`bInheritHandles` TRUE, no list), so the core holds what the launcher holds -
//! Codex's pipes to the launcher among them - and a launcher that ends first leaves Codex waiting for the end of its
//! output until the core ends too. The maintainer's decision 3 of 2026-12-10 keeps that (DECISIONS.md "Gate 1: the seven
//! harmless differences accepted, decision 3 carried out in beta.6"; beta.3's AUDIT-LEFT W5, which handed the core only
//! its own three pipes, is undone): the relay's own start (`launcher::spawn_for`) hands the child an inheritable marker of
//! this process, where Popen's start of the same program does not.
//!
//! The children are this binary again in their `helper` roles (an ignored test run by name, the role in a `car-role=`
//! argument); what one says comes after `MARK`.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::time::{Duration, Instant};

use car_platform::spawn::marker::{Marker, mark_inherited};
use car_platform::spawn::{Spawn, Stream, SystemStarter};

const MARK: &str = "\u{1}car-relay\u{1}";

fn argument(name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    std::env::args().find_map(|each| each.strip_prefix(&prefix).map(str::to_owned))
}

/// The child: whether the value it is given is a handle here (the parent's marker, which it then sets).
#[test]
#[ignore = "the child the proof starts, never a test of its own"]
fn helper() {
    if argument("car-role").as_deref() != Some("marker") {
        return;
    }
    let value: usize = argument("car-marker").unwrap().parse().unwrap();
    let found = mark_inherited(value);
    let mut out = std::io::stdout().lock();
    write!(
        out,
        "{MARK}{}{MARK}",
        if found { "inherited" } else { "not inherited" }
    )
    .unwrap();
    out.flush().unwrap();
}

fn said(spawn: &Spawn) -> String {
    let mut child = SystemStarter.start_listed(spawn).unwrap();
    drop(child.stdin.take());
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stdout.read_to_string(&mut text);
        text
    });
    let status = child.wait_timeout(Duration::from_secs(60)).unwrap();
    if status.is_none() {
        let _ = child.kill();
    }
    let text = reader.join().unwrap();
    let at = text
        .find(MARK)
        .unwrap_or_else(|| panic!("no mark in {text:?}"));
    let rest = &text[at + MARK.len()..];
    rest[..rest.find(MARK).unwrap_or(rest.len())].to_owned()
}

#[test]
fn the_relay_hands_the_core_every_inheritable_handle_as_process_start_did() {
    let marker = Marker::new().unwrap();
    let argv: Vec<String> = vec![
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        "--ignored".into(),
        "--exact".into(),
        "helper".into(),
        "--quiet".into(),
        "car-role=marker".into(),
        format!("car-marker={}", marker.value()),
    ];
    let home = std::env::temp_dir();
    let relay = car_bin::launcher::spawn_for(argv.clone(), &home.to_string_lossy());
    assert!(relay.every_handle_inherited());
    assert_eq!(said(&relay), "inherited");
    assert!(marker.is_set(), "the core set the launcher's marker");

    // The control: the same program through Popen's start (the handle list) holds nothing of the launcher's.
    let marker = Marker::new().unwrap();
    let mut argv = argv;
    *argv.last_mut().unwrap() = format!("car-marker={}", marker.value());
    let popen = Spawn::new(argv).with_streams(Stream::Piped, Stream::Piped, Stream::Piped);
    assert_eq!(said(&popen), "not inherited");
    assert!(!marker.is_set());
}

/// How long the core of `launcher_helper` runs on after its launcher has ended.
const CORE_SECONDS: u64 = 8;

/// A launcher that ended first: the relay's start of a core that runs on and writes nothing (cmd waiting on PING to
/// loopback, its output to NUL), then this launcher gone at once - as Codex sees a launcher it stopped, or one that
/// failed, while its core still runs.
#[test]
#[ignore = "the child the proof starts, never a test of its own"]
fn launcher_helper() {
    if argument("car-role").as_deref() != Some("launcher") {
        return;
    }
    let system = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
    let core: Vec<String> = vec![
        system.join("cmd.exe").to_string_lossy().into_owned(),
        "/d".into(),
        "/c".into(),
        format!(
            "{} -n {} 127.0.0.1 >nul",
            system.join("PING.EXE").to_string_lossy(),
            CORE_SECONDS + 1
        ),
    ];
    let spawn = car_bin::launcher::spawn_for(core, &std::env::temp_dir().to_string_lossy());
    let child = SystemStarter.start_listed(&spawn).unwrap();
    let mut out = std::io::stdout().lock();
    write!(out, "{MARK}{}{MARK}", child.id()).unwrap();
    out.flush().unwrap();
    std::process::exit(0);
}

#[test]
fn codex_reads_the_end_of_the_output_only_when_the_core_ends_as_v0626_did() {
    let argv: Vec<String> = vec![
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        "--ignored".into(),
        "--exact".into(),
        "launcher_helper".into(),
        "--quiet".into(),
        "car-role=launcher".into(),
    ];
    // Codex's start of the launcher: its output a pipe Codex reads until every writer has closed it.
    let codex = Spawn::new(argv).with_streams(Stream::Null, Stream::Piped, Stream::Null);
    let started = Instant::now();
    let mut launcher = SystemStarter.start_listed(&codex).unwrap();
    let mut output = launcher.stdout.take().unwrap();
    let mut text = String::new();
    let _ = output.read_to_string(&mut text);
    let took = started.elapsed();
    let _ = launcher.wait_timeout(Duration::from_secs(60));
    assert!(
        text.contains(MARK),
        "the launcher started its core: {text:?}"
    );
    // The core holds Codex's pipe (every handle inherited), so Codex reads the end only once the core has ended.
    assert!(
        took >= Duration::from_secs(CORE_SECONDS / 2),
        "Codex read the end of the launcher's output after {took:?}, before its core ended: the core did not hold it"
    );
}

/// A core that ends in the middle of a session ends its launcher, with its code, while Codex still holds the launcher's
/// input open: Codex reads the end of the output at once, not only when it next writes or lets go.
#[test]
fn a_core_that_ends_first_ends_the_launcher_whose_input_is_still_open() {
    let home = std::env::temp_dir().join(format!("car-relay-core-ends-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("app").join("src")).unwrap();
    std::fs::create_dir_all(home.join("app").join("bin")).unwrap();
    // This binary as the core: the test harness refuses `mcp --home <home>` and ends with 101 by itself.
    let core = car_bin::launcher::core_of(&home.to_string_lossy());
    std::fs::copy(std::env::current_exe().unwrap(), &core).unwrap();
    let mut environment: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("CODEX_AUTO_RESUME_PLUGIN_HOME"))
        .collect();
    environment.push((
        "CODEX_AUTO_RESUME_PLUGIN_HOME".into(),
        home.clone().into_os_string(),
    ));
    let codex = Spawn::new(vec![env!("CARGO_BIN_EXE_codex-auto-resume-mcp").to_owned()])
        .with_env(environment)
        .with_flags(0x0800_0000) // CREATE_NO_WINDOW
        .with_streams(Stream::Piped, Stream::Null, Stream::Null);
    let mut launcher = SystemStarter.start_listed(&codex).unwrap();
    let input = launcher.stdin.take();
    let ended = launcher.wait_timeout(Duration::from_secs(20)).unwrap();
    if ended.is_none() {
        let _ = launcher.kill();
    }
    drop(input);
    let _ = std::fs::remove_dir_all(&home);
    let code = ended.expect("the launcher waited for an input nobody was closing");
    assert_eq!(code.code(), Some(101));
}
