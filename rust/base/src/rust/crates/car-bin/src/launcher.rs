//! The MCP launcher's work (`gui/McpLauncher.cs`, retargeted by D18): find the installation, start its core's MCP
//! server, relay the streams, end with the core's code once the core has ended.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::Duration;

use car_platform::spawn::{Spawn, Stream, SystemStarter};

/// `CREATE_NO_WINDOW`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `InstallHome()`: the configured installation, else the account's default - `<profile>\.codex-auto-resume`, where the
/// profile is `USERPROFILE`, else the account's profile folder as Windows gives it (`gui/McpLauncher.cs` asked
/// `Environment.GetFolderPath(SpecialFolder.UserProfile)`; std's `home_dir` asks the same `GetUserProfileDirectoryW`,
/// as the hook launcher does). Only where Windows gives none either is it the relative `.codex-auto-resume`, as
/// `Path.Combine("", ...)` made it.
pub fn install_home(env: &dyn Fn(&str) -> Option<String>) -> String {
    for name in [
        car_config::names::ENV_PLUGIN_HOME,
        car_config::names::ENV_HOME,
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
        .join(car_config::names::INSTALL_ROOT)
        .to_string_lossy()
        .into_owned()
}

/// The core the launcher starts, inside the installation (PLAN 6.1).
pub fn core_of(home: &str) -> PathBuf {
    PathBuf::from(home)
        .join(car_config::names::APP_DIR)
        .join(car_config::names::APP_BIN)
        .join(car_config::names::LAUNCHER)
}

/// The command line the core is started with.
pub fn arguments(home: &str) -> Vec<String> {
    vec![
        core_of(home).to_string_lossy().into_owned(),
        "mcp".to_owned(),
        "--home".to_owned(),
        home.to_owned(),
    ]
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

/// .NET Framework's `Process.Start` refusal for a file Windows cannot run (ERROR_BAD_EXE_FORMAT 193 and
/// ERROR_EXE_MACHINE_TYPE_MISMATCH 216): `Win32Exception(code, SR.InvalidApplication)`, its own text, not Windows'.
pub const INVALID_APPLICATION: &str =
    "The specified executable is not a valid application for this OS platform.";

/// What `gui/McpLauncher.cs` printed for a start that failed: the exception's `Message` (REVIEW-std N3). For a
/// Windows error that is `Win32Exception.Message` - Windows' message for the code (FormatMessage, the thread's
/// language, as std asks it) with its trailing white space and full stops taken off, "Unknown error (0x<hex>)" where
/// Windows has none - except the two codes above, for which `Process.Start` hands its own sentence. Never the code,
/// never Rust's `Debug` or `os error N` tail.
pub fn start_failure(error: &car_platform::spawn::SpawnError) -> String {
    use car_platform::spawn::SpawnError;
    let SpawnError::Os(error) = error else {
        return error.to_string();
    };
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    if code == 193 || code == 216 {
        return INVALID_APPLICATION.to_owned();
    }
    let text = error.to_string();
    let tail = format!(" (os error {code})");
    let message = text.strip_suffix(&tail).unwrap_or(&text);
    if message.starts_with("OS Error ") {
        // std's text where FormatMessageW found none.
        return format!("Unknown error (0x{:x})", code as u32);
    }
    message
        .trim_end_matches(|c: char| c <= ' ' || c == '.')
        .to_owned()
}

/// `Console.Error.WriteLine(text)`: in the console's output code page (the ANSI one with no console) and CRLF, as
/// .NET Framework writes a redirected standard error (car-platform `console`; REVIEW-std N3); on a console itself the
/// characters, as std writes them there.
fn say(text: &str) {
    use std::io::IsTerminal;
    let mut stderr = std::io::stderr();
    let _ = if stderr.is_terminal() {
        writeln!(stderr, "{text}")
    } else {
        stderr.write_all(&car_platform::console::error_line(text))
    };
}

/// One direction's relay on a thread of its own, and the word of its end: the thread holds the sender, which goes when
/// the thread ends, so [`join_within`] is woken by the end itself.
fn relay(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
) -> (Receiver<()>, JoinHandle<()>) {
    let (ended, end) = mpsc::channel::<()>();
    // D15: a panic ends this direction's relay as a closed stream would, rather than as an unjoined panic.
    let thread = std::thread::spawn(move || {
        let _ended = ended;
        let _ = car_machine::caught::catch(|| pump(&mut from, &mut to));
    });
    (end, thread)
}

/// `Thread.Join(wait)`: the relay's end, or `wait`, whichever is first; never more. A wait on the end, as .NET's is,
/// not a poll: seat rdfix found a 20 ms poll here letting a relay run some tens of milliseconds past v0.6.26's
/// `output.Join(2000)` (rustdiff run 48917070890, diffs_covinst held-past-join, the hook launcher's twin).
fn join_within(end: &Receiver<()>, wait: Duration) {
    let _ = end.recv_timeout(wait);
}

/// The core's start as gui/McpLauncher.cs's `Process.Start` made it: three redirected streams, no window, the
/// installation's folder, the program in quotes, and every inheritable handle of this launcher handed down (.NET's
/// `bInheritHandles` TRUE with no list - Codex's pipes to this launcher among them, so a launcher that ends first leaves
/// Codex reading its output until the core ends too, as v0.6.26's did). The maintainer's decision 3 of 2026-12-10
/// (DECISIONS.md "Gate 1: the seven harmless differences accepted, decision 3 carried out in beta.6") undoes beta.3's
/// AUDIT-LEFT W5, which had handed the core only its own three pipes.
pub fn spawn_for(argv: Vec<String>, home: &str) -> Spawn {
    Spawn::new(argv)
        .with_program_quoted()
        .with_every_handle_inherited()
        .with_flags(CREATE_NO_WINDOW)
        .with_streams(Stream::Piped, Stream::Piped, Stream::Piped)
        .with_cwd(home)
}

/// The launcher's `main` around `body` (D15): a panic anywhere in it ends the launcher with 1, the code every other
/// entry ends an uncaught error with, rather than Rust's 101 and its "panicked at" text.
pub fn guarded(body: impl FnOnce() -> i32) -> i32 {
    car_machine::caught::catch(body).unwrap_or(1)
}

/// `McpLauncher.Main`: the exit code.
pub fn run() -> i32 {
    let env = |name: &str| std::env::var(name).ok();
    let home = install_home(&env);
    let core = core_of(&home);
    if !core.is_file()
        || !PathBuf::from(&home)
            .join(car_config::names::APP_DIR)
            .join("src")
            .is_dir()
    {
        say(&format!(
            concat!(
                car_config::product_text!(name),
                " is not installed at {home}; run its installer, then {action}."
            ),
            home = home,
            action = if car_config::names::IS_CODEX {
                "reload the plugin"
            } else {
                "restart the MCP server"
            }
        ));
        return 1;
    }
    let spawn = spawn_for(arguments(&home), &home);
    let mut child = match SystemStarter.start_listed(&spawn) {
        Ok(child) => child,
        Err(error) => {
            say(&format!(
                concat!(
                    "Could not start the ",
                    car_config::product_text!(name),
                    " MCP server: {}"
                ),
                start_failure(&error)
            ));
            return 1;
        }
    };
    let output = child
        .stdout
        .take()
        .map(|from| relay(from, std::io::stdout()).0);
    let errors = child
        .stderr
        .take()
        .map(|from| relay(from, std::io::stderr()).0);
    // On a thread of its own too, which closes the core's input where Codex's ends: a core that has ended first ends this
    // launcher, though Codex keeps the input open and says nothing more.
    let _input = child.stdin.take().map(|to| relay(std::io::stdin(), to).0);
    let code = child
        .wait()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(1);
    for end in [output, errors].iter().flatten() {
        join_within(end, Duration::from_secs(2));
    }
    code
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    /// A stream that panics at its first read, as an unexpected fault in a relayed direction would.
    struct Panicking;

    impl Read for Panicking {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("IndexError: a read that fails")
        }
    }

    /// D15: a panic in the launcher's body ends it with 1, as every other entry ends an uncaught error.
    #[test]
    fn a_panic_in_the_launcher_ends_it_with_one() {
        assert_eq!(super::guarded(|| panic!("TypeError: in the launcher")), 1);
        assert_eq!(super::guarded(|| 7), 7);
    }

    /// D15: a relay whose source panics ends that direction quietly: its thread finishes and joins clean.
    #[test]
    fn a_relay_whose_source_panics_ends_quietly() {
        let (end, _) = super::relay(Panicking, std::io::sink());
        let started = std::time::Instant::now();
        super::join_within(&end, std::time::Duration::from_secs(5));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(4),
            "the join was not woken by the relay's end"
        );
        let (_, thread) = super::relay(Panicking, std::io::sink());
        assert!(thread.join().is_ok(), "the relay's panic was not caught");
    }
}
