//! The Codex app another person runs on this PC, who lets everyone ask about its processes, is never this person's: the
//! engine beside it, signed by OpenAI in a folder of that person's, is not listed, started or waited for. One test in a
//! file of its own: the stand-in process list is this process's variable.

use car_codex::errors::{Error, Result};
use car_codex::pairing;
use car_codex::system::{System, object};
use car_machine::json::Value;
use car_platform::realworld::NO_REAL_PROCESSES;

const MAIN: &str =
    r"X:\Programs\WindowsApps\OpenAI.Codex_26.1.0.0_x64__2p2nqsd0c76g0\app\ChatGPT.exe";
const OURS: &str = r"X:\Ours\codex.exe";
const THEIRS: &str = r"X:\Theirs\codex.exe";

/// car-platform's own list of processes; every engine is signed by OpenAI.
struct Pc;

impl System for Pc {
    fn env(&self, name: &str) -> Option<String> {
        (name == "ProgramW6432").then(|| r"X:\Programs".to_owned())
    }
    fn processes_named(&self, names: &[&str], families: &[&str]) -> Result<Vec<Value>> {
        Ok(car_platform::kernel::processes_named(names, families)?
            .into_iter()
            .map(|each| {
                object(vec![
                    ("pid", Value::from(i64::from(each.pid))),
                    ("parent", Value::from(i64::from(each.parent))),
                    (
                        "path",
                        each.path.as_deref().map_or(Value::Null, Value::from),
                    ),
                    (
                        "created",
                        each.created
                            .map_or(Value::Null, |at| Value::from(at as i64)),
                    ),
                    (
                        "family",
                        each.family.as_deref().map_or(Value::Null, Value::from),
                    ),
                ])
            })
            .collect())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok(pairing::OPENAI_SIGNER.to_owned())
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        true
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

#[test]
fn another_person_s_codex_app_is_neither_this_one_s_nor_in_its_way() {
    let list = std::env::temp_dir().join(format!("car-another-account-{}.txt", std::process::id()));
    // SAFETY: this file's one test, before anything else runs.
    unsafe { std::env::set_var(NO_REAL_PROCESSES, &list) };
    let runs = |lines: &[String]| {
        std::fs::write(&list, lines.join("\n")).unwrap();
        pairing::reset();
        let rows = pairing::inventory(&Pc).unwrap();
        (
            pairing::app_engines(&Pc),
            pairing::app_running(&Pc, &rows).unwrap(),
            rows,
        )
    };
    let app = |pid: i64, engine: &str, whose: &str| {
        [
            format!("{pid}\t1\tChatGPT.exe\t{MAIN}\t{pid}\t\t{whose}"),
            format!(
                "{}\t{pid}\tcodex.exe\t{engine}\t{}\t\t{whose}",
                pid + 1,
                pid + 1
            ),
        ]
    };
    let (theirs, ours) = (app(5100, THEIRS, "other account"), app(4100, OURS, ""));

    // This person's app is closed: nothing of theirs is an engine to look for or to start.
    let (engines, running, rows) = runs(&theirs);
    assert_eq!(
        engines,
        Err(Error::Adapter("desktop_main_missing_or_ambiguous"))
    );
    assert!(!running);
    assert_eq!(pairing::engines_instead(&Pc, &rows, OURS), Ok(Vec::new()));
    // Both are open: this one's alone is paired, as if the other were not there.
    let (engines, running, _) = runs(&[ours, theirs].concat());
    assert_eq!((engines, running), (Ok(vec![OURS.to_owned()]), true));
    let _ = std::fs::remove_file(&list);
}
