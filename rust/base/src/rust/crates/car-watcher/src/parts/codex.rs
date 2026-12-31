//! Codex's answers ([`AppParts`]): the engine join ([`crate::join::Joined`]), car-codex's reader and [`crate::cliengine`],
//! asked as the watcher always asked them.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use car_codex::source::LocalSource;
use car_control::host::Host;
use car_control::parts::codex::{APP, CodexParts};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;

use super::{AppParts, CommandApp, CommandLine, HomeReader, Unread, Written, not_offered};
use crate::app::EngineMaker;
use crate::cliengine::{self, Found, Pairing, Refusal};
use crate::fail::{Fault, Res};

/// Codex's parts, which every program has unless it hands in another app's.
pub fn parts() -> Arc<dyn AppParts> {
    Arc::new(CodexParts)
}

/// The App Server reader's own lines go to the process's log. Only a sink is kept: nothing is asked of Codex.
pub fn set_log(sink: crate::api::LogLine) {
    car_codex::appserver::set_log(sink);
}

/// The sizes of what Codex's readers keep, for the memory test.
#[cfg(feature = "soak-probe")]
pub fn probe_sizes() -> Vec<(&'static str, usize)> {
    let mut sizes: Vec<_> = car_codex::rollout::probe_sizes().into_iter().collect();
    sizes.push(("chain_memories", car_codex::chains::probe_memories()));
    sizes
}

/// The watcher's split ids, read only (`chain_memory(split_chains_file, writable=False)`). Where the host stands for
/// another app this refuses: a program that forgot to hand its parts on must not end up in Codex's files.
fn reader(host: &Arc<dyn Host>, chains_file: &str, home: &str) -> Res<LocalSource> {
    if host.parts().app() != APP {
        return Err(not_offered("Codex's reader"));
    }
    let chains = car_codex::chains::memory(Some(Path::new(chains_file)), false);
    LocalSource::new(host.os(), home, Some(chains))
        .map_err(|error| Fault::named(error.class(), error.message()))
}

fn unread(error: car_codex::errors::Error) -> Unread {
    if error.is_history_not_yet() {
        Unread::NotYet
    } else {
        Unread::Failed
    }
}

impl HomeReader for LocalSource {
    fn home(&self) -> &str {
        &self.home
    }
    fn written(&self) -> Result<Written, Unread> {
        let found = LocalSource::written(self).map_err(unread)?;
        Ok(Written {
            state_written: found.state_written,
            history_written: found.history_written,
        })
    }
    fn cloud_tasks(&self) -> Option<i64> {
        LocalSource::cloud_tasks(self)
    }
    fn passed_over(
        &self,
        since: f64,
        before: f64,
        newest: usize,
        deadline: f64,
    ) -> Result<Map, Unread> {
        LocalSource::passed_over(
            self,
            &Value::Float(since),
            &Value::Float(before),
            true,
            &BTreeSet::new(),
            Some(newest),
            Some(deadline),
        )
        .map_err(unread)
    }
    fn rescan_evidence(&self, thread: &str, turn: &str) -> &'static str {
        LocalSource::rescan_evidence(self, thread, turn)
    }
}

impl AppParts for CodexParts {
    fn maker(&self) -> Box<dyn EngineMaker> {
        Box::new(crate::join::Joined::new())
    }
    fn primary_record_keys(&self, _home: &str) -> Vec<String> {
        vec![String::new()]
    }
    fn home_reader(
        &self,
        host: &Arc<dyn Host>,
        chains_file: &str,
        home: &str,
    ) -> Res<Box<dyn HomeReader>> {
        Ok(Box::new(reader(host, chains_file, home)?))
    }
    fn source(
        &self,
        host: &Arc<dyn Host>,
        chains_file: &str,
        home: &str,
    ) -> Res<Box<dyn car_engine::Source>> {
        let reader = reader(host, chains_file, home)?;
        Ok(Box::new(crate::join::codex::CodexSource(reader)))
    }
    fn commands(&self) -> Option<&dyn CommandLine> {
        Some(self)
    }
    fn setup_finds_app(&self) -> bool {
        use cliengine::installer;
        installer::engine().is_some_and(|engine| installer::takes_plugins(&engine))
    }
}

impl CommandLine for CodexParts {
    fn backend(
        &self,
        app: &CommandApp<'_>,
        plug: &Guarded,
    ) -> (Result<Found, Refusal>, Vec<String>) {
        cliengine::backend(app.project_root, app.state_dir, app.engine, app.home, plug)
    }
    fn paired(
        &self,
        app: &CommandApp<'_>,
        plug: &Guarded,
        backend: &Found,
    ) -> (Pairing, Vec<String>) {
        let (root, state) = (app.project_root, app.state_dir);
        cliengine::app_paired(root, state, app.engine, app.home, plug, backend)
    }
    fn history(&self, app: &CommandApp<'_>, since: f64) -> Result<(), String> {
        cliengine::history(app.chains_file, app.home, since)
    }
    fn engine_word(&self, app: &CommandApp<'_>, version: &str, app_server: bool) -> Option<String> {
        cliengine::engine_word_on(app.project_root, app.state_dir, version, app_server)
    }
    fn on_app_server(&self) -> bool {
        cliengine::kept_on_app_server()
    }
    fn official_engine(&self, path: &str) -> (bool, String) {
        cliengine::official_engine(path)
    }
    fn live_view(&self, app: &CommandApp<'_>, engine: &str) -> Result<Value, String> {
        cliengine::doctor_live_view(app.project_root, app.state_dir, app.home, engine)
    }
}
