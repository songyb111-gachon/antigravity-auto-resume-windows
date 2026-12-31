//! The made-up product: names, one reader and an engine that only counts. What it has no notion of is absent, and what
//! nobody may ask it here panics.
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Host, Judge, Raised};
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
    pub scenario: Mutex<&'static str>,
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

struct Talks(&'static str);
impl Names for Talks {
    fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map> {
        let name = Map::from_iter([(Str::from("name"), Value::from(NAME))]);
        threads
            .iter()
            .map(|thread| ((*thread).to_owned(), name.clone()))
            .collect()
    }
    fn project_key(&self, _: &str) -> Option<String> {
        (self.0 == "projects").then(|| "e".repeat(64))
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
    fn plugin_copy(&self, _: &str, _: &str, paths: &car_config::Paths) -> Option<Value> {
        Some(Value::Object(Map::from_iter([
            ("bound".into(), Value::from(paths.home.as_str())),
            ("matches".into(), Value::Bool(false)),
            ("reason".into(), Value::from("absent")),
        ])))
    }
    fn record_keys(&self, home: &str, primary: bool) -> Option<Vec<String>> {
        Some(if primary {
            self.primary_record_keys(home)
        } else {
            vec![super::FOREIGN.into()]
        })
    }
    fn names(
        &self,
        _: Arc<dyn Os + Send + Sync>,
        home: &str,
        _: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        assert!(Path::new(home).ends_with("madeup data"), "{home}");
        Some(Box::new(Talks(*self.scenario.lock().unwrap())))
    }
    fn desktop(&self, _: &str, paths: &car_config::Paths) -> Option<Map> {
        (*self.scenario.lock().unwrap() == "desktop").then(|| {
            Map::from_iter([
                ("beside".into(), Value::from(paths.state_dir.as_str())),
                ("version".into(), Value::from("1.2.3")),
                ("relay".into(), Value::from("ready")),
                ("home".into(), Value::from("private")),
                ("identity".into(), Value::from("private")),
            ])
        })
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        ["desktop", "flat"]
            .contains(&*self.scenario.lock().unwrap())
            .then_some(self)
    }
    fn app_running(&self) -> Option<bool> {
        None
    }
    fn layout(&self, _: &str) -> Value {
        Value::Null
    }
}

impl AppParts for Madeup {
    fn partial_checkup(&self) -> bool {
        true
    }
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
        Ok(Box::new(Reader(
            home.to_owned(),
            self.asked.clone(),
            *self.scenario.lock().unwrap(),
        )))
    }
    fn source(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn car_engine::Source>> {
        if *self.scenario.lock().unwrap() == "missing" {
            return Err(car_watcher::fail::Fault::named("Unreadable", "missing"));
        }
        Ok(Box::new(Silent))
    }
    fn rescan_judge(&self, _: &Control, _: f64) -> Option<Result<Box<dyn Judge>, Raised>> {
        (*self.scenario.lock().unwrap() == "judge")
            .then(|| Ok(Box::new(Kept(self.asked.clone())) as Box<dyn Judge>))
    }
    fn commands(&self) -> Option<&dyn CommandLine> {
        panic!("no command line runs here")
    }
    fn setup_finds_app(&self) -> bool {
        panic!("nothing is installed here")
    }
}

/// A judge that ends nothing.
struct Kept(Asked);
impl Judge for Kept {
    fn judge(&mut self, _: &Map, _: &[Map]) -> Result<(Value, Value), Raised> {
        self.0.lock().unwrap().push("judge");
        Ok((Value::from("waiting"), Value::Null))
    }
}

struct Reader(String, Asked, &'static str);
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
        match self.2 {
            "unchecked" => Ok(Map::from_iter([("unchecked".into(), Value::from(2))])),
            "unreadable" => Ok(Map::from_iter([("unreadable".into(), Value::Bool(true))])),
            "copied" => {
                let mut entry = super::waiting();
                entry.insert("status".into(), Value::from("failed"));
                Ok(Map::from_iter([(
                    "passed".into(),
                    Value::Array(vec![Value::Object(entry)]),
                )]))
            }
            _ => Err(Unread::Failed),
        }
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

impl Compatibility for Madeup {
    fn view(&self, _: &car_control::parts::Installed<'_>, _: &Path, _: &Map) -> Value {
        Value::Null
    }
    fn live(
        &self,
        _: &car_control::parts::Installed<'_>,
        _: &Path,
        _: &str,
        _: &Value,
    ) -> Result<Value, car_control::host::Raised> {
        unreachable!()
    }
    fn import(
        &self,
        _: &car_control::parts::Installed<'_>,
        _: &Path,
        _: &Str,
        _: &Value,
    ) -> Result<Value, car_control::host::Raised> {
        unreachable!()
    }
    fn refresh(&self, _: &str, _: &Path) -> Result<Value, car_control::host::Raised> {
        unreachable!()
    }
    fn reported(&self, view: &Value) -> Option<car_control::parts::Reported> {
        let Value::Str(version) = super::at(view, "version") else {
            return None;
        };
        Some(car_control::parts::Reported {
            version: version.as_str()?.to_owned(),
            checked: vec!["engine_present"],
        })
    }
    fn worked_here(
        &self,
        view: &Value,
        _: &car_config::Paths,
    ) -> Option<car_control::worked::Worked> {
        use car_control::worked::{COUNTED, Worked};
        if *self.scenario.lock().unwrap() == "flat" {
            return None;
        }
        // The fixture has one recovery placed on this exact desktop version.
        Some(if super::at(view, "version") == &Value::from("1.2.3") {
            Worked {
                state: COUNTED,
                recovered: 1,
                failed: 0,
                neither: 0,
                last_day: None,
            }
        } else {
            Worked::unavailable()
        })
    }
    fn summary(&self, _: &Value) -> Option<Value> {
        None
    }
}
