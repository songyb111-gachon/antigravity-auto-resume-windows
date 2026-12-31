//! One bound desktop, one memory of quota and one dispatch lock per watcher.
use crate::{Antigravity, Standard, compat, desktop_parts, joined};
use antigravity_io::{clock::SystemClock, compat::DesktopVerdict};
use app_antigravity::{
    readiness::{CreditGuard, compat::Verdict},
    relay::document::RelayStatus,
};
use car_engine::{Engine, Given};
use car_machine::json::{Map, Value};
use car_policy::{plug::Guarded, settings::managed::Managed};
use car_store::Store;
use car_watcher::{
    app::EngineMaker,
    clock::{monotonic, wall},
    fail::{Fault, Res},
    join::{
        Bound, SharedLog,
        engine::{Driven, Words},
        store::EngineStore,
    },
    toasts::Toasts,
    watchloop::TickEngine,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

struct Gate {
    state: PathBuf,
    verdict: RefCell<DesktopVerdict>,
    desktop: PathBuf,
    log: SharedLog,
}

fn state(
    beat: Option<RelayStatus>,
    guard: CreditGuard,
    read: impl FnOnce() -> Verdict,
) -> &'static str {
    let Some(relay) = beat.as_ref() else {
        return "unknown";
    };
    app_antigravity::readiness::desktop_verdict(true, relay, guard, read).gate_word()
}

impl Gate {
    fn word(&self) -> &'static str {
        if antigravity_io::data::Home::open(&self.desktop).is_err() {
            return "unknown";
        }
        state(
            compat::relay(&self.state, wall()),
            CreditGuard::AfterResetOnly,
            || {
                let choice = compat::discover();
                let Ok(mut verdict) = self.verdict.try_borrow_mut() else {
                    return Verdict::Unknown;
                };
                verdict.word(
                    choice.as_ref().and_then(compat::installed),
                    || choice.as_ref()?.file_version(),
                    |line| self.log.info(line),
                )
            },
        )
    }
}

pub(crate) struct Maker {
    bound: Option<Bound>,
    gate: Option<Rc<Gate>>,
    quota: Option<Rc<Standard>>,
    refresh: Option<Box<dyn Fn()>>,
    dispatch: Arc<Mutex<()>>,
}

impl Maker {
    pub fn new(product: &Antigravity) -> Self {
        let quota = product.program.clone().map(Standard::new).map(Rc::new);
        let refresh = quota.clone().map(|reader| {
            Box::new(move || {
                reader.refresh(None);
            }) as Box<dyn Fn()>
        });
        Self {
            bound: None,
            gate: None,
            quota,
            refresh,
            dispatch: Arc::default(),
        }
    }

    fn build(
        &self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<Guarded>,
    ) -> Res<Engine> {
        let missing = || Fault::named("EngineNotJoined", "desktop unavailable");
        let bound = self.bound.as_ref().ok_or_else(missing)?;
        let gate = Rc::clone(self.gate.as_ref().ok_or_else(missing)?);
        let home = Path::new(&bound.codex_home);
        let product = Path::new(&bound.paths.home);
        let parts = match &self.quota {
            Some(standard) => standard.parts(home, product),
            // The absence of an approved quota CLI is not a reading.
            None => desktop_parts(home, product, Arc::new(SystemClock), |_| None),
        }
        .map_err(|_| missing())?;
        let key = parts.scope.root.as_str().to_owned();
        let (source, backend) = joined(parts).map_err(|_| missing())?;
        let lock = Rc::clone(&bound.home_lock);
        let host = Arc::clone(&bound.host);
        let env = host.clone();
        let languages = host.clone();
        let log = bound.log.clone();
        let toasts = notifications(bound);
        let given = Given {
            dispatch_lock: Some(self.dispatch.clone()),
            clock: Box::new(wall),
            log: Some(Box::new(move |thread, code, detail| {
                log.engine(thread, code, detail);
            })),
            options: Map::from_iter([(
                "delivery_timeout_seconds".into(),
                car_engine::DELIVERY_TIMEOUT.into(),
            )]),
            notify: Some(Box::new(move |event, detail| {
                toasts.call(event, detail);
                Ok(())
            })),
            language: Some(
                car_words::interface::language(&|key| host.environ(key), &|| {
                    host.windows_languages()
                })
                .to_owned(),
            ),
            home_lock: Some(Box::new(move || Ok(lock()))),
            engine_state: Some(Box::new(move || Ok(gate.word().into()))),
            plug,
            connectivity: Some(Box::new(move || {
                Ok(host
                    .internet()
                    .ok()
                    .flatten()
                    .map_or(Value::Null, Value::Bool))
            })),
            home_key: key,
            open_store: true,
            once_words: Some(Box::new(Words::of(
                bound.paths.once_words_file.clone(),
                bound.host.clone(),
            ))),
            draw: Box::new(|| {
                let bytes = car_control::host::std_random(8);
                let word = bytes
                    .into_iter()
                    .fold(0u64, |acc, byte| (acc << 8) | u64::from(byte));
                (word >> 11) as f64 / (1u64 << 53) as f64
            }),
            local: bound.host.local_clock(),
            environ: Box::new(move |name| env.environ(name)),
            windows_languages: Box::new(move || languages.windows_languages()),
            os: bound.host.os(),
        };
        let mut engine = Engine::new(
            Box::new(EngineStore(store.clone(), None)),
            Box::new(source),
            Box::new(backend),
            given,
        );
        let log = bound.log.clone();
        engine.reconciliation_log = Some(Box::new(move |thread, code| {
            log.engine(Some(thread), code, &Value::Null)
        }));
        engine.monotonic = Box::new(monotonic);
        engine.awake = Some(car_platform::power::awake_seconds);
        engine.apply_policy(&Value::Object(values.clone()), Some(managed.clone()));
        Ok(engine)
    }
}

fn notifications(bound: &Bound) -> Toasts {
    let announce = bound.announce.clone();
    let host = bound.host.clone();
    let home = bound.codex_home.clone();
    let log = bound.log.clone();
    Toasts::new(
        Arc::new(move |event, detail| {
            let identity = || {
                let Some(thread) = detail.get("thread_id").and_then(car_watcher::join::text) else {
                    return Value::Null;
                };
                host.parts()
                    .names(host.os(), &home, None)
                    .and_then(|names| names.identities(&[thread]).remove(thread))
                    .map_or(Value::Null, Value::Object)
            };
            announce(event, detail, &identity)
        }),
        Arc::new(move |line| log.info(line)),
    )
}

impl EngineMaker for Maker {
    fn bind(&mut self, bound: Bound) {
        self.bound = None;
        self.gate = None;
        if bound.host.parts().app() == car_brand::names::THIS.id {
            let state = PathBuf::from(&bound.paths.state_dir);
            let bundled = compat::data(&bound.project_root).join(product_names::COMPAT_DATA);
            self.gate = Some(Rc::new(Gate {
                verdict: RefCell::new(DesktopVerdict::new(&bundled, &compat::cache(&state))),
                state,
                desktop: PathBuf::from(&bound.codex_home),
                log: bound.log.clone(),
            }));
            self.bound = Some(bound);
        }
    }

    fn engine(
        &mut self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        Ok(Box::new(Driven(self.build(store, values, managed, plug)?)))
    }

    fn compatibility_tick(&mut self) {
        // QuotaReader starts its worker only for an old or absent reading.
        // No look or store lock waits for the process.
        if let Some(refresh) = &self.refresh
            && let Some(gate) = &self.gate
            && matches!(compat::relay(&gate.state, wall()), Some(RelayStatus::On(_)))
        {
            refresh();
        }
    }

    fn app_identity(&mut self) -> Res<Value> {
        let gate = self
            .gate
            .as_ref()
            .ok_or_else(|| Fault::named("EngineNotJoined", ""))?;
        let id = compat::relay(&gate.state, wall()).and_then(|beat| beat.identity());
        Ok(id.map_or(Value::Null, |id| {
            Value::Array(vec![id.pid.into(), id.started_at.into()])
        }))
    }

    fn engine_state(&self) -> String {
        self.gate
            .as_ref()
            .map_or("unknown", |gate| gate.word())
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::Scratch;
    use app_antigravity::relay::{
        document::{Beat, Identity},
        name::HomeKind,
    };
    use car_control::host::SystemHost;
    use car_watcher::{clock::LogClock, parts::AppParts};

    #[test]
    fn requires_a_relay_and_credit_safety() {
        let on = || {
            Some(RelayStatus::On(Beat {
                identity: Identity {
                    pid: 42,
                    started_at: 1760000000.0,
                },
                version: None,
                takes_model: false,
                takes_records: false,
                drop_folder: "requests",
            }))
        };
        let safe = CreditGuard::AfterResetOnly;
        assert_eq!(
            app_antigravity::readiness::desktop_verdict(false, &on().unwrap(), safe, || panic!()),
            Verdict::Unknown
        );
        for missing in [None, Some(RelayStatus::Stale), Some(RelayStatus::Off)] {
            assert_eq!(state(missing, safe, || Verdict::Verified), "unknown");
        }
        assert_eq!(
            state(on(), CreditGuard::RunSetting { works: false }, || {
                Verdict::Checked
            }),
            "unknown"
        );
        assert_eq!(state(on(), safe, || Verdict::Incompatible), "incompatible");
        assert_eq!(
            state(on(), safe, || Verdict::Compatible),
            "structurally_compatible"
        );
    }

    struct NoLinks;
    impl car_store::session::Links for NoLinks {
        fn is_symlink(&self, _: &Path) -> bool {
            false
        }
    }

    #[test]
    fn desktop_engine() {
        let scratch = Scratch::new("bound");
        let root = scratch.0.to_str().unwrap();
        let paths = car_config::Paths::new(
            Some(root),
            root,
            &|_| None,
            car_config::Os::here(false, Arc::new(car_watcher::app::Probe)),
        )
        .unwrap();
        let folder = scratch.0.join("desktop");
        std::fs::create_dir(&folder).unwrap();
        std::fs::create_dir_all(&paths.state_dir).unwrap();
        let store = Rc::new(
            Store::open(Path::new(&paths.state_dir), Arc::new(NoLinks))
                .ok()
                .unwrap(),
        );
        let log = car_config::logbook::Logbook::open(&paths.log_file, "", &[]);
        let product = Arc::new(Antigravity::default());
        let host = Arc::new(SystemHost::for_app(root, product.clone()));
        let plug = Arc::new(Guarded::null());
        let bound = Bound {
            paths,
            project_root: root.into(),
            codex_home: folder.to_str().unwrap().into(),
            codex_exe: None,
            host,
            log: SharedLog::new(log, LogClock::here()),
            home_lock: Rc::new(|| false),
            pending: Default::default(),
            announce: Arc::new(|_, _, _| Ok(false)),
            plug: plug.clone(),
        };
        let mut maker = Maker::new(&product);
        let settings = Map::new();
        let held = car_policy::settings::managed::parse(&Value::Null);
        assert!(
            product
                .maker()
                .engine(&store, &settings, &held, plug.clone())
                .is_err()
        );
        let asked = Rc::new(std::cell::Cell::new(false));
        let observe = asked.clone();
        maker.refresh = Some(Box::new(move || observe.set(true)));
        maker.bind(bound);
        maker.compatibility_tick();
        let engine = maker
            .build(&store, &settings, &held, plug.clone())
            .ok()
            .unwrap();
        assert_eq!(
            engine.home_key,
            antigravity_io::home::key(HomeKind::Record, &folder).unwrap()
        );
        assert!(!(engine.home_lock)().unwrap());
        assert_eq!((engine.engine_state)().unwrap(), Value::from("unknown"));
        assert_eq!(maker.unmatched(), None);
        assert!(!asked.get());
        assert_eq!(maker.app_identity().ok(), Some(Value::Null));
        let now = wall().floor();
        let beat = app_antigravity::relay::document::beat_document(
            Identity {
                pid: 42,
                started_at: now,
            },
            now,
            "1",
        )
        .unwrap();
        std::fs::write(
            scratch
                .0
                .join(product_names::RELAY_DIR)
                .join("heartbeat.json"),
            beat.to_string(),
        )
        .unwrap();
        maker.compatibility_tick();
        assert!(asked.get());
        assert_eq!(
            maker.app_identity().ok(),
            Some(Value::Array(vec![42.into(), now.into()]))
        );
        assert!(maker.engine(&store, &settings, &held, plug).is_ok());
    }
}
