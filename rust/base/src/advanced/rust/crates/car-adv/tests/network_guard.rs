//! Seat guardfix (REVIEW-gate2 FIX 3): where `CAR_NO_REAL_NETWORK` names a file, the gh runner (the report's gh, Codex's
//! own sign-in and sign-out) starts nothing; the refusal is appended to the file by the program's file name and first
//! word, never a later word or the input. One test in a file of its own: the variable is this process's.
//!
//! Never starts a real gh, even with the guard broken: the program asked for is not there (the start then fails as an
//! OSError too - the record is what tells the two apart).

use std::sync::Arc;

use car_adv_control::report::github::{Call, Jobs, ProcessRunner, RunError, Runner};

struct NoJob;

impl Jobs for NoJob {
    fn adopt(&self, _child: &mut car_platform::spawn::Child) -> std::io::Result<()> {
        Err(std::io::Error::other("no job here"))
    }
}

#[test]
fn the_gh_runner_starts_nothing_where_the_network_guard_is_set() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-guardfix-network-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let record = folder.join("network.txt");
    // SAFETY: this file's one test, before anything else runs.
    unsafe {
        std::env::set_var("CAR_NO_REAL_ENGINE", "1");
        std::env::set_var(car_platform::realworld::NO_REAL_NETWORK, &record);
    }
    let call = Call {
        argv: vec![
            folder.join("no-gh").join("gh.exe").display().to_string(),
            "issue".to_owned(),
            "create".to_owned(),
            "--repo".to_owned(),
            "someone/somewhere".to_owned(),
        ],
        env: Vec::new(),
        cwd: folder.display().to_string(),
        stdin: Some(b"a body with a ghp_token".to_vec()),
        timeout: 5,
        flags: 0,
    };
    let answer = ProcessRunner {
        jobs: Arc::new(NoJob),
    }
    .run(&call);
    let said = std::fs::read_to_string(&record).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(
        matches!(answer, Err(RunError::Failed("OSError"))),
        "{answer:?}"
    );
    assert_eq!(said, "network\trun gh.exe issue\n");
}
