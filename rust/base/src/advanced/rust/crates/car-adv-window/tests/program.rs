//! The built Dashboard of the advanced edition (tests/test_edition_window.py): a Windows program with no console, that holds the
//! edition's commands.
#[path = "../../../../../rust/crates/car-window/tests/common/version.rs"]
mod version;

#[test]
fn it_opens_no_console_and_holds_the_editions_commands() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_CodexAutoResumeSettingsAdvanced")).unwrap();
    version::check(&program, "Codex Auto Resume settings (Advanced edition)");
    let u32_at = |at: usize| u32::from_le_bytes(program[at..at + 4].try_into().unwrap()) as usize;
    let header = u32_at(0x3c);
    assert_eq!(&program[header..header + 4], b"PE\0\0");
    // The optional header's Subsystem: 2 is Windows' own, 3 a console's.
    let subsystem = header + 24 + 68;
    assert_eq!(program[subsystem..subsystem + 2], [2, 0]);
    let holds = |s: &str| program.windows(s.len()).any(|w| w == s.as_bytes());
    assert!(holds("retry-now"), "a command of its own is found");
    for of_its_own in [
        "advanced-arm",
        "advanced-prompt-follow",
        "advanced-headless-stop",
    ] {
        assert!(holds(of_its_own), "{of_its_own}");
    }
}

#[test]
fn both_dashboards_and_the_standalone_setup_use_the_same_installer_window() {
    let setup =
        include_str!("../../../../../rust/crates/car-installer/src/bin/car-setup-carrier.rs");
    let standard = include_str!("../../../../../rust/crates/car-window/src/main.rs");
    let advanced = include_str!("../src/main.rs");
    for entry in [standard, advanced, setup] {
        assert!(
            entry
                .lines()
                .any(|l| l == r#"#![windows_subsystem = "windows"]"#)
        );
    }
    for entry in [standard, advanced] {
        assert_eq!(entry.matches("car_window::app::run(").count(), 1);
    }
    let opening = include_str!("../../../../../rust/crates/car-window/src/app/opening.rs");
    assert!(opening.contains("car_installer::remove::run(path, parent)"));
    assert!(opening.contains("car_installer::remove::refused()"));
    let modal = include_str!("../../../../../rust/crates/car-window/src/app/setup.rs");
    assert!(modal.contains("use car_installer::{"));
    assert!(modal.contains("Live::open(window, Some(&over),"));
    assert!(
        setup.contains("car_installer::carrier::entry(guarded, late, car_installer::live::setup)")
    );
    assert!(
        include_str!("../../../../../rust/crates/car-installer/src/live.rs")
            .contains("present(Window::new(flow, words),")
    );
}
