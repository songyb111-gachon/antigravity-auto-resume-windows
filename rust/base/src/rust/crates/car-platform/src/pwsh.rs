//! Run a fixed Windows PowerShell script, with values passed beside it rather than in it (`pwsh.py`).
//!
//! The reasons are the reference's, and they stand: a value never becomes script text (PowerShell's tokenizer treats
//! four more characters as single quotes, which made a project folder's name a code injection); each travels as an
//! environment variable of the child, the script reads it with `$env:NAME`; and the script itself is the one
//! argument after `-Command`, quoted by `list2cmdline` - never as base64 behind an encoded-command switch (issue
//! #65). The child always has `CREATE_NO_WINDOW` (`spawn`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::spawn::{Spawn, SpawnError, Starter, Stream};

/// Namespaced so a value can never collide with, or be mistaken for, a real setting.
pub const PREFIX: &str = include!("../../car-brand/src/product.in").env_arg;
/// Windows limits an environment variable to 32,767 characters; a value near it is a bug, refused rather than cut.
pub const MAX_VALUE: usize = 16000;

/// A static reason only - never a transcript, never a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerShellError(pub &'static str);

impl std::fmt::Display for PowerShellError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for PowerShellError {}

/// `[A-Z][A-Z0-9_]{0,40}\Z`.
fn valid_name(name: &str) -> bool {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) if first.is_ascii_uppercase() => {}
        _ => return false,
    }
    let rest: Vec<char> = characters.collect();
    rest.len() <= 40
        && rest
            .iter()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
}

/// The in-box Windows PowerShell, by absolute path, never whatever is on PATH.
pub fn executable() -> Option<PathBuf> {
    let root = std::env::var("SystemRoot")
        .ok()
        .filter(|value| !value.is_empty())?;
    let path = under(root);
    path.is_file().then_some(path)
}

/// Windows PowerShell 5.1 under the Windows folder `root`: the one place its path is spelled (STANDARDS F6). Each
/// caller names the folder as its reference read it (this module's [`executable`], the Apps entry's uninstall command,
/// the setup program, the compatibility refresh); none looks on PATH.
pub fn under(root: impl AsRef<Path>) -> PathBuf {
    root.as_ref()
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe")
}

/// The child's environment: ours, minus every argument variable a parent set, plus one variable per value.
pub fn environment(
    values: &[(&str, Option<&str>)],
) -> Result<Vec<(OsString, OsString)>, PowerShellError> {
    let mut child: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.to_string_lossy().to_uppercase().starts_with(PREFIX))
        .collect();
    for (name, value) in values {
        if !valid_name(name) {
            return Err(PowerShellError("invalid argument name"));
        }
        let text = value.unwrap_or("");
        if text.contains('\0') {
            return Err(PowerShellError("an argument contains a NUL character"));
        }
        if text.chars().count() > MAX_VALUE {
            return Err(PowerShellError("an argument is too long"));
        }
        child.push((
            OsString::from(format!("{PREFIX}{name}")),
            OsString::from(text),
        ));
    }
    Ok(child)
}

/// How a fixed script refers to a value: `$env:CODEX_AUTO_RESUME_ARG_NAME`.
pub fn reference(name: &str) -> Result<String, PowerShellError> {
    if !valid_name(name) {
        return Err(PowerShellError("invalid argument name"));
    }
    Ok(format!("$env:{PREFIX}{name}"))
}

/// What a PowerShell line runs, after its switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Run<'a> {
    /// A constant script, whole, as the one argument after `-Command` (values travel in the environment).
    Command(&'a str),
    /// A script file this product ships, by its path, and that script's own arguments: `-ExecutionPolicy Bypass -File
    /// <path> <arguments>`.
    File(&'a str, &'a [&'a str]),
}

/// The switches a line has besides `-NoProfile`, which every line has: each where its caller's reference had it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Switches {
    /// `-NoLogo`.
    pub no_logo: bool,
    /// `-NonInteractive`.
    pub non_interactive: bool,
}

/// Every PowerShell command line the product builds - the one builder (STANDARDS F6): `shell` by its full path, then
/// `-NoLogo` where asked, `-NoProfile`, `-NonInteractive` where asked, and what it runs. The script, or the script
/// file's path, goes on as one argument, untouched; nothing here is ever encoded (issue #65).
pub fn argv(shell: &str, switches: Switches, run: Run<'_>) -> Vec<String> {
    let mut line = vec![shell.to_owned()];
    if switches.no_logo {
        line.push("-NoLogo".to_owned());
    }
    line.push("-NoProfile".to_owned());
    if switches.non_interactive {
        line.push("-NonInteractive".to_owned());
    }
    match run {
        Run::Command(script) => {
            line.push("-Command".to_owned());
            line.push(script.to_owned());
        }
        Run::File(path, arguments) => {
            line.extend(["-ExecutionPolicy", "Bypass", "-File"].map(str::to_owned));
            line.push(path.to_owned());
            line.extend(arguments.iter().map(|each| (*each).to_owned()));
        }
    }
    line
}

/// Recognise the full file invocation or its old short form without the profile and policy options.
pub(crate) fn matches_file(words: &[String], file: &str, arguments: &[&str]) -> bool {
    let Some(shell) = words.first() else {
        return false;
    };
    let switches = Switches {
        no_logo: true,
        non_interactive: false,
    };
    let full = argv(shell, switches, Run::File(file, arguments));
    words == full || (words.get(..2) == full.get(..2) && words.get(2..) == full.get(5..))
}

/// The argv that runs the constant `script`: the script whole, as the one argument after `-Command`.
pub fn script_argv(shell: &str, script: &str) -> Vec<String> {
    let switches = Switches {
        no_logo: false,
        non_interactive: true,
    };
    argv(shell, switches, Run::Command(script))
}

/// What `run` can fail with.
#[derive(Debug)]
pub enum RunError {
    PowerShell(PowerShellError),
    Spawn(SpawnError),
}

impl From<PowerShellError> for RunError {
    fn from(error: PowerShellError) -> Self {
        RunError::PowerShell(error)
    }
}

impl From<SpawnError> for RunError {
    fn from(error: SpawnError) -> Self {
        RunError::Spawn(error)
    }
}

/// The Rust lane's toast guard (seat corefix): where this is set, a toast script is never started. The Python lane has
/// tests/no_real_toast.py, which stands in front of `subprocess.run`; a Rust process the suite starts
/// (tests/rustdiff/shim.py's car-core-stub) has no such seam, so the shim sets this to a file of its own, and each
/// refused toast is one line appended to it, which the shim hands to no_real_toast: the test that reached it fails.
pub const NO_REAL_TOAST: &str = include!("../../car-brand/src/product.in").env_car_no_real_toast;
/// What every toast script says (`notify::SCRIPT`), and nothing else the product runs does (no_real_toast's TOAST_MARK).
pub const TOAST_MARK: &str = "CreateToastNotifier";

/// Whether [`NO_REAL_TOAST`] refuses `script` here, the attempt recorded where the variable names an absolute file.
fn toast_refused(script: &str) -> bool {
    let Some(record) = std::env::var_os(NO_REAL_TOAST).filter(|value| !value.is_empty()) else {
        return false;
    };
    if !script.contains(TOAST_MARK) {
        return false;
    }
    let record = PathBuf::from(record);
    if record.is_absolute() {
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&record)
        {
            let _ = file.write_all(b"toast\n");
        }
    }
    true
}

/// Run `script` with `values` available as environment variables; its exit code. `script` must be a constant: it is
/// the caller's code, not data.
pub fn run(
    starter: &dyn Starter,
    script: &str,
    values: &[(&str, Option<&str>)],
    timeout: Duration,
) -> Result<i32, RunError> {
    if toast_refused(script) {
        return Err(RunError::PowerShell(PowerShellError(
            "a real toast is refused here",
        )));
    }
    let shell = executable().ok_or(PowerShellError("PowerShell is unavailable"))?;
    let spawn = Spawn::new(script_argv(&shell.to_string_lossy(), script))
        .with_env(environment(values)?)
        .with_streams(Stream::Null, Stream::Null, Stream::Null);
    Ok(starter.run(&spawn, timeout)?)
}
