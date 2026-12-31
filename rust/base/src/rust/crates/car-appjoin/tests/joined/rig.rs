//! The engine's own tick over the made-up app and a real store file in a temp folder.

use crate::store::EngineStore;
use crate::world::{FakeHands, Lent, STOP, World};
use car_appjoin::{AppBackend, AppSource, Join, Parts};
use car_engine::{Engine, Given, Row};
use car_machine::app::ids::RouteId;
use car_machine::app::spec::Edition;
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;
use car_policy::classify::clock::{LocalClock, Tm};
use car_policy::plug::Guarded;
use car_policy::settings::os::Os;
use car_store::{Options, Store};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

struct NoLinks;
impl car_store::session::Links for NoLinks {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

/// Noon of one day, whatever is asked: no test here reads a time of day.
struct Noon;
impl LocalClock for Noon {
    fn localtime(&self, _: f64) -> Py<Tm> {
        Ok(Tm {
            year: 2027,
            mon: 1,
            mday: 15,
            hour: 12,
            min: 0,
            sec: 0,
            wday: 4,
        })
    }
    fn mktime(&self, _: i64, _: i64, _: i64, _: i64, _: i64, _: i64) -> Py<f64> {
        Ok(STOP)
    }
}

struct Paths;
impl Os for Paths {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

/// A folder of one test, gone with the last who holds it.
pub struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl std::ops::Deref for Folder {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

pub fn folder() -> Rc<Folder> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("car-appjoin-{}-{next}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    Rc::new(Folder(folder))
}

/// What the store holds, as a machine that stops now would leave it.
pub fn copy_state(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        // The shared memory of the open connection: it is made again from the log beside it.
        if entry.path().is_file() && !name.to_string_lossy().ends_with("-shm") {
            std::fs::copy(entry.path(), to.join(name)).unwrap();
        }
    }
}

pub fn join(world: &Rc<World>) -> Rc<Join> {
    let clock = world.clone();
    let joined = Join::new(Parts {
        spec: world.spec,
        scope: world.scope.clone(),
        edition: Edition::Standard,
        route: RouteId::lit("queue"),
        app: Box::new(Lent(world.clone())),
        hands: Box::new(FakeHands(world.clone())),
        clock: Box::new(move || clock.clock.get()),
    });
    joined.map_err(|why| format!("{why:?}")).unwrap()
}

pub struct Rig {
    pub world: Rc<World>,
    pub engine: Engine,
    pub store: Rc<Store>,
    pub log: Rc<RefCell<Vec<String>>>,
    /// Last: it goes once the store is closed.
    pub folder: Rc<Folder>,
}

impl Rig {
    /// A new installation, switched on a little before the stop.
    pub fn new(world: &Rc<World>) -> Self {
        let rig = Self::open(world, folder());
        rig.store.set_enabled(true, STOP - 100.0).unwrap();
        rig
    }

    /// A watcher that starts over what a folder holds.
    pub fn open(world: &Rc<World>, folder: Rc<Folder>) -> Self {
        let clock = world.clock.clone();
        let options = Options {
            migrate: true,
            check: true,
            clock: Box::new(move || clock.get()),
            links: Arc::new(NoLinks),
        };
        let store = Store::open_with(&folder, options);
        let store = Rc::new(store.map_err(|error| error.message().to_string()).unwrap());
        let join = join(world);
        let log = Rc::new(RefCell::new(Vec::new()));
        let (clock, told) = (world.clone(), log.clone());
        let given = Given {
            dispatch_lock: None,
            clock: Box::new(move || clock.clock.get()),
            log: Some(Box::new(move |_, event, _| {
                told.borrow_mut().push(event.to_owned())
            })),
            options: Map::new(),
            notify: Some(Box::new(|_, _| Ok(()))),
            language: Some("en".into()),
            home_lock: Some(Box::new(|| Ok(true))),
            engine_state: Some(Box::new(|| Ok(Value::from("verified")))),
            plug: Arc::new(Guarded::null()),
            connectivity: Some(Box::new(|| Ok(Value::Null))),
            home_key: if world.told("named_home") {
                String::new()
            } else {
                "a".repeat(64)
            },
            open_store: false,
            once_words: None,
            draw: Box::new(|| 0.0),
            local: Box::new(Noon),
            environ: Box::new(|_| None),
            windows_languages: Box::new(Vec::new),
            os: Arc::new(Paths),
        };
        let mut engine = Engine::new(
            Box::new(EngineStore(store.clone(), None)),
            Box::new(AppSource(join.clone())),
            Box::new(AppBackend(join)),
            given,
        );
        let clock = world.clone();
        engine.monotonic = Box::new(move || clock.clock.get() + clock.elapsed_extra.get());
        Self {
            world: world.clone(),
            engine,
            store,
            folder,
            log,
        }
    }

    /// The program ends, however it stood, and starts again over the same folder.
    pub fn restarted(self) -> Self {
        let (world, folder) = (self.world.clone(), self.folder.clone());
        drop(self);
        Self::open(&world, folder)
    }

    pub fn tick(&mut self) {
        let ticked = self.engine.tick();
        assert_eq!(ticked, Ok(()), "log: {:?}", self.log.borrow());
        // What was prepared is either done or dropped, at the end of every tick.
        let sent = i32::try_from(self.world.sent()).unwrap();
        assert_eq!(self.world.prepared.get(), sent);
    }

    /// Ticks until `until`, one every `step` seconds.
    pub fn run(&mut self, until: f64, step: f64) {
        while self.world.clock.get() < until {
            self.world.pass(step);
            self.tick();
        }
    }

    pub fn records(&self) -> Vec<Row> {
        let states: Vec<String> = car_machine::domain::states::RecordState::ALL
            .iter()
            .map(|state| state.as_str().to_owned())
            .collect();
        self.store.records_in(&states, None).unwrap()
    }

    pub fn state(&self, index: usize) -> String {
        let records = self.records();
        text(&records[index], "state")
    }
}

pub fn text(row: &Row, name: &str) -> String {
    match row.get(name) {
        Some(Value::Str(text)) => text.as_str().unwrap().to_owned(),
        other => format!("{other:?}"),
    }
}
