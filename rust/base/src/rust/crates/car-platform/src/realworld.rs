//! The Rust lane's guards for the calls that reach the world outside a test (seat coreport2, in seat corefix's
//! pattern): a power action of this PC (`powerdown::act`: sleep, hibernate, shut down) and a window or program the
//! notification's buttons start (`handover::hand_over`, `SystemStarter::start_inheriting_nothing`: the Dashboard, the
//! advanced edition's chat); since seat guardfix also every start of a program of ours (below), this PC's Credential
//! Manager ([`NO_REAL_SECRETS`]: `credman::Windows`) and the network beyond 127.0.0.1 ([`NO_REAL_NETWORK`]:
//! `winhttp::send`, and the report's gh runner, which asks [`network_refused`]).
//!
//! A Python test stands in for these with patches (`tray.open_dashboard`, `subprocess.Popen`, `win.powerdown`), which a
//! Rust process the suite starts (tests/rustdiff/shim.py's car-core-stub) cannot see - as `winreg` was not seen on
//! 2026-11-29, when such a run wrote this PC's real protocol handler. So where [`NO_REAL_POWER`] or [`NO_REAL_LAUNCH`] is
//! set (to anything not empty) the call is refused, and where it names an absolute file, one line saying what would have
//! been done is appended to it:
//!
//! * `power\t<action>` - `act` answers false (as for a refused action), nothing is asked of Windows;
//! * `hand_over\t<exe>\t<page>\t<row>` - no window is asked to come forward (`hand_over` answers false: no window took
//!   it);
//! * `secret\t<read|write|delete>\t<target>` - the Credential Manager is not asked; the call answers
//!   [`SECRETS_REFUSED`] (the secret is never recorded);
//! * `network\t<what>` - nothing is sent or started; `winhttp::send` answers `Refused`, the gh runner an `OSError`;
//! * `start\t<command line>` - nothing is started. `SystemStarter::start_inheriting_nothing` (the Dashboard's and the
//!   chat's opener) answers as a started program with pid 0, as a test's `subprocess.Popen` stand-in answers;
//!   `SystemStarter::start_detached` (every start that outlives its caller: the watcher from `start-watcher`, the
//!   Dashboard's Start and setup, the Dashboard after setup, the launcher's child and relaunch, the link handler's
//!   core, MW's helper) and `SystemStarter::launch` (a card's link through explorer.exe) answer the refusal as an
//!   `OSError` ([`LAUNCH_REFUSED`]): no process can be answered in their place (seat guardfix, REVIEW-gate2 FIX 1).
//!
//! Not guarded, on purpose: `SystemStarter::start_listed` / `start_listed_guarded` and `Starter::run` - the helpers a
//! caller waits for or whose streams it holds (Codex's engine and app server, PowerShell, the MCP and hook launchers'
//! relay of the core, the setup's installer, car-legacy's start, the install test's double), which a Rust-lane test
//! must still be able to start (the real-engine guard keeps this PC's Codex out of them; the toast's PowerShell has its
//! own guard).
//!
//! `CAR_NO_POWER_ACTION` (powerdown's own switch, the suite's for every Rust process) still refuses on its own; this one
//! also records.

use std::io::Write;
use std::path::PathBuf;

/// The power-action guard: set, `powerdown::act` does nothing and records the action.
pub const NO_REAL_POWER: &str = include!("../../car-brand/src/product.in").env_car_no_real_power;
/// The launch guard: set, the Dashboard's hand-over and every start of a program of ours do nothing and are recorded.
pub const NO_REAL_LAUNCH: &str = include!("../../car-brand/src/product.in").env_car_no_real_launch;
/// The text of the `OSError` a start refused by [`NO_REAL_LAUNCH`] answers.
pub const LAUNCH_REFUSED: &str =
    "refused: CAR_NO_REAL_LAUNCH is set, so no program of ours is started here";

/// The secrets guard (seat guardfix, REVIEW-gate2 FIX 3): set, `credman::Windows` reads, writes and deletes nothing in
/// this PC's Credential Manager - whose targets are not per home, so a scratch home's secret would be the installed
/// advanced edition's - and records `secret\t<read|write|delete>\t<target>` (never the secret).
pub const NO_REAL_SECRETS: &str =
    include!("../../car-brand/src/product.in").env_car_no_real_secrets;
/// The network guard (seat guardfix, REVIEW-gate2 FIX 3): set, `winhttp::send` reaches no address but 127.0.0.1 (a
/// test's own loopback server), and the report's gh runner (`gh`, Codex's own sign-in and sign-out) starts
/// nothing; each recorded as `network\t<what>` (the scheme and host, or the program's file name and first word - never
/// a path, a query or a body, which can hold a token).
pub const NO_REAL_NETWORK: &str =
    include!("../../car-brand/src/product.in").env_car_no_real_network;
/// The text a secret refused by [`NO_REAL_SECRETS`] answers.
pub const SECRETS_REFUSED: &str = "refused: CAR_NO_REAL_SECRETS is set";

/// Whether `variable` is set here; where it names an absolute file, `line` is appended to it.
fn refused(variable: &str, line: &str) -> bool {
    let Some(record) = std::env::var_os(variable).filter(|value| !value.is_empty()) else {
        return false;
    };
    let record = PathBuf::from(record);
    if record.is_absolute()
        && let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&record)
    {
        let _ = file.write_all(format!("{line}\n").as_bytes());
    }
    true
}

/// Whether a power action is refused here (and recorded).
pub fn power_refused(action: &str) -> bool {
    refused(NO_REAL_POWER, &format!("power\t{action}"))
}

/// Whether asking an open window of `exe` to come forward is refused here (and recorded).
pub fn hand_over_refused(exe: &str, page: Option<&str>, row: Option<&str>) -> bool {
    refused(
        NO_REAL_LAUNCH,
        &format!(
            "hand_over\t{exe}\t{}\t{}",
            page.unwrap_or(""),
            row.unwrap_or("")
        ),
    )
}

/// Whether starting `argv` (a window of ours) is refused here (and recorded).
pub fn launch_refused(argv: &[String]) -> bool {
    refused(
        NO_REAL_LAUNCH,
        &format!("start\t{}", crate::cmdline::list2cmdline(argv)),
    )
}

/// Whether the Credential Manager's `op` (`read`, `write`, `delete`) on `target` is refused here (and recorded).
pub fn secret_refused(op: &str, target: &str) -> bool {
    refused(NO_REAL_SECRETS, &format!("secret\t{op}\t{target}"))
}

/// Whether reaching the network for `what` is refused here (and recorded): `what` names no path, query or body.
pub fn network_refused(what: &str) -> bool {
    refused(NO_REAL_NETWORK, &format!("network\t{what}"))
}

/// The process guard (seat guardfix, after seat coreharness round 3): set, `kernel`'s process lookups that discovery,
/// the pairing and the doctor use (`processes_named`, `running_images`, `process_identity`, `process_image`) never read
/// this PC's processes - a test's stand-ins for the process list are Python patches the stub cannot see, and the doctor
/// read the maintainer's open ChatGPT app - but answer from the stand-in list the variable names: a file of one process a
/// line, `pid\tparent\tname\tpath\tcreated\tfamily` (an empty field is none), then `\tother account` where it is not
/// this account's; or nothing at all where it names no such file ("1").
pub const NO_REAL_PROCESSES: &str =
    include!("../../car-brand/src/product.in").env_car_no_real_processes;

/// One process of the stand-in list ([`NO_REAL_PROCESSES`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandInProcess {
    pub pid: u32,
    pub parent: u32,
    /// The program's file name, as Toolhelp gives it.
    pub name: String,
    pub path: Option<String>,
    pub created: Option<u64>,
    pub family: Option<String>,
    /// Whether it runs as this account.
    pub ours: bool,
}

/// The stand-in process list where [`NO_REAL_PROCESSES`] is set (empty where it names no readable file, and a line
/// that is not one process is skipped); None where it is not set: the real lookups answer.
pub fn stand_in_processes() -> Option<Vec<StandInProcess>> {
    let named = std::env::var_os(NO_REAL_PROCESSES).filter(|value| !value.is_empty())?;
    let path = PathBuf::from(named);
    let text = if path.is_absolute() {
        std::fs::read_to_string(&path).unwrap_or_default()
    } else {
        String::new()
    };
    let field = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|each| !each.is_empty())
            .map(str::to_owned)
    };
    Some(
        text.lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let pid = parts.next()?.trim().parse().ok()?;
                let parent = parts.next()?.trim().parse().ok()?;
                let name = field(parts.next())?;
                let path = field(parts.next());
                let created = field(parts.next()).and_then(|each| each.parse().ok());
                let family = field(parts.next());
                let ours = field(parts.next()).as_deref() != Some("other account");
                Some(StandInProcess {
                    pid,
                    parent,
                    name,
                    path,
                    created,
                    family,
                    ours,
                })
            })
            .collect(),
    )
}
