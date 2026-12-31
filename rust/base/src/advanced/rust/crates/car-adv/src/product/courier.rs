//! The courier's product world (`courier/__main__.py`'s defaults, seat S7.3d): what `codex-auto-resume.exe courier
//! --home <home> ...` runs over, and core's control layer as the remote reach sees it (`control/remote.py` `control`).
//!
//! | `courier::main::World` | the reference's default |
//! |---|---|
//! | `runtime` | `Runtime(paths)` (the product's options) |
//! | `backend` | Credential Manager (`keep.secrets_of`: `credentials.Secrets` over Windows) |
//! | `opener` | `http.urlopen` (WinHTTP: `courier::http::SystemOpener`) |
//! | `smtp` | `smtplib.SMTP_SSL`/`SMTP` with `socket.getfqdn()` (`channels::smtp::TcpWire`) |
//! | `catalogs`, `local` | `statement.CATALOGS`, the C runtime's local time |
//! | `paused` | `report.records.paused(paths)` |
//! | `server`, `poller` | `api.start(runtime, port, lan)`, `telegram.run(runtime, stop)` with core's layer |
//! | `lock` | `mutex(paths)` / `resident.mutex(paths)`: core's named mutex, not waited for |
//!
//! Made only by the role; never by a test (the courier's diffs run `main_with` over a scripted world).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_config::Paths;
use car_machine::json::{Map, Value};

use crate::courier::main::SharedRuntime;
use crate::courier::remote::{Failed, Layer};
use crate::statement::Catalogs;

use super::courier_runtime::SharedAdapter;

/// The courier's world over this installation.
pub struct SystemWorld {
    project_root: PathBuf,
    catalogs: Arc<Catalogs>,
    local: car_platform::localclock::Crt,
}

impl SystemWorld {
    pub fn new(project_root: &Path) -> SystemWorld {
        SystemWorld {
            project_root: project_root.to_path_buf(),
            catalogs: Arc::new(catalogs(project_root)),
            local: car_platform::localclock::Crt,
        }
    }
}

/// `statement.CATALOGS` in the language core renders in (`l10n.current()`).
pub fn catalogs(project_root: &Path) -> Catalogs {
    Catalogs::new(super::locales(project_root), Box::new(current))
}

/// `l10n.current()` of this process.
pub fn current() -> String {
    let host = car_control::host::SystemHost::new("");
    let environ = |name: &str| car_control::host::Host::environ(&host, name);
    let windows = || car_control::host::Host::windows_languages(&host);
    car_words::l10n::current(&environ, &windows).to_owned()
}

/// A named mutex held for the round, released (on the thread that took it) as the round ends.
struct Held(car_platform::sync::Mutex);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.exit();
    }
}

/// `Runtime(paths)` as the courier's parts ask it.
pub fn runtime_of(paths: &Paths, project_root: &Path) -> SharedRuntime {
    let shared = crate::runtime::Shared::new(paths.clone(), super::options(paths, project_root));
    Arc::new(SharedAdapter::new(shared))
}

fn credentials() -> Arc<dyn car_platform::credman::Backend> {
    Arc::new(car_platform::credman::Windows {
        prefix: crate::credentials::TARGET_PREFIX,
    })
}

impl crate::courier::main::World for SystemWorld {
    fn runtime(&self, paths: &Paths) -> Result<SharedRuntime, ()> {
        Ok(runtime_of(paths, &self.project_root))
    }

    fn backend(&self) -> Arc<dyn car_platform::credman::Backend> {
        credentials()
    }

    fn opener(&self) -> Arc<dyn crate::courier::http::Opener> {
        Arc::new(crate::courier::http::SystemOpener { plain: false })
    }

    fn smtp(&self) -> Box<dyn crate::courier::channels::smtp::Wire> {
        Box::new(crate::courier::channels::smtp::TcpWire::new(
            car_platform::network::fqdn(),
            None,
            std::time::Duration::from_secs(
                u64::try_from(crate::courier::channels::MAIL_SECONDS).unwrap_or(0),
            ),
        ))
    }

    fn catalogs(&self) -> &Catalogs {
        &self.catalogs
    }

    fn local(&self) -> &dyn car_machine::localclock::LocalClock {
        &self.local
    }

    fn paused(&self, paths: &Paths) -> Option<bool> {
        crate::report::reading::paused(paths)
    }

    fn clock(&self) -> f64 {
        super::now()
    }

    fn sleep(&self, seconds: f64) {
        if seconds.is_finite() && seconds > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
        }
    }

    fn server(&self) -> crate::courier::resident::ServerFactory {
        let catalogs = Arc::clone(&self.catalogs);
        let project_root = self.project_root.clone();
        Arc::new(move |runtime: &SharedRuntime, port: i64, lan: bool| {
            let page_catalogs = Arc::clone(&catalogs);
            let service = crate::courier::api::Service {
                runtime: Arc::clone(runtime),
                port,
                lan,
                layer: Arc::new(CoreLayer::new(runtime.paths().clone(), &project_root)),
                backend: credentials(),
                clock: Arc::new(super::now),
                page: Arc::new(move || {
                    let locale = current();
                    let catalog: Map = page_catalogs
                        .catalog(&locale)
                        .map_err(|_| ())?
                        .into_iter()
                        .map(|(key, text)| (key.into(), Value::from(text.as_str())))
                        .collect();
                    crate::courier::page::render(&catalog, &Value::from(locale.as_str()))
                }),
                // the product replaces nothing (a test seam, seat proxy5b4)
                replaced: None,
            };
            crate::courier::api::start_on(service, crate::courier::api::bind_address(lan), port)
                .map(|running| Box::new(running) as Box<dyn crate::courier::resident::Served>)
                .map_err(|_| ())
        })
    }

    fn poller(&self) -> crate::courier::resident::Poller {
        let catalogs = Arc::clone(&self.catalogs);
        let project_root = self.project_root.clone();
        Arc::new(
            move |runtime: SharedRuntime, stop: crate::courier::telegram::Stop| {
                let layer = Arc::new(CoreLayer::new(runtime.paths().clone(), &project_root));
                let poller = crate::courier::telegram::Poller {
                    runtime,
                    backend: credentials(),
                    opener: Arc::new(crate::courier::http::SystemOpener { plain: false }),
                    layer,
                    clock: Arc::new(super::now),
                    words: crate::courier::telegram::Words {
                        catalogs: Arc::clone(&catalogs),
                        locale: None,
                        current: Arc::new(current),
                        local: Arc::new(car_platform::localclock::Crt),
                    },
                    listed: None,
                    offered: None,
                    ignored_at: None,
                    name: None,
                    alone: false,
                    cut: 0,
                };
                crate::courier::telegram::run(poller, &stop);
            },
        )
    }

    fn lock(&self, paths: &Paths, serve: bool) -> Result<Box<dyn std::any::Any>, &'static str> {
        let made = if serve {
            crate::courier::resident::mutex(paths, 0.0)
        } else {
            car_platform::sync::Mutex::new(&format!("courier\0{}", paths.state_dir), 0.0).ok()
        };
        let mut mutex = made.ok_or("mutex_creation_failed")?;
        mutex.enter().map_err(|error| error.0)?;
        Ok(Box::new(Held(mutex)))
    }

    fn paths(&self, home: &str) -> Result<Paths, ()> {
        super::hook::paths_of(home, &self.project_root).ok_or(())
    }
}

/// `courier/__main__.py` `main(argv)` with the product's world: the role's body.
pub fn main(argv: &[String]) -> i32 {
    let world = SystemWorld::new(&super::project_root());
    crate::courier::main::main_with(argv, &world)
}

/// `remote.control(paths)`: core's control layer over this installation, as the remote reach reads and acts on it.
/// A `Control` is made for each call (core's layer keeps nothing between calls that these use), over one plug.
pub struct CoreLayer {
    paths: Paths,
    host: Arc<dyn car_control::host::Host>,
    plug: Arc<car_policy::plug::Guarded>,
}

impl CoreLayer {
    pub fn new(paths: Paths, project_root: &Path) -> CoreLayer {
        let host: Arc<dyn car_control::host::Host> = Arc::new(car_control::host::SystemHost::new(
            &project_root.to_string_lossy(),
        ));
        // `Control(paths)` in the courier's process: the plug this installation runs (`edition.plug(paths)`).
        let plug = Arc::new(super::plug_in(&paths, project_root));
        CoreLayer { paths, host, plug }
    }

    /// A layer over a host and plug of the caller's.
    pub fn over(
        paths: Paths,
        host: Arc<dyn car_control::host::Host>,
        plug: Arc<car_policy::plug::Guarded>,
    ) -> CoreLayer {
        CoreLayer { paths, host, plug }
    }

    fn control(&self) -> car_control::Control {
        car_control::Control::new(
            self.paths.clone(),
            Arc::clone(&self.host),
            Arc::clone(&self.plug),
        )
    }
}

fn raised(failure: car_control::Failure) -> Failed {
    match failure {
        car_control::Failure::Control(_) => Failed::Raised("ControlError".to_owned()),
        car_control::Failure::Other(class) => Failed::Raised(class),
    }
}

/// `LegacyStore` has no such read: the reference's call raises AttributeError.
fn no_attribute<T>() -> Result<T, Failed> {
    Err(Failed::Raised("AttributeError".to_owned()))
}

/// The default Codex home's recoveries: an advanced capability sees no other home's, and a list that names no home must
/// not offer one of theirs to cancel.
fn rows(found: Vec<Map>) -> Vec<Value> {
    let of_another = |row: &Map| row.get("home_key").is_some_and(car_machine::pyval::truthy);
    let own = found.into_iter().filter(|row| !of_another(row));
    own.map(Value::Object).collect()
}

impl Layer for CoreLayer {
    fn pending_rows(&self) -> Result<Vec<Value>, Failed> {
        use car_control::layer::State;
        match self.control().open(true).map_err(raised)? {
            State::Current(store) => store
                .pending()
                .map(rows)
                .map_err(|error| Failed::Raised(error.class().to_owned())),
            State::Legacy(_) => no_attribute(),
        }
    }

    fn status_document(&self, now: f64) -> Result<Value, Failed> {
        use car_control::layer::State;
        use car_machine::pyval;
        let control = self.control();
        let managed = control.managed();
        let loaded =
            car_policy::settings::read(&car_codex::system::PolicyOs, &control.settings_path())
                .map_err(|error| Failed::Raised(format!("{error:?}")))?;
        let values = car_policy::settings::managed::clamp(&loaded, &managed);
        let store_error = |error: car_store::Error| Failed::Raised(error.class().to_owned());
        let (stored, heartbeat, pending) = match control.open(true).map_err(raised)? {
            State::Current(store) => (
                store.settings().map_err(store_error)?,
                store.watcher_status().map_err(store_error)?,
                store.pending().map_err(store_error)?,
            ),
            State::Legacy(store) => {
                // `store.settings()` first, then `store.watcher_status()`, which a legacy store has not.
                store.settings().map_err(store_error)?;
                return no_attribute();
            }
        };
        let heartbeat = heartbeat.unwrap_or_default();
        let enabled = match stored.get("enabled") {
            Some(found) => pyval::truthy(found),
            None => return Err(Failed::Raised("KeyError".to_owned())),
        } && !managed.disable_auto_resume;
        let observe_only = stored.get("observe_only").is_some_and(pyval::truthy)
            || values.get("observe_only").is_some_and(pyval::truthy);
        let engine = match heartbeat.get("engine_state") {
            Some(found) if pyval::truthy(found) => found.clone(),
            _ => Value::from("unknown"),
        };
        car_policy::settings::statusfile::content(
            &Value::Float(now),
            &Value::from(self.host.version().as_str()),
            &Value::Bool(self.watcher_running() == Some(true)),
            &Value::Bool(enabled),
            &Value::Bool(observe_only),
            &engine,
            &Value::Array(rows(pending)),
            heartbeat.get("usage").unwrap_or(&Value::Null),
        )
        .map_err(|class| Failed::Raised(class.to_owned()))
    }

    fn set_enabled(&self, enabled: bool) -> Result<Value, Failed> {
        self.control().set_enabled(enabled).map_err(raised)
    }

    fn cancel_interruption(&self, id: &Value, actor: &str) -> Result<Value, Failed> {
        self.control()
            .cancel_interruption(id, actor)
            .map_err(raised)
    }

    fn release_hold(&self, id: &Value, thread: &Value, actor: &str) -> Result<Value, Failed> {
        self.control()
            .release_hold(id, thread, actor)
            .map_err(raised)
    }

    fn watcher_running(&self) -> Option<bool> {
        self.control().watcher_running()
    }
}
