//! The one program the relay starts. It is an argument: nothing here looks for one.
use crate::clock::Clock;
use app_antigravity::relay::{
    SEND_TIMEOUT,
    worker::{ChildEnd, Launch},
};
use std::ffi::OsString;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LOOK: Duration = Duration::from_millis(20);
/// How long a child that was told to end is waited for. It decides nothing any more.
const ENDING: Duration = Duration::from_secs(5);

/// The program that hands a message to the app, and the arguments before the relay's own.
#[derive(Clone, Debug)]
pub struct Launcher {
    program: PathBuf,
    arguments: Vec<OsString>,
}
impl Launcher {
    /// `None` for a program that is no full path to an `.exe`: a short name is looked for in folders others can write to, and a
    /// batch file goes through `cmd.exe`, which would read the message for commands.
    pub fn new(program: PathBuf, arguments: Vec<OsString>) -> Option<Self> {
        let is_exe = program
            .extension()
            .is_some_and(|end| end.eq_ignore_ascii_case("exe"));
        (program.is_absolute() && is_exe).then_some(Self { program, arguments })
    }

    /// Start it, with no window and nothing to read from or write to. `None` where Windows refused: then none was started.
    pub(super) fn start(&self, launch: &Launch) -> Option<Child> {
        Command::new(&self.program)
            .args(&self.arguments)
            .args(launch.arguments())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .ok()
    }
}

/// Exit codes are unsigned on Windows and in the published answers.
fn code(status: ExitStatus) -> ChildEnd {
    status.code().map_or(ChildEnd::Lost, |code| {
        ChildEnd::Exited(i64::from(code.cast_unsigned()))
    })
}

/// Wait for its end, no longer than `SEND_TIMEOUT` on the steady clock, and end it then.
pub(super) fn wait(child: &mut Child, clock: &dyn Clock) -> ChildEnd {
    let begun = clock.steady();
    let waited = |least: Duration| clock.steady().saturating_sub(begun) >= least;
    let longest = Duration::from_secs_f64(SEND_TIMEOUT);
    loop {
        // Asked before the look: a child that ended while the PC slept has ended, however late it is seen.
        let over = waited(longest);
        match child.try_wait() {
            Ok(Some(status)) => return code(status),
            Err(_) => return ChildEnd::Lost,
            Ok(None) if over => break,
            Ok(None) => clock.sleep(LOOK),
        }
    }
    let _ = child.kill();
    while !waited(longest + ENDING) && !matches!(child.try_wait(), Ok(Some(_)) | Err(_)) {
        clock.sleep(LOOK);
    }
    ChildEnd::TimedOut
}
