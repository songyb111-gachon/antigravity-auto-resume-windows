//! `control/codexstart.py` (seat S7.3a2): Start-with-Codex through WMI, the advanced edition's route at P9.
//!
//! Codex runs each plugin's MCP server inside a job object with KILL_ON_JOB_CLOSE and no breakaway (measured, MW), so
//! a watcher the server starts plainly dies with it. This capability's route asks WMI's Win32_Process.Create to start
//! the watcher, whose parent becomes WmiPrvSE - outside the job. Core builds the command line and calls the route once
//! (`capabilities::codexstart`); this runs one constant PowerShell script through car-platform's `pwsh` (values in environment variables,
//! PowerShell by its System32 path, CREATE_NO_WINDOW) and reads back the created watcher's pid. Nothing here builds a
//! command line, sends, claims or touches a setting.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use car_machine::json::{Int, Map, Str, Value};

/// The WMI create, as a constant `pwsh.run` script (the tag's `_WMI_CREATE`, byte for byte).
pub const WMI_CREATE: &str = concat!(
    r"
$cmd = $env:",
    car_config::product_text!(env_arg),
    r"WMI_COMMAND
$pidfile = $env:",
    car_config::product_text!(env_arg),
    r"WMI_PIDFILE
$startup = New-CimInstance -Namespace root/cimv2 -ClassName Win32_ProcessStartup -ClientOnly -Property @{ ShowWindow = [uint16]0 }
$r = Invoke-CimMethod -Namespace root/cimv2 -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = $cmd; ProcessStartupInformation = $startup }
if ($null -eq $r) { exit 4 }
if ($r.ReturnValue -ne 0) { exit (100 + [int]$r.ReturnValue) }
[System.IO.File]::WriteAllText($pidfile, [string]$r.ProcessId)
exit 0
"
);
pub const TIMEOUT_SECONDS: f64 = 30.0;

/// How the route runs PowerShell (`pwsh.run`'s shape): the exit code, or why there was none.
pub type Runner = Arc<
    dyn Fn(&str, &[(&str, Option<&str>)], Duration) -> Result<i32, car_platform::pwsh::RunError>
        + Send
        + Sync,
>;

/// The one create of the route, without what core is told of it (`capabilities::codexstart`).
#[derive(Clone)]
pub struct Create {
    pub runner: Runner,
    pub available: Arc<dyn Fn() -> bool + Send + Sync>,
}

fn code(value: Value) -> Value {
    let mut map = Map::new();
    map.insert(Str::new("code"), value);
    Value::Object(map)
}

fn word(text: &str) -> Value {
    Value::Str(Str::new(text))
}

/// An OSError's class as Python names it.
fn os_class(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::NotFound => "FileNotFoundError",
        std::io::ErrorKind::PermissionDenied => "PermissionError",
        std::io::ErrorKind::AlreadyExists => "FileExistsError",
        std::io::ErrorKind::IsADirectory => "IsADirectoryError",
        _ => "OSError",
    }
}

/// `tempfile.mkstemp(prefix="car-swc-")`: a new empty file in the temporary folder.
fn mkstemp() -> Result<PathBuf, std::io::Error> {
    let folder = std::env::temp_dir();
    let mut last = None;
    for _ in 0..100 {
        let name = format!(
            "car-swc-{}",
            car_platform::random::token_hex(4).map_err(|_| std::io::Error::other("no random"))?
        );
        let path = folder.join(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => last = Some(error),
            Err(error) => return Err(error),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

impl Create {
    /// `start(command)`: the WMI create for `command`, and the created pid or why it failed. Never raises.
    pub fn run(&self, command: &str) -> Value {
        if !(self.available)() {
            return code(word("no_powershell"));
        }
        let pidfile = match mkstemp() {
            Ok(path) => path,
            Err(error) => return code(word(os_class(&error))),
        };
        let found = self.create(command, &pidfile);
        let _ = std::fs::remove_file(&pidfile);
        found
    }

    fn create(&self, command: &str, pidfile: &Path) -> Value {
        use car_platform::pwsh::RunError;
        use car_platform::spawn::SpawnError;
        let file = pidfile.to_string_lossy().into_owned();
        let ran = (self.runner)(
            WMI_CREATE,
            &[("WMI_COMMAND", Some(command)), ("WMI_PIDFILE", Some(&file))],
            Duration::from_secs_f64(TIMEOUT_SECONDS),
        );
        let exit = match ran {
            Ok(exit) => exit,
            Err(RunError::Spawn(SpawnError::Timeout)) => {
                let mut map = Map::new();
                map.insert(Str::new("uncertain"), word("timeout"));
                return Value::Object(map);
            }
            Err(RunError::Spawn(SpawnError::Os(error))) => return code(word(os_class(&error))),
            Err(RunError::PowerShell(_)) => return code(word("PowerShellError")),
        };
        if exit != 0 {
            return code(Value::Int(Int::from(i64::from(exit))));
        }
        let pid = std::fs::read(pidfile)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| python_int(&text));
        match pid {
            Some(pid) => {
                let mut map = Map::new();
                map.insert(Str::new("pid"), Value::Int(Int::from(pid)));
                Value::Object(map)
            }
            None => code(word("no_pid")),
        }
    }
}

/// `int(text.strip())` of a pid file: an optional sign, digits (underscores between them), whitespace around.
fn python_int(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    let (sign, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
        || !digits.chars().all(|c| c.is_ascii_digit() || c == '_')
    {
        return None;
    }
    digits
        .replace('_', "")
        .parse::<i64>()
        .ok()
        .map(|n| sign * n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(exit: Result<i32, &'static str>, pid: Option<&'static str>, here: bool) -> Create {
        let runner: Runner = Arc::new(move |script, values, timeout| {
            assert_eq!(script, WMI_CREATE);
            assert_eq!(timeout, Duration::from_secs_f64(TIMEOUT_SECONDS));
            let file = values
                .iter()
                .find(|(name, _)| *name == "WMI_PIDFILE")
                .and_then(|(_, value)| *value)
                .map(PathBuf::from);
            if let (Some(file), Some(pid)) = (file, pid) {
                std::fs::write(file, pid).ok();
            }
            match exit {
                Ok(code) => Ok(code),
                Err("timeout") => Err(car_platform::pwsh::RunError::Spawn(
                    car_platform::spawn::SpawnError::Timeout,
                )),
                Err(_) => Err(car_platform::pwsh::RunError::PowerShell(
                    car_platform::pwsh::PowerShellError("refused"),
                )),
            }
        });
        Create {
            runner,
            available: Arc::new(move || here),
        }
    }

    fn one(key: &str, value: Value) -> Value {
        let mut map = Map::new();
        map.insert(Str::new(key), value);
        Value::Object(map)
    }

    #[test]
    fn the_script_is_the_tags_byte_for_byte() {
        let source =
            include_str!("../../../../../src/codex_auto_resume_advanced/control/codexstart.py");
        let start = source.find("_WMI_CREATE = r\"\"\"").map(|at| at + 18);
        let script =
            start.and_then(|at| source[at..].find("\"\"\"").map(|end| &source[at..at + end]));
        assert_eq!(
            script.map(|text| text.replace("\r\n", "\n")),
            Some(WMI_CREATE.to_owned())
        );
    }

    #[test]
    fn each_outcome_is_the_tags_word() {
        assert_eq!(
            route(Ok(0), Some(" 7321\n"), true).run("cmd"),
            one("pid", Value::Int(Int::from(7321)))
        );
        assert_eq!(
            route(Ok(121), None, true).run("cmd"),
            one("code", Value::Int(Int::from(121)))
        );
        assert_eq!(
            route(Ok(0), Some("x"), true).run("cmd"),
            one("code", word("no_pid"))
        );
        assert_eq!(
            route(Ok(0), None, true).run("cmd"),
            one("code", word("no_pid"))
        );
        assert_eq!(
            route(Ok(0), Some("1"), false).run("cmd"),
            one("code", word("no_powershell"))
        );
        assert_eq!(
            route(Err("timeout"), None, true).run("cmd"),
            one("uncertain", word("timeout"))
        );
        assert_eq!(
            route(Err("refused"), None, true).run("cmd"),
            one("code", word("PowerShellError"))
        );
    }

    #[test]
    fn a_pid_reads_as_python_int_reads_it() {
        assert_eq!(python_int(" +12 "), Some(12));
        assert_eq!(python_int("1_000"), Some(1000));
        assert_eq!(python_int("_1"), None);
        assert_eq!(python_int(""), None);
        assert_eq!(python_int("1.0"), None);
    }
}
