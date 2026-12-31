//! The app a command line asks about: Codex, unless the machine was made for another.

use std::path::Path;
use std::sync::Arc;

use car_watcher::parts::{AppParts, CommandApp};

use super::{Raised, SystemOutside};
use crate::cli::App;

impl SystemOutside {
    /// This machine, asked about the app whose parts these are.
    pub fn for_app(parts: Arc<dyn AppParts>) -> SystemOutside {
        SystemOutside { parts: Some(parts) }
    }
    pub(super) fn parts(&self) -> Arc<dyn AppParts> {
        self.parts
            .clone()
            .unwrap_or_else(car_watcher::parts::codex::parts)
    }
}

/// A command's App, as the app's parts are asked about it.
pub(super) fn command_app<'a>(app: &'a App, state_dir: &'a Path) -> CommandApp<'a> {
    CommandApp {
        project_root: &app.machine.project_root,
        state_dir,
        chains_file: &app.paths.split_chains_file,
        engine: app.codex_exe_override.as_deref(),
        home: &app.codex_home,
    }
}

pub(super) fn no_engine() -> Raised {
    let refused = car_watcher::parts::not_offered("looking for an engine");
    Raised::new(refused.class(), refused.message())
}
