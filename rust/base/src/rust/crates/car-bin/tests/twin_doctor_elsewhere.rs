//! Rust twin of tests/test_doctor_engine_elsewhere.py's command lines (seat heldfix; tests/tag_amendments.json class
//! W-d, the first holder src/rust/crates/car-codex/tests/twin_doctor_signer.rs). The tag's AnotherOfficialEngineTests and
//! StillAProblemTests run `doctor` and `status` over stand-ins for the process list, the identities the pairing
//! confirms, Windows' signature answer and the engines' own answers, which no program of the Rust core can reach. The
//! Rust core's judgement is held in three layers, each run:
//!
//! * here, car-bin's `doctor` and `status` run in process on tests/twin_machine's host and outside, the engine found
//!   (`backend`) and the pairing's answer (`paired`: the app's main pid 10 and server pid 20, and the engine whose look
//!   that was) stood in for: the lines and exit codes the tag test asserts, for the app serving from its signed package
//!   (another official engine: no problem, named, the engine found first still said first), from the engine found
//!   (what it always said), and with no server matched (the unmatched line, exit 1 - the setup's last word warns on it);
//! * car-watcher tests/twin_pairing_again.rs: `_app_paired`'s steps - no identity, the engine moved, discovery again,
//!   the look again - and none again where the engine did not move (a named engine, an engine not official) or
//!   discovery refuses;
//! * car-codex tests/twin_doctor_signer.rs: which engine is official (OpenAI's signature alone outside the official
//!   folder; another signer, an untrusted or unreadable signature is not).

mod twin_machine;

use car_bin::seam::{Backend, History, Paired};
use twin_machine::{Knobs, Recording, cli, fresh, guards, machine, nothing_else_reached};

const UNMATCHED: &str = "running, but its Codex server could not be matched";
const ELSEWHERE: &str =
    "its server runs from another official Codex engine, which the watcher takes up";

/// The `ChatGPT app` line and the one after it (the tag's `app_line`).
fn app_line(out: &str) -> String {
    let lines: Vec<&str> = out.lines().collect();
    let first = lines
        .iter()
        .position(|line| line.starts_with("ChatGPT app"))
        .unwrap_or_else(|| panic!("no ChatGPT app line: {out}"));
    lines[first..(first + 2).min(lines.len())].join("\n")
}

#[test]
fn the_doctor_and_the_status_say_the_engine_the_app_serves_from() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let place = guards("doctorelsewhere");
    let scratch = fresh(&place, "doctorelsewhere");
    let engine = |name: &str| {
        let path = scratch.join(name).join("codex.exe");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, format!("MZ-{name}")).unwrap();
        Backend {
            codex_exe: path.to_string_lossy().into_owned(),
            engine_version: "codex-cli 0.166.0".to_owned(),
        }
    };
    let first = engine("bin-0123456789abcdef");
    let package = engine("WindowsApps-OpenAI.Codex");
    let home = scratch.join("home").to_string_lossy().into_owned();
    // A Codex home of the twin's own whose history reads, as the tag's fixture has one.
    let codex = scratch.join("codex");
    std::fs::create_dir_all(codex.join("sessions")).unwrap();
    let codex = codex.to_string_lossy().into_owned();
    let outside = Recording::new();
    *outside.history.lock().unwrap() = Some(History::Readable);
    let on = machine(Knobs::new(), outside.clone(), car_watcher::api::null, &[]);
    let found = |paired: Option<Paired>| {
        *outside.backend.lock().unwrap() = Some((first.clone(), "unmatched".to_owned()));
        *outside.paired.lock().unwrap() = paired;
    };
    let serving = |looked: &Backend| Paired {
        identity: Some((10, 20)),
        looked: looked.clone(),
        app_look: "matched".to_owned(),
    };
    let doctor = || {
        cli(
            &on,
            &["--home", &home, "--quiet", "--codex-home", &codex, "doctor"],
        )
    };
    // The doctor's own failures with no app at all: a scratch machine's (no watcher, nothing registered). The app's
    // line adds none of its own where it is no problem.
    found(Some(serving(&first)));
    let (baseline, out, _) = doctor();
    assert_eq!(baseline, 0, "{out}");

    // test_the_app_serving_from_its_signed_package_is_no_problem
    found(Some(serving(&package)));
    let (code, out_elsewhere, _) = doctor();
    let said = app_line(&out_elsewhere);
    assert!(!out_elsewhere.contains(UNMATCHED), "{out_elsewhere}");
    assert!(
        said.contains("ChatGPT app      : main pid 10, codex app-server pid 20"),
        "{said}"
    );
    assert!(said.contains(ELSEWHERE), "{said}");
    assert!(
        said.contains(&package.codex_exe),
        "the engine the watcher takes up is named: {said}"
    );
    assert!(
        out_elsewhere.contains(&format!("codex.exe        : {}", first.codex_exe)),
        "the engine found first is still said first: {out_elsewhere}"
    );
    assert_eq!(code, baseline, "no problem of its own: {out_elsewhere}");

    // test_status_says_the_same
    let (_code, status, _) = cli(&on, &["--home", &home, "--codex-home", &codex, "status"]);
    let line = app_line(&status);
    let line = line.lines().next().unwrap();
    assert!(
        line.contains(&format!(
            "running (pid 10, codex server pid 20; {ELSEWHERE})"
        )),
        "{line}"
    );

    // test_an_app_serving_from_the_engine_found_says_what_it_always_said (and a second build in bin found by
    // discovery itself: the engine found is the one the app runs, so there is nothing to note)
    assert!(
        out.contains("ChatGPT app      : main pid 10, codex app-server pid 20\n"),
        "{out}"
    );
    assert!(!out.contains(ELSEWHERE), "{out}");
    found(Some(serving(&first)));
    let (_code, status, _) = cli(&on, &["--home", &home, "--codex-home", &codex, "status"]);
    assert!(
        status.contains("running (pid 10, codex server pid 20)"),
        "{status}"
    );
    assert!(!status.contains(ELSEWHERE), "{status}");

    // StillAProblemTests: a server not signed by OpenAI, one that fails its engine checks, or a named engine - the
    // pairing finds no server of the engine and does not look again (twin_pairing_again.rs): the unmatched line, and
    // the doctor ends 1.
    found(Some(Paired {
        identity: None,
        looked: first.clone(),
        app_look: "unmatched".to_owned(),
    }));
    let (code, out, _) = doctor();
    assert!(
        out.contains(&format!("ChatGPT app      : {UNMATCHED}")),
        "{out}"
    );
    assert!(!out.contains(ELSEWHERE), "{out}");
    assert_eq!(code, 1, "{out}");
    let (code, out, _) = cli(
        &on,
        &[
            "--home",
            &home,
            "--quiet",
            "--codex-home",
            &codex,
            "--codex-exe",
            &first.codex_exe,
            "doctor",
        ],
    );
    assert!(
        out.contains(&format!("ChatGPT app      : {UNMATCHED}")),
        "{out}"
    );
    assert_eq!(code, 1, "{out}");
    nothing_else_reached(&place);
}
