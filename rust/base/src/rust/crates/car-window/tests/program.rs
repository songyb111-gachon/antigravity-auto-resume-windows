//! The built Dashboard (tests/test_edition_window.py): a Windows program with no console, with nothing of the advanced
//! edition in it.
#[path = "common/version.rs"]
mod version;

#[test]
fn it_opens_no_console_and_holds_nothing_of_the_advanced_edition() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_CodexAutoResumeSettings")).unwrap();
    version::check(&program, "Codex Auto Resume settings (Standard edition)");
    let u32_at = |at: usize| u32::from_le_bytes(program[at..at + 4].try_into().unwrap()) as usize;
    let header = u32_at(0x3c);
    assert_eq!(&program[header..header + 4], b"PE\0\0");
    // The optional header's Subsystem: 2 is Windows' own, 3 a console's.
    let subsystem = header + 24 + 68;
    assert_eq!(program[subsystem..subsystem + 2], [2, 0]);
    let holds = |s: &str| program.windows(s.len()).any(|w| w == s.as_bytes());
    assert!(holds("retry-now"), "a command of its own is found");
    for of_the_other in [
        "advanced-arm",
        "advanced-prompt-follow",
        "advanced-headless-stop",
    ] {
        assert!(!holds(of_the_other), "{of_the_other}");
    }
}
