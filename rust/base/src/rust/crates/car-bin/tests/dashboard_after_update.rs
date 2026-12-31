//! What tests/test_upgrade_handover.py's DashboardAfterUpdateTests held (ledger LED4), over src/setup/rust/install.ps1:
//! an update asks this installation's Dashboard windows to close themselves, ends none, says what happened to each and
//! opens them again where they were, on every way out.
//!
//! The functions are lifted from the script by their names and run by Windows PowerShell with stand-in windows, a
//! stand-in `Start-Process` and a scratch home: no Dashboard of this PC is looked for, asked or started. The one real
//! start is of a windowless program of this test, compiled by Windows' own C# compiler and ended by its process id.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const NO_WINDOW: u32 = 0x0800_0000;
const INSTALL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../src/setup/rust/install.ps1"
));
const REOPEN_RS: &str = include_str!("../../car-window/src/reopen.rs");
/// The installer's four reporting helpers, so a lifted block talks as it does in a run.
const VOICE: &str = r#"[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
function Step { param([string]$m) Write-Host ('  ' + $m) }
function Ok   { param([string]$m) Write-Host ('  [ok] ' + $m) }
function Warn { param([string]$m) Write-Host ('  [!]  ' + $m) }
function Fail { param([string]$m) Write-Host ('  [x]  ' + $m) }
"#;
const STAND_IN: &str = r#"using System;
using System.Diagnostics;
using System.IO;
using System.Threading;

static class StandIn
{
    static void Main()
    {
        File.WriteAllText(Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "stand-in.pid"),
                          Process.GetCurrentProcess().Id.ToString());
        Thread.Sleep(90000);
    }
}
"#;

/// From the line that begins `from` up to the next place `to` stands.
fn block(from: &str, to: &str) -> &'static str {
    let start = INSTALL.find(from).unwrap_or_else(|| panic!("no {from}"));
    let end = INSTALL[start..]
        .find(to)
        .unwrap_or_else(|| panic!("no {to} after {from}"));
    &INSTALL[start..start + end]
}
fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!(
            "car-dashboard-update-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
        Scratch(folder)
    }
    fn home(&self) -> PathBuf {
        self.0.join("home")
    }
    /// The home's config folder's file names.
    fn config(&self) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(self.home().join("config"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.0.join(name))
            .unwrap_or_default()
            .trim_start_matches('\u{feff}')
            .to_owned()
    }
    /// Runs `script` as a file and answers what it printed; it must end with 0.
    fn run(&self, script: &str, arguments: &[&str]) -> String {
        let probe = self.0.join("probe.ps1");
        std::fs::write(&probe, format!("\u{feff}{script}\n")).unwrap();
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let shell = Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let done = Command::new(shell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&probe)
            .args(arguments)
            .stdin(Stdio::null())
            .creation_flags(NO_WINDOW)
            .output()
            .expect("Windows PowerShell ran");
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        assert!(
            done.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&done.stderr)
        );
        said
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let until = Instant::now() + Duration::from_secs(10);
        while std::fs::remove_dir_all(&self.0).is_err() && self.0.exists() && Instant::now() < until
        {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

/// One run of Open-ClosedDashboard over `records` - (name, line, seconds written before the request, or None for after
/// it) - once for each of `calls`.
struct Reopen<'a> {
    records: &'a [(String, &'a str, Option<u32>)],
    calls: &'a [&'a str],
    asked: bool,
    fallback: &'a [&'a str],
}
impl<'a> Reopen<'a> {
    fn of(records: &'a [(String, &'a str, Option<u32>)]) -> Self {
        Reopen {
            records,
            calls: &["-Updated"],
            asked: true,
            fallback: &[],
        }
    }
    fn script(&self, scratch: &Scratch, real_start: bool) -> String {
        let home = scratch.home();
        let mut script = String::from(VOICE);
        script += block("function Resolve-Canonical {", "function Get-Edition {");
        script += block("function Remove-OwnedItem {", "function Invoke-Setup {");
        script += block(
            "function Open-ClosedDashboard {",
            "function Start-StoppedWatcher {",
        );
        if !real_start {
            script += &format!(
                "function Start-Process {{ param($FilePath, $ArgumentList, $WorkingDirectory, [switch]$NoNewWindow) \
                 $said = [string]$ArgumentList; if (-not $said) {{ $said = '(none)' }}; \
                 Add-Content -LiteralPath {} -Value $said }}\n",
                quoted(&scratch.0.join("started.txt").to_string_lossy())
            );
        }
        let fallback: Vec<_> = self.fallback.iter().map(|page| quoted(page)).collect();
        script += &format!(
            "$ErrorActionPreference = 'Stop'\n$OwnedHome = {home}\n$InstallHome = $OwnedHome\n\
             $script:DashboardsReopened = $false\n$now = [DateTime]::UtcNow\n$script:DashboardsAskedAt = {asked}\n\
             $script:DashboardsFallback = @({fallback})\n",
            home = quoted(&home.to_string_lossy()),
            asked = if self.asked { "$now" } else { "$null" },
            fallback = fallback.join(", ")
        );
        for (name, line, before) in self.records {
            let path = quoted(&home.join("config").join(name).to_string_lossy());
            let seconds = before.map_or(1, |b| -i64::from(b));
            script += &format!(
                "[IO.File]::WriteAllText({path}, {})\n(Get-Item -LiteralPath {path}).LastWriteTimeUtc = $now.AddSeconds({seconds})\n",
                quoted(line)
            );
        }
        for call in self.calls {
            script += &format!("Open-ClosedDashboard {call}\n");
        }
        script
    }
    /// What it printed, the argument lines it asked to start (a start with none says `(none)`), the records left.
    fn run(&self) -> (String, Vec<String>, Vec<String>) {
        let scratch = Scratch::new("reopen");
        std::fs::write(scratch.home().join("CodexAutoResumeSettings.exe"), b"").unwrap();
        let said = scratch.run(&self.script(&scratch, false), &[]);
        let started = scratch.read("started.txt");
        let started = started.lines().map(str::to_owned).collect();
        (said, started, scratch.config())
    }
}
fn record(number: usize, line: &str) -> (String, &str, Option<u32>) {
    (format!("reopen-after-update-{number}.txt"), line, None)
}
const OPENED: &str = "[ok] The Dashboard was opened again";

/// The names one of the Rust window's lists holds (car-window/src/reopen.rs).
fn names(list: &str) -> Vec<&'static str> {
    let from = REOPEN_RS.find(&format!("pub const {list}:")).unwrap();
    let body = &REOPEN_RS[from..from + REOPEN_RS[from..].find("];").unwrap()];
    body.split('"').skip(1).step_by(2).collect()
}

#[test]
fn a_record_opens_only_with_the_words_the_windows_own_parse_takes() {
    let (pages, sections) = (names("PAGES"), names("SECTIONS"));
    assert!(pages.contains(&"history") && sections.contains(&"appearance"));
    let mut accepted: Vec<String> = vec![];
    for page in &pages {
        accepted.push(format!("--page={page}"));
        accepted.push(format!("--focus=page.{page}"));
    }
    for section in &sections {
        accepted.push(format!("--section={section}"));
        accepted.push(format!("--focus=section.{section}"));
    }
    accepted.extend(
        [
            "--theme=system",
            "--theme=light",
            "--theme=dark",
            "--design=classic",
            "--design=plain",
            "--design=soft",
            "--settings",
            "--maximized",
            "--reopened=1",
            "--reopened=9",
            "--bounds=-120,0,1024,768",
            "--bounds=100,-32768,800,600",
            "--frame=7,0,7,7",
            "--focus=save",
            "--focus=start",
            "--focus=setting.notify_on_failure",
            "--page=history --section=general --bounds=10,20,800,600 --maximized --frame=8,0,8,8 --theme=dark --design=classic --reopened=2 --focus=page.history",
        ]
        .map(str::to_owned),
    );
    let refused = [
        "--uninstall",
        r"--uninstall C:\Users\ExampleUser",
        "--page=nowhere",
        "--page=History",
        "--settings=1",
        "--theme=blue",
        "--design=Soft",
        "--reopened=0",
        "--reopened=10",
        "--bounds=1,2,3",
        "--bounds=1,2,-3,4",
        "--frame=100,0,0,0",
        "--focus=setting.Name",
        "--focus=nowhere",
        "--reopened=\u{661}",
        "--page=history  --maximized",
        "--page=history --hook",
        "--page=history\n--uninstall",
        "-page=history",
        "--page=history;calc",
    ];
    for (lines, opened) in [
        (
            accepted.iter().map(String::as_str).collect::<Vec<_>>(),
            accepted.len(),
        ),
        (refused.to_vec(), 0),
    ] {
        let records: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| record(100 + i, line))
            .collect();
        let (said, started, left) = Reopen::of(&records).run();
        assert_eq!(said.matches(OPENED).count(), opened, "{said}");
        assert_eq!(started.len(), opened, "{started:?}");
        assert!(left.is_empty(), "{left:?}");
    }
}

#[test]
fn a_record_is_opened_once_and_removed_and_a_stale_one_is_only_removed() {
    let line = "--page=history --reopened=1";
    let fresh = [record(4242, line)];
    let (said, started, left) = Reopen {
        calls: &["-Updated", "", "-Updated"],
        fallback: &["pending"],
        ..Reopen::of(&fresh)
    }
    .run();
    assert_eq!(
        started,
        [
            format!("{line} --after-update"),
            "--page=pending".to_owned()
        ],
        "each window opened once, however often it is called"
    );
    assert!(
        said.contains("[ok] The Dashboard was opened again on the new version"),
        "{said}"
    );
    assert!(left.is_empty(), "{left:?}");
    // Written an hour before this run asked: an earlier update's.
    let stale = [("reopen-after-update-4242.txt".to_owned(), line, Some(3600))];
    let (_, started, left) = Reopen::of(&stale).run();
    assert!(started.is_empty(), "a stale record was opened");
    assert!(
        left.is_empty(),
        "a stale record was left for a later update"
    );
    let (_, started, _) = Reopen {
        asked: false,
        ..Reopen::of(&fresh)
    }
    .run();
    assert!(
        started.is_empty(),
        "nothing was asked to close, so nothing opens"
    );
}

#[test]
fn an_update_that_stops_opens_the_dashboard_again_as_it_was() {
    let records = [record(4242, "--page=settings --reopened=2")];
    let (said, started, _) = Reopen {
        calls: &[""],
        ..Reopen::of(&records)
    }
    .run();
    assert_eq!(started, ["--page=settings --reopened=2 --after-update"]);
    assert!(said.contains(OPENED), "{said}");
    assert!(!said.contains("on the new version"), "{said}");
}

#[test]
fn a_window_closed_by_the_fallback_opens_again_on_its_page_or_the_overview() {
    let records = [record(301, "--page=settings --reopened=1")];
    let (said, mut started, left) = Reopen {
        fallback: &["pending", "", "nowhere"],
        ..Reopen::of(&records)
    }
    .run();
    started.sort();
    assert_eq!(
        started,
        [
            "(none)",
            "(none)",
            "--page=pending",
            "--page=settings --reopened=1 --after-update"
        ],
        "its own record's words, the selected tab, else nothing - the Overview"
    );
    assert_eq!(
        said.matches("[ok] The Dashboard was opened again on the new version")
            .count(),
        4
    );
    assert!(left.is_empty(), "{left:?}");
    let (_, started, _) = Reopen {
        asked: false,
        fallback: &["pending"],
        ..Reopen::of(&[])
    }
    .run();
    assert!(
        started.is_empty(),
        "nothing was asked to close, so nothing opens"
    );
}

#[test]
fn the_dashboard_opened_again_holds_none_of_the_installers_handles() {
    // In an app container's own folder (a sandboxed worker's temporary files) the shell asks the person at the PC whether
    // this unknown program may run. It is started there by nobody: every other run of the tests starts it.
    if std::env::temp_dir()
        .iter()
        .any(|part| part.eq_ignore_ascii_case("AC"))
    {
        eprintln!("not in an app container: Windows would ask on the screen");
        return;
    }
    let scratch = Scratch::new("handles");
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let compiler = Path::new(&windows).join(r"Microsoft.NET\Framework64\v4.0.30319\csc.exe");
    let source = scratch.0.join("stand-in.cs");
    std::fs::write(&source, STAND_IN).unwrap();
    let program = scratch.home().join("CodexAutoResumeSettings.exe");
    let built = Command::new(compiler)
        .args(["/nologo", "/target:winexe"])
        .arg(format!("/out:{}", program.display()))
        .arg(&source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(NO_WINDOW)
        .status()
        .expect("Windows' C# compiler ran");
    assert!(built.success() && program.is_file());
    let records = [record(4242, "--page=overview --reopened=1")];
    let script = Reopen::of(&records).script(&scratch, true);
    let begun = Instant::now();
    // The output is read to its end, as the Dashboard that started an update reads it.
    let said = scratch.run(&script, &[]);
    let took = begun.elapsed();
    let pid_file = scratch.home().join("stand-in.pid");
    let until = Instant::now() + Duration::from_secs(15);
    while !pid_file.is_file() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(100));
    }
    let pid = std::fs::read_to_string(&pid_file).unwrap_or_default();
    if let Ok(pid) = pid.trim().parse::<u32>() {
        // The stand-in this test started, by the id it wrote itself.
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(NO_WINDOW)
            .status();
    }
    assert!(
        said.contains("[ok] The Dashboard was opened again on the new version"),
        "{said}"
    );
    assert!(!pid.is_empty(), "the stand-in Dashboard never started");
    assert!(
        took < Duration::from_secs(45),
        "the output's end waited for the Dashboard opened again to close: {took:?}"
    );
}

#[test]
fn every_way_out_once_the_dashboard_was_asked_opens_it_again() {
    const PROBE: &str = r#"
$ast = [System.Management.Automation.Language.Parser]::ParseFile($args[0], [ref]$null, [ref]$null)
$tries = @($ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.TryStatementAst] -and $n.Finally -and $n.Finally.Extent.Text -match 'Open-ClosedDashboard' }, $true))
'tries ' + $tries.Count
$try = $tries[0]
'body ' + $try.Body.Extent.StartLineNumber + ' ' + $try.Body.Extent.EndLineNumber
'last ' + [object]::ReferenceEquals($ast.EndBlock.Statements[$ast.EndBlock.Statements.Count - 1], $try)
foreach ($e in $ast.FindAll({ param($n) $n -is [System.Management.Automation.Language.ExitStatementAst] }, $true)) { 'exit ' + $e.Extent.StartLineNumber }
"#;
    let scratch = Scratch::new("ways");
    let installer = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\..\setup\rust\install.ps1");
    let said = scratch.run(PROBE, &[installer.to_str().unwrap()]);
    let found = |key: &str| {
        said.lines()
            .filter_map(|l| l.strip_prefix(key))
            .map(str::trim)
            .collect::<Vec<_>>()
    };
    assert_eq!(found("tries "), ["1"], "{said}");
    assert_eq!(
        found("last "),
        ["True"],
        "nothing after the try may end the script"
    );
    let body: Vec<usize> = found("body ")[0]
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    let line_of = |piece: &str| 1 + INSTALL.lines().position(|l| l.contains(piece)).unwrap();
    let asked = line_of("$dashboardsOpen = $upgrade -and (Get-OwnedDashboardProcess).Count -gt 0");
    assert!(
        body[0] < asked,
        "the try begins before the Dashboard is asked to close"
    );
    let late: Vec<usize> = found("exit ")
        .iter()
        .map(|n| n.parse().unwrap())
        .filter(|&n| n > body[0])
        .collect();
    assert!(late.len() >= 4, "the exits after the close step were found");
    for n in late {
        assert!(
            n < body[1],
            "an exit after the close step lies outside the try: line {n}"
        );
    }
    let stale = 1 + INSTALL
        .lines()
        .enumerate()
        .position(|(i, l)| i + 1 > body[0] && l.contains("-Filter 'reopen-after-update*.txt'"))
        .unwrap();
    assert!(
        stale < asked,
        "a record an earlier update left is removed before the windows are asked"
    );
}

/// One run of Close-OwnedDashboard over stand-in windows (process id, selected tab, kind): a `new` window answers the
/// event by writing its reopen record and closing, an `unsaved` one writes that it keeps unsaved changes and stays, an
/// `old` one answers nothing and closes when asked to as a window is, a `stuck` one stays, a `hidden` one has no window.
struct Closed {
    result: String,
    sent: Vec<u32>,
    left: Vec<String>,
}
fn close(windows: &[(u32, &str, &str)]) -> Closed {
    let scratch = Scratch::new("close");
    let home = scratch.home();
    let asked = scratch.0.join("closed.txt");
    let fakes: Vec<_> = windows
        .iter()
        .map(|(id, page, kind)| {
            format!(
                "@{{ ProcessId = {id}; Page = {}; Kind = {}; Alive = $true }}",
                quoted(page),
                quoted(kind)
            )
        })
        .collect();
    let mut script = String::from(VOICE);
    script += block("function Resolve-Canonical {", "function Get-Edition {");
    script += block(
        "function Get-UpdateEventName {",
        "function Get-OwnedWatcherProcess {",
    );
    script += block("function Remove-OwnedItem {", "function Invoke-Setup {");
    let close = block("function Get-DashboardPage {", "function Invoke-Codex {");
    script += &close.replace(
        "[Windows.Automation.AutomationElement]::FromHandle($handle)",
        "$(Get-TabList $handle)",
    );
    script += include_str!("dashboard_after_update/tabs.ps1");
    script += &format!(
        r#"
$ErrorActionPreference = 'Stop'
$OwnedHome = {home}
$InstallHome = $OwnedHome
$script:DashboardsAskedAt = $null
$script:DashboardsFallback = @()
$exe = Join-Path $OwnedHome 'CodexAutoResumeSettings.exe'
$global:Fakes = @({fakes})
function Test-Signalled {{
    try {{ $e = [System.Threading.EventWaitHandle]::OpenExisting((Get-UpdateEventName $InstallHome)) }} catch {{ return $false }}
    try {{ return $e.WaitOne(0) }} finally {{ $e.Dispose() }}
}}
function Get-OwnedDashboardProcess {{
    foreach ($f in $global:Fakes) {{
        if (-not $f.Alive -or $null -eq $script:DashboardsAskedAt) {{ continue }}
        $config = Join-Path $InstallHome 'config'
        if (-not (Test-Signalled)) {{ continue }}
        if ($f.Kind -eq 'new') {{ Set-Content -LiteralPath (Join-Path $config ('reopen-after-update-' + $f.ProcessId + '.txt')) -Value '--page=history'; $f.Alive = $false }}
        if ($f.Kind -eq 'unsaved') {{ Set-Content -LiteralPath (Join-Path $config ('update-unsaved-' + $f.ProcessId + '.txt')) -Value 'unsaved' }}
    }}
    return ,@($global:Fakes | Where-Object {{ $_.Alive }} | ForEach-Object {{ [pscustomobject]@{{ ProcessId = $_.ProcessId; ExecutablePath = $exe }} }})
}}
function Close-DashboardWindow {{
    param([int]$ProcessId)
    Add-Content -LiteralPath {asked} -Value $ProcessId
    $f = @($global:Fakes | Where-Object {{ $_.ProcessId -eq $ProcessId }})[0]
    if ($f.Kind -eq 'hidden') {{ return $false }}
    if ($f.Kind -ne 'stuck') {{ $f.Alive = $false }}
    return $true
}}
$r = Close-OwnedDashboard -AnswerSeconds 1 -CloseSeconds 1
if ($script:queried) {{ throw 'unexpected process query' }}
'unsaved=' + $r.Unsaved + ' stuck=' + $r.Stuck + ' fallback=[' + (@($r.Fallback) -join ',') + '] ' + @($r.Fallback).Count + ' kept=[' + (@($script:DashboardsFallback) -join ',') + '] asked=' + ($null -ne $script:DashboardsAskedAt) + ' signalled=' + (Test-Signalled)
"#,
        home = quoted(&home.to_string_lossy()),
        asked = quoted(&asked.to_string_lossy()),
        fakes = fakes.join(", ")
    );
    let said = scratch.run(&script, &[]);
    Closed {
        result: said.lines().last().unwrap_or_default().trim().to_owned(),
        sent: scratch
            .read("closed.txt")
            .split_whitespace()
            .map(|n| n.parse().unwrap())
            .collect(),
        left: scratch
            .config()
            .into_iter()
            .filter(|n| n.starts_with("update-unsaved-"))
            .collect(),
    }
}

#[test]
fn a_dashboard_of_an_earlier_version_is_closed_as_a_window_is_and_opens_again() {
    let closed = close(&[
        (101, "pending", "old"),
        (102, "", "old"),
        (103, "history", "new"),
    ]);
    assert_eq!(
        closed.sent,
        [101, 102],
        "only the windows that said nothing are sent WM_CLOSE"
    );
    // Kept for Open-ClosedDashboard, the event let go again, and nothing left in config.
    assert_eq!(
        closed.result,
        "unsaved=0 stuck=0 fallback=[pending,] 2 kept=[pending,] asked=True signalled=False"
    );
    assert!(closed.left.is_empty());
}

#[test]
fn unsaved_changes_are_said_only_of_a_window_that_said_so() {
    let mut closed = close(&[
        (201, "x", "unsaved"),
        (202, "x", "stuck"),
        (203, "x", "hidden"),
    ]);
    closed.sent.sort();
    assert_eq!(closed.sent, [202, 203]);
    assert_eq!(
        closed.result,
        "unsaved=1 stuck=2 fallback=[] 0 kept=[] asked=True signalled=False"
    );
    assert!(closed.left.is_empty(), "the answers are removed once read");
    let none = close(&[]);
    assert_eq!(
        none.result, "unsaved=0 stuck=0 fallback=[] 0 kept=[] asked=False signalled=False",
        "nothing open, nothing asked"
    );
    assert!(none.sent.is_empty());
}

#[test]
fn the_dashboard_is_asked_before_the_files_move_and_never_ended() {
    // Asked through its own close - the event, held by the runs above, and WM_CLOSE for a window that does not answer -
    // and never ended from outside; ten seconds for an answer and twenty for the close, no minute's wait.
    let asked = block(
        "$dashboardsOpen = $upgrade -and (Get-OwnedDashboardProcess).Count -gt 0",
        "$pairs = @(@{ src = 'app'",
    );
    assert!(asked.contains("$closed = Close-OwnedDashboard"));
    let close = block("function Close-OwnedDashboard {", "function Invoke-Codex {");
    assert!(close.contains("param([int]$AnswerSeconds = 10, [int]$CloseSeconds = 20)"));
    assert!(!asked.contains("AddSeconds(60)") && !close.contains("AddSeconds(60)"));
    let fallback = block(
        "function Close-DashboardWindow {",
        "function Close-OwnedDashboard {",
    );
    assert!(fallback.contains("$process.CloseMainWindow()"));
    for kill in ["Stop-Process", "Kill(", "taskkill", ".Kill"] {
        for part in [asked, close, fallback] {
            assert!(!part.contains(kill), "{kill}");
        }
    }
}

#[test]
fn the_update_says_what_happened_to_each_window_truthfully() {
    let step = block(
        "    $dashboardsOpen = $upgrade -and (Get-OwnedDashboardProcess).Count -gt 0",
        "    # Replace only the program directories.",
    );
    let said = |unsaved: u32, stuck: u32, fallback: &str| {
        let scratch = Scratch::new("said");
        let script = format!(
            "{VOICE}$upgrade = $true\nfunction Get-OwnedDashboardProcess {{ return ,@(1) }}\n\
             function Close-OwnedDashboard {{ return @{{ Unsaved = {unsaved}; Stuck = {stuck}; Fallback = @({fallback}) }} }}\n{step}"
        );
        scratch.run(&script, &[])
    };
    let fallback = said(0, 0, "'pending'");
    assert!(fallback.contains("earlier version"), "{fallback}");
    assert!(fallback.contains("[ok] The Dashboard closed"), "{fallback}");
    assert!(said(1, 0, "").contains("unsaved changes stayed open"));
    let stuck = said(0, 1, "");
    assert!(stuck.contains("could not be closed"), "{stuck}");
    assert!(!stuck.contains("unsaved"), "{stuck}");
    for text in [fallback, said(0, 0, "")] {
        assert!(!text.contains("unsaved") && !text.contains("[!]"), "{text}");
    }
}

#[test]
fn only_selected_dashboard_tabs_supply_pages() {
    let closed = close(&[
        (301, "overview", "old"),
        (302, "pending", "old"),
        (303, "history", "old"),
        (304, "statistics", "old"),
        (305, "diagnostics", "old"),
        (306, "settings", "old"),
        (307, "Pending", "old"),
        (308, "pending;calc", "old"),
        (309, "", "old"),
    ]);
    let pages = "overview,pending,history,statistics,diagnostics,settings,,,";
    assert_eq!(
        closed.result,
        format!("unsaved=0 stuck=0 fallback=[{pages}] 9 kept=[{pages}] asked=True signalled=False")
    );
}
