//! Seat fixb (stage 2, the audit's FIX groups in car-adv): each group's Rust test, failing before its fix.
//!
//! - F16: one tended capability whose `make` raises at P8 fails that capability's tend alone - the tick goes on to the
//!   others (the reference let it out of the whole tick: AUDIT "S7.2a (runtime.py, kept): `_tick`'s
//!   `_own(self._code_of(definition), "tend")` ... outside the try").
//!
//! Run: `cargo test --locked -p car-adv --test audit_fixb` (in src/advanced/rust). Every home is a scratch folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use car_adv::capabilities::{Code, Raised, Said, Spoke};
use car_adv::runtime::{self, Options, Shared};
use car_adv_machine::vocabulary::{AutoResult, Measurement, OptionKey};
use car_adv_policy::measured::Table;
use car_adv_policy::registry;
use car_adv_policy::registry::CapabilityDef;
use car_adv_policy::seam::{Edges, Unavailable};
use car_adv_policy::statement::Catalogs;
use car_machine::json::{Map, Value};
use car_policy::plug::{Point, View};

const NOW: f64 = 1_800_000_000.0;

#[derive(Debug)]
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, path: &Path) -> bool {
        car_platform::links::is_symlink(path)
    }
}

struct Counter(Mutex<u64>);

impl car_adv_store::state::seam::Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

/// Nothing of the machine: no view, no measurement, nothing follows.
struct NoEdges;

impl Edges for NoEdges {
    fn default_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn default_live_view(&self) -> Result<Value, Unavailable> {
        Err(Unavailable)
    }
    fn table_for(&self, _engine: Option<&str>) -> Result<Table, Unavailable> {
        Ok(Table::new())
    }
    fn checked_for(
        &self,
        _engine: Option<&str>,
    ) -> Result<std::collections::BTreeMap<Measurement, AutoResult>, Unavailable> {
        Ok(Default::default())
    }
    fn sending_points(&self) -> Vec<Point> {
        Vec::new()
    }
    fn hook_follow(&self, _armed: bool) {}
    fn power_tasks_follow(&self, _armed: bool) {}
    fn account_forget(&self) {}
    fn usage_touched(&self, _key: OptionKey) -> Vec<i64> {
        Vec::new()
    }
    fn usage_order_problem(
        &self,
        _values: &std::collections::BTreeMap<String, std::collections::BTreeMap<OptionKey, i64>>,
        _windows: &[i64],
    ) -> (Option<String>, Option<String>) {
        (None, None)
    }
    fn usage_previews(&self, _now: f64) -> Vec<(i64, Option<String>)> {
        Vec::new()
    }
    fn wording_problem(&self, _words: &Value) -> Option<String> {
        None
    }
    fn wording_limit(&self) -> i64 {
        0
    }
    fn wording_placeholders(&self) -> Vec<String> {
        Vec::new()
    }
}

struct NoView;

impl View for NoView {}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("car-adv-fixb-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the scratch home");
    folder
}

/// A runtime over the shipped registry on `home`, its codes made by `maker`; every capability stands off.
fn runtime_on(home: &Path, maker: Arc<car_adv::capabilities::Maker>) -> Arc<Shared> {
    let text = home.to_string_lossy().into_owned();
    let paths = car_config::Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths");
    Shared::new(
        paths,
        Options {
            registry: Arc::new(registry::shipped(false).expect("the shipped registry")),
            clock: Arc::new(|| NOW),
            policy: Arc::new(|| Ok(car_adv_policy::policy::none())),
            view: Some(Arc::new(|| Ok(Value::Object(Map::new())))),
            measured: Some(Arc::new(|| Ok(Table::new()))),
            live: None,
            catalogs: Catalogs::new(String::new(), Box::new(|| "en".to_owned())),
            edges: Box::new(NoEdges),
            maker,
            tokens: Arc::new(Counter(Mutex::new(0))),
            log: None,
            auto_check: None,
        },
    )
}

// ------------------------------------------------------------------------------------------------------------ F16
static TENDED: AtomicUsize = AtomicUsize::new(0);

/// A run kind's code whose clean-up is counted.
struct Tends;

impl Code for Tends {
    fn tend(&mut self, _view: &dyn View) -> Option<Spoke> {
        TENDED.fetch_add(1, Ordering::SeqCst);
        Some(Ok(Said::Defer))
    }
}

#[test]
fn f16_a_tended_capability_whose_make_raises_fails_only_its_own_tend() {
    let home = scratch("f16");
    let shipped = registry::shipped(false).expect("the shipped registry");
    let tended: Vec<String> = shipped
        .at(Point::Tick)
        .into_iter()
        .map(|definition| definition.id.clone())
        .filter(|id| runtime::tended(id))
        .collect();
    assert!(
        tended.len() >= 2,
        "two tended capabilities at P8: {tended:?}"
    );
    let faulty = tended[0].clone();
    let maker_faulty = faulty.clone();
    let maker = Arc::new(
        move |definition: &CapabilityDef, _: &car_config::Paths| -> Option<Box<dyn Code>> {
            if definition.id == maker_faulty {
                runtime::make_raised(Raised::new("RuntimeError"));
                return None;
            }
            Some(Box::new(Tends))
        },
    );
    let shared = runtime_on(&home, maker);
    TENDED.store(0, Ordering::SeqCst);
    let ticked = shared.enter(|runtime| runtime.tick(&NoView).map(|errands| errands.is_some()));
    assert_eq!(
        ticked.ok(),
        Some(false),
        "the tick goes on past {faulty}'s raising make"
    );
    assert_eq!(
        TENDED.load(Ordering::SeqCst),
        tended.len() - 1,
        "every other tended capability was tended"
    );
    // The next tick asks the faulty make again (nothing is cached of a raise) and still tends the rest.
    let again = shared.enter(|runtime| runtime.tick(&NoView).map(|errands| errands.is_some()));
    assert_eq!(again.ok(), Some(false));
    assert_eq!(TENDED.load(Ordering::SeqCst), 2 * (tended.len() - 1));
    drop(shared);
    let _ = std::fs::remove_dir_all(&home);
}

// ------------------------------------------------------------------------------------------------------------ F17
struct Replies(Option<i64>);

impl car_adv_courier::courier::http::Opener for Replies {
    fn open(
        &self,
        _request: &car_adv_courier::courier::http::Request,
        _most: usize,
    ) -> Result<car_adv_courier::courier::http::Answer, car_adv_courier::courier::http::Fault> {
        Ok(car_adv_courier::courier::http::Answer {
            status: self.0,
            body: Ok(b"ok".to_vec()),
            expired: false,
        })
    }
}

#[test]
fn f17_a_reply_whose_status_is_no_number_is_a_failed_request() {
    use car_adv_courier::courier::http;
    use car_adv_courier::courier::http::Failure;
    let url = "https://ntfy.example.com/a-topic-made-up";
    assert_eq!(
        http::post(url, b"x", &[], 5.0, &Replies(None)),
        Err(Failure::failed("timeout", None)),
        "never read as 200"
    );
    assert_eq!(
        http::post(url, b"x", &[], 5.0, &Replies(Some(200))),
        Ok("2xx")
    );
    assert_eq!(
        http::post(url, b"x", &[], 5.0, &Replies(Some(302))),
        Err(Failure::failed("4xx", Some(302)))
    );
}

// ------------------------------------------------------------------------------------------------------------ F18
#[test]
fn f18_a_record_that_cannot_be_written_is_left_as_it_was() {
    use car_adv::evidence::{self, Fault, MEASUREMENT_FORMAT};
    use car_adv_machine::vocabulary::Verdict;
    let folder = scratch("f18");
    let target = folder.join("measurement-m1.json");
    // A blocked record whose loaded JSON holds a lone surrogate (escaped, as json.dumps writes one).
    let body = format!(
        "{{\r\n  \"format\": \"{MEASUREMENT_FORMAT}\",\r\n  \"step\": \"m1\",\r\n  \"verdict\": \"blocked\",\r\n  \
         \"codex_version\": \"0.155.0\",\r\n  \"observed\": {{\r\n    \"loaded_listed\": true\r\n  }},\r\n  \
         \"x\": \"\\udc80\"\r\n}}\r\n"
    );
    std::fs::write(&target, body.as_bytes()).expect("the record");
    let completed = evidence::complete(
        Measurement::M1,
        Verdict::Fail,
        "not_as_expected",
        &Value::from("0.155.0"),
        "2026-12-01T00:00:00Z",
        Some(&folder),
    );
    assert_eq!(completed, Err(Fault::Raised("UnicodeEncodeError")));
    assert_eq!(
        std::fs::read(&target).expect("the record is still there"),
        body.as_bytes(),
        "the evidence is byte for byte as it was"
    );
    let left: Vec<_> = std::fs::read_dir(&folder)
        .expect("the folder")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(left.len(), 1, "no temporary file is left: {left:?}");
    // A record that can be written is written whole, CRLF as text mode writes it.
    let clean = body.replace(",\r\n  \"x\": \"\\udc80\"", "");
    std::fs::write(&target, clean.as_bytes()).expect("the record");
    evidence::complete(
        Measurement::M1,
        Verdict::Fail,
        "not_as_expected",
        &Value::from("0.155.0"),
        "2026-12-01T00:00:00Z",
        Some(&folder),
    )
    .expect("the completion");
    let written = std::fs::read_to_string(&target).expect("the record");
    assert!(written.contains("\"completion\": {\r\n"), "{written}");
    assert!(
        !written.replace("\r\n", "").contains('\n'),
        "every newline is CRLF"
    );
    let _ = std::fs::remove_dir_all(&folder);
}

// ------------------------------------------------------------------------------------------------------------ F20
/// The refusal word of a bridge card's answer.
fn refusal_of(answer: &Value) -> Option<String> {
    match answer {
        Value::Object(map) => match map.get("refusal") {
            Some(Value::Str(word)) => word.as_str().map(str::to_owned),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn f20_the_cards_that_raised_refuse_with_their_closed_codes() {
    let home = scratch("f20");
    let maker = Arc::new(|definition: &CapabilityDef, paths: &car_config::Paths| {
        car_adv::capabilities::make(definition, paths)
    });
    let shared = runtime_on(&home, maker);
    // advanced-reset-go-on over a state that cannot be read: state_unavailable, never a raise.
    let answered = shared.enter(|runtime| {
        let generation =
            car_adv_store::state::sql::get(&runtime.state.meta().expect("meta"), "generation")
                .clone();
        runtime.faults.set("reset_rule", true);
        let answer =
            car_adv_control::control::resets::go_on(runtime, &Value::from(1i64), &generation);
        runtime.faults.set("reset_rule", false);
        answer.map(|answer| refusal_of(&answer))
    });
    assert_eq!(answered.ok(), Some(Some("state_unavailable".to_owned())));
    // advanced-conversations where no Codex home can be named: state_unavailable, never a raise.
    car_adv_codex::codex::home::install_codex_home(Box::new(|_| Err(Raised::new("RuntimeError"))));
    let answered = shared.enter(|runtime| {
        car_adv_control::control::conversations::view(runtime).map(|answer| refusal_of(&answer))
    });
    assert_eq!(answered.ok(), Some(Some("state_unavailable".to_owned())));
    drop(shared);
    let _ = std::fs::remove_dir_all(&home);
}

// ------------------------------------------------------------------------------------------------------------- F8
#[test]
fn f8_the_registry_checks_wordings_requires_and_sends() {
    use car_adv_machine::vocabulary::{CapabilityKind, WordingKey};
    let shipped = registry::shipped(false).expect("the shipped registry");
    for definition in &shipped.definitions {
        assert_eq!(
            registry::problems(definition),
            Vec::<String>::new(),
            "{}",
            definition.id
        );
    }
    let base = shipped
        .definitions
        .iter()
        .find(|definition| definition.id == "headless_run")
        .expect("headless_run")
        .clone();
    let mut twice = base.clone();
    twice.wordings = vec![WordingKey::FleetAlias, WordingKey::FleetAlias];
    assert_eq!(registry::problems(&twice), vec!["wordings".to_owned()]);
    let mut malformed = base.clone();
    malformed.requires = vec!["Not An Id".to_owned()];
    assert_eq!(registry::problems(&malformed), vec!["requires".to_owned()]);
    let mut quiet = base.clone();
    quiet.sends = Some(false);
    assert_eq!(registry::problems(&quiet), vec!["sends".to_owned()]);
    let mut action = shipped
        .definitions
        .iter()
        .find(|definition| definition.kind == CapabilityKind::Action)
        .expect("an action")
        .clone();
    action.sends = Some(true);
    assert_eq!(registry::problems(&action), vec!["sends".to_owned()]);
    let mut all = base;
    all.wordings = vec![WordingKey::WrapCustomWeekly, WordingKey::WrapCustomWeekly];
    all.requires = vec![String::new()];
    all.sends = Some(false);
    assert_eq!(
        registry::problems(&all).len(),
        3,
        "three problems, one each"
    );
}

// ------------------------------------------------------------------------------------------------------------- F7
#[test]
fn f7_a_catalog_or_config_that_is_not_utf8_is_one_that_cannot_be_read() {
    let folder = scratch("f7");
    std::fs::write(folder.join("en.json"), br#"{"greeting": "hello"}"#).expect("en");
    std::fs::write(folder.join("ko.json"), b"{\"greeting\": \"\xff\xfe\"}").expect("ko");
    let catalogs = Catalogs::new(folder.clone(), Box::new(|| "ko".to_owned()));
    let table = catalogs
        .catalog("ko")
        .expect("English stands in, never UnicodeDecodeError");
    assert_eq!(
        table.get("greeting").map(String::as_str),
        Some("hello"),
        "{table:?}"
    );
    std::fs::write(
        folder.join("config.toml"),
        b"cli_auth_credentials_store = \"\xff\"\n",
    )
    .expect("config");
    assert_eq!(
        car_adv_codex::codex::authfile::usable(&folder).map_err(|fault| fault.class),
        Ok(car_adv_codex::codex::authfile::UNREADABLE)
    );
    let _ = std::fs::remove_dir_all(&folder);
}
