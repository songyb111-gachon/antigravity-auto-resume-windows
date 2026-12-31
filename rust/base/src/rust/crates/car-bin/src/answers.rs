//! What the setup program asks before install.ps1 starts, and hands on (v0.6.28-beta.2, seat nostart; DESIGN.md of
//! plans/v0628-nops, stage 1): the home's claim and the canary, in one deliberate start of the new core by the program
//! that installs - where until now PowerShell started it, out of a temporary folder, and security programs take exactly
//! that for an attack (issue #80).
//!
//! The question is the archive's own core's `setup-answers` ([`crate::roles::setup_answers`]): Codex first, as install.ps1
//! looks for it, and then `claim-home`, so the rule stays in one place, and a core that a security program stops is found
//! out here, before a file of the installation has moved. A block ends the run with the sentence install.ps1 says
//! ([`start_refusal`], [`no_answer`]). An answer goes on in two variables ([`CLAIMED_HOME`], [`CLAIMED_CORE`]), which
//! install.ps1 believes only where its own look agrees (Get-SetupClaim) and only for this program's own run: a third,
//! [`CLAIMED_TOKEN`], must be what this program wrote beside the home's marker ([`TOKEN_FILE`]), which install.ps1 takes
//! away whatever it finds - so a pair a person's shell or a bootstrap inherited is never an answer. Everything else - no Codex, a Codex without
//! plugins, a home that is not ours, an answer that is not one - hands nothing on, and install.ps1 asks and refuses at its
//! own places and in its own words, as it does for every run without this program: no refusal has moved.
//!
//! What is found about Codex is NOT handed on - it would choose which `codex.exe` runs, and a variable must not:
//! install.ps1 finds the engine itself, and asks the installed core whether the Store package's is OpenAI's, once the
//! files are in place.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use car_platform::job::{CREATE_SUSPENDED, own_tree};
use car_platform::spawn::{Spawn, SpawnError, Stream, SystemStarter};

use crate::setup::{EXIT_OK, PLUGIN_NAME};

/// The installation root the new core said is ours (`claim-home`'s second line).
pub const CLAIMED_HOME: &str = car_config::names::ENV_SETUP_CLAIMED_HOME;
/// The program that said so, by its full path: the archive's own core, which has started and answered on this PC.
pub const CLAIMED_CORE: &str = car_config::names::ENV_SETUP_CLAIMED_CORE;
/// This run's token: 32 random hexadecimal digits, also written to [`TOKEN_FILE`] in the home (review finding 2).
pub const CLAIMED_TOKEN: &str = car_config::names::ENV_SETUP_CLAIMED_TOKEN;
/// Beside the home's marker; install.ps1 reads it once and removes it, whatever the variables say.
pub const TOKEN_FILE: &str = ".setup-claim";
/// The switch with which the one-file Setup asks this program the same questions before it runs Install.cmd: the answer
/// comes as four lines on standard output ([`ANSWERED`], the home, the core, the token), and nothing is installed.
pub const ANSWERS_SWITCH: &str = "-Answers";
pub const ANSWERED: &str = "answers: home, core, token";
/// How long the core may take to answer, the minute it gives `codex plugin --help` within it. Past it nothing is handed
/// on, and install.ps1 asks as it always did.
const ANSWER_LIMIT: Duration = Duration::from_secs(180);

/// Whether `name` is one of the two variables an answer goes on in: never passed on from outside.
pub fn is_answer(name: &str) -> bool {
    [CLAIMED_HOME, CLAIMED_CORE, CLAIMED_TOKEN]
        .iter()
        .any(|each| name.eq_ignore_ascii_case(each))
}

/// What [`ask`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answers {
    /// The new core ran and the home is ours: the three variables' values.
    Claimed {
        home: String,
        core: String,
        token: String,
    },
    /// Nothing to hand on: install.ps1 asks for itself.
    Unasked,
    /// The new core did not run: these lines, and the run ends with nothing changed.
    Blocked(Vec<String>),
}

impl Answers {
    /// The variables for install.ps1, or the lines that end the run.
    pub fn handed(self) -> Result<Vec<(OsString, OsString)>, Vec<String>> {
        match self {
            Answers::Claimed { home, core, token } => Ok(vec![
                (CLAIMED_HOME.into(), home.into()),
                (CLAIMED_CORE.into(), core.into()),
                (CLAIMED_TOKEN.into(), token.into()),
            ]),
            Answers::Unasked => Ok(Vec::new()),
            Answers::Blocked(lines) => Err(lines),
        }
    }
}

/// What the watcher runs from, beside the core in app\bin: its host, which the sign-in entry starts, and the library it
/// loads (install.ps1's Get-MissingWatcherFile, #81). The core answers every command without them, so an installation that
/// lacks one was told only that its watcher could not be seen running.
const WATCHER_FILES: [&str; 2] = [car_config::names::HOST, car_config::names::LIBRARY];

/// The questions, for the archive at `root` and the installation home `home` (install.ps1's own reading of it).
pub fn ask(root: &Path, home: Option<&Path>) -> Answers {
    preflight(root, home, false)
}

pub(crate) fn preflight(root: &Path, home: Option<&Path>, update: bool) -> Answers {
    let core = root
        .join("payload")
        .join(car_config::names::APP_DIR)
        .join(car_config::names::APP_BIN)
        .join(format!("{PLUGIN_NAME}.exe"));
    // Another installation holds the lock: install.ps1 says so, and nothing is claimed beside it.
    if !core.is_file() || car_platform::homelock::install_in_progress() {
        return Answers::Unasked;
    }
    let installed = home.is_some_and(|home| home.join(car_config::names::APP_DIR).exists());
    // Before the claim: a home is not made for an archive that cannot watch.
    if let Some(why) = core.parent().and_then(watcher_file_refusal) {
        return Answers::Blocked(refusal(&why, installed));
    }
    claim(root, &core.to_string_lossy(), installed, update)
}

/// Exercise the new core even on update, but never create a removed home before the locked check.
fn claim(root: &Path, core: &str, installed: bool, update: bool) -> Answers {
    let query = if update {
        "verify-home"
    } else {
        "setup-answers"
    };
    let spawn = Spawn::new([core, query]).with_cwd(root).with_streams(
        Stream::Null,
        Stream::Piped,
        Stream::Null,
    );
    let output = match run_tree(&spawn, ANSWER_LIMIT) {
        Ok(Some(output)) => output,
        Ok(None) => return Answers::Unasked,
        Err(SpawnError::Os(error)) => {
            let code = match error.raw_os_error() {
                None if error.kind() == std::io::ErrorKind::NotFound => Some(2),
                code => code,
            };
            return Answers::Blocked(refusal(&start_refusal(core, code), installed));
        }
        Err(SpawnError::Timeout) => return Answers::Unasked,
    };
    let code = output.status.code().unwrap_or(crate::FAILED);
    let said = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = said.lines().collect();
    if code != EXIT_OK && lines.len() < 2 {
        return Answers::Blocked(refusal(&no_answer(core, code), installed));
    }
    if update && !installed {
        return Answers::Unasked;
    }
    match lines[..] {
        ["owned" | "claimed", home] if code == EXIT_OK && !home.is_empty() => {
            // The token beside the marker: where it cannot be written, there is no answer, and install.ps1 asks itself.
            let Ok(token) = car_platform::random::token_hex(16) else {
                return Answers::Unasked;
            };
            if std::fs::write(Path::new(home).join(TOKEN_FILE), &token).is_err() {
                return Answers::Unasked;
            }
            Answers::Claimed {
                home: home.to_owned(),
                core: core.to_owned(),
                token,
            }
        }
        // No Codex, not ours, or words this program does not know: install.ps1 asks, and refuses where it always did.
        _ => Answers::Unasked,
    }
}

/// `spawn` started in a job object of its own and read to its end within `limit`; None where it ran longer, could not
/// be put in the job or read. Either way nothing it started outlives this call: the job ends with it (review finding 4,
/// the `codex plugin --help` a core that was given up on had started).
fn run_tree(spawn: &Spawn, limit: Duration) -> Result<Option<std::process::Output>, SpawnError> {
    let suspended = spawn.clone().with_flags(spawn.flags() | CREATE_SUSPENDED);
    let mut child = SystemStarter.start_listed(&suspended)?;
    let Ok(tree) = own_tree(&mut child) else {
        return Ok(None);
    };
    if !matches!(child.wait_timeout(limit), Ok(Some(_))) {
        drop(tree);
        let _ = child.kill();
        return Ok(None);
    }
    let output = child.wait_with_output().ok();
    drop(tree);
    Ok(output)
}

/// `codex-auto-resume-setup.exe -Answers`: the answer for the one-file Setup, on standard output. Its code: 0, with
/// four lines where there is an answer and none where there is not; [`crate::FAILED`] with the sentence where the new core
/// did not run.
pub fn say_answers(root: &Path, home: Option<&Path>) -> i32 {
    let (lines, code) = match ask(root, home) {
        Answers::Claimed { home, core, token } => {
            (vec![ANSWERED.to_owned(), home, core, token], EXIT_OK)
        }
        Answers::Unasked => (Vec::new(), EXIT_OK),
        Answers::Blocked(lines) => (lines, crate::FAILED),
    };
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
    code
}

fn leaf(program: &str) -> &str {
    program.rsplit(['\\', '/']).next().unwrap_or(program)
}

/// Why `program` did not start, as install.ps1's Get-StartRefusal says it - the one text of tests/data/start_refusals.json,
/// which install.ps1, the bootstrap and the window are held to as well. `code` is Windows' own error; none is a start
/// that failed without one. "A security program" is certain only where Windows says so.
pub fn start_refusal(program: &str, code: Option<i32>) -> String {
    let name = leaf(program);
    match code {
        Some(code @ (225 | 226)) => {
            format!(
                "A security program on this PC stopped or removed {name} (Windows error {code})."
            )
        }
        Some(code @ (1260 | 4551)) => format!(
            "A security program on this PC, or a policy set on it, stopped or removed {name} (Windows error {code})."
        ),
        other => {
            let why = match other {
                Some(2 | 3) => "the file was there and is gone.".to_owned(),
                Some(5) => "Windows did not allow it to start (access denied).".to_owned(),
                None | Some(0) => "Windows could not start it.".to_owned(),
                Some(code) => format!("Windows could not start it (error {code})."),
            };
            may_have(name, &why)
        }
    }
}

/// A program that started and ended before it said a word of its answer (Get-NoAnswer).
pub fn no_answer(program: &str, code: i32) -> String {
    may_have(
        leaf(program),
        &format!("it ended without an answer (exit code {code})."),
    )
}

/// Why the archive's `bin` cannot give a watcher - a file of its is not there, empty, a folder or a link - or none
/// (Write-MissingWatcherFile's sentence).
fn watcher_file_refusal(bin: &Path) -> Option<String> {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    let whole = |name: &&str| {
        std::fs::symlink_metadata(bin.join(name)).is_ok_and(|found| {
            found.is_file() && found.len() > 0 && found.file_attributes() & REPARSE_POINT == 0
        })
    };
    let name = WATCHER_FILES.iter().find(|name| !whole(name))?;
    Some(may_have(
        name,
        "this installer came with it, and it is missing or not a whole file.",
    ))
}

fn may_have(name: &str, why: &str) -> String {
    format!("A security program on this PC may have stopped or removed {name}: {why}")
}

/// Write-StartRefusal's lines: the sentence, what it means here - nothing has moved yet - and where to read more.
fn refusal(why: &str, installed: bool) -> Vec<String> {
    let then = if installed {
        "Nothing was changed: the version installed here is as it was and goes on."
    } else {
        "Nothing was installed or changed."
    };
    vec![
        format!("  [x]  {why}"),
        format!("       {then}"),
        "       Nothing we build is signed, which some security programs take as a reason to stop it. Read more under"
            .to_owned(),
        concat!("       \"Code signing\" in docs/VERIFY.md: ", car_config::product_text!(project), "/blob/main/docs/VERIFY.md#code-signing")
            .to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    /// Review finding 4 (2026-12-21): a core given up on at the time limit ends with everything it started. The
    /// stand-in is a hidden cmd.exe that starts a child holding a file open and then waits far past the limit: once the
    /// limit has passed, nothing holds the file. Killing the one process left that child running (the file stayed held).
    #[test]
    fn a_core_given_up_on_ends_with_everything_it_started() {
        let folder =
            std::env::temp_dir().join(format!("car-v0628-answers-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let held = folder.join("held.txt");
        // Each word its own argument, so `start /b`, `>` and `&` reach cmd.exe as they are: a background ping whose output
        // goes to the file (it holds it open), and a foreground one that waits.
        let held_text = held.to_string_lossy().into_owned();
        let words = [
            "cmd.exe",
            "/d",
            "/c",
            "start",
            "/b",
            "ping",
            "-n",
            "120",
            "127.0.0.1",
            ">",
            &held_text,
            "&",
            "ping",
            "-n",
            "120",
            "127.0.0.1",
            ">",
            "nul",
        ];
        let spawn = super::Spawn::new(words).with_cwd(&folder).with_streams(
            super::Stream::Null,
            super::Stream::Piped,
            super::Stream::Null,
        );
        let given = std::time::Instant::now();
        let ran = super::run_tree(&spawn, super::Duration::from_secs(3)).expect("cmd.exe starts");
        assert!(ran.is_none(), "it ran past the limit");
        assert!(
            given.elapsed() < super::Duration::from_secs(60),
            "given up on at the limit"
        );
        assert!(held.is_file(), "the child had started");
        // Windows lets go of an ended process's files a moment after it ends.
        let free = (0..100).any(|_| {
            let gone = std::fs::remove_file(&held).is_ok();
            if !gone {
                std::thread::sleep(super::Duration::from_millis(100));
            }
            gone
        });
        let _ = std::fs::remove_dir_all(&folder);
        assert!(free, "a process the core started still holds its file");
    }

    use car_machine::json::{Value, from_str};

    use super::*;

    /// tests/data/start_refusals.json: the table every copy of the sentence is held to.
    fn table() -> Value {
        from_str(include_str!(
            "../../../../../tests/data/start_refusals.json"
        ))
        .expect("the table")
    }

    fn text(value: Option<&Value>) -> String {
        match value {
            Some(Value::Str(text)) => text.as_str().expect("text").to_owned(),
            other => panic!("no text: {other:?}"),
        }
    }

    #[test]
    fn every_refusal_is_the_one_text() {
        let Value::Object(table) = &table() else {
            panic!("an object")
        };
        let program = r"C:\scratch\app\bin\codex-auto-resume.exe";
        let Some(Value::Object(started)) = table.get("not_started") else {
            panic!("not_started")
        };
        let mut seen = 0;
        for (code, said) in started.iter() {
            let code = match code.as_str().expect("a key") {
                "none" => None,
                code => Some(code.parse().expect("a code")),
            };
            assert_eq!(start_refusal(program, code), text(Some(said)), "{code:?}");
            seen += 1;
        }
        assert!(seen >= 8, "the table has {seen} refusals");
        let Some(Value::Object(silent)) = table.get("no_answer") else {
            panic!("no_answer")
        };
        for (code, said) in silent.iter() {
            let code: i32 = code.as_str().expect("a key").parse().expect("a code");
            assert_eq!(no_answer(program, code), text(Some(said)), "{code}");
        }
        let bin = std::env::temp_dir().join(format!("car-came-with-{}", std::process::id()));
        std::fs::create_dir_all(&bin).expect("a scratch folder");
        for name in WATCHER_FILES {
            let said = text(table.get("came_with")).replace("codex-auto-resume.exe", name);
            let file = bin.join(name);
            assert_eq!(watcher_file_refusal(&bin), Some(said.clone()), "not there");
            std::fs::write(&file, b"").expect("an empty file");
            assert_eq!(watcher_file_refusal(&bin), Some(said.clone()), "empty");
            std::fs::remove_file(&file).expect("the file");
            std::fs::create_dir(&file).expect("a folder of its name");
            assert_eq!(watcher_file_refusal(&bin), Some(said), "a folder");
            std::fs::remove_dir(&file).expect("the folder");
            std::fs::write(&file, b"MZ").expect("the file");
        }
        assert_eq!(watcher_file_refusal(&bin), None);
        let _ = std::fs::remove_dir_all(&bin);
        let Some(Value::Array(more)) = table.get("more") else {
            panic!("more")
        };
        let more: Vec<String> = more.iter().map(|line| text(Some(line))).collect();
        for (installed, key) in [(false, "nothing_installed"), (true, "nothing_changed")] {
            let mut want = vec!["  [x]  why".to_owned(), text(table.get(key))];
            want.extend(more.iter().cloned());
            assert_eq!(refusal("why", installed), want);
        }
    }

    /// A run's token as setup-answers makes it: 32 lower-case hexadecimal digits.
    const RUN_DIGITS: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn an_answer_goes_on_in_three_variables_and_a_block_in_lines() {
        let claimed = Answers::Claimed {
            home: r"C:\scratch\home".into(),
            core: r"C:\scratch\core.exe".into(),
            token: RUN_DIGITS.into(),
        };
        assert_eq!(
            claimed.handed(),
            Ok(vec![
                (CLAIMED_HOME.into(), r"C:\scratch\home".into()),
                (CLAIMED_CORE.into(), r"C:\scratch\core.exe".into()),
                (CLAIMED_TOKEN.into(), RUN_DIGITS.into()),
            ])
        );
        assert_eq!(Answers::Unasked.handed(), Ok(Vec::new()));
        assert_eq!(
            Answers::Blocked(vec!["why".into()]).handed(),
            Err(vec!["why".to_owned()])
        );
        assert!(is_answer("codex_auto_resume_setup_claimed_HOME") && is_answer(CLAIMED_CORE));
        assert!(is_answer("Codex_Auto_Resume_Setup_Claimed_Token"));
        assert!(!is_answer(crate::PROGRESS_LINES));
    }
}
