//! car-bin: the shared half of the binaries, so the other edition's build can reuse it (seat S5.2).
//!
//! The core's library: [`roles::main_with`] is `codex-auto-resume.exe`'s dispatcher once it is the core - the bridge
//! (`bridge`), the MCP server (`mcp`), `plugin_setup.py`'s commands ([`setup`]) and the command line ([`cli`]), every
//! word parsed as the reference's argparse parses it ([`argparse`] over the tag's own tables, `parsers_gen.rs`). The
//! advanced edition's binary passes its own [`Role`]s to [`main_with`]: the role registry seam (P7-DESIGN). car-harness's
//! `car-core-stub` (the CODEX_AR_CORE=rust shim) and `car-core-world` (the legacy shapes' diff) run it today.
//!
//! `codex-auto-resume.exe` is the real core, [`main_with`]`(&[])` (S6.2b). The **stub core** ([`core_main`]) is a binary
//! of its own, `car-core-proof.exe`, for the release's proofs alone: every command is refused with [`NOT_PORTED`], and
//! where [`TEST_CORE`] names a program the stub hands every command to it (the test double of `tests/install_double.py`)
//! and ends with its code. The proofs - the installer proofs and `rust_legacy_bootstraps.check_entry` - put the stub at
//! `app\bin\codex-auto-resume.exe` of their scratch installations, never the real core: the real core's `setup` writes
//! the Run value, the AUMID and the link handler through car-platform, and no scratch home redirects HKCU (Integration
//! 8 kept the stub as the core for that reason). The stub is never shipped (rust_release.py copies only the core, and
//! refuses a core that carries the test forward and is not the stub).
//!
//! `codex-auto-resume-setup.exe` is the setup program v0.6.26's bootstrap hands a Rust archive over to (BRIDGE.md
//! section 4, [`setup_main`]): it starts the archive's own core once, for the home's claim ([`answers`]), runs the
//! archive's `install\install.ps1` - the installer every route ends in - with no window of any kind, waits for it, keeps
//! what it printed in a log, and ends with its code.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

use car_platform::pwsh;
use car_platform::spawn::{Spawn, Stream, SystemStarter};

pub mod answers;
pub mod argparse;
pub mod cli;
pub mod edition;
mod exclusive;
pub mod handed;
pub mod launcher;
pub mod left;
#[rustfmt::skip]
pub mod parsers_gen;
pub mod roles;
pub mod seam;
pub mod setup;
pub mod uris;

pub use handed::{
    PROGRESS_END, PROGRESS_LINES, PROGRESS_SWITCH, WINDOW_CLOSES, WINDOW_PROGRAM, WINDOW_READ,
    is_progress_line, progress_argv, run_handed, run_handed_after,
};
pub use roles::{Role, main_for, main_with};

/// The code a command that is not ported yet ends with (as `car-core-stub` and the shim lane answer it).
pub const NOT_PORTED: i32 = 3;

/// The program the stub core hands every command to, where it is set: the installer proofs' test double (S8.2).
pub const TEST_CORE: &str = car_config::names::ENV_TEST_CORE;
/// An argument put before the command's words (the double's script, when [`TEST_CORE`] is an interpreter).
pub const TEST_CORE_SCRIPT: &str = car_config::names::ENV_TEST_CORE_SCRIPT;
/// Set for the double: the stub core that handed the command on (the payload's copy, or the installation's).
pub const TEST_CORE_EXE: &str = car_config::names::ENV_TEST_CORE_EXE;

/// `codex-auto-resume.exe <words>`: the test double's answer where [`TEST_CORE`] names one; otherwise one line on
/// standard error naming the words, then [`NOT_PORTED`].
pub fn core_stub(words: &[String]) -> i32 {
    if let Some(code) = test_double(words) {
        return code;
    }
    say(&format!(
        concat!(
            car_config::product_text!(slug),
            ": `{}` is not ported yet (stub core); nothing was done"
        ),
        words.join(" ")
    ));
    NOT_PORTED
}

/// The whole of `codex-auto-resume.exe`'s `main`: a panic is caught (D15) and ends with 1.
pub fn core_main() -> i32 {
    std::panic::set_hook(Box::new(|_| {}));
    // A thread with the stack for a deeply nested document (car_machine::stack): the panic it ends with is caught here.
    std::panic::catch_unwind(|| car_machine::stack::run_deep(|| core_stub(&arguments())))
        .unwrap_or(1)
}

/// The command handed to the test double, waited for, its code answered; `None` where no double is named.
fn test_double(words: &[String]) -> Option<i32> {
    let program = std::env::var_os(TEST_CORE).filter(|value| !value.is_empty())?;
    let program = PathBuf::from(program);
    if !program.is_file() {
        say(&format!(
            concat!(
                car_config::product_text!(slug),
                ": {TEST_CORE} names {}, which is not a file; nothing was done"
            ),
            program.display(),
            TEST_CORE = TEST_CORE
        ));
        return Some(1);
    }
    let mut argv = vec![program.to_string_lossy().into_owned()];
    if let Some(script) = std::env::var_os(TEST_CORE_SCRIPT).filter(|value| !value.is_empty()) {
        argv.push(script.to_string_lossy().into_owned());
    }
    argv.extend(words.iter().cloned());
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.to_string_lossy().eq_ignore_ascii_case(TEST_CORE_EXE))
        .collect();
    if let Ok(me) = std::env::current_exe() {
        env.push((TEST_CORE_EXE.into(), me.into_os_string()));
    }
    let spawn = Spawn::new(argv)
        .with_env(env)
        .with_streams(Stream::Own, Stream::Own, Stream::Own);
    match SystemStarter.start_listed(&spawn) {
        Ok(mut child) => Some(
            child
                .wait()
                .ok()
                .and_then(|status| status.code())
                .unwrap_or(1),
        ),
        Err(error) => {
            say(&format!(
                concat!(
                    car_config::product_text!(slug),
                    ": the test double could not be started: {error}"
                ),
                error = error
            ));
            Some(1)
        }
    }
}

/// install.ps1's code for an edition change nobody asked for (`$EDITION_CHANGE_REFUSED`), which the setup program
/// also ends with when it is handed an edition other than its own (BRIDGE.md section 4).
pub const EDITION_REFUSED: i32 = 14;
/// Words the setup program does not take (argparse's code: "no such command" to whoever reads it).
pub const USAGE: i32 = 2;
/// Nothing could be run: no installer beside the program, no Windows PowerShell, a start Windows refused.
pub const FAILED: i32 = 1;
/// The log the setup program keeps of what the installer printed, in the user's temporary folder: the folder it runs
/// from is deleted by the bootstrap once it ends (BRIDGE.md section 4).
pub const SETUP_LOG: &str = car_config::names::SETUP_LOG;

/// What the setup program was handed (BRIDGE.md section 3), in install.ps1's own words.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Handover {
    /// `update`, `another` or `install`; `None` where no `-Handover` was given.
    pub mode: Option<String>,
    /// `standard` or `advanced`, where `-Edition` was given.
    pub edition: Option<String>,
    pub skip_startup: bool,
    pub allow_edition_change: bool,
    pub delete_saved_accounts: bool,
    /// The setup program's own: no Dashboard opened at the end (a caller with no person in front of it).
    pub silent: bool,
    /// `-Answers`: only what install.ps1 would be handed, said to the one-file Setup; nothing is installed.
    pub answers: bool,
}

/// The words as BRIDGE.md section 3 gives them: `-Handover update|another|install -Edition standard|advanced
/// [-SkipStartup] [-AllowEditionChange] [-DeleteSavedAccounts]`, and `-Silent`; `-Answers`, which takes no `-Handover`.
/// Names and values are read without regard to case, as PowerShell reads a script's parameters; anything else is refused.
pub fn parse_setup(words: &[String]) -> Result<Handover, String> {
    let mut handover = Handover::default();
    let mut index = 0;
    while index < words.len() {
        let word = words[index].to_ascii_lowercase();
        match word.as_str() {
            "-handover" | "-edition" => {
                let Some(value) = words.get(index + 1) else {
                    return Err(format!("{} needs a value", words[index]));
                };
                let value = value.to_ascii_lowercase();
                if word == "-handover" {
                    if !matches!(value.as_str(), "update" | "another" | "install") {
                        return Err(format!(
                            "-Handover takes update, another or install, not {value}"
                        ));
                    }
                    handover.mode = Some(value);
                } else {
                    if !matches!(value.as_str(), "standard" | "advanced") {
                        return Err(format!("-Edition takes standard or advanced, not {value}"));
                    }
                    handover.edition = Some(value);
                }
                index += 2;
                continue;
            }
            "-skipstartup" => handover.skip_startup = true,
            "-alloweditionchange" => handover.allow_edition_change = true,
            "-deletesavedaccounts" => handover.delete_saved_accounts = true,
            "-silent" => handover.silent = true,
            "-answers" => handover.answers = true,
            _ => {
                return Err(format!("{} is not a word this program takes", words[index]));
            }
        }
        index += 1;
    }
    if handover.answers && handover.mode.is_some() {
        return Err("-Answers installs nothing, so it takes no -Handover".into());
    }
    Ok(handover)
}

/// install.ps1's arguments for `handover`, after `-File <install.ps1>`: install.ps1's own switches, as today's setup
/// program passes them to Install.cmd, and `-Silent`, since nothing here can answer a question.
pub fn installer_switches(handover: &Handover) -> Vec<String> {
    let mut switches = vec!["-Silent".to_string()];
    if handover.skip_startup {
        switches.push("-SkipStartup".into());
    }
    if handover.allow_edition_change {
        switches.push("-AllowEditionChange".into());
    }
    if handover.delete_saved_accounts {
        switches.push("-DeleteSavedAccounts".into());
    }
    switches
}

/// The archive this setup program came in: `<root>\payload\app\bin\codex-auto-resume-setup.exe`, so four folders up,
/// where `install\install.ps1` must be.
pub fn archive_root(program: &Path) -> Option<PathBuf> {
    let root = program.parent()?.parent()?.parent()?.parent()?;
    root.join("install")
        .join("install.ps1")
        .is_file()
        .then(|| root.to_path_buf())
}

/// Windows PowerShell 5.1, by the system folder: never a `powershell` found on PATH.
fn powershell() -> Option<PathBuf> {
    let system = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .filter(|value| !value.is_empty())?;
    let path = pwsh::under(PathBuf::from(system));
    path.is_file().then_some(path)
}

/// The installation home, as install.ps1 reads it: CODEX_AUTO_RESUME_PLUGIN_HOME where it is set, else
/// `.codex-auto-resume` in the profile.
fn install_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os(car_config::names::ENV_PLUGIN_HOME)
        && !home.to_string_lossy().trim().is_empty()
    {
        return Some(PathBuf::from(home));
    }
    std::env::var_os("USERPROFILE")
        .filter(|value| !value.is_empty())
        .map(|profile| PathBuf::from(profile).join(car_config::names::INSTALL_ROOT))
}

/// `codex-auto-resume-setup.exe <words>` (BRIDGE.md section 4), for `edition`, the edition this program was built for.
///
/// Handed over (`-Handover`), it takes the person's yes as given and runs the archive's own installer,
/// `install\install.ps1`, with install.ps1's switches: the installer takes the install lock
/// (`Local\CodexAutoResume.Install`) itself, stops the watcher, closes this installation's Dashboards but the one
/// CODEX_AUTO_RESUME_UPDATING_DASHBOARD names, keeps the state, refuses an edition change without -AllowEditionChange
/// (14), and ends with 0 only when it installed. This program waits for it - so nothing it leaves running runs from
/// the folder the bootstrap deletes - and ends with its code; at the end of an install that succeeded it opens the
/// new Dashboard, as today's setup window does. An `-Edition` other than its own ends with 14 before anything is run.
/// Without `-Handover` nothing is run (the window that would ask first is P6's). While it installs, the archive's window
/// program shows how far it is (v0.6.27-beta.4, decision 5: [`progress_argv`], [`run_handed`]); `-Silent` shows none.
///
/// Before install.ps1 starts, the archive's own core is started once, by this program, for the home's claim
/// ([`answers::ask`], v0.6.28-beta.2): a core a security program stops ends the run there, with nothing changed. With
/// `-Answers` that is all it does: the one-file Setup asks, and runs Install.cmd itself.
pub fn setup_main(edition: &str, words: &[String]) -> i32 {
    std::panic::set_hook(Box::new(|_| {}));
    let (edition, words) = (edition.to_owned(), words.to_vec());
    std::panic::catch_unwind(|| car_machine::stack::run_deep(move || setup(&edition, &words)))
        .unwrap_or(FAILED)
}

fn setup(edition: &str, words: &[String]) -> i32 {
    let handover = match parse_setup(words) {
        Ok(handover) => handover,
        Err(_) => return USAGE,
    };
    if handover.mode.is_none() && !handover.answers {
        return USAGE;
    }
    if handover
        .edition
        .as_deref()
        .is_some_and(|asked| asked != edition)
    {
        return EDITION_REFUSED;
    }
    let Some(root) = std::env::current_exe()
        .ok()
        .and_then(|program| archive_root(&program))
    else {
        return FAILED;
    };
    if handover.answers {
        return answers::say_answers(&root, install_home().as_deref());
    }
    let Some(powershell) = powershell() else {
        return FAILED;
    };
    let installer = root.join("install").join("install.ps1");
    let log = std::env::temp_dir().join(SETUP_LOG);
    let window = progress_argv(&root, &handover);
    let code = run_handed_after(
        || {
            let replacement = handover
                .mode
                .as_deref()
                .filter(|s| matches!(*s, "another" | "update"));
            let mut answers =
                answers::preflight(&root, install_home().as_deref(), replacement.is_some())
                    .handed()?;
            if let Some(mode) = replacement {
                answers.push((handed::UPDATE.into(), mode.into()));
            }
            Ok(answers)
        },
        installer_argv(&powershell, &installer, &handover),
        &root,
        &log,
        window,
        (WINDOW_CLOSES, WINDOW_READ),
    );
    if code == 0 && !handover.silent {
        open_dashboard();
    }
    code
}

/// The installer's line: Windows PowerShell by its full path, `-File <install.ps1>` and install.ps1's switches.
fn installer_argv(powershell: &Path, installer: &Path, handover: &Handover) -> Vec<String> {
    let switches = installer_switches(handover);
    let arguments: Vec<&str> = switches.iter().map(String::as_str).collect();
    let line = pwsh::Switches {
        no_logo: true,
        non_interactive: true,
    };
    pwsh::argv(
        &powershell.to_string_lossy(),
        line,
        pwsh::Run::File(&installer.to_string_lossy(), &arguments),
    )
}

/// The Dashboard of the installation just made, opened as today's setup window opens it at its end: by its own file
/// in the installation, with no argument. A Dashboard that cannot be opened is no failure of the install.
/// The page the Dashboard that started the update stood on (src/gui/DashboardMaintenance.cs, PageArgument and
/// UpdatingPageVariable), handed to this program through the bootstrap's environment (v0.6.27-beta.4, beta.3's live
/// acceptance W5 note 12). An update started by v0.6.26 or older names none.
pub const UPDATING_PAGE: &str = car_config::names::ENV_UPDATING_PAGE;

/// The Dashboard's pages a new window may be opened on - install.ps1's Open-ClosedDashboard words, the advanced
/// edition's two included (a standard window ignores them).
const DASHBOARD_PAGES: [&str; 8] = [
    "overview",
    "pending",
    "history",
    "statistics",
    "diagnostics",
    "settings",
    "advanced",
    "chat",
];

/// `--page=<name>` for a page [`UPDATING_PAGE`] names, exactly as the window spells it; `None` for anything else, and the
/// new window opens on the Overview as it always did. Pure.
pub fn page_word(value: &str) -> Option<String> {
    DASHBOARD_PAGES
        .contains(&value)
        .then(|| format!("--page={value}"))
}

fn open_dashboard() {
    let Some(home) = install_home() else {
        return;
    };
    let _ = open_dashboard_in(&home, std::env::vars_os().collect());
}

/// The variable through which the bootstrap tells the installer which Dashboard waits for the update (its process
/// id): the installer's close step spares that window, and it closes itself once this program has ended.
pub const UPDATING_DASHBOARD: &str = car_config::names::ENV_UPDATING_DASHBOARD;

/// What [`open_dashboard_in`] did with the installation's Dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardOpen {
    /// The installation has no `CodexAutoResumeSettings.exe`: nothing to open.
    NotInstalled,
    /// A window of that program that is open took the request to come forward where it is.
    CameForward,
    /// A process runs that program already - one still starting, with no window to ask yet: it shows itself.
    RunsAlready,
    /// None was open or starting, so one was started.
    Started,
    /// None was open or starting, and starting one failed (no failure of the install).
    NotStarted,
}

/// The new Dashboard at the end of an install that succeeded, opened ONCE, as the setup window's Finish and the
/// Dashboard's own update open it (src/gui/HostApp.cs, HandOver.OpenOnce): a window of the installation's program that is
/// open comes forward where it is; a process that runs that program already - with or without a window yet - is left
/// to show itself; only where neither is found is one started, on the page the Dashboard that started the update stood
/// on ([`UPDATING_PAGE`]).
///
/// v0.6.27 final (beta.6's live acceptance, result 2, R5): an update closed a Dashboard (install.ps1's close step) and
/// install.ps1 opened it again where it was (Open-ClosedDashboard: its page, section and bounds, `--after-update`) just
/// before it ended; half a second later this program started one more, by its file and a page alone. Neither window was
/// on screen yet, so neither start found the other to hand over to (a window takes an open request only once it is
/// shown, src/gui/WindowReopen.cs TakeOpenRequest), and two Dashboards stood on the same rectangle. install.ps1 has always
/// ended before this runs, so the window it opened again already runs here - however close the two starts are - and it
/// is the one kept: asked to come forward where it is, never on this program's page.
///
/// The Dashboard waiting for the update ([`UPDATING_DASHBOARD`]) is never taken for one: it closes as this ends. The
/// update moved its program aside (`CodexAutoResumeSettings.exe.old-<stamp>`), so it is not this file anyway; it is
/// left out by its process id as well. `environment` is this program's: the new window's, less the two words that were
/// the bootstrap's.
pub fn open_dashboard_in(home: &Path, environment: Vec<(OsString, OsString)>) -> DashboardOpen {
    let dashboard = home.join(car_config::names::SETTINGS);
    if !dashboard.is_file() {
        return DashboardOpen::NotInstalled;
    }
    // The waiting Dashboard's process id is the bootstrap's word to the installer, and the page it stood on this
    // program's: neither is the new window's.
    let mut page = None;
    let mut updating = None;
    let env: Vec<(OsString, OsString)> = environment
        .into_iter()
        .filter(|(name, value)| {
            let name = name.to_string_lossy();
            if answers::is_answer(&name) {
                return false;
            }
            if name.eq_ignore_ascii_case(UPDATING_PAGE) {
                page = page_word(&value.to_string_lossy());
                return false;
            }
            if name.eq_ignore_ascii_case(UPDATING_DASHBOARD) {
                updating = value.to_string_lossy().trim().parse::<u32>().ok();
                return false;
            }
            true
        })
        .collect();
    let exe = dashboard.to_string_lossy().into_owned();
    if came_forward(&exe, updating) {
        return DashboardOpen::CameForward;
    }
    if dashboard_runs(&exe, updating) {
        return DashboardOpen::RunsAlready;
    }
    let mut argv = vec![exe];
    argv.extend(page);
    let spawn = Spawn::new(argv).with_env(env).with_cwd(home);
    // Detached: the window outlives this program and inherits none of its caller's pipes (review install2 B1, the
    // audit of every start that outlives its caller).
    match SystemStarter.start_detached(&spawn, false) {
        Ok(_) => DashboardOpen::Started,
        Err(_) => DashboardOpen::NotStarted,
    }
}

/// True when a window of the program `exe` that is open - in a process other than `besides` - took the request to come
/// forward where it is (car-platform's handover, as `handover::hand_over` asks it with no page). Refused, and recorded,
/// where the Rust lane's launch guard is set (`realworld::NO_REAL_LAUNCH`).
fn came_forward(exe: &str, besides: Option<u32>) -> bool {
    use car_platform::handover;
    if car_platform::realworld::hand_over_refused(exe, None, None) {
        return false;
    }
    let text = handover::request_text(None, None);
    handover::windows_of(exe)
        .into_iter()
        .filter(|(_, pid)| Some(*pid) != besides)
        .any(|(window, pid)| handover::ask(window, pid, &text))
}

/// Whether a process other than this one and `besides` runs the program `exe` - that very file, by its full path in one
/// spelling - whether or not it has a window yet (HandOver.RunsAlready, src/gui/HostApp.cs). A program of the same name
/// elsewhere - another installation, the archive's own window program, a Dashboard whose program an update moved aside
/// - is not it. Where the process list cannot be read, none runs.
pub fn dashboard_runs(exe: &str, besides: Option<u32>) -> bool {
    use car_platform::handover::spelled;
    let target = spelled(exe);
    let Some(name) = Path::new(exe)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
    else {
        return false;
    };
    let Ok(found) = car_platform::kernel::processes_named(&[name.as_str()], &[]) else {
        return false;
    };
    let own = std::process::id();
    found.into_iter().any(|process| {
        process.pid != own
            && Some(process.pid) != besides
            && process
                .path
                .as_deref()
                .is_some_and(|path| spelled(path) == target)
    })
}

/// One line to stderr, or nothing where it cannot be written: never a panic.
fn say(line: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{line}");
    let _ = stderr.flush();
}

/// This process's arguments after the program, as text (lossy where one is not Unicode).
/// The link handler's windowless program's file name, beside the core in app\bin.
pub const LINK_PROGRAM: &str = car_config::names::LINK;

/// `codex-auto-resume-link.exe`'s whole run: `codex-auto-resume.exe` beside it, with `words`, its three streams on NUL
/// and no window (`CREATE_NO_WINDOW`, which every start of ours carries), waited for; its exit code - or 1 where it is
/// not there or cannot be started, as a missing program ends (car-legacy's rule). A panic ends with 1 (D15).
pub fn link_main(words: &[String]) -> i32 {
    std::panic::set_hook(Box::new(|_| {}));
    let words = words.to_vec();
    std::panic::catch_unwind(move || {
        let Some(core) = std::env::current_exe()
            .ok()
            .and_then(|program| {
                program
                    .parent()
                    .map(|folder| folder.join(car_config::names::LAUNCHER))
            })
            .filter(|core| core.is_file())
        else {
            return 1;
        };
        let mut argv = vec![core.to_string_lossy().into_owned()];
        argv.extend(words);
        let mut spawn = Spawn::new(argv);
        if let Some(folder) = core.parent() {
            spawn = spawn.with_cwd(folder);
        }
        match SystemStarter.start_detached(&spawn, false) {
            Ok(mut child) => child.wait().unwrap_or(1),
            Err(_) => 1,
        }
    })
    .unwrap_or(1)
}

pub fn arguments() -> Vec<String> {
    std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_updating_page_is_passed_on_only_as_a_page_of_the_window() {
        assert_eq!(page_word("pending").as_deref(), Some("--page=pending"));
        assert_eq!(page_word("advanced").as_deref(), Some("--page=advanced"));
        for refused in [
            "",
            "Pending",
            "pending ",
            "--page=pending",
            "pending --maximized",
            "repair",
        ] {
            assert_eq!(page_word(refused), None, "{refused:?}");
        }
    }

    #[test]
    fn the_bridge_words_are_read_as_install_ps1_reads_its_switches() {
        let handover = parse_setup(&words(
            "-Handover another -Edition advanced -SkipStartup -AllowEditionChange -DeleteSavedAccounts",
        ))
        .unwrap();
        assert_eq!(handover.mode.as_deref(), Some("another"));
        assert_eq!(handover.edition.as_deref(), Some("advanced"));
        assert!(
            handover.skip_startup
                && handover.allow_edition_change
                && handover.delete_saved_accounts
        );
        assert_eq!(
            installer_switches(&handover),
            words("-Silent -SkipStartup -AllowEditionChange -DeleteSavedAccounts")
        );
        let plain = parse_setup(&words("-handover UPDATE -edition Standard")).unwrap();
        assert_eq!(
            (plain.mode.as_deref(), plain.edition.as_deref()),
            (Some("update"), Some("standard"))
        );
        assert_eq!(installer_switches(&plain), words("-Silent"));
    }

    /// Seat f6one (STANDARDS F6): the setup program's line, pinned as it was before the one builder took it over.
    #[test]
    fn the_installer_line_is_the_one_it_was() {
        let shell = Path::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        let installer = Path::new(r"C:\Example Archive\install\install.ps1");
        let handover = parse_setup(&words(
            "-Handover update -Edition standard -SkipStartup -DeleteSavedAccounts",
        ))
        .unwrap();
        assert_eq!(
            installer_argv(shell, installer, &handover),
            [
                r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"C:\Example Archive\install\install.ps1",
                "-Silent",
                "-SkipStartup",
                "-DeleteSavedAccounts",
            ]
        );
        let plain = parse_setup(&words("-Handover install")).unwrap();
        assert_eq!(
            installer_argv(shell, installer, &plain)[1..],
            [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"C:\Example Archive\install\install.ps1",
                "-Silent",
            ]
        );
    }

    /// The setup program's PowerShell: under SystemRoot where it is set, and only a file that is there.
    #[test]
    fn the_setup_shell_is_under_the_system_folder() {
        let root = std::env::var_os("SystemRoot").expect("SystemRoot is set on Windows");
        let want = PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        assert_eq!(powershell(), want.is_file().then_some(want));
    }

    #[test]
    fn anything_else_is_refused() {
        for given in [
            "-Handover",
            "-Handover later",
            "-Edition other",
            "-Force",
            "update",
            "-Handover update -Edition",
            "-Answers -Handover update",
        ] {
            assert!(parse_setup(&words(given)).is_err(), "{given}");
        }
    }

    #[test]
    fn another_edition_ends_with_fourteen_and_no_handover_with_two_before_anything_runs() {
        assert_eq!(
            setup("standard", &words("-Handover update -Edition advanced")),
            EDITION_REFUSED
        );
        assert_eq!(setup("advanced", &words("-Edition advanced")), USAGE);
        assert_eq!(setup("standard", &words("-Handover nope")), USAGE);
    }

    #[test]
    fn the_archive_root_is_four_folders_up_where_its_installer_is() {
        let base = std::env::temp_dir().join(format!("car-bin-root-{}", std::process::id()));
        let program = base
            .join("payload")
            .join("app")
            .join("bin")
            .join("codex-auto-resume-setup.exe");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        assert_eq!(archive_root(&program), None);
        std::fs::create_dir_all(base.join("install")).unwrap();
        std::fs::write(base.join("install").join("install.ps1"), b"#").unwrap();
        assert_eq!(archive_root(&program), Some(base.clone()));
        let _ = std::fs::remove_dir_all(&base);
    }
}
