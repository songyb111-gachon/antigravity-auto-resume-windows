//! The Stop hook launcher's work (`gui/HookLauncher.cs` of v0.6.26, retargeted by P6 Q4): find the installation, start
//! its core's Stop hook handler, hand it Codex's one JSON object, and relay its one answer - whole, and only from a
//! handler that ended 0 within the bound.
//!
//! What the C# launcher did, kept: the installation is `CODEX_AUTO_RESUME_PLUGIN_HOME`, else `CODEX_AUTO_RESUME_HOME`,
//! else `%USERPROFILE%\.codex-auto-resume`; nothing installed is nothing to say (exit 0, nothing written); the child's
//! three streams are piped (a child started with `CREATE_NO_WINDOW` and no explicit handles has no usable ones), its
//! standard error read and dropped, its input handed over on a thread of its own so an input that never ends cannot keep
//! the launcher past its bound; past [`BOUND`] the child is ended and the launcher passes; an exit other than 0 passes;
//! the launcher never writes to standard error and every way out is 0.
//!
//! What changed with the interpreter: the child is `app\bin\codex-auto-resume.exe hook --home <home>` - the core's `hook`
//! role, whose body is car-adv's `hook::handler::main` (`--home <home>` is the argument list `hook.main(sys.argv[2:])` was
//! handed) - started through car-platform's one starter, which ORs in `CREATE_NO_WINDOW`, from the installation's folder.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use car_platform::spawn::{Spawn, Stream, SystemStarter};

/// The outer bound (`BoundMilliseconds`): the handler answers within its own two seconds or passes
/// (`car_adv_hook::hook::handler::BUDGET_SECONDS`); this is for a core that never got that far.
pub const BOUND: Duration = Duration::from_millis(8000);
/// How long the relays are given to finish once the child has ended (`output.Join(2000)`).
pub const JOIN: Duration = Duration::from_millis(2000);
/// The core's role this launcher starts.
pub const ROLE: &str = "hook";

/// `InstallHome()`: `CODEX_AUTO_RESUME_PLUGIN_HOME`, else `CODEX_AUTO_RESUME_HOME`, else `<profile>\.codex-auto-resume`
/// where the profile is `USERPROFILE`, else the account's profile folder as Windows gives it (the C# launcher's
/// `Environment.GetFolderPath(SpecialFolder.UserProfile)`; std's `home_dir` asks the same `GetUserProfileDirectoryW`).
pub fn install_home(env: &dyn Fn(&str) -> Option<String>) -> String {
    for name in [
        include!("../../../../../rust/crates/car-brand/src/product.in").env_plugin_home,
        include!("../../../../../rust/crates/car-brand/src/product.in").env_home,
    ] {
        if let Some(found) = env(name).filter(|each| !each.is_empty()) {
            return found;
        }
    }
    let profile = env("USERPROFILE")
        .filter(|each| !each.is_empty())
        .or_else(|| std::env::home_dir().map(|found| found.to_string_lossy().into_owned()))
        .unwrap_or_default();
    PathBuf::from(profile)
        .join(include!("../../../../../rust/crates/car-brand/src/product.in").install_root)
        .to_string_lossy()
        .into_owned()
}

/// The command line the core is started with: `<core> hook --home <home>`.
pub fn arguments(home: &str) -> Vec<String> {
    vec![
        car_bin::launcher::core_of(home)
            .to_string_lossy()
            .into_owned(),
        ROLE.to_owned(),
        "--home".to_owned(),
        home.to_owned(),
    ]
}

/// Whether there is an installation to ask: its core, and the folder of its data, as the MCP launcher asks.
pub fn installed(home: &str) -> bool {
    car_bin::launcher::core_of(home).is_file()
        && Path::new(home)
            .join(include!("../../../../../rust/crates/car-brand/src/product.in").app_dir)
            .join("src")
            .is_dir()
}

/// The child as it is started: three piped streams, no window, the installation's folder, the program in quotes, and
/// every inheritable handle of this launcher handed down, as gui/HookLauncher.cs's `Process.Start` started it (.NET's
/// `bInheritHandles` TRUE with no list, Codex's pipes among them). The maintainer's decision 3 of 2026-12-10 (DECISIONS.md
/// "Gate 1: the seven harmless differences accepted, decision 3 carried out in beta.6") undoes beta.3's AUDIT-LEFT W5,
/// which had handed the core only its own three pipes.
pub fn spawn_for(argv: Vec<String>, cwd: &str) -> Spawn {
    Spawn::new(argv)
        .with_program_quoted()
        .with_every_handle_inherited()
        .with_streams(Stream::Piped, Stream::Piped, Stream::Piped)
        .with_cwd(PathBuf::from(cwd))
}

fn pump(from: &mut dyn Read, to: &mut dyn Write) {
    let mut buffer = [0u8; 8192];
    loop {
        match from.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => {
                if to
                    .write_all(&buffer[..read])
                    .and_then(|_| to.flush())
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}

/// One relay thread's [`pump`], a panic in it caught (D15): that relay ends where it was, as one whose read or write
/// failed does; the launcher goes on to its answer (0 whatever happened, the guarded path's).
fn pumped(from: &mut dyn Read, to: &mut dyn Write) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pump(from, to)));
}

/// A relay's thread ([`pumped`], so a panic ends it as a closed stream would) and the word of its end: the thread
/// holds the sender, which goes when the thread ends, so [`join_within`] is woken by the end itself.
fn relay_thread(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
) -> Receiver<()> {
    let (ended, end) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _ended = ended;
        pumped(&mut from, &mut to);
    });
    end
}

/// `Thread.Join(wait)`: waits for the thread to end, or for `wait`, whichever is first; never more. A wait on the
/// thread's end, as .NET's is, not a poll: seat rdfix found a 10 ms poll here (and on the exit) taking the answer up to
/// some tens of milliseconds after the C# launcher's `answer.ToArray()`, so a held pipe's late bytes were relayed where
/// v0.6.26 had already let them go (rustdiff run 48917070890, diffs_covinst held-past-join).
fn join_within(end: &Receiver<()>, wait: Duration) {
    let _ = end.recv_timeout(wait);
}

/// The output read so far (the C# launcher's `MemoryStream answer`), written by the relay as it reads.
#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<u8>>>);

impl Write for Kept {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// One run of `spawn`: `input` handed to its standard input, then closed; its standard output kept, its standard
/// error dropped. The answer to relay: `Some(bytes)` only for a child that ended 0 within `bound`; `None` for every
/// doubt (it could not start, it was ended at the bound, it ended otherwise). The bytes are what the relay had read
/// once it ended or [`JOIN`] passed - the C# launcher's `output.Join(2000)` then `answer.ToArray()`, kept as it was:
/// a child that ended 0 while something it started still held the pipe open is relayed as far as it was read.
pub fn answer(spawn: &Spawn, input: Box<dyn Read + Send>, bound: Duration) -> Option<Vec<u8>> {
    let mut child = SystemStarter.start_listed(spawn).ok()?;
    let kept = Kept::default();
    let output = child
        .stdout
        .take()
        .map(|from| relay_thread(from, kept.clone()));
    let errors = child
        .stderr
        .take()
        .map(|from| relay_thread(from, std::io::sink()));
    if let Some(mut to) = child.stdin.take() {
        let mut input = input;
        // A thread of its own, never joined: an input that never ends must not keep the launcher past its bound.
        std::thread::spawn(move || {
            pumped(&mut input, &mut to);
            drop(to);
        });
    }
    // `process.WaitForExit(BoundMilliseconds)`: woken by the exit itself.
    let status = match child.wait_timeout(bound) {
        Ok(Some(status)) => status,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    };
    for end in [output, errors].iter().flatten() {
        join_within(end, JOIN);
    }
    // Only a handler that finished is relayed: a decision cut short at the bound is no decision, and an exit other
    // than 0 is a doubt, which passes.
    if status.code() != Some(0) {
        return None;
    }
    let bytes = kept
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    Some(bytes)
}

/// `HookLauncher.Main`: always 0; the handler's answer on standard output where there is one.
pub fn run() -> i32 {
    let env = |name: &str| std::env::var(name).ok();
    let home = install_home(&env);
    if !installed(&home) {
        return 0;
    }
    let spawn = spawn_for(arguments(&home), &home);
    if let Some(bytes) = answer(&spawn, Box::new(std::io::stdin()), BOUND)
        && !bytes.is_empty()
    {
        let mut stdout = std::io::stdout();
        let _ = stdout.write_all(&bytes).and_then(|_| stdout.flush());
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_platform::spawn::CREATE_NO_WINDOW;
    use std::time::Instant;

    fn cmd(script: &[&str]) -> Spawn {
        let mut argv = vec!["cmd.exe".to_owned(), "/d".to_owned(), "/c".to_owned()];
        argv.extend(script.iter().map(|each| (*each).to_owned()));
        spawn_for(argv, &std::env::temp_dir().to_string_lossy())
    }

    fn given(bytes: &'static [u8]) -> Box<dyn Read + Send> {
        Box::new(bytes)
    }

    #[test]
    fn the_installation_is_found_as_the_c_sharp_launcher_found_it() {
        let env = |name: &str| match name {
            "CODEX_AUTO_RESUME_PLUGIN_HOME" => Some(String::new()),
            "CODEX_AUTO_RESUME_HOME" => Some(r"D:\Home".to_owned()),
            "USERPROFILE" => Some(r"C:\Users\ExampleUser".to_owned()),
            _ => None,
        };
        assert_eq!(install_home(&env), r"D:\Home");
        let env = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\ExampleUser".to_owned());
        assert_eq!(
            install_home(&env),
            r"C:\Users\ExampleUser\.codex-auto-resume"
        );
        let env =
            |name: &str| (name == "CODEX_AUTO_RESUME_PLUGIN_HOME").then(|| r"E:\Plugin".to_owned());
        assert_eq!(install_home(&env), r"E:\Plugin");
        // No USERPROFILE: the profile folder Windows gives the account, as GetFolderPath(UserProfile) did.
        let env = |_: &str| None;
        let expected = std::env::home_dir()
            .expect("an account has a profile folder")
            .join(".codex-auto-resume");
        assert_eq!(install_home(&env), expected.to_string_lossy());
    }

    #[test]
    fn the_child_is_the_core_s_hook_role_with_its_home_and_no_window() {
        let home = r"C:\Users\ExampleUser\.codex-auto-resume";
        assert_eq!(
            arguments(home),
            [
                r"C:\Users\ExampleUser\.codex-auto-resume\app\bin\codex-auto-resume.exe",
                "hook",
                "--home",
                home
            ]
        );
        let spawn = spawn_for(arguments(home), home);
        assert_eq!(
            (spawn.stdin, spawn.stdout, spawn.stderr),
            (Stream::Piped, Stream::Piped, Stream::Piped)
        );
        assert_eq!(spawn.flags() & CREATE_NO_WINDOW, CREATE_NO_WINDOW);
    }

    #[test]
    fn nothing_installed_is_nothing_to_ask() {
        let folder = std::env::temp_dir().join(format!("car-hook-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("app").join("bin")).unwrap();
        let home = folder.to_string_lossy().into_owned();
        assert!(!installed(&home), "no core");
        std::fs::write(car_bin::launcher::core_of(&home), b"MZ").unwrap();
        assert!(!installed(&home), "a core but no app\\src");
        std::fs::create_dir_all(folder.join("app").join("src")).unwrap();
        assert!(installed(&home));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_answer_of_a_child_that_ended_0_is_relayed_whole_with_its_input_handed_over() {
        // `more` writes what it reads to its standard output: the input reached the child, and came back whole.
        let got = answer(&cmd(&["more"]), given(b"{\"decision\":\"block\"}"), BOUND);
        let text = String::from_utf8(got.expect("relayed")).unwrap();
        assert_eq!(text.trim_end(), "{\"decision\":\"block\"}");
    }

    #[test]
    fn standard_error_is_dropped() {
        let got = answer(&cmd(&["echo", "said", "1>&2"]), given(b""), BOUND);
        assert_eq!(got, Some(Vec::new()));
    }

    #[test]
    fn a_child_that_failed_passes() {
        let got = answer(
            &cmd(&["echo", "block", "&", "exit", "/b", "1"]),
            given(b""),
            BOUND,
        );
        assert_eq!(got, None);
    }

    #[test]
    fn a_child_past_the_bound_is_ended_and_passes() {
        let started = Instant::now();
        let got = answer(
            &cmd(&["ping", "-n", "6", "127.0.0.1", ">nul"]),
            given(b""),
            Duration::from_millis(500),
        );
        assert_eq!(got, None);
        assert!(
            started.elapsed() < Duration::from_secs(4),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn an_input_that_never_ends_does_not_hold_the_launcher() {
        struct Endless;
        impl Read for Endless {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                std::thread::sleep(Duration::from_secs(60));
                Ok(0)
            }
        }
        let started = Instant::now();
        let got = answer(&cmd(&["echo", "go", "on"]), Box::new(Endless), BOUND);
        assert_eq!(
            String::from_utf8(got.expect("relayed")).unwrap().trim_end(),
            "go on"
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_child_that_ended_while_its_own_child_held_the_pipe_is_relayed_as_far_as_it_was_read() {
        // `start /b` leaves a process holding the inherited output open after cmd itself has ended 0: what was read by
        // then is relayed, after the 2 s join, as the C# launcher's MemoryStream was.
        let started = Instant::now();
        let got = answer(
            &cmd(&[
                "echo",
                "first",
                "&",
                "start",
                "/b",
                "ping",
                "-n",
                "5",
                "127.0.0.1",
            ]),
            given(b""),
            BOUND,
        );
        // ping's own lines are in the console's code page, so the bytes are compared, not a text.
        let bytes = got.expect("relayed");
        assert!(bytes.starts_with(b"first"), "{bytes:?}");
        // The two relays are given their 2 s each, one after the other, as the C# launcher's two Joins were.
        assert!(
            started.elapsed() < Duration::from_secs(6),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_program_that_cannot_start_passes() {
        let spawn = spawn_for(
            vec![r"C:\nowhere\codex-auto-resume.exe".to_owned()],
            &std::env::temp_dir().to_string_lossy(),
        );
        assert_eq!(answer(&spawn, given(b""), BOUND), None);
    }

    // Decision 3 (2026-12-10; DECISIONS.md "Gate 1: ... decision 3 carried out in beta.6"): gui/HookLauncher.cs's
    // `Process.Start` handed the core every inheritable handle of the launcher (`bInheritHandles` TRUE, no list), Codex's
    // pipes among them, and the relay's start does too again (beta.3's AUDIT-LEFT W5 undone); Popen's start of the same
    // program holds nothing of it. The child is this test binary in its marker role.
    const MARK: &str = "\u{1}car-hook-relay\u{1}";

    fn argument(name: &str) -> Option<String> {
        let prefix = format!("{name}=");
        std::env::args().find_map(|each| each.strip_prefix(&prefix).map(str::to_owned))
    }

    #[test]
    #[ignore = "the child the proof starts, never a test of its own"]
    fn marker_helper() {
        if argument("car-role").as_deref() != Some("marker") {
            return;
        }
        let value: usize = argument("car-marker").unwrap().parse().unwrap();
        let found = car_platform::spawn::marker::mark_inherited(value);
        let mut out = std::io::stdout().lock();
        write!(
            out,
            "{MARK}{}{MARK}",
            if found { "inherited" } else { "not inherited" }
        )
        .unwrap();
        out.flush().unwrap();
    }

    fn marker_said(spawn: &Spawn) -> String {
        let bytes = answer(spawn, given(b""), BOUND).expect("the helper answered");
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let at = text
            .find(MARK)
            .unwrap_or_else(|| panic!("no mark in {text:?}"));
        let rest = &text[at + MARK.len()..];
        rest[..rest.find(MARK).unwrap_or(rest.len())].to_owned()
    }

    #[test]
    fn the_relay_hands_the_core_every_inheritable_handle_as_process_start_did() {
        use car_platform::spawn::marker::Marker;
        let marker = Marker::new().unwrap();
        let mut argv: Vec<String> = vec![
            std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            "--ignored".into(),
            "--exact".into(),
            "hook_launcher::tests::marker_helper".into(),
            "--quiet".into(),
            "car-role=marker".into(),
            format!("car-marker={}", marker.value()),
        ];
        let relay = spawn_for(argv.clone(), &std::env::temp_dir().to_string_lossy());
        assert!(relay.every_handle_inherited());
        assert_eq!(marker_said(&relay), "inherited");
        assert!(marker.is_set(), "the core set the launcher's marker");

        let marker = Marker::new().unwrap();
        *argv.last_mut().unwrap() = format!("car-marker={}", marker.value());
        let popen = Spawn::new(argv).with_streams(Stream::Piped, Stream::Piped, Stream::Piped);
        assert_eq!(marker_said(&popen), "not inherited");
        assert!(!marker.is_set());
    }

    /// A pipe whose read panics, as a relay's own bug would.
    struct Panicking;

    impl Read for Panicking {
        fn read(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
            panic!("a relay's bug")
        }
    }

    #[test]
    fn a_relay_that_panics_ends_its_own_thread_only() {
        let mut kept = Vec::new();
        pumped(&mut Panicking, &mut kept);
        assert!(kept.is_empty());
        // the launcher still answers with a handler whose input relay panicked
        let ran = answer(
            &cmd(&["echo", "ok"]),
            Box::new(Panicking),
            Duration::from_secs(20),
        );
        assert_eq!(ran.as_deref().map(<[u8]>::trim_ascii), Some(&b"ok"[..]));
    }
}
