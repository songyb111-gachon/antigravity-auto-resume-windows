//! v0.6.29 (bug hunt ADVE-10 and its review): how an automatic account switch ends - counted before the app is closed, put
//! back whatever became of the waits, and not counted where nothing was closed.
//!
//! The real look and the real swap over a scratch home: a stand-in seal, restart, account read and process list. No
//! account, sign-in, process or app of this PC is asked.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use car_adv::engine::autoswitch::{self, AutoSwitch, Hands, Seams, Worldly};
use car_adv_codex::codex::account::{Opener, Session};
use car_adv_codex::codex::authfile::Fault;
use car_adv_codex::codex::swap::World;
use car_adv_store::profiles::Profiles;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::scoped::Scoped;
use car_adv_store::state::seam::Tokens;
use car_adv_store::state::seam::accounts::{Failure, Host};
use car_machine::json::Value;
use car_policy::plug::{ReadFailed, View};

const NOW: f64 = 1_800_000_000.0;

fn json(text: &str) -> Value {
    car_machine::compat::loads(text).unwrap()
}

#[derive(Debug)]
struct Links;
impl car_config::Links for Links {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

struct Counter(AtomicUsize);
impl Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let next = self.0.fetch_add(1, Ordering::SeqCst) + 1;
        format!("{next:0>width$x}", width = count * 2)
    }
}

struct Seal(Counter, String);
impl Host for Seal {
    fn seal(&self, data: &[u8]) -> Result<Vec<u8>, Failure> {
        if let Value::Object(row) = &json(std::str::from_utf8(data).unwrap()) {
            if self.1.starts_with("case-failed")
                && row
                    .get("failed_at")
                    .is_some_and(|v| !matches!(v, Value::Null))
            {
                return Err(Failure("metadata write failed".into()));
            }
            if self.1 == "case-times"
                && matches!(row.get("times"), Some(Value::Array(times)) if times.len() == 10)
            {
                return Err(Failure("times write failed".into()));
            }
        }
        Ok([b"SEALED:", data].concat())
    }
    fn open(&self, blob: &[u8]) -> Result<Vec<u8>, Failure> {
        blob.strip_prefix(b"SEALED:")
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Failure("not sealed".into()))
    }
    fn lock(&self, _: &Path, _: f64) -> Result<Box<dyn std::any::Any>, Failure> {
        Ok(Box::new(()))
    }
    fn private(&self, _: &Path) {}
    fn sweep(&self, _: &Path, _: Option<&Path>) {}
    fn unwind(&self, _: &Value, _: Option<&Path>) -> bool {
        true
    }
    fn token(&self, count: usize) -> String {
        self.0.hex(count)
    }
}

struct Quiet {
    tokens: Counter,
    system: car_codex::system::Platform,
}
impl Worldly for Quiet {
    fn world(&self) -> World<'_> {
        World {
            tokens: &self.tokens,
            private: &|_| true,
            pause: &|_| {},
            inventory: &|| Some(Vec::new()),
            own: &Vec::new,
            system: &self.system,
            app_running: &|| Some(false),
            clock: &|| 0.0,
            sleep: &|_| {},
        }
    }
}

struct NoSession;
impl Opener for NoSession {
    fn open(&self, _: Option<&Path>) -> Result<Box<dyn Session + '_>, Fault> {
        panic!("a session")
    }
}

/// One wait until `gone`.
struct Waits(Arc<AtomicUsize>);
impl View for Waits {
    fn settings(&self) -> Result<Value, ReadFailed> {
        Ok(json(r#"{"enabled":true}"#))
    }
    fn records_in(&self, _: &[&str]) -> Result<Vec<Value>, ReadFailed> {
        let row = r#"{"category":"usage_limit","state":"waiting_reset","detected_at":1799999000,
            "interruption_id":"one"}"#;
        Ok(if self.0.load(Ordering::SeqCst) == 0 {
            vec![json(row)]
        } else {
            Vec::new()
        })
    }
}

fn sign_in(name: &str) -> Vec<u8> {
    format!(
        r#"{{"OPENAI_API_KEY":null,"tokens":{{"id_token":"synthetic-{name}","refresh_token":"r"}},"last_refresh":"2026-01-01T00:00:00Z"}}"#
    )
    .into_bytes()
}

/// What one look left: how often the app was restarted, how many switches were counted as each restart began, the sign-in
/// in place at the end, and the switches counted then (None: no file of them).
struct Left {
    counted_at: Vec<usize>,
    in_place: Vec<u8>,
    counted: Option<usize>,
}

fn counted(folder: &Path) -> Option<usize> {
    let data = std::fs::read(folder.join("switch.times")).ok()?;
    let Value::Object(found) = &json(std::str::from_utf8(&data["SEALED:".len()..]).unwrap()) else {
        panic!("the times");
    };
    let Some(Value::Array(times)) = found.get("times") else {
        panic!("the times");
    };
    Some(times.len())
}

/// A look that switches to a saved account and finds `answers` signed in after it. The waits are gone once the app is
/// closed where `goes`; where not `closes`, it is not closed at all.
fn look(name: &str, answers: &'static str, goes: bool, closes: bool) -> Left {
    autoswitch::install_replaced(Box::new(|method, _| match method {
        "why_not" => Some(Ok(Value::Null)),
        "choose" => Some(Ok(Value::from(TARGET.lock().unwrap().as_str()))),
        _ => None,
    }));
    static TARGET: Mutex<String> = Mutex::new(String::new());
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let home: PathBuf =
        std::env::temp_dir().join(format!("car-v0629-fixadv-{name}-{}", std::process::id()));
    let codex = home.join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(codex.join("auth.json"), sign_in("cur@x.com")).unwrap();
    let text = home.to_str().unwrap();
    let paths = car_config::Paths::new(
        Some(text),
        text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .unwrap();
    let state = AdvancedState::new(
        paths.clone(),
        Arc::new(car_adv_policy::registry::shipped(false).unwrap()),
        Box::new(|| NOW),
        Arc::new(Counter(AtomicUsize::new(0))),
    );
    let host = Arc::new(Seal(Counter(AtomicUsize::new(0)), name.to_owned()));
    let store = Profiles::new(&home, host, Box::new(|| NOW));
    let folder = store.directory.clone();
    if name == "case-times" {
        store.note_attempts(&[NOW as i64 - 10; 9]).unwrap();
    }
    let plan = Value::from("plus");
    *TARGET.lock().unwrap() = store
        .save(&sign_in("new@x.com"), &Value::from("new@x.com"), &plan)
        .unwrap();
    // Whose sign-in it is cannot be read while the switch itself is settled: the next look does it.
    static UNKNOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    UNKNOWN.store(name == "case-failed-later", Ordering::SeqCst);
    let gone = Arc::new(AtomicUsize::new(0));
    let counts = Arc::new(Mutex::new(Vec::new()));
    let (leaves, seen, times) = (gone.clone(), counts.clone(), folder.clone());
    let file = codex.join("auth.json");
    let read = file.clone();
    let home_of = codex.clone();
    let code = AutoSwitch::new(Seams {
        store,
        home: Box::new(move || Ok(home_of.clone())),
        session_for: Box::new(NoSession),
        read_real: Box::new(move || {
            let email = if std::fs::read(&read).unwrap() == sign_in("cur@x.com") {
                "cur@x.com"
            } else if UNKNOWN.load(Ordering::SeqCst) {
                return json(r#"{"present":null}"#);
            } else {
                answers
            };
            json(&format!(
                r#"{{"present":true,"plan_word":"plus","email":"{email}","kind":"chatgpt"}}"#
            ))
        }),
        world: Box::new(Quiet {
            tokens: Counter(AtomicUsize::new(0)),
            system: car_codex::system::Platform::new(),
        }),
        hands: Hands {
            restart: Some(Box::new(move |between| {
                seen.lock().unwrap().push(counted(&times).unwrap_or(0));
                if !closes {
                    return Ok(Some((Value::from("not_ended"), Value::Null)));
                }
                leaves.store(usize::from(goes), Ordering::SeqCst);
                between()?;
                Ok(Some((Value::from("restarted"), Value::from("closed"))))
            })),
            idle: Box::new(|| Value::Float(1000.0)),
            busy: Box::new(|| Ok(false)),
            paths,
        },
    });
    let on = || true;
    let scoped = Scoped {
        state: &state,
        capability: Value::from(autoswitch::CAPABILITY),
        on: Some(&on),
        verdict: None,
        armed: None,
    };
    code.look(&scoped, &Waits(gone), NOW).unwrap();
    UNKNOWN.store(false, Ordering::SeqCst);
    if name.starts_with("case-failed") {
        code.settle(&scoped).unwrap();
    }
    let left = Left {
        counted_at: counts.lock().unwrap().clone(),
        in_place: std::fs::read(&file).unwrap(),
        counted: counted(&folder),
    };
    drop(scoped);
    drop(state);
    std::fs::remove_dir_all(home).unwrap();
    left
}

/// The other account does not answer as itself: the one before is put back at once, though the last wait went when the
/// app was closed for the switch.
#[test]
fn a_switch_that_failed_is_put_back_though_nothing_waits_any_more() {
    for (name, goes) in [("back-gone", true), ("back", false)] {
        let left = look(name, "somebody@x.com", goes, true);
        assert!(left.in_place == sign_in("cur@x.com"), "{name}");
        assert_eq!(left.counted_at.len(), 2, "{name}");
        assert_eq!(left.counted, Some(1), "{name}");
    }
}

/// The switch is counted before the app is closed, so a watcher that ends in the middle has counted it; one that was
/// made is counted once, and one where the app was never closed not at all.
#[test]
fn a_switch_is_counted_before_it_is_made() {
    let made = look("made", "new@x.com", false, true);
    assert_eq!((made.counted_at, made.counted), (vec![1], Some(1)));
    assert!(made.in_place == sign_in("new@x.com"));
    let not = look("not-closed", "new@x.com", false, false);
    assert_eq!((not.counted_at, not.counted), (vec![1], None));
    assert!(not.in_place == sign_in("cur@x.com"));
}

#[test]
fn a_failed_profile_write_does_not_forget_the_put_back() {
    for name in ["case-failed", "case-failed-later"] {
        let left = look(name, "somebody@x.com", true, true);
        assert!(left.in_place == sign_in("cur@x.com"), "{name}");
    }
}

#[test]
fn no_tenth_switch_without_a_durable_reservation() {
    let left = look("case-times", "new@x.com", false, true);
    assert!(left.counted_at.is_empty());
    assert!(left.in_place == sign_in("cur@x.com"));
    assert_eq!(left.counted, Some(9));
}

#[test]
fn a_cancelling_wait_is_not_a_reason_to_switch_accounts() {
    struct Cancelling;
    impl View for Cancelling {
        fn records_in(&self, _: &[&str]) -> Result<Vec<Value>, ReadFailed> {
            Ok(vec![
                json(
                    r#"{"interruption_id":"kept","category":"usage_limit","detected_at":1799999000}"#,
                ),
                json(
                    r#"{"interruption_id":"cancelled","category":"usage_limit","detected_at":1799999000,"cancel_requested":true}"#,
                ),
            ])
        }
    }

    assert_eq!(
        autoswitch::waiting(&Cancelling, NOW).unwrap(),
        [json(
            r#"{"interruption_id":"kept","category":"usage_limit","detected_at":1799999000}"#
        )]
    );
}
