//! What tests/test_compat_bootstrap.py and test_installer.py held of the C# window's runs of the bootstrap
//! (ledger LED4).
use super::{
    Request,
    tests::{Window, drive},
};
use std::{path::Path, time::Duration};

#[test]
fn the_update_checks_budget_sits_well_inside_what_the_window_waits() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../scripts/bootstrap.ps1");
    let text = std::fs::read_to_string(script).unwrap();
    let budget: u64 = text
        .lines()
        .find_map(|line| line.strip_prefix("$CheckBudgetSeconds = "))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    // Ten seconds for PowerShell to start and read the script before its clock starts.
    assert!(budget + 10 < Request::check().limit().as_secs(), "{budget}");
    // The one request before the budget is looked at has its own timeout, which the worst case assumes.
    let head = &text[text.find("function Get-NewestPublishedVersion").unwrap()
        ..text.find("function Get-Remote").unwrap()];
    assert!(head.contains("-TimeoutSec 60"), "{head}");
}

#[test]
fn the_dashboard_reads_the_bootstrap_as_utf8() {
    // Raw UTF-8 on both streams, as bootstrap.ps1 sets its console to write.
    const SCRIPT: &str = r#"
$text = -join [char[]]@(0xD55C, 0xAE00, 0x20, 0xE9, 0x20, 0x627, 0x20, 0x4E2D)
foreach ($stream in @([Console]::OpenStandardOutput(), [Console]::OpenStandardError())) {
    $bytes = [Text.Encoding]::UTF8.GetBytes("said $text`n")
    $stream.Write($bytes, 0, $bytes.Length)
    $stream.Flush()
}
exit 0
"#;
    let window = Window::answering(false);
    let output = drive(SCRIPT, Duration::from_secs(60), &Request::check(), &window);
    let said = "said \u{d55c}\u{ae00} \u{e9} \u{627} \u{4e2d}";
    assert_eq!(output.printed.trim(), said, "{output:?}");
    assert_eq!(output.errors.trim(), said, "{output:?}");
}
