//! The product's `seam::Edges` (S7.3d): each function `arming.py` imports inside a method, called as the reference
//! calls it over this installation (`Edges` names each; Integration 10 names the owners).
//!
//! `account.forget(self.state)` and `usage.previews(self.state, now)` take the runtime's state in the reference; here
//! the edges open an `AdvancedState` of their own over the same home, registry and clock (the same file, opened and
//! closed per call as every state call is). AUDIT-v0628 "S7.3d" records it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_config::Paths;
use car_machine::json::{Map, Value};
use car_policy::plug::Point;

use crate::compat_views::CompatViews;
use crate::measured::Table;
use crate::registry::Registry;
use crate::seam::{Edges, Unavailable};
use crate::vocabulary::OptionKey as Key;
use crate::vocabulary::{AutoResult, Measurement};

/// The edges over this installation: its home, its `app`, the registry the runtime runs.
pub struct SystemEdges {
    paths: Paths,
    project_root: PathBuf,
    registry: Arc<Registry>,
}

impl SystemEdges {
    pub fn new(paths: Paths, project_root: &Path, registry: Arc<Registry>) -> SystemEdges {
        SystemEdges {
            paths,
            project_root: project_root.to_path_buf(),
            registry,
        }
    }

    fn os() -> car_config::Os {
        car_config::Os::here(false, Arc::new(car_control::host::Probe))
    }

    /// `config.codex_home()`.
    fn codex_home() -> Result<String, Unavailable> {
        let env = |name: &str| std::env::var(name).ok();
        car_config::codex::codex_home(&env, &Self::os()).map_err(|_| Unavailable)
    }

    /// `config.version()` of this installation's code.
    fn version(&self) -> String {
        car_config::codex::version(&self.project_root.to_string_lossy(), &mut |_| {})
    }

    /// `compatio`'s registry over this installation: the bundled data beside core's package, the report and the cache
    /// in the home.
    fn views(&self) -> Result<CompatViews, Unavailable> {
        let data = self
            .project_root
            .join("src")
            .join(car_config::names::PACKAGE)
            .join("data");
        let text = |path: PathBuf| path.to_string_lossy().into_owned();
        Ok(CompatViews {
            registry: car_codex::compat::views::Registry {
                system: Arc::new(car_codex::system::Platform::new()),
                config: Self::os(),
                bundled: text(data.join(car_config::names::COMPAT_DATA)),
                reported: text(data.join(car_config::names::REPORTED)),
                cache_file: self.paths.compat_cache_file.clone(),
                report_file: self.paths.compat_report_file.clone(),
                version: self.version(),
            },
            codex_home: Self::codex_home()?,
            settings_file: PathBuf::from(&self.paths.settings_file),
            now: Box::new(super::now),
        })
    }

    /// The runtime's state as the reference hands it to `forget` and `previews`: one over the same home.
    fn state(&self) -> crate::state::AdvancedState {
        crate::state::AdvancedState::new(
            self.paths.clone(),
            Arc::clone(&self.registry),
            Box::new(super::now),
            Arc::new(crate::credentials::SystemTokens),
        )
    }
}

impl Edges for SystemEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        self.views()?.default_view()
    }

    fn local_proofs(&self) -> Option<Option<crate::proof::Proofs>> {
        // Read only: the watcher's `LocalProof` is the one writer; a reader never ends an attempt nor rewrites the file.
        Some(crate::engine::localproof::peek(
            &crate::engine::localproof::RealFile {
                paths: self.paths.clone(),
            },
        ))
    }

    fn default_live_view(&self) -> Result<Value, Unavailable> {
        self.views()?.default_live_view()
    }

    fn table_for(&self, engine: Option<&str>) -> Result<Table, Unavailable> {
        let version = self.version();
        // v0.6.27 beta.2 (seat nu-b, NU7): the product keeps an expired, newer download as an old document
        // (`compatdata::adopt_beta`); every reference world adopts as v0.6.26.
        Ok(crate::compatdata::table_for_beta(
            Some(Path::new(&self.paths.state_dir)),
            engine,
            &crate::measured::table(),
            super::now(),
            crate::compatdata::this_product(&version),
            true,
        ))
    }

    fn engine_checked(&self, engine: Option<&str>) -> crate::arming::Reacknowledge {
        // Read only: the watcher's `autocheck::tend` is the one writer. A record that cannot be read is none (Pending:
        // the check rewrites it at its next look).
        let record = crate::autocheck::read_record(Path::new(&self.paths.advanced_dir))
            .ok()
            .flatten();
        crate::arming::reacknowledgement(record.as_ref(), engine, super::now())
    }

    fn compat_data_old(&self) -> Option<Value> {
        crate::compatdata::old_label(
            Some(Path::new(&self.paths.state_dir)),
            super::now(),
            crate::compatdata::this_product(&self.version()),
        )
    }

    fn lapsed_fails(&self, engine: Option<&str>) -> Vec<Measurement> {
        // The product's own adoption (keep_old), as table_for above: the fails the arming table it reads keeps.
        let version = self.version();
        crate::compatdata::table_and_lapsed_beta(
            Some(Path::new(&self.paths.state_dir)),
            engine,
            &crate::measured::table(),
            super::now(),
            crate::compatdata::this_product(&version),
            true,
        )
        .1
    }

    fn checked_for(
        &self,
        engine: Option<&str>,
    ) -> Result<BTreeMap<Measurement, AutoResult>, Unavailable> {
        crate::autocheck::results_for(Path::new(&self.paths.advanced_dir), engine)
            .map_err(|_| Unavailable)
    }

    fn sending_points(&self) -> Vec<Point> {
        sending_points()
    }

    fn hook_follow(&self, armed: bool) {
        // `hookplugin.follow(paths, armed)`: Codex's own copies under the Codex home this installation drives.
        let os = Self::os();
        let env = |name: &str| std::env::var(name).ok();
        // `inuse.home(paths)` raising leaves the follow undone (arming's `try` around both).
        let Ok(home) = crate::codex::inuse::home(Some(&self.paths.home), &env, &os) else {
            return;
        };
        crate::control::hookplugin::follow_real(&self.paths, Some(Path::new(&home)), armed);
    }

    fn power_tasks_follow(&self, armed: bool) {
        crate::control::powertasks::follow(&self.paths, armed);
    }

    fn account_forget(&self) {
        let _ = crate::engine::account::forget_real(&self.state());
    }

    fn usage_touched(&self, key: Key) -> Vec<i64> {
        crate::engine::usage::touched(key.as_str())
    }

    fn usage_order_problem(
        &self,
        values: &BTreeMap<String, BTreeMap<Key, i64>>,
        windows: &[i64],
    ) -> (Option<String>, Option<String>) {
        let values = order_values(values);
        match crate::engine::usage::order_problem(&values, windows) {
            Ok((refusal, warning)) => (refusal.map(str::to_owned), warning.map(str::to_owned)),
            Err(_) => (None, None),
        }
    }

    fn usage_previews(&self, now: f64) -> Vec<(i64, Option<String>)> {
        let world = crate::engine::usage::World::installed();
        crate::engine::usage::previews(&world, &self.state(), now).unwrap_or_default()
    }

    fn wording_problem(&self, words: &Value) -> Option<String> {
        crate::engine::wrapwords::check_custom(words)
            .err()
            .map(|problem| problem.code().to_owned())
    }

    fn wording_limit(&self) -> i64 {
        i64::try_from(car_policy::classify::continuation::MAX_CUSTOM_LENGTH).unwrap_or(i64::MAX)
    }

    fn goal_try(&self) -> bool {
        // The product's goal_continuation tries the Goal channel where M2b is unsettled (`product::worlds::goal_world`).
        true
    }

    fn goal_tries(&self) -> Vec<crate::try_result::Results> {
        // Read only - the watcher's `GoalTries` is the file's one writer; a surface never expires or rewrites it. A file
        // missing, too large or damaged is read as no tries (E10's reading).
        use crate::engine::goaltry::{RealFile, Tries, TriesFile};
        RealFile {
            paths: self.paths.clone(),
        }
        .read()
        .map(|value| Tries::read(&value).engines)
        .unwrap_or_default()
    }

    fn goal_tries_refused(&self) -> bool {
        // Read only, by the watcher's own rule (`goaltry::load`): there, and unreadable or damaged.
        crate::engine::goaltry::load(&crate::engine::goaltry::RealFile {
            paths: self.paths.clone(),
        })
        .is_none()
    }

    fn wording_placeholders(&self) -> Vec<String> {
        crate::engine::wrapwords::PLACEHOLDERS
            .iter()
            .map(|each| (*each).to_owned())
            .collect()
    }
}

/// `runtime.SENDING`'s points, in the plug's order.
pub fn sending_points() -> Vec<Point> {
    Point::ALL
        .iter()
        .copied()
        .filter(|point| crate::registry::sending(*point).is_some())
        .collect()
}

/// The options as `usage.order_problem` reads them: `{capability: {key: value}}`.
pub fn order_values(values: &BTreeMap<String, BTreeMap<Key, i64>>) -> Map {
    values
        .iter()
        .map(|(capability, options)| {
            let options: Map = options
                .iter()
                .map(|(key, value)| (key.as_str().into(), Value::from(*value)))
                .collect();
            (capability.as_str().into(), Value::Object(options))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sending_points_are_runtimes() {
        assert_eq!(
            sending_points(),
            vec![
                Point::Gates,
                Point::Text,
                Point::Sender,
                Point::Outcome,
                Point::Schedule,
                Point::Delivery,
                Point::Unloaded,
                Point::Admission,
            ]
        );
    }

    #[test]
    fn the_wording_edges_are_wrapwords() {
        let base = std::env::temp_dir().join(format!("car-adv-edges-{}", std::process::id()));
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let registry = Arc::new(crate::registry::shipped(false).expect("registry"));
        let edges = SystemEdges::new(paths, &base, registry);
        assert_eq!(
            edges.wording_problem(&Value::from("")),
            Some("empty".to_owned())
        );
        assert_eq!(edges.wording_problem(&Value::from("fine words")), None);
        assert_eq!(
            edges.wording_placeholders(),
            ["percent", "window", "stop_at", "reset"]
        );
        assert!(edges.wording_limit() > 0);
        assert_eq!(
            edges.usage_touched(Key::Attempts),
            crate::engine::usage::touched("attempts")
        );
        let mut values = BTreeMap::new();
        values.insert(
            "usage_wrap_up".to_owned(),
            BTreeMap::from([(Key::WrapFiveHour, 30)]),
        );
        let built = order_values(&values);
        assert_eq!(
            car_machine::json::to_string(&Value::Object(built), &Default::default()).unwrap(),
            r#"{"usage_wrap_up": {"wrap_five_hour": 30}}"#
        );
    }
}
