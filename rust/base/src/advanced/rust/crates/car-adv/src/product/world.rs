//! The product's live hands (S7.3d): what each capability's `make` takes from the installation where the skeleton's
//! table (`capabilities::make`) made it bare, and the worlds the entry points install (`usage`, `surfaces`).
//!
//! [`maker`] is `definition.make(paths)` as an installed edition runs it: the shipped table, with the capabilities
//! whose code needs the live world made through their `make_with` (the Stop hook's Codex home by `inuse.home`, the
//! report's flow over gh, the home's mutex and the watcher's report). Nothing here is run by a test against this PC.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_config::Paths;

use crate::capabilities::Code;
use crate::registry::CapabilityDef;

/// This installation, as the live hands reach it.
pub struct World {
    pub paths: Paths,
    pub project_root: PathBuf,
    /// `statement.CATALOGS` (the continuations' words).
    pub catalogs: Arc<crate::statement::Catalogs>,
    /// The product's edges (goal_continuation's `_m2b` reads the view and the measured table through them).
    pub edges: Arc<dyn crate::seam::Edges + Send + Sync>,
}

impl World {
    pub fn system(
        paths: &Paths,
        project_root: &Path,
        catalogs: Arc<crate::statement::Catalogs>,
        edges: Arc<dyn crate::seam::Edges + Send + Sync>,
    ) -> World {
        World {
            paths: paths.clone(),
            project_root: project_root.to_path_buf(),
            catalogs,
            edges,
        }
    }

    /// `config.version()` of this installation's code.
    pub fn product_version(&self) -> String {
        car_config::codex::version(&self.project_root.to_string_lossy(), &mut |_| {})
    }

    /// `autocheck.tend`'s world: Windows' answers through car-codex, and the product's version.
    pub fn auto_check(&self) -> crate::autocheck::World {
        crate::autocheck::World {
            system: Arc::new(car_codex::system::Platform::new()),
            product_version: self.product_version(),
        }
    }
}

fn os() -> car_config::Os {
    car_config::Os::here(false, Arc::new(car_control::host::Probe))
}

/// `inuse.home(paths)`: the Codex home the watcher told, else `config.codex_home()`; None where it cannot be read.
pub fn codex_home_of(paths: &Paths) -> Option<PathBuf> {
    let env = |name: &str| std::env::var(name).ok();
    crate::codex::inuse::home(Some(&paths.home), &env, &os())
        .ok()
        .map(PathBuf::from)
}

/// `definition.make(paths)` of the installed edition.
pub fn maker(
    world: Arc<World>,
) -> impl Fn(&CapabilityDef, &Paths) -> Option<Box<dyn Code>> + Send + Sync {
    use super::worlds;
    use crate::engine;
    move |definition: &CapabilityDef, paths: &Paths| match definition.id.as_str() {
        "stop_hook_continuation" => {
            crate::capabilities::stophook::make_with(paths, Arc::new(codex_home_of))
        }
        "compact_continue" => engine::compact::make_with(paths, worlds::run_world(paths)),
        "model_fallback" => engine::fallback::make_with(paths, worlds::run_world(paths)),
        "headless_run" => engine::headless::make_with(paths, worlds::run_world(paths)),
        "empty_response" => engine::emptyreply::make_with(
            paths,
            worlds::look_world(paths, Arc::clone(&world.catalogs)),
        ),
        // v0.6.27 beta.2 (seat nt-a): both take their narrowed route's seams (NARROW-TRY-DESIGN 2.4, 2.5).
        "keep_going" => engine::keepgoing::make_narrowed(
            paths,
            worlds::look_world(paths, Arc::clone(&world.catalogs)),
            worlds::narrowing(paths, Arc::clone(&world.edges)),
        ),
        "subagent_parent" => engine::subagent::make_narrowed(
            paths,
            worlds::look_world(paths, Arc::clone(&world.catalogs)),
            worlds::narrowing(paths, Arc::clone(&world.edges)),
        ),
        "goal_continuation" => {
            engine::goal::make_with(paths, worlds::goal_world(paths, Arc::clone(&world.edges)))
        }
        // v0.6.27 beta.2 (seat nt-b): reset_credit and parallel_dispatch read the narrowing (NARROW-TRY-DESIGN 2.1, 2.2).
        "reset_credit" => engine::credits::make_with(
            paths,
            engine::narrowed::Narrowing::product(paths, Arc::clone(&world.edges)),
        ),
        "parallel_dispatch" => engine::parallel::make_with(
            paths,
            engine::narrowed::Narrowing::product(paths, Arc::clone(&world.edges)),
        ),
        "open_to_send" => engine::opentarget::make_with(paths, worlds::open_world(paths)),
        "steer_send" => engine::steer::make_with(paths, worlds::steer_world(paths)),
        "codex_chat" => engine::chat::make_with(paths, worlds::capability_open(paths)),
        "compat_report" => crate::capabilities::report::make_with(
            paths,
            worlds::report_config(paths, &world.project_root),
        ),
        "crash_restart" => Some(Box::new(engine::supervise::CrashRestart::new(
            paths.clone(),
            None,
            Some(Box::new(worlds::gave_up_notice)),
        ))),
        "idle_update_check" => Some(Box::new(engine::updatecheck::IdleUpdateCheck::new(
            paths.clone(),
            None,
            Box::new(engine::updatecheck::managed_policy),
            Box::new(engine::updatecheck::thread_start),
            Box::new(worlds::installed_version(&world.project_root)),
            Box::new(worlds::log_line),
        ))),
        "fleet_view" => Some(Box::new(engine::fleet::FleetView::new(
            paths.clone(),
            Box::new(worlds::status_now(paths, &world.project_root)),
            Box::new(engine::fleet::thread_spawn),
            Box::new(engine::analytics::monotonic),
            Box::new(engine::fleet::guarded_homes),
        ))),
        "window_anchor" => {
            let home = paths.home.clone();
            Some(Box::new(engine::anchor::WindowAnchor::new(
                paths.clone(),
                Some(worlds::anchor_session(paths)),
                Box::new(move || crate::codex::inuse::told(Some(&home))),
                worlds::anchor_backend(paths),
                Box::new(engine::anchor::thread_begin),
                Box::new(worlds::log_line),
                Box::new(car_platform::localclock::Crt),
            )))
        }
        "marker_free_continuation" => {
            engine::markerfree::make_with(paths, worlds::capability_open(paths))
        }
        "usage_analytics" => engine::analytics::make_with(
            paths,
            worlds::analytics_proof(paths, Arc::clone(&world.edges)),
        ),
        "prompt_queue" => engine::promptqueue::make_with(
            paths,
            worlds::capability_open(paths),
            worlds::turn_running(paths),
        ),
        _ => crate::capabilities::make(definition, paths),
    }
}
