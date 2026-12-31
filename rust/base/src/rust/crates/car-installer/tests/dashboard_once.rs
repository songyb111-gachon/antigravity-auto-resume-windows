//! What tests/test_dashboard_not_opened_twice.py held of the C# programs that open a Dashboard after an update
//! (ledger LED4), on the Dashboard's own way of opening its successor (car_installer::dashboard::open). The launch
//! guard and a stand-in process list: nothing is started and no window is asked. One test, for the environment is one
//! for the whole program.

#[test]
fn the_dashboard_is_asked_and_looked_for_before_one_is_started() {
    let folder = std::env::temp_dir().join(format!("car-installer-once-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let home = folder.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let exe = home.join("CodexAutoResumeSettings.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    let record = folder.join("launches.txt");
    let processes = folder.join("processes.txt");
    // SAFETY: the only test of this program, and no thread of it reads the environment meanwhile.
    unsafe {
        std::env::set_var("CAR_NO_REAL_LAUNCH", &record);
        std::env::set_var("CAR_NO_REAL_PROCESSES", &processes);
    }
    let open = |listed: &str| {
        std::fs::write(&processes, listed).unwrap();
        let _ = std::fs::remove_file(&record);
        let opened = car_installer::dashboard::open(&home, Some("diagnostics"));
        (opened, std::fs::read_to_string(&record).unwrap_or_default())
    };
    let program = exe.to_str().unwrap();
    let asked = format!("hand_over\t{program}\t\t\n");
    let start =
        car_platform::cmdline::list2cmdline(&[program.to_owned(), "--page=diagnostics".to_owned()]);
    // With none open and none starting, the new Dashboard is started on the page - after the open one was asked for.
    let (opened, launches) = open("");
    assert!(!opened, "the launch guard refused the start");
    assert_eq!(launches, format!("{asked}start\t{start}\n"));
    // One still starting, or from before it answered a request, has no window to ask: none is started beside it.
    let running = format!("501\t1\tCodexAutoResumeSettings.exe\t{program}\t\t\n");
    let (opened, launches) = open(&running);
    assert!(opened, "it is there");
    assert_eq!(launches, asked);
    // The same name elsewhere is not this installation's.
    let elsewhere = folder.join("CodexAutoResumeSettings.exe");
    let other = format!(
        "502\t1\tCodexAutoResumeSettings.exe\t{}\t\t\n",
        elsewhere.display()
    );
    let (opened, launches) = open(&other);
    assert!(!opened);
    assert_eq!(launches, format!("{asked}start\t{start}\n"));
    // Where no Dashboard will be there, nothing is asked or started.
    std::fs::remove_file(&exe).unwrap();
    assert_eq!(open(&running), (false, String::new()));
    let _ = std::fs::remove_dir_all(&folder);
}
