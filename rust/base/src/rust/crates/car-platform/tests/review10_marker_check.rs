//! Seat review10: whether the marker command tests/realworld_guard.rs (seat coreport2) uses to prove "the program ran
//! under the guard" can leave its marker at all. Here NO launch guard is set: a command that cannot leave its file even
//! unguarded makes `assert!(!marker.exists())` true whatever the guard does.
//!
//! It FAILED while realworld_guard.rs built `cmd.exe /c "type nul > \"<marker>\""` (list2cmdline escapes the inner
//! quotes as `\"`, which cmd.exe does not read, so the command never leaves its file). Seat guardfix (REVIEW-gate2 FIX 2)
//! builds it as plain words; this holds realworld_guard.rs's construction to leaving its file when nothing refuses it,
//! and keeps the quoted form beside it as the counter-example it was.

use car_platform::spawn::{Spawn, SystemStarter};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[test]
fn the_guard_test_s_marker_command_leaves_its_file_when_nothing_refuses_it() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-review10-marker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    // SAFETY: this file's one test.
    unsafe {
        std::env::remove_var(car_platform::realworld::NO_REAL_LAUNCH);
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_ENGINE, "1");
    }
    let comspec =
        std::env::var("ComSpec").unwrap_or_else(|_| r"C:\Windows\System32\cmd.exe".into());

    // realworld_guard.rs's own construction (seat guardfix): plain words.
    let plain = folder.join("started.txt");
    let argv = vec![
        comspec.clone(),
        "/c".to_owned(),
        "type".to_owned(),
        "nul".to_owned(),
        ">".to_owned(),
        plain.display().to_string(),
    ];
    let line = car_platform::cmdline::list2cmdline(&argv);
    let pid = SystemStarter
        .start_inheriting_nothing(&Spawn::new(argv).with_flags(CREATE_NO_WINDOW), false)
        .expect("started");

    // The quoted form realworld_guard.rs used before: the counter-example.
    let quoted = folder.join("quoted.txt");
    let words = vec![
        comspec,
        "/c".to_owned(),
        format!("type nul > \"{}\"", quoted.display()),
    ];
    let _ = SystemStarter
        .start_inheriting_nothing(&Spawn::new(words).with_flags(CREATE_NO_WINDOW), false)
        .expect("started");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let (left_plain, left_quoted) = (plain.exists(), quoted.exists());
    let _ = std::fs::remove_dir_all(&folder);
    eprintln!("pid {pid}; command line {line}");
    eprintln!("plain marker left: {left_plain}; quoted marker left: {left_quoted}");
    assert!(
        left_plain,
        "realworld_guard.rs's marker command leaves no file even with no guard set: its 'the program ran under the \
         guard' assertion cannot fail (the quoted form left one: {left_quoted}); command line {line}"
    );
    // And realworld_guard.rs builds that plain form, not the quoted one again.
    let source = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("realworld_guard.rs"),
    )
    .expect("realworld_guard.rs")
    .replace("\r\n", "\n");
    assert!(
        !source.contains(r#"format!("type nul > \""#),
        "realworld_guard.rs builds its marker command quoted again"
    );
    assert!(
        source.contains(
            "\"/c\".to_owned(),\n        \"type\".to_owned(),\n        \"nul\".to_owned(),\n        \">\".to_owned(),\n        marker.display().to_string(),"
        ),
        "realworld_guard.rs's marker command is not the plain words this holds"
    );
}
