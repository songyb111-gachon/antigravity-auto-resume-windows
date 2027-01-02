//! The bootstrap here is a script of the test's own in a folder of the test's own, started where the installed one would
//! be; it asks nothing of the network and changes nothing. The setup program it names is an empty file, which Windows
//! never starts.
use super::*;
use std::sync::mpsc::{Receiver, channel};

/// The setup window's stand-in: every line it heard, and its one answer.
pub(crate) struct Window {
    pub lines: Mutex<Vec<String>>,
    pub notes: Mutex<Vec<Option<String>>>,
    pub answer: bool,
}
impl Window {
    pub fn answering(answer: bool) -> Self {
        Self {
            lines: Default::default(),
            notes: Default::default(),
            answer,
        }
    }
    pub fn heard(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}
impl Hearing for Window {
    fn line(&self, line: &str) {
        self.lines.lock().unwrap().push(line.into())
    }
    fn ask(&self, notes: Option<String>) -> bool {
        self.notes.lock().unwrap().push(notes);
        self.answer
    }
}
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let name = format!(
            "car-v0629-hand-{}",
            car_platform::random::token_hex(8).unwrap()
        );
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn update(answer: Option<&str>) -> Request {
    Request::update(
        answer.unwrap_or("2"),
        answer.is_some(),
        Some("diagnostics".into()),
    )
}
fn pick(flags: &[&str]) -> Request {
    Request {
        expected: None,
        flags: flags.iter().map(|s| s.to_string()).collect(),
        page: None,
    }
}

#[test]
fn every_run_has_its_switches_its_limit_and_its_private_environment() {
    let root = Path::new(r"D:\Example Folder");
    let shell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    let pick = pick(&["-Pick", "0.6.24", "-Edition", "Advanced", "-Force"]);
    for (request, flags, limit, page, heard) in [
        (Request::check(), vec!["-CheckOnly"], 120, None, false),
        (Request::listing(), vec!["-Versions"], 430, None, false),
        (
            update(None),
            vec!["-Update", "-AskFirst"],
            1200,
            Some("diagnostics"),
            true,
        ),
        (
            update(Some("1.2.3-beta")),
            vec!["-Version", "1.2.3-beta", "-AskFirst"],
            1200,
            Some("diagnostics"),
            true,
        ),
        (
            pick,
            vec!["-Pick", "0.6.24", "-Edition", "Advanced", "-Force"],
            1200,
            None,
            true,
        ),
    ] {
        assert_eq!(request.limit().as_secs(), limit);
        let ours = "0123456789abcdef0123456789abcdef";
        let plan = plan(shell, root, &request, heard.then_some(ours)).unwrap();
        assert_eq!(
            &plan.argv()[1..7],
            [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"D:\Example Folder\app\scripts\bootstrap.ps1"
            ]
        );
        assert_eq!(&plan.argv()[7..], flags);
        assert_ne!(plan.flags() & car_platform::spawn::CREATE_NO_WINDOW, 0);
        let value = |name: &str| {
            plan.env()
                .unwrap()
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string_lossy().into_owned())
        };
        assert_eq!(value(HOME).as_deref(), root.to_str());
        assert_eq!(value(OWNER), Some(std::process::id().to_string()));
        assert_eq!(value(PAGE).as_deref(), page);
        assert_eq!(value(start::VARIABLE).as_deref(), heard.then_some(ours));
        assert_eq!(
            value(progress::VARIABLE).as_deref(),
            heard.then_some("1"),
            "{flags:?}"
        );
    }
}

struct Pipe(Sender<String>, Vec<u8>);
impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.1.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        let said = String::from_utf8(std::mem::take(&mut self.1)).unwrap();
        self.0.send(said).unwrap();
        Ok(())
    }
}
fn talk<'a>(request: &'a Request, window: &'a Window) -> (Talk<'a>, Receiver<String>) {
    let root = Path::new(r"D:\Example Folder");
    let talk = Talk::new(root, request, window, &|_| None).unwrap();
    let (tx, rx) = channel();
    talk.input.open(Pipe(tx, vec![]));
    (talk, rx)
}
#[test]
fn hunt_update_cannot_accept_a_newer_download() {
    let window = Window::answering(true);
    let request = update(None);
    let (mut talk, input) = talk(&request, &window);
    talk.hear("ask: install v3", &mut String::new());
    assert_eq!(input.try_recv().unwrap(), "later\r\n");
    assert!(window.notes.lock().unwrap().is_empty());
}

#[test]
fn a_question_is_answered_once_and_a_count_is_only_heard() {
    for (agreed, said) in [(true, "install\r\n"), (false, "later\r\n")] {
        let window = Window::answering(agreed);
        let request = update(None);
        let (mut talk, input) = talk(&request, &window);
        let mut printed = String::new();
        for line in [
            "Downloading v2",
            "progress: download 3/4",
            "notes: D:\\docs ",
            "ask: install v2",
        ] {
            talk.hear(line, &mut printed);
        }
        assert_eq!(input.try_iter().collect::<Vec<_>>(), [said]);
        assert_eq!(
            printed,
            "Downloading v2\nnotes: D:\\docs \nask: install v2\n"
        );
        assert_eq!(window.heard().len(), 4);
        assert_eq!(window.notes.lock().unwrap().len(), 1);
    }
    // A pick never asks, so a line that looks like the question is only a line.
    let window = Window::answering(true);
    let request = pick(&["-Pick", "2", "-Edition", "Standard"]);
    let (mut talk, input) = talk(&request, &window);
    talk.hear("ask: install v2", &mut String::new());
    assert!(input.try_recv().is_err() && window.notes.lock().unwrap().is_empty());
}
/// The bootstrap starts the program itself on `no`: an update that asks for something else than was agreed on, or after
/// this window stopped waiting. A pick is refused for good.
#[test]
fn an_update_that_is_not_agreed_on_is_no_and_a_pick_is_refused() {
    let line = r"setup: start D:\elsewhere\Setup.exe -Handover update -Edition standard";
    let window = Window::answering(true);
    let request = update(None);
    let (mut unasked, input) = talk(&request, &window);
    unasked.hear(line, &mut String::new());
    unasked.stop();
    assert_eq!(input.try_iter().collect::<Vec<_>>(), ["no\r\n"]);
    let (stopped, input) = talk(&request, &window);
    stopped.stop();
    stopped.stop();
    assert_eq!(input.try_iter().collect::<Vec<_>>(), ["no\r\n"]);

    let folder = std::env::temp_dir();
    for flags in [
        vec!["-Pick", "2", "-Edition", "Advanced"],
        vec!["-Pick", "2"],
    ] {
        let request = pick(&flags);
        let (mut talk, input) = talk(&request, &window);
        let line = format!(
            r"setup: start {}\codex-auto-resume-{}\unpacked\Setup.exe -Handover another -Edition standard",
            folder.display(),
            talk.start.token()
        );
        talk.hear(&line, &mut String::new());
        talk.hear(&line, &mut String::new());
        assert_eq!(
            input.try_iter().collect::<Vec<_>>(),
            ["refused\r\n", "refused\r\n"]
        );
    }
}

const HANDOVER: &str = r#"
[Console]::OutputEncoding = New-Object Text.UTF8Encoding $false
'Downloading v2'
'progress: download 1/2'
"notes: $PSScriptRoot"
'ask: install v2'
$answer = [Console]::In.ReadLine()
"heard: $answer"
if ($answer -ne 'install') { 'update: later 1 2'; exit 16 }
$folder = Join-Path ([IO.Path]::GetTempPath()) ('codex-auto-resume-' + $env:CODEX_AUTO_RESUME_DASHBOARD_STARTS_SETUP)
$program = Join-Path $folder 'unpacked\Setup.exe'
New-Item -ItemType Directory -Force (Split-Path $program) | Out-Null
New-Item -ItemType File $program | Out-Null
try {
    "setup: start $program -Handover update -Edition standard"
    'heard: ' + [Console]::In.ReadLine()
} finally { Remove-Item -Recurse -Force $folder }
[Console]::Error.WriteLine('one more')
'update: handover 1 2 19'
exit 17
"#;
pub(super) fn drive(
    script_text: &str,
    limit: Duration,
    request: &Request,
    window: &dyn Hearing,
) -> Output {
    let folder = Folder::new();
    let file = script(&folder.0);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // Charge the script's work to follow, never the time PowerShell takes to load.
    // Hold even the short timeout case until the shell can read its input.
    let script_text = format!(
        r#"[Console]::Write('R')
if ([Console]::ReadLine() -ne 'go') {{ exit 8 }}
{script_text}"#
    );
    std::fs::write(&file, script_text).unwrap();
    std::fs::write(file.with_file_name("CHANGELOG.md"), "## v2 - now\n- new\n").unwrap();
    let notes = |docs: &Path| car_installer::look::notes(docs, "en", "2");
    let talk = Talk::new(&folder.0, request, window, &notes).unwrap();
    let shell = pwsh::executable().unwrap();
    let plan = plan(&shell, &folder.0, request, Some(talk.start.token())).unwrap();
    // The product goes through `launch`, which a test's guard refuses; the script is the test's.
    let mut child = SystemStarter.start_listed(&plan).unwrap();
    let mut pipe = child.stdout.take().unwrap();
    let (send, ready) = std::sync::mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        let mut byte = [0];
        let result = pipe.read_exact(&mut byte).map(|()| byte);
        let _ = send.send(result);
        pipe
    });
    let signal = ready.recv_timeout(Duration::from_secs(60));
    if signal.is_err() {
        let _ = child.kill();
    }
    assert_eq!(signal.unwrap().unwrap(), *b"R");
    child.stdout = Some(reader.join().unwrap());
    child.stdin.as_mut().unwrap().write_all(b"go\r\n").unwrap();
    follow(child, limit, Some(talk)).unwrap()
}
#[test]
fn a_whole_run_asks_starts_hears_the_refusal_and_ends_on_the_programs_code() {
    let window = Window::answering(true);
    let output = drive(HANDOVER, Duration::from_secs(60), &update(None), &window);
    assert_eq!(output.end, End::Done(17), "{output:?}");
    assert!(output.printed.contains("heard: install\n"), "{output:?}");
    // Windows would not start it: said to the person, kept for the tail, and final.
    assert!(output.printed.contains("heard: refused\n"), "{output:?}");
    assert!(output.printed.contains("Setup.exe"));
    assert!(!output.printed.contains("progress: "));
    assert_eq!(output.errors.trim(), "one more");
    let heard = window.heard();
    assert!(heard.iter().any(|s| s == "progress: download 1/2"));
    assert!(
        heard
            .iter()
            .any(|s| s.starts_with("  [x]  A security program"))
    );
    assert!(heard.iter().any(|s| s == "one more"));
    let notes = window.notes.lock().unwrap();
    assert!(notes[0].as_deref().unwrap().contains("new"), "{notes:?}");
}
#[test]
fn putting_it_off_starts_nothing_and_the_wait_for_an_answer_is_not_the_runs() {
    let window = Window::answering(false);
    let output = drive(HANDOVER, Duration::from_secs(60), &update(None), &window);
    assert_eq!(output.end, End::Done(16));
    assert!(
        output
            .printed
            .ends_with("heard: later\nupdate: later 1 2\n")
    );
    // One that does not end is told that nobody answers any more, and is left to end by itself.
    let waits = "'still here'; [Console]::In.ReadLine() | Out-Null";
    let output = drive(waits, Duration::from_millis(1500), &update(None), &window);
    assert_eq!(output.end, End::Running);
    assert!(output.printed.is_empty());
}

#[test]
fn the_verified_download_waits_for_one_explicit_install_answer() {
    assert_eq!(
        Request::update("2", false, None).flags,
        ["-Update", "-AskFirst"]
    );
    assert_eq!(
        Request::update("2-beta.1", true, None).flags,
        ["-Version", "2-beta.1", "-AskFirst"]
    );
    #[cfg(not(car_product_file))]
    {
        let script = include_str!("../../../../../../scripts/bootstrap.ps1");
        let lines: Vec<_> = script.lines().map(str::trim).collect();
        let mut rest = lines.as_slice();
        for line in [
            "$ExitLater = 16",
            "Ok ('Archive contents verified as Codex Auto Resume v' + $target)",
            "if ($AskFirst -and -not $Pick) {",
            r"Write-Host ('notes: ' + (Join-Path $unpacked 'payload\app\docs'))",
            "Write-Host ('ask: install v' + $target)",
            "$answer = [Console]::In.ReadLine()",
            "if ($answer -cne 'install') {",
            "Write-Host ('update: later ' + $installed + ' ' + $target)",
            "exit $ExitLater",
            r"$installer = Join-Path $unpacked 'install\install.ps1'",
        ] {
            if !line.starts_with("$answer =") {
                assert_eq!(lines.iter().filter(|&&l| l == line).count(), 1, "{line}");
            }
            let at = rest
                .iter()
                .position(|&l| l == line)
                .unwrap_or_else(|| panic!("out of order: {line}"));
            rest = &rest[at + 1..];
        }
    }
    let card = include_str!("../maintenance.rs")
        .split_once("fn install(")
        .unwrap()
        .1
        .split_once("fn ended(")
        .unwrap()
        .0;
    assert_eq!(card.matches("Effect::Setup(").count(), 1);
    assert_eq!(card.matches("worker::update(").count(), 1);
}

#[test]
fn both_install_routes_forward_only_a_page_the_dashboard_can_reopen() {
    let root = Path::new(r"D:\Example Folder");
    let shell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut data = Data::new();
    for (name, edition, expected) in [
        ("overview", false, None),
        ("pending", false, Some("pending")),
        ("history", false, Some("history")),
        ("statistics", false, Some("statistics")),
        ("diagnostics", false, Some("diagnostics")),
        ("settings", false, Some("settings")),
        ("advanced", false, None),
        ("chat", false, None),
        ("advanced", true, Some("advanced")),
        ("chat", true, Some("chat")),
        ("pending --uninstall", true, None),
        ("", true, None),
    ] {
        if edition {
            data.extra_pages = vec!["advanced", "chat"];
        }
        data.page = name.into();
        assert_eq!(page(&data).as_deref(), expected);
        let mut version = pick(&["-Pick", "2"]);
        version.page = page(&data);
        for request in [Request::update("2", false, page(&data)), version] {
            let start = plan(shell, root, &request, None).unwrap();
            let pages: Vec<_> = start
                .env()
                .unwrap()
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case("CODEX_AUTO_RESUME_UPDATING_PAGE"))
                .map(|(_, value)| value.to_str().unwrap())
                .collect();
            assert_eq!(pages.as_slice(), expected.as_slice(), "{name}");
        }
    }
}
