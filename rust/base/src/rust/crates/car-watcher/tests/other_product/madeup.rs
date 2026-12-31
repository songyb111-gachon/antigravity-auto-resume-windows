//! The made-up product: names, one reader and an engine that only counts. What it has no notion of is absent, and what
//! nobody may ask it here panics.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use car_control::host::Host;
use car_control::parts::{Compatibility, Names, Parts, evidence};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use car_policy::plug::Guarded;
use car_policy::settings::{managed::Managed, os::Os};
use car_store::session::Store;
use car_watcher::app::EngineMaker;
use car_watcher::fail::Res;
use car_watcher::parts::{AppParts, CommandLine, HomeReader, Unread, Written};
use car_watcher::watchloop::TickEngine;

pub const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
pub const TURN: &str = "0a1b2c3d-0002-7000-8000-000000000002";
pub const NAME: &str = "A talk of the made-up app";

type Asked = Arc<Mutex<Vec<&'static str>>>;

#[derive(Default)]
pub struct Madeup {
    pub home: Mutex<String>,
    asked: Asked,
}

impl Madeup {
    pub fn count(&self, what: &str) -> usize {
        let asked = self.asked.lock().unwrap();
        asked.iter().filter(|each| **each == what).count()
    }
    fn note(&self, what: &'static str) {
        self.asked.lock().unwrap().push(what);
    }
}

struct Talks;
impl Names for Talks {
    fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map> {
        let name = Map::from_iter([(Str::from("name"), Value::from(NAME))]);
        threads
            .iter()
            .map(|thread| ((*thread).to_owned(), name.clone()))
            .collect()
    }
    fn project_key(&self, _: &str) -> Option<String> {
        None
    }
    fn elsewhere(&self, _: &str) -> Option<Box<dyn Names>> {
        None
    }
}

impl Parts for Madeup {
    fn app(&self) -> &'static str {
        "madeup"
    }
    fn home(&self) -> String {
        self.home.lock().unwrap().clone()
    }
    fn names(
        &self,
        _: Arc<dyn Os + Send + Sync>,
        home: &str,
        _: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        assert!(Path::new(home).ends_with("madeup data"), "{home}");
        Some(Box::new(Talks))
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        None
    }
    fn app_running(&self) -> Option<bool> {
        None
    }
    fn layout(&self, _: &str) -> Value {
        Value::Null
    }
}

impl AppParts for Madeup {
    fn maker(&self) -> Box<dyn EngineMaker> {
        self.note("maker");
        Box::new(Joined(self.asked.clone()))
    }
    fn primary_record_keys(&self, home: &str) -> Vec<String> {
        assert_eq!(home, *self.home.lock().unwrap());
        vec![super::PRIMARY.into(), super::PREVIOUS.into(), String::new()]
    }
    fn home_reader(&self, host: &Arc<dyn Host>, _: &str, home: &str) -> Res<Box<dyn HomeReader>> {
        assert_eq!(host.parts().app(), "madeup");
        Ok(Box::new(Reader(home.to_owned(), self.asked.clone())))
    }
    fn source(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn car_engine::Source>> {
        Ok(Box::new(Silent))
    }
    fn commands(&self) -> Option<&dyn CommandLine> {
        panic!("no command line runs here")
    }
    fn setup_finds_app(&self) -> bool {
        panic!("nothing is installed here")
    }
}

struct Reader(String, Asked);
impl HomeReader for Reader {
    fn home(&self) -> &str {
        &self.0
    }
    fn written(&self) -> Result<Written, Unread> {
        Ok(Written {
            state_written: None,
            history_written: Some(1_000.0),
        })
    }
    fn cloud_tasks(&self) -> Option<i64> {
        None
    }
    fn passed_over(&self, _: f64, _: f64, _: usize, _: f64) -> Result<Map, Unread> {
        Err(Unread::Failed)
    }
    fn rescan_evidence(&self, thread: &str, turn: &str) -> &'static str {
        self.1.lock().unwrap().push("evidence");
        assert_eq!((thread, turn), (THREAD, TURN));
        evidence::LATER_MESSAGE
    }
}

struct Joined(Asked);
impl EngineMaker for Joined {
    fn engine(
        &mut self,
        _: &Rc<Store>,
        _: &Map,
        _: &Managed,
        _: Arc<Guarded>,
    ) -> Res<Box<dyn TickEngine>> {
        Ok(Box::new(Counting(self.0.clone())))
    }
}

struct Counting(Asked);
impl car_watcher::waking::Sleeper for Counting {
    fn after_sleep(&mut self, _: f64, _: f64, _: f64) -> Res<()> {
        Ok(())
    }
}
impl car_watcher::afterwork::Activity for Counting {
    fn activity(&mut self, _: &[String]) -> Res<Value> {
        Ok(Value::Null)
    }
    fn follow_option(&self) -> Option<Value> {
        None
    }
}
impl TickEngine for Counting {
    fn tick(&mut self) -> Res<()> {
        self.0.lock().unwrap().push("tick");
        Ok(())
    }
    fn watch_needed(&mut self) -> Res<bool> {
        Ok(false)
    }
    fn watch(&mut self) -> Res<()> {
        Ok(())
    }
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        Ok(None)
    }
    fn detection_failed(&self) -> Option<bool> {
        Some(false)
    }
    fn handed_waits(&self) -> Map {
        Map::new()
    }
    fn apply_policy(&mut self, _: &Value, _: &Managed) {}
    fn set_retiring(&mut self, _: bool) {}
    fn latest_failures(&mut self, _: f64) -> Res<Vec<Value>> {
        Ok(Vec::new())
    }
}

/// The engine's reader for a product that lists nothing: every question is refused, except that the failed turn is not
/// in what it lists (which sends Rescan to the evidence).
struct Silent;

macro_rules! refused {
    ($(fn $name:ident(&self $(, _: $arg:ty)* $(,)?) -> $out:ty;)+) => {
        $(fn $name(&self, $(_: $arg),*) -> Py<$out> {
            Err("NotImplementedError")
        })+
    };
}

impl car_scheduler::Source for Silent {
    refused! {
        fn marker_rows(&self, _: &str, _: &str) -> Vec<Map>;
        fn queued_rows(&self, _: &str, _: &str) -> Vec<Map>;
        fn queue_row(&self, _: &str, _: &str, _: &str) -> Map;
        fn later_turns(&self, _: &str, _: &Value, _: Option<&str>, _: &str) -> Vec<Map>;
        fn foreign_queued(&self, _: &str, _: &str) -> i64;
    }
}

impl car_engine::Source for Silent {
    fn turn_observation(&self, _: &str, _: &str, _: &str) -> Py<Map> {
        Ok(Map::from_iter([(Str::from("found"), Value::Bool(false))]))
    }
    fn set_kinds(&mut self, _: &BTreeSet<String>, _: &BTreeSet<String>) {}
    refused! {
        fn latest(&self, _: &str) -> Option<Map>;
        fn progress(&self, _: &str, _: &Value, _: Option<&str>) -> Map;
        fn latest_failures(&self, _: f64, _: &[&str], _: bool, _: bool) -> Vec<Map>;
        fn passed_over(&self, _: f64, _: f64, _: &BTreeSet<String>) -> Map;
        fn reset_hint(&self, _: &str, _: &str) -> Map;
        fn failure_snapshot(&self, _: &str, _: &str) -> Map;
        fn turn_markers(&self, _: &str, _: &str, _: &[String]) -> Vec<String>;
        fn turn_progress(&self, _: &str, _: &str) -> Option<bool>;
        fn marker_presence(&self, _: &str, _: &str) -> Map;
        fn projection(&self, _: &str) -> Map;
        fn project_key(&self, _: &str) -> Option<String>;
        fn task_facts(&self, _: &str, _: bool, _: bool) -> Map;
        fn stalled_turns(&self, _: f64, _: f64, _: f64) -> Vec<Map>;
        fn activity(&self, _: &[String], _: f64, _: &Value) -> Map;
        fn newer_than_engine(&self, _: &str, _: &BTreeSet<String>, _: &Value) -> bool;
        fn taken(&self, _: &str, _: &BTreeSet<String>, _: &BTreeSet<String>) -> bool;
        fn detect(&self, _: &Value) -> Option<Map>;
        fn admissible(&self, _: &Value) -> Option<Map>;
        fn needing(&self, _: &Value, _: &[&str]) -> Option<Map>;
    }
}
