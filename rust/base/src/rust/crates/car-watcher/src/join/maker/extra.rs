//! A different writer changes only the engine of the home that saw it.
use super::*;

pub struct HomeTransport {
    transport: Arc<Transport>,
    default: String,
    stamp: Stamp,
    may_act: Box<dyn Fn(&Codex) -> bool>,
    due: f64,
    wait: f64,
}

impl HomeTransport {
    pub fn new(transport: Arc<Transport>, may_act: impl Fn(&Codex) -> bool + 'static) -> Self {
        let default = held(&transport).codex_exe.clone();
        Self {
            transport,
            stamp: file_stamp(&default),
            default,
            may_act: Box::new(may_act),
            due: 0.0,
            wait: ELSEWHERE_FIRST_WAIT,
        }
    }
}

impl HomeBackend for HomeTransport {
    fn app_identity(&mut self) -> Res<Value> {
        held(&self.transport)
            .app_identity()
            .map(|found| found.unwrap_or(Value::Null))
            .map_err(|error| codex_failed(&error))
    }

    fn refresh(&mut self, now: f64, rebuild: &mut dyn FnMut() -> Res<()>) -> Res<()> {
        // A worker keeps this inner Arc from preparation through the launch guard.
        if Arc::strong_count(&self.transport.0) != 1 {
            return Ok(());
        }
        let mut backend = held(&self.transport);
        // A replacement at the same path invalidates usage immediately,
        // including on a pinned build and during rediscovery backoff.
        let changed = file_stamp(&backend.codex_exe) != self.stamp;
        if !changed && (backend.named_engine || now < self.due) {
            return Ok(());
        }
        let alternate = normcase(&backend.codex_exe) != normcase(&self.default);
        // The dispatch gate can prevent a blocked build from ever seeing
        // that another build now holds the conversation.
        let reset = changed || (alternate && !(self.may_act)(&backend));
        if !reset && !backend.home_writer_pending() {
            if alternate {
                self.due = now + ELSEWHERE_FIRST_WAIT;
            }
            return Ok(());
        }
        self.due = now + self.wait;
        self.wait = (self.wait * 2.0).min(ELSEWHERE_LONGEST_WAIT);
        let next = if reset {
            let mut next = at(&backend, &self.default);
            next.named_engine = backend.named_engine;
            if next.codex_home != backend.codex_home || next.codex_exe != self.default {
                return Ok(());
            }
            next
        } else {
            let config = car_config::Os::here(false, Arc::new(crate::app::Probe));
            let Some(next) = backend.home_writer(&config) else {
                return Ok(());
            };
            next
        };
        let stamp = file_stamp(&next.codex_exe);
        if normcase(&next.codex_exe) != normcase(&self.default)
            && (stamp.is_none() || !(self.may_act)(&next))
        {
            return Ok(());
        }
        // The new engine shares this transport. Build it first so a failure
        // cannot expose the next backend to the old engine's cached permission.
        drop(backend);
        rebuild()?;
        *held(&self.transport) = next;
        self.stamp = stamp;
        if !reset {
            self.wait = ELSEWHERE_FIRST_WAIT;
        }
        Ok(())
    }
}

fn at(old: &Codex, path: &str) -> Codex {
    Codex::new(
        Arc::clone(&old.system),
        &old.codex_home,
        path,
        true,
        &old.product_version,
    )
}

impl Joined {
    pub(super) fn make_home_backend(&mut self, path: &str, exe: &str) -> Res<Box<dyn HomeBackend>> {
        let version = Self::version(self.bound()?);
        let system = self.system();
        let mut backend = Codex::new(system, path, exe, true, &version);
        backend.named_engine = self
            .backend
            .borrow()
            .as_ref()
            .is_some_and(|default| held(default).named_engine);
        let transport = Arc::new(Transport::new(backend));
        self.homes.retain(|_, t| Arc::strong_count(t) > 1);
        self.homes.insert(path.to_owned(), Arc::clone(&transport));
        Ok(Box::new(self.home_transport(transport)))
    }

    pub(super) fn home_transport(&self, transport: Arc<Transport>) -> HomeTransport {
        let evaluator = Rc::clone(&self.compat);
        HomeTransport::new(transport, move |backend| {
            evaluator.borrow().as_ref().is_some_and(|e| {
                matches!(
                    e.acting_for(backend),
                    "verified" | "checked" | "structurally_compatible"
                )
            })
        })
    }

    // The evaluator already loaded the registry for this tick. Weigh a different
    // version against that same data without publishing another home's report.
    pub(super) fn home_compatibility(
        &self,
        given: &mut Given,
        backend: &Arc<Transport>,
        exe: &str,
    ) {
        let ordinary = given.engine_state.take().expect("joined engine");
        let evaluator = Rc::clone(&self.compat);
        let transport = Arc::clone(backend);
        let default = normcase(exe);
        given.engine_state = Some(Box::new(move || {
            let backend = held(&transport);
            if normcase(&backend.codex_exe) == default {
                return ordinary();
            }
            Ok(Value::from(
                evaluator
                    .borrow()
                    .as_ref()
                    .map_or("unknown", |e| e.acting_for(&backend)),
            ))
        }));
    }
}

impl Joined {
    pub(super) fn build_home(
        &mut self,
        store: &Rc<Store>,
        path: &str,
        exe: &str,
        key: &str,
        lock: Rc<RefCell<Box<dyn HeldLock>>>,
        (values, managed): (&Map, &Managed),
    ) -> Res<Box<dyn TickEngine>> {
        let backend = match self.homes.get(path) {
            Some(found) => Arc::clone(found),
            None => {
                self.home_backend(path, exe)?;
                Arc::clone(&self.homes[path])
            }
        };
        let bound = self.bound()?;
        let source = self.source(bound, path)?;
        let mut given = self.given(
            bound,
            path,
            key,
            Box::new(move || Ok(lock.borrow().held())),
            Arc::new(Guarded::null()),
        )?;
        self.home_compatibility(&mut given, &backend, exe);
        let (source, timer) = timed::attach(source, &backend, &mut self.breaks.borrow_mut());
        let mut engine = Engine::new(
            Box::new(EngineStore(Rc::clone(store), None)),
            Box::new(CodexSource(source)),
            Box::new(backend),
            given,
        );
        engine.word_wait = self.word_wait.clone();
        engine.reconciliation_log = Some(bound.log.reconciliation());
        engine.awake = Some(car_platform::power::awake_seconds);
        engine.monotonic = Box::new(crate::clock::monotonic);
        engine.apply_policy(&Value::Object(values.clone()), Some(managed.clone()));
        Ok(timed::drive(Driven(engine), timer))
    }
}
