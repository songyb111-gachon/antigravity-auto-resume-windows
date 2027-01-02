//! One bound desktop, one memory of quota and one dispatch lock per watcher.
use crate::{
    Antigravity, Standard, bind, compat, joined,
    parts::{Updated, running},
    relay::Last,
    starts,
};
use antigravity_io::{clock::SystemClock, compat::DesktopVerdict, home, relay::seen::RelaySeen};
use app_antigravity::{
    readiness::{CreditGuard, compat::Verdict},
    relay::name::HomeKind,
    relay::{
        Outcome,
        document::{Identity, RelayStatus},
    },
};
use car_engine::{
    Engine, Given,
    impossible::{LOOK_EVERY_SECONDS, USAGE_BROKEN_REASONS, relay_facts},
};
use car_machine::{
    domain::profiles::THIS,
    json::{Map, Value},
    vocab_gen::domain_states::WAITING,
};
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
    watchloop::{RecoveryFacts, TickEngine},
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex},
};

struct Gate {
    state: PathBuf,
    verdict: RefCell<DesktopVerdict>,
    desktop: PathBuf,
    log: SharedLog,
    seen: RefCell<Seen>,
}

/// The memory of a relay seen on, and the last two looks for a running app (`_relay_seen`, `_desktop_looks`).
struct Seen {
    memory: RelaySeen,
    asked: Option<f64>,
    before: bool,
    open: bool,
}

impl Seen {
    fn new(memory: RelaySeen) -> Self {
        Self {
            memory,
            asked: None,
            before: false,
            open: false,
        }
    }

    /// Whether Antigravity runs, and ran at the look a minute before: its relay needs a moment after a start
    /// (`_desktop_stays_open`).
    fn stays_open(&mut self, now: f64, open: impl FnOnce() -> Option<bool>) -> bool {
        if self
            .asked
            .is_none_or(|at| now < at || now - at >= LOOK_EVERY_SECONDS)
        {
            self.before = self.open;
            self.open = open() == Some(true);
            self.asked = Some(now);
        }
        self.before && self.open
    }
}

/// `_recovery_facts` for the reasons the waiting records carry: whether the relay is on, and what holds against it. The
/// last answer counts only against the relay that gave it.
fn facts(
    reasons: &BTreeSet<String>,
    on: impl FnOnce() -> Option<Identity>,
    last: Option<(Outcome, Identity)>,
) -> RecoveryFacts {
    let told = |each: &&str| reasons.contains(*each);
    if !THIS
        .relay_waits
        .iter()
        .chain(USAGE_BROKEN_REASONS)
        .any(told)
    {
        return (None, BTreeMap::new());
    }
    let on = on();
    let same = on.is_some() && on == last.map(|(_, relay)| relay);
    let end = last.map(|(end, _)| end.text());
    (
        Some(on.is_some()),
        relay_facts(reasons, end.as_deref(), Some(same)),
    )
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
    /// The version before an update, while the relay that version saw has not come on again and Antigravity runs: only a
    /// restart of Antigravity takes the new relay.
    fn unseen(&self, now: f64, open: impl FnOnce() -> Option<bool>) -> Option<String> {
        let mut seen = self.seen.try_borrow_mut().ok()?;
        if seen.memory.seen_current() {
            return None;
        }
        let on = matches!(compat::relay(&self.state, now)?, RelayStatus::On(_));
        let stays = !on && seen.memory.updated_from().is_some() && seen.stays_open(now, open);
        seen.memory
            .look(Some(on), Some(stays), |line| self.log.info(line))
    }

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
    find: Option<crate::parts::BoundFinder>,
    quota: Option<Standard>,
    updated: Updated,
    watcher_state: Arc<Mutex<Option<PathBuf>>>,
    dispatch: Arc<Mutex<()>>,
    last: Last,
}

impl Maker {
    pub fn new(product: &Antigravity) -> Self {
        Self {
            bound: None,
            gate: None,
            find: product.program.clone(),
            quota: None,
            updated: product.updated.clone(),
            watcher_state: product.watcher_state.clone(),
            dispatch: Arc::default(),
            last: Last::default(),
        }
    }

    // Start a fresh reader for every binding. A cached reading from a previous
    // product folder must never follow the maker to a different one.
    fn bind_quota(&mut self, paths: &car_config::Paths) {
        self.quota = self.find.clone().map(|find| {
            let state = PathBuf::from(&paths.state_dir);
            Standard::new(Arc::new(move || find(&state)))
        });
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
        let last = self.last.clone();
        let parts = match &self.quota {
            Some(standard) => standard.parts_with(home, product, last),
            // The absence of an approved quota CLI is not a reading.
            None => bind(home, product, Arc::new(SystemClock), |_, _| None, last),
        }
        .map_err(|_| missing())?;
        let key = parts.scope.root.as_str().to_owned();
        let default = key.clone();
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
        // The main folder has a key of its own; without this the core never clears its file of one-time messages.
        engine.default_home_key = default;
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
    .tracked(&bound.pending)
}

impl EngineMaker for Maker {
    fn bind(&mut self, bound: Bound) {
        self.bound = None;
        self.gate = None;
        self.quota = None;
        if bound.host.parts().app() == car_brand::names::THIS.id {
            let state = PathBuf::from(&bound.paths.state_dir);
            self.bind_quota(&bound.paths);
            let bundled = compat::data(&bound.project_root).join(product_names::COMPAT_DATA);
            let version = car_config::codex::version(&bound.project_root, &mut |line| {
                bound.log.info(line);
            });
            let memory = RelaySeen::open(state.join(product_names::RELAY_SEEN), Some(&version));
            self.gate = Some(Rc::new(Gate {
                seen: RefCell::new(Seen::new(memory)),
                verdict: RefCell::new(DesktopVerdict::new(&bundled, &compat::cache(&state))),
                state,
                desktop: PathBuf::from(&bound.codex_home),
                log: bound.log.clone(),
            }));
            self.bound = Some(bound);
        }
        self.updated.set(None);
        *self
            .watcher_state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            self.gate.as_ref().map(|gate| gate.state.clone());
    }

    fn engine(
        &mut self,
        store: &Rc<Store>,
        values: &Map,
        managed: &Managed,
        plug: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        let driven = Driven(self.build(store, values, managed, plug)?);
        match &self.quota {
            Some(reader) => Ok(Box::new(crate::heartbeat::Dashboard(
                driven,
                Rc::clone(&reader.quota),
            ))),
            None => Ok(Box::new(driven)),
        }
    }

    fn compatibility_tick(&mut self) {
        if let Some(gate) = &self.gate {
            self.updated
                .set(gate.unseen(wall(), || running(starts().as_deref())));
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

    fn recovery_facts(&mut self, store: &Store, engine: &mut dyn TickEngine) -> Res<RecoveryFacts> {
        let missing = || Fault::named("EngineNotJoined", "");
        let gate = self.gate.as_ref().ok_or_else(missing)?;
        let key = home::key(HomeKind::Record, &gate.desktop).map_err(|_| missing())?;
        let waiting = WAITING.iter().map(ToString::to_string).collect::<Vec<_>>();
        let rows = store.records_in(&waiting, Some(&key))?;
        let held = rows.iter().filter_map(|row| row.get("last_error"));
        let handed = engine.handed_waits();
        let reasons = held
            .chain(handed.iter().map(|(_, reason)| reason))
            .filter_map(car_watcher::join::text)
            .map(str::to_owned)
            .collect();
        let on = || compat::relay(&gate.state, wall())?.identity();
        Ok(facts(&reasons, on, self.last.get()))
    }

    fn engine_state(&self) -> String {
        self.gate
            .as_ref()
            .map_or("unknown", |gate| gate.word())
            .into()
    }
}

#[cfg(test)]
mod tests;
