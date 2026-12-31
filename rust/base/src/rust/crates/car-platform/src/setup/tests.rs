use super::*;

#[test]
fn the_carrier_has_one_handler_for_its_whole_run() {
    let source = include_str!("../setup.rs");
    assert_eq!(source.matches("SetConsoleCtrlHandler(").count(), 1);
    assert!(
        source
            .split_once("pub fn watch()")
            .unwrap()
            .1
            .split_once("\n}")
            .unwrap()
            .0
            .contains("SetConsoleCtrlHandler(Some(heard), true)")
    );
    let carrier = include_str!("../../../car-installer/src/carrier.rs");
    let (_, run) = carrier.split_once("setup::watch();").unwrap();
    let (run, _) = run.split_once("setup::cleaned();").unwrap();
    assert!(run.contains("archive.start("));
}

#[test]
fn a_console_close_waits_until_the_folder_is_gone() {
    use std::{fs, sync::mpsc};
    let dir = std::env::temp_dir().join(format!(
        "car-v0629-g6-{}",
        crate::random::token_hex(8).unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    watch();
    assert!(!heard(0).as_bool());
    outlive_ctrl_c();
    assert!(heard(0).as_bool() && heard(1).as_bool());
    assert!(!closing());
    let (tx, rx) = mpsc::channel();
    let thread = car_machine::stack::spawn_deep(move || {
        let result = heard(2);
        tx.send(result.as_bool()).unwrap();
    });
    let until = Instant::now() + Duration::from_secs(2);
    while !closing() && Instant::now() < until {
        std::thread::yield_now();
    }
    let waiting =
        closing() && !left().is_zero() && rx.recv_timeout(Duration::from_millis(50)).is_err();
    fs::remove_dir(&dir).unwrap();
    cleaned();
    assert!(waiting);
    assert_eq!(rx.recv_timeout(Duration::from_secs(1)), Ok(false));
    thread.join().unwrap();
}
