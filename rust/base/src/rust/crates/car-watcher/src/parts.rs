//! What the watcher needs from the app besides what car-control asks ([`car_control::parts::Parts`]): the engine, the
//! readers of the check and of Rescan, and what a command line looks at. One object answers all of it; Codex's is
//! [`codex::CodexParts`], and a program for another app hands its own in where it starts ([`crate::api::Watcher::start_app`],
//! car-bin `roles::main_for_app`).
//!
//! What a product has no notion of is refused by name ([`not_offered`]), never answered with "nothing found".

use std::path::Path;
use std::sync::Arc;

use car_control::Control;
use car_control::host::{Host, Judge, Raised};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

use crate::app::EngineMaker;
use crate::cliengine::{Found, Pairing, Refusal};
use crate::fail::{Fault, Res};

pub mod codex;

/// Named here so that a program which supplies parts needs no other crate for it.
pub use car_engine::Source as EngineSource;

/// When one data folder of the app was last written to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Written {
    pub state_written: Option<f64>,
    pub history_written: Option<f64>,
}

/// Why a reader brought nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The app has not made its history yet: read, and holding nothing.
    NotYet,
    /// It could not be read, so what it holds is unknown.
    Failed,
}

/// One data folder of the app, as Diagnostics' check and Rescan read it. Read only.
pub trait HomeReader {
    fn home(&self) -> &str;
    fn written(&self) -> Result<Written, Unread>;
    /// Conversations that run elsewhere and leave nothing here; None where the app does not say.
    fn cloud_tasks(&self) -> Option<i64>;
    /// `{"passed", "more", "unchecked"}`: the latest turn of each conversation, newest first, at most `newest`, and why
    /// each is not taken up. `deadline` is on [`car_control::parts::shared::reader_clock`].
    fn passed_over(
        &self,
        since: f64,
        before: f64,
        newest: usize,
        deadline: f64,
    ) -> Result<Map, Unread>;
    /// What the records hold after `turn`, in the words of [`car_control::parts::evidence`].
    fn rescan_evidence(&self, thread: &str, turn: &str) -> &'static str;
}

/// The App a command line builds, as the questions about its engine need it.
pub struct CommandApp<'a> {
    pub project_root: &'a str,
    pub state_dir: &'a Path,
    pub chains_file: &'a str,
    /// The engine the command line or Settings name.
    pub engine: Option<&'a str>,
    pub home: &'a str,
}

/// Product-specific probes and renderings. A compatibility result is already
/// read, so wording cannot repeat an import or substitute another live check.
#[derive(Clone, Copy)]
pub enum Report<'a> {
    Status,
    Doctor,
    CreditSafety,
    Compatibility(&'a Value),
    Import(&'a Value),
}

/// Display lines in order. Only the doctor uses the second field, as a problem.
pub type Lines = Vec<(String, Option<String>)>;

/// What `status`, `doctor` and the installer ask about the app's engine. Lines to log come back in order.
pub trait CommandLine {
    /// None uses the normal probe. Doctor covers the first four checks.
    /// CreditSafety replaces the history check when Doctor already read history.
    fn lines(&self, _app: &CommandApp<'_>, _report: Report<'_>) -> Option<Lines> {
        None
    }
    fn backend(
        &self,
        app: &CommandApp<'_>,
        plug: &Guarded,
    ) -> (Result<Found, Refusal>, Vec<String>);
    fn paired(
        &self,
        app: &CommandApp<'_>,
        plug: &Guarded,
        backend: &Found,
    ) -> (Pairing, Vec<String>);
    /// Whether the history was read, else the class of what stopped it (`HistoryNotYet` where there is none yet).
    fn history(&self, app: &CommandApp<'_>, since: f64) -> Result<(), String>;
    fn engine_word(&self, app: &CommandApp<'_>, version: &str, app_server: bool) -> Option<String>;
    fn on_app_server(&self) -> bool;
    fn official_engine(&self, path: &str) -> (bool, String);
    fn live_view(&self, app: &CommandApp<'_>, engine: &str) -> Result<Value, String>;
}

/// One product's answers, for the whole program.
pub trait AppParts: car_control::parts::Parts {
    /// None follows app presence. Some(None) means the product cannot tell yet.
    fn history_expected(&self) -> Option<Option<bool>> {
        None
    }
    /// The engine join of one watcher.
    fn maker(&self) -> Box<dyn EngineMaker>;
    /// Current record key and any aliases proven to belong to this folder. No proof means no match.
    fn primary_record_keys(&self, home: &str) -> Vec<String> {
        self.record_keys(home, true).unwrap_or_default()
    }
    /// Isolate unreadable folders and report an incomplete search as unknown.
    fn partial_checkup(&self) -> bool {
        false
    }
    fn home_reader(
        &self,
        host: &Arc<dyn Host>,
        chains_file: &str,
        home: &str,
    ) -> Res<Box<dyn HomeReader>>;
    /// What an engine that only reads is made over (the check's and Rescan's; it can send nothing).
    fn source(
        &self,
        host: &Arc<dyn Host>,
        chains_file: &str,
        home: &str,
    ) -> Res<Box<dyn car_engine::Source>>;
    /// The product's own rules for Rescan: what still stands of each waiting record. `None`: an engine over [`Self::source`]
    /// and [`HomeReader::rescan_evidence`] judges. A record is retired only on proof; what cannot be read leaves it waiting.
    fn rescan_judge(
        &self,
        _control: &Control,
        _now: f64,
    ) -> Option<Result<Box<dyn Judge>, Raised>> {
        None
    }
    /// None: a command line has no engine to look for, and says so.
    fn commands(&self) -> Option<&dyn CommandLine>;
    /// Whether setup finds the app here. False leaves the installation unmade.
    fn setup_finds_app(&self) -> bool;
}

/// The stock program and DLL both supply Codex parts. A renamed build needs its own join.
pub fn accepts(parts: &dyn AppParts) -> bool {
    let stock = car_control::parts::codex::APP;
    car_config::names::ID == stock || parts.app() != stock
}

/// The refusal for a question a product cannot be asked.
pub fn not_offered(what: &str) -> Fault {
    Fault::named(
        "NotImplementedError",
        format!("{what} is not offered for this app"),
    )
}
