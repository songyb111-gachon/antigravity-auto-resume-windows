//! Seat guardfix (after seat coreharness round 3): where `CAR_NO_REAL_PROCESSES` is set, car-platform's process
//! lookups that discovery, the pairing and the doctor use answer from the stand-in list it names and never from this
//! PC's processes. One test in a file of its own: the variable is this process's.
//!
//! What proves the real list unread: processes every Windows PC runs (svchost.exe, and this test's own program) are
//! not found, and this very process has no identity; only the stand-in's rows come back.

use car_platform::kernel::{process_identity, process_image, processes_named, running_images};
use car_platform::realworld::NO_REAL_PROCESSES;

#[test]
fn the_process_lookups_answer_from_the_stand_in_list_alone() {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-guardfix-procs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let list = folder.join("processes.txt");
    std::fs::write(
        &list,
        "4100\t4000\tChatGPT.exe\tC:\\Scratch\\WindowsApps\\OpenAI.Codex_1.0.0.0_x64__x\\app\\ChatGPT.exe\t133000000000000000\tOpenAI.Codex_x\n\
         4200\t4100\tcodex.exe\tC:\\Scratch\\bin\\codex.exe\t133000000000000001\t\n\
         5100\t5000\tChatGPT.exe\tC:\\Scratch\\WindowsApps\\OpenAI.Codex_1.0.0.0_x64__x\\app\\ChatGPT.exe\t133000000000000002\tOpenAI.Codex_x\tother account\n\
         5200\t5100\tcodex.exe\tC:\\Scratch\\theirs\\codex.exe\t133000000000000003\t\tother account\n\
         not a process line\n",
    )
    .unwrap();
    // SAFETY: this file's one test, before anything else runs.
    unsafe { std::env::set_var(NO_REAL_PROCESSES, &list) };
    let own = std::process::id();
    let own_name = std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    let named = processes_named(&["svchost.exe", &own_name, "codex.exe"], &[]).unwrap();
    assert_eq!(
        named.iter().map(|each| each.pid).collect::<Vec<_>>(),
        [4200, 5200],
        "{named:?}"
    );
    // Another account's process is one Windows would not open, whatever its owner lets everyone ask: no path to start.
    assert_eq!(
        named[0].path.as_deref(),
        Some("C:\\Scratch\\bin\\codex.exe")
    );
    assert_eq!((&named[1].path, named[1].created), (&None, None));
    let by_family = processes_named(&[], &["OpenAI.Codex_x"]).unwrap();
    assert_eq!(
        by_family.iter().map(|each| each.pid).collect::<Vec<_>>(),
        [4100]
    );
    assert_eq!(by_family[0].parent, 4000);
    assert_eq!(
        running_images().unwrap(),
        [
            "c:\\scratch\\windowsapps\\openai.codex_1.0.0.0_x64__x\\app\\chatgpt.exe",
            "c:\\scratch\\bin\\codex.exe",
            "c:\\scratch\\windowsapps\\openai.codex_1.0.0.0_x64__x\\app\\chatgpt.exe",
            "c:\\scratch\\theirs\\codex.exe"
        ]
    );
    assert!(process_identity(own).is_err(), "this process was read");
    let identity = process_identity(4200).unwrap();
    assert_eq!(
        (identity.path.as_str(), identity.created),
        ("c:\\scratch\\bin\\codex.exe", 133000000000000001)
    );
    assert_eq!(process_image(own), None, "this process was read");
    assert_eq!(
        process_image(4100).as_deref(),
        Some("C:\\Scratch\\WindowsApps\\OpenAI.Codex_1.0.0.0_x64__x\\app\\ChatGPT.exe")
    );

    // A variable that names no file is the empty list: nothing runs.
    // SAFETY: as above.
    unsafe { std::env::set_var(NO_REAL_PROCESSES, "1") };
    assert!(
        processes_named(&["svchost.exe", &own_name], &[])
            .unwrap()
            .is_empty()
    );
    assert_eq!(running_images(), Some(Vec::new()));
    assert!(process_identity(own).is_err());
    let _ = std::fs::remove_dir_all(&folder);
}
