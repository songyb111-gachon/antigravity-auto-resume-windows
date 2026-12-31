//! The Stop hook handler's live hands (`hook/handler.py` `Hands.live(paths)`, seat S7.3d): what `codex-auto-resume.exe
//! hook --home <home>` reads and writes for one installation.
//!
//! | hand | the reference |
//! |---|---|
//! | `armed` | `Arming(AdvancedState(paths)).current().get(CAPABILITY) == ArmingState.ARMED` (the state closed after) |
//! | `settings` | `config.load_settings(paths)` |
//! | `latest` | `LocalSource(config.codex_home(), chains=chain_memory(paths.split_chains_file)).latest(thread)` |
//! | `claim` | `engine.hookclaims.claim(paths, failure, turn_key, now)` with its defaults |
//!
//! Never exercised by a test against this PC: the handler's diffs run `decide`/`main` over the tests' own hands.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_config::Paths;
use car_machine::json::{Map, Value};

use crate::hook::handler::Hands;
use crate::vocabulary::{ArmingState, HookOutcome};

/// `Hands.live(paths)`.
pub struct LiveHands {
    paths: Paths,
    project_root: PathBuf,
}

impl LiveHands {
    pub fn new(paths: Paths, project_root: &Path) -> LiveHands {
        LiveHands {
            paths,
            project_root: project_root.to_path_buf(),
        }
    }

    fn host(&self) -> car_control::host::SystemHost {
        car_control::host::SystemHost::new(&self.project_root.to_string_lossy())
    }
}

/// `config.Paths(home)` of this program's installation; None where the home cannot be made into paths.
pub fn paths_of(home: &str, project_root: &Path) -> Option<Paths> {
    let env = |name: &str| std::env::var(name).ok();
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    Paths::new(Some(home), &project_root.to_string_lossy(), &env, os).ok()
}

/// The hook role: `hook/handler.py` `main(argv)` over the live hands ([`hands_for`]).
pub fn main(
    argv: &[String],
    stdin: Box<dyn std::io::Read + Send>,
    out: &mut dyn std::io::Write,
) -> i32 {
    crate::hook::handler::main(argv, stdin, out, None, Some(hands_for))
}

/// What the handler's `main` makes the hands of a `--home` with (`hands_for`).
pub fn hands_for(home: &str) -> Option<Arc<dyn Hands>> {
    let root = super::project_root();
    let paths = paths_of(home, &root)?;
    Some(Arc::new(LiveHands::new(paths, &root)))
}

fn class(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

impl Hands for LiveHands {
    fn armed(&self) -> Result<bool, String> {
        let shared = crate::runtime::Shared::new(
            self.paths.clone(),
            super::options(&self.paths, &self.project_root),
        );
        let state = shared.enter(|runtime| {
            let found = runtime
                .arming()
                .current(None, None)
                .get(crate::state::seam::hooks::HOOK_CAPABILITY);
            runtime.state.close();
            found
        });
        Ok(state == Some(ArmingState::Armed))
    }

    fn settings(&self) -> Result<Value, String> {
        car_policy::settings::read(
            &car_codex::system::PolicyOs,
            Path::new(&self.paths.settings_file),
        )
        .map(Value::Object)
        .map_err(class)
    }

    fn latest(&self, thread: &str) -> Result<Value, String> {
        use car_control::host::Host;
        let host = self.host();
        let chains =
            car_codex::chains::memory(Some(Path::new(&self.paths.split_chains_file)), true);
        let home = host.codex_home();
        let source =
            car_codex::source::LocalSource::new(host.os(), &home, Some(chains)).map_err(class)?;
        Ok(source
            .latest(thread)
            .map_err(class)?
            .map_or(Value::Null, Value::Object))
    }

    fn claim(
        &self,
        failure: &Map,
        turn_key: &str,
        now: f64,
    ) -> Result<Option<HookOutcome>, String> {
        use car_control::host::Host;
        let host = self.host();
        let registry = Arc::new(
            crate::registry::product(super::installed(&self.project_root)).map_err(class)?,
        );
        let managed = || Ok(host.managed());
        let clock = car_platform::localclock::Crt;
        let world = crate::engine::hookclaims::World {
            managed: &managed,
            clock: &clock,
            tokens: Arc::new(crate::credentials::SystemTokens),
        };
        Ok(crate::engine::hookclaims::claim(
            &self.paths,
            failure,
            turn_key,
            now,
            &registry,
            crate::engine::hookclaims::BUSY_SECONDS,
            &world,
        ))
    }

    fn clock(&self) -> f64 {
        super::now()
    }

    fn variable(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn languages(&self) -> Vec<String> {
        car_control::host::Host::windows_languages(&self.host())
    }
}
