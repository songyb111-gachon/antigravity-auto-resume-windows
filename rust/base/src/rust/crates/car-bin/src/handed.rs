//! The setup program's progress window during a handover (v0.6.27-beta.4, the maintainer's decision 5 of 2026-12-10; the
//! beta's live acceptance, finding 2), moved out of lib.rs as it was written (seat setupsmall): the window's line
//! ([`progress_argv`]), the installer run that hands it every line and keeps them in the setup log ([`run_handed`]), and
//! the pieces they share. [`crate::setup_main`] is its one caller.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

use car_platform::spawn::{Spawn, Stream, SystemStarter};

use crate::answers::is_answer;
use crate::{FAILED, Handover};

/// The archive's window program, at the payload's root beside app\ (BRIDGE.md section 1).
pub const WINDOW_PROGRAM: &str = car_config::names::SETTINGS;
/// The window program's switch for the setup's progress window (src/gui/InstallerFlow.cs, InstallerHandover.Switch).
pub const PROGRESS_SWITCH: &str = "--setup-progress";
/// This program's last line to the progress window: this and the installer's exit code (InstallerHandover.EndLine).
pub const PROGRESS_END: &str = car_config::names::SETUP_END;
/// The variable with which install.ps1 says how much of a step is done (`progress: <step> <done>/<total>`), set for
/// the installer where a window shows it (src/gui/InstallerFlow.cs, InstallerProgress.Variable): the bar moves on counts.
pub const PROGRESS_LINES: &str = car_config::names::ENV_PROGRESS_LINES;
/// What the Setup program's window alone says (src/setup/window/Setup.cs): that a person has just answered "Run at Windows
/// sign-in". This program asks nobody, so the installer never hears it from here (REV-INST-12).
pub const SIGN_IN_ANSWERED: &str = car_config::names::ENV_SETUP_SIGN_IN_ANSWERED;
/// How long the progress window may take to close itself after an install that ended well: it closes as its bar fills.
pub const WINDOW_CLOSES: std::time::Duration = std::time::Duration::from_secs(30);
/// How long a progress window that says the install did not finish is left for the person to read and close, before
/// this program ends it (that one process, by its own handle): nothing it started may outlive it, and v0.6.26's
/// Dashboard, which waits for this program, gives the whole update 20 minutes.
pub const WINDOW_READ: std::time::Duration = std::time::Duration::from_secs(300);

/// The progress window's line (v0.6.27-beta.4, the maintainer's decision 5 of 2026-12-10; the beta's live acceptance,
/// finding 2: during a handover the person saw no window of this program's): the archive's window program,
/// `<root>\payload\CodexAutoResumeSettings.exe`, with [`PROGRESS_SWITCH`] and the handover's mode. None for `-Silent`
/// (no person in front of it), without a mode, or where the archive carries no window program. Pure but for the one
/// file it looks for.
pub fn progress_argv(root: &Path, handover: &Handover) -> Option<Vec<String>> {
    if handover.silent {
        return None;
    }
    let mode = handover.mode.as_deref()?;
    let program = root.join("payload").join(WINDOW_PROGRAM);
    program.is_file().then(|| {
        vec![
            program.to_string_lossy().into_owned(),
            PROGRESS_SWITCH.to_owned(),
            mode.to_owned(),
        ]
    })
}

/// Whether `line` is one of install.ps1's counts for the window's bar (`progress: <step> <done>/<total>`), which the
/// window reads and the log leaves out, as the setup window has it (InstallerProgress.IsProgress). Pure.
pub fn is_progress_line(line: &str) -> bool {
    let Some(rest) = line.trim().strip_prefix("progress: ") else {
        return false;
    };
    let mut parts = rest.split(' ');
    let (Some(step), Some(count), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let Some((done, total)) = count.split_once('/') else {
        return false;
    };
    let whole = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    !step.is_empty()
        && step
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
        && whole(done)
        && whole(total)
        && matches!((done.parse::<u64>(), total.parse::<u64>()), (Ok(d), Ok(t)) if t > 0 && d <= t)
}

type Sink = Arc<Mutex<Option<std::fs::File>>>;
/// The lines for the progress window: a channel to a thread of its own that writes them, so a window that reads slowly
/// or not at all never holds the installer's output (and so the installer) back. None where no window is shown.
type Feed = Option<std::sync::mpsc::Sender<String>>;

/// Runs the installer (`argv`, in `folder`) with its two streams kept, line by line, in `log`, and - where `window`
/// names a progress window ([`progress_argv`]) - handed to that window as well, with [`PROGRESS_END`] and the code
/// last; its exit code, or [`FAILED`]. The window is waited for before this returns (`limits`: after a run that ended
/// well, otherwise - [`WINDOW_CLOSES`] and [`WINDOW_READ`] for the setup) and ended past that. A window that cannot be
/// started, or stops reading, costs the installation nothing: it goes on, logged as before.
pub fn run_handed(
    argv: Vec<String>,
    folder: &Path,
    log: &Path,
    window: Option<Vec<String>>,
    limits: (std::time::Duration, std::time::Duration),
) -> i32 {
    run_handed_after(|| Ok(Vec::new()), argv, folder, log, window, limits)
}

pub(crate) const UPDATE: &str = car_config::names::ENV_HANDOVER_UPDATE;

/// What is settled before the installer starts ([`crate::answers`]): the variables it is handed besides this program's
/// own, or the lines that end the run.
pub type Before = Result<Vec<(OsString, OsString)>, Vec<String>>;

/// [`run_handed`], with `before` asked once the progress window is up and before the installer starts. Where it answers
/// lines, they are the run's whole output - in the log and in the window, as the installer's own would be - the
/// installer is never started, and the run ends with [`FAILED`].
pub fn run_handed_after(
    before: impl FnOnce() -> Before,
    argv: Vec<String>,
    folder: &Path,
    log: &Path,
    window: Option<Vec<String>>,
    limits: (std::time::Duration, std::time::Duration),
) -> i32 {
    let sink: Sink = Arc::new(Mutex::new(std::fs::File::create(log).ok()));
    let mut shown = window.and_then(|line| {
        let started = SystemStarter.start_listed(&Spawn::new(line).with_cwd(folder).with_streams(
            Stream::Piped,
            Stream::Null,
            Stream::Null,
        ));
        match started {
            Ok(child) => Some(child),
            Err(error) => {
                keep(
                    &sink,
                    &format!("The progress window could not be started: {error}"),
                );
                None
            }
        }
    });
    let feed: Feed = shown
        .as_mut()
        .and_then(|child| child.stdin.take())
        .map(|pipe| {
            let (lines, read) = std::sync::mpsc::channel::<String>();
            // Ends with the channel, or where the window stops reading; never joined, so a window that hangs holds
            // nothing here but itself (ended below past its limit).
            std::thread::spawn(move || write_window(pipe, &read));
            lines
        });
    let code = match before() {
        Ok(handed) => run_logged(argv, folder, &sink, &feed, shown.is_some(), handed),
        Err(lines) => {
            for line in &lines {
                tell(&feed, line);
                keep(&sink, line);
            }
            FAILED
        }
    };
    if let Some(mut child) = shown {
        tell(&feed, &format!("{PROGRESS_END}{code}"));
        drop(feed);
        let limit = if code == 0 { limits.0 } else { limits.1 };
        if !matches!(child.wait_timeout(limit), Ok(Some(_))) {
            keep(&sink, "The progress window was still open; it was closed.");
            let _ = child.kill();
            let _ = child.wait_timeout(std::time::Duration::from_secs(5));
        }
    }
    code
}

/// Runs the installer with its two streams kept, line by line, in the log `sink` and handed to the window's `feed`;
/// its exit code, or [`FAILED`]. With `counted`, install.ps1 is asked for its counts ([`PROGRESS_LINES`]). `handed` is
/// what this program answered for the installer: an answer that was in this program's own environment is not one.
fn run_logged(
    argv: Vec<String>,
    folder: &Path,
    sink: &Sink,
    feed: &Feed,
    counted: bool,
    handed: Vec<(OsString, OsString)>,
) -> i32 {
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            !is_answer(&name)
                && !name.eq_ignore_ascii_case(UPDATE)
                && !name.eq_ignore_ascii_case(SIGN_IN_ANSWERED)
                && !(counted && name.eq_ignore_ascii_case(PROGRESS_LINES))
        })
        .collect();
    if counted {
        env.push((PROGRESS_LINES.into(), "1".into()));
    }
    env.extend(handed);
    let spawn = Spawn::new(argv)
        .with_env(env)
        .with_cwd(folder)
        .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let mut child = match SystemStarter.start_listed(&spawn) {
        Ok(child) => child,
        Err(error) => {
            keep(
                sink,
                &format!("The installer could not be started: {error}"),
            );
            return FAILED;
        }
    };
    let streams: Vec<Box<dyn Read + Send>> = [
        child
            .stdout
            .take()
            .map(|out| Box::new(out) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|err| Box::new(err) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    let readers: Vec<_> = streams
        .into_iter()
        .map(|stream| {
            let sink = Arc::clone(sink);
            let feed = feed.clone();
            std::thread::spawn(move || kept_lines(stream, &sink, &feed))
        })
        .collect();
    let code = child
        .wait()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(FAILED);
    for reader in readers {
        let _ = reader.join();
    }
    keep(sink, &format!("The installer ended with code {code}."));
    code
}

/// Each line of one of the installer's streams into the log and to the progress window (D15): a panic in the reading
/// ends that stream's logging quietly, and the setup still answers the installer's code. The window's counts
/// ([`is_progress_line`]) go to the window alone.
fn kept_lines(stream: Box<dyn Read + Send>, sink: &Sink, feed: &Feed) {
    let _ = car_machine::caught::catch(|| {
        for line in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches('\r');
            tell(feed, line);
            if !is_progress_line(line) {
                keep(sink, line);
            }
        }
    });
}

/// One line for the progress window, where one is shown: never waits.
fn tell(feed: &Feed, line: &str) {
    if let Some(lines) = feed {
        let _ = lines.send(line.to_owned());
    }
}

/// The progress window's writer: each line, UTF-8, until the channel ends (then the pipe closes, and the window reads
/// its end) or the window stops reading.
fn write_window(mut pipe: std::process::ChildStdin, read: &std::sync::mpsc::Receiver<String>) {
    let _ = car_machine::caught::catch(|| {
        for line in read.iter() {
            if writeln!(pipe, "{line}").is_err() || pipe.flush().is_err() {
                return;
            }
        }
    });
}

fn keep(sink: &Sink, line: &str) {
    if let Ok(mut guard) = sink.lock()
        && let Some(file) = guard.as_mut()
    {
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream that panics at its first read.
    struct Panicking;

    impl Read for Panicking {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("IndexError: a read that fails")
        }
    }

    /// D15: an installer stream whose reading panics ends its logging quietly, on a thread that joins clean.
    #[test]
    fn an_installer_stream_that_panics_ends_its_logging_quietly() {
        let sink: Sink = Arc::new(Mutex::new(None));
        let reader = std::thread::spawn(move || kept_lines(Box::new(Panicking), &sink, &None));
        assert!(reader.join().is_ok(), "the reader's panic was not caught");
    }
}
