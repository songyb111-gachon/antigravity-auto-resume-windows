//! Codex's answers ([`Parts`]): car-codex's readers and compatibility data, asked as this layer always asked them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_codex::LocalSource;
use car_codex::compat::views::Registry;
use car_machine::json::{Map, Str, Value};
use car_policy::settings::os::Os;

use super::{Compatibility, Installed, Names, Parts};
use crate::host::{Host, Probe, Raised};

/// [`Parts::app`] of Codex.
pub const APP: &str = "codex";

/// The published programs' parts.
pub struct CodexParts;

/// Codex's parts, which every host has unless it was made for another app.
pub fn parts() -> Arc<dyn Parts> {
    Arc::new(CodexParts)
}

impl Names for LocalSource {
    fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map> {
        LocalSource::identities(self, threads.iter().copied())
            .into_iter()
            .map(|(thread, labels)| (thread.to_owned(), labels))
            .collect()
    }
    fn project_key(&self, thread: &str) -> Option<String> {
        LocalSource::project_key(self, thread).ok().flatten()
    }
    fn elsewhere(&self, home: &str) -> Option<Box<dyn Names>> {
        let other = LocalSource::elsewhere(self, home).ok()?;
        Some(Box::new(other))
    }
}

impl Parts for CodexParts {
    fn app(&self) -> &'static str {
        APP
    }
    fn home(&self) -> String {
        let env = |name: &str| std::env::var(name).ok();
        car_config::codex::codex_home(&env, &car_config::Os::here(false, Arc::new(Probe)))
            .unwrap_or_default()
    }
    fn account_home(&self) -> Option<String> {
        car_platform::registry_reads::codex_home(
            &car_platform::registry::WinRegistry::current_user(),
        )
    }
    fn known_homes(&self, host: &dyn Host) -> Vec<Str> {
        crate::homefind::app_homes(host, std::env::var("LOCALAPPDATA").ok().as_deref())
    }
    fn names(
        &self,
        os: Arc<dyn Os + Send + Sync>,
        home: &str,
        chains: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        let chains = chains.map(|file| car_codex::chains::memory(Some(Path::new(file)), true));
        let source = LocalSource::new(os, home, chains).ok()?;
        Some(Box::new(source))
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        Some(self)
    }
    fn app_running(&self) -> Option<bool> {
        car_codex::pairing::app_running_now(&car_codex::system::Platform::new())
    }
    fn layout(&self, file: &str) -> Value {
        car_codex::layout::read(file).unwrap_or(Value::Null)
    }
}

/// The bundled data beside the package, and the report and the cache in the state folder.
fn registry(at: &Installed<'_>, state_dir: &Path) -> Registry {
    let text = |path: PathBuf| path.to_string_lossy().into_owned();
    let data = Path::new(at.project_root)
        .join("src")
        .join(car_config::names::PACKAGE)
        .join("data");
    Registry {
        system: Arc::new(car_codex::system::Platform::new()),
        config: car_config::Os::here(false, Arc::new(Probe)),
        bundled: text(data.join(car_config::names::COMPAT_DATA)),
        reported: text(data.join(car_config::names::REPORTED)),
        cache_file: text(state_dir.join(car_config::names::CACHE)),
        report_file: text(state_dir.join(car_config::names::COMPATIBILITY)),
        version: at.version.clone(),
    }
}

impl Compatibility for CodexParts {
    fn view(&self, at: &Installed<'_>, state_dir: &Path, settings: &Map) -> Value {
        // Any failure is no view, as `homes_view`'s `except Exception` makes it.
        let settings = Value::Object(settings.clone());
        car_codex::compat::views::reader_view(&registry(at, state_dir), at.now, &settings)
            .unwrap_or(Value::Null)
    }

    fn live(
        &self,
        at: &Installed<'_>,
        state_dir: &Path,
        home: &str,
        explicit: &Value,
    ) -> Result<Value, Raised> {
        // Discovery and the engine's checks run now (car-codex's real-engine guard included); what they raised goes to
        // the command line as the reference's exception does.
        let explicit = match explicit {
            Value::Str(named) => named.as_str().filter(|named| !named.is_empty()),
            _ => None,
        };
        let registry = registry(at, state_dir);
        car_codex::compat::views::live_view(&registry, home, None, None, explicit, at.now)
            .map_err(|error| Raised::new(error.class(), error.message()))
    }

    fn import(
        &self,
        at: &Installed<'_>,
        state_dir: &Path,
        target: &Str,
        origin: &Value,
    ) -> Result<Value, Raised> {
        // Written as the cache only if it passes, after `paths.ensure()` of the home the state folder is in.
        let registry = registry(at, state_dir);
        let home = state_dir
            .parent()
            .map(|home| home.to_string_lossy().into_owned());
        let ensure = || {
            let env = |name: &str| std::env::var(name).ok();
            car_config::Paths::new(
                home.as_deref(),
                at.project_root,
                &env,
                car_config::Os::here(false, Arc::new(Probe)),
            )
            .is_ok_and(|paths| paths.ensure().is_ok())
        };
        Ok(car_codex::compat::cache::import_document(
            &registry.bundled,
            &registry.cache_file,
            &ensure,
            target.as_str(),
            origin,
            &registry.product(),
            at.now,
        ))
    }

    fn refresh(&self, project_root: &str, home: &Path) -> Result<Value, Raised> {
        // This installation's own `scripts/bootstrap.ps1 -Compatibility`, by Windows PowerShell with no window. It is
        // what reaches the network, so where car-platform's network guard is set (a test of the Rust programs) it is not
        // started, and the answer is that of a refresh that asked nothing.
        if car_platform::realworld::network_refused("powershell.exe -Compatibility") {
            let mut map = Map::new();
            map.insert(Str::from("answer"), Value::from("unavailable"));
            map.insert(Str::from("sequence"), Value::Null);
            map.insert(Str::from("reason"), Value::Null);
            return Ok(Value::Object(map));
        }
        let env: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().collect();
        car_codex::compatio::run_refresh(
            &home.to_string_lossy(),
            None,
            project_root,
            &env,
            None,
            &car_codex::compatio::SystemRunner,
        )
        .map_err(|error| Raised::new(error.class(), error.message()))
    }

    fn summary(&self, view: &Value) -> Option<Value> {
        car_codex::compat::report::mcp_view(view).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::super::evidence;
    use car_codex::rollout;

    /// The words are a contract between a product's reader and Rescan: Codex's own must be these.
    #[test]
    fn the_evidence_words_are_codexs_own() {
        assert_eq!(evidence::LATER_MESSAGE, rollout::LATER_MESSAGE);
        assert_eq!(evidence::TOO_LARGE, rollout::TOO_LARGE);
        assert_eq!(evidence::UNREADABLE, rollout::UNREADABLE);
        assert_eq!(evidence::ROLLED_BACK, rollout::ROLLED_BACK);
    }
}
