//! T-FAULT-1. Replay each public Arming operation with one failing port method at a time.
//! The real forwarding layer is between the scripted state and Arming throughout.
use super::*;
use crate::arming::{ArmRequest, Arming, CoreView, KeepRequest, Lent, Memo, States};
use crate::runtime::faults::Faulted;
use crate::seam::{
    ArmRow, ContinuationRow, Meta, Move, OverrideRow, ResetRule, StateFault, StatePort, StateResult,
};
use crate::state::faults::Faults;
use crate::vocabulary::{
    Actor, ArmingState, ArmingWarning, ContinuationReason, OffReason, OverrideKind, PromptReason,
    Refusal, RuleReason, RuleState, SteerReason, WordingKey,
};
use car_machine::caught;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

struct Script<'a> {
    target: &'a str,
    column: usize,
    calls: RefCell<BTreeSet<&'static str>>,
}

impl Script<'_> {
    fn answer<T>(&self, method: &'static str, value: T) -> StateResult<T> {
        self.calls.borrow_mut().insert(method);
        if method != self.target {
            return Ok(value);
        }
        Err(match self.column {
            1 => StateFault::State,
            2 => StateFault::Stale,
            3 => StateFault::Refused(Refusal::InvalidRequest),
            _ => StateFault::Other {
                class: if self.column == 4 {
                    "TypeError"
                } else {
                    "OperationalError"
                },
                message: method.into(),
            },
        })
    }
}

impl StatePort for Script<'_> {
    fn arming(&self) -> StateResult<Vec<(String, ArmRow)>> {
        self.answer(
            "arming",
            vec![(
                ID.into(),
                ArmRow {
                    state: ArmingState::Armed,
                    since: Some(NOW - 1.),
                    actor: Some(Actor::Dashboard),
                    reason: None,
                    statement_revision: None,
                    engine_version: None,
                    warnings: vec![],
                    keep_on: true,
                    send_again: true,
                },
            )],
        )
    }
    fn meta(&self) -> StateResult<Meta> {
        self.answer(
            "meta",
            Meta {
                generation: 1,
                global_hourly: 24,
            },
        )
    }
    fn ever_moved(&self, _: &str) -> StateResult<bool> {
        self.answer("ever_moved", Default::default())
    }
    fn move_to(
        &self,
        _: &str,
        _: ArmingState,
        _: Actor,
        _: Option<OffReason>,
        _: Option<&Value>,
        _: Option<&str>,
        _: Option<&[ArmingWarning]>,
        _: Option<i64>,
        _: f64,
    ) -> StateResult<(bool, i64)> {
        self.answer("move_to", (true, 2))
    }
    fn move_set(
        &self,
        _: &[Move],
        _: Actor,
        _: i64,
        _: f64,
        _: &[String],
    ) -> StateResult<(i64, i64)> {
        self.answer("move_set", (1, 2))
    }
    fn all_off(&self, _: Actor, _: OffReason, _: f64) -> StateResult<(i64, i64)> {
        self.answer("all_off", (1, 2))
    }
    fn set_keep_on(
        &self,
        _: &str,
        _: bool,
        _: bool,
        _: Actor,
        _: Option<i64>,
        _: f64,
    ) -> StateResult<i64> {
        self.answer("set_keep_on", Default::default())
    }
    fn send_again_off(&self, _: &str, _: OffReason, _: f64) -> StateResult<bool> {
        self.answer("send_again_off", Default::default())
    }
    fn note_kept(&self, _: &str, _: OffReason, _: f64) -> StateResult<bool> {
        self.answer("note_kept", Default::default())
    }
    fn set_global_hourly(&self, _: i64, _: i64, _: Actor, _: f64) -> StateResult<i64> {
        self.answer("set_global_hourly", Default::default())
    }
    fn spends_since(&self, _: &str, _: f64) -> StateResult<Vec<(String, Vec<f64>)>> {
        self.answer("spends_since", vec![("row".into(), vec![NOW])])
    }
    fn open_overrides(&self, _: OverrideKind) -> StateResult<Vec<OverrideRow>> {
        self.answer(
            "open_overrides",
            vec![OverrideRow {
                interruption_id: "row".into(),
                capability: ID.into(),
                created_at: NOW,
            }],
        )
    }
    fn use_override(&self, _: &str, _: &str, _: f64) -> StateResult<()> {
        self.answer("use_override", ())
    }
    fn resent(&self, _: &str) -> StateResult<bool> {
        self.answer("resent", Default::default())
    }
    fn payers(&self, _: &str, _: Option<f64>) -> StateResult<Vec<(String, Vec<f64>)>> {
        self.answer("payers", vec![(ID.into(), vec![NOW])])
    }
    fn reset_rules(&self) -> StateResult<Vec<ResetRule>> {
        self.answer(
            "reset_rules",
            vec![ResetRule {
                rule_id: Value::from(1_i64),
                capability: "reset_credit".into(),
                launching_at: None,
                record_state: None,
            }],
        )
    }
    fn end_rule(&self, _: &Value, _: RuleState, _: RuleReason, _: f64) -> StateResult<()> {
        self.answer("end_rule", ())
    }
    fn reading_has_credits(&self) -> StateResult<bool> {
        self.answer("reading_has_credits", true)
    }
    fn clear_reading(&self) -> StateResult<()> {
        self.answer("clear_reading", ())
    }
    fn end_prompts(&self, _: PromptReason, _: f64) -> StateResult<()> {
        self.answer("end_prompts", ())
    }
    fn end_requested_steers(&self, _: SteerReason, _: f64) -> StateResult<()> {
        self.answer("end_requested_steers", ())
    }
    fn continuations_pending(&self) -> StateResult<Vec<ContinuationRow>> {
        self.answer(
            "continuations_pending",
            vec![ContinuationRow {
                capability: "empty_response".into(),
                record_state: Some("waiting".into()),
            }],
        )
    }
    fn end_continuations(&self, _: ContinuationReason, _: &str, _: f64) -> StateResult<()> {
        self.answer("end_continuations", ())
    }
    fn options(&self, _: &str) -> StateResult<BTreeMap<OptionKey, i64>> {
        self.answer("options", Default::default())
    }
    fn wordings(&self, _: &str) -> StateResult<BTreeMap<WordingKey, Option<String>>> {
        self.answer("wordings", Default::default())
    }
    fn set_option(
        &self,
        _: &str,
        _: &Value,
        _: &Value,
        _: &Value,
        _: Actor,
        _: f64,
    ) -> StateResult<i64> {
        self.answer("set_option", Default::default())
    }
    fn set_wording(
        &self,
        _: &str,
        _: &Value,
        _: &Value,
        _: &Value,
        _: Actor,
        _: f64,
    ) -> StateResult<i64> {
        self.answer("set_wording", Default::default())
    }
    fn add_rule(
        &self,
        _: &Value,
        _: &Value,
        _: &Value,
        _: &Value,
        _: &Value,
        _: Actor,
        _: f64,
    ) -> StateResult<(Value, i64)> {
        self.answer("add_rule", (Value::from(1_i64), 2))
    }
    fn remove_rule(&self, _: &Value, _: &Value, _: Actor, _: f64) -> StateResult<i64> {
        self.answer("remove_rule", Default::default())
    }
    fn rules(&self) -> StateResult<Vec<Value>> {
        self.answer("rules", Default::default())
    }
    fn rule_hits(&self, _: f64) -> StateResult<Vec<(Value, i64)>> {
        self.answer("rule_hits", Default::default())
    }
    fn failure_samples(&self, _: f64) -> StateResult<Vec<Value>> {
        self.answer("failure_samples", Default::default())
    }
    fn aggregated(&self, _: &[Value]) -> StateResult<Value> {
        self.answer("aggregated", Value::Array(vec![]))
    }
    fn tag_is_valid(&self, _: &str) -> bool {
        true
    }
}
struct Duplicate;
impl CoreView for Duplicate {
    fn get(&self, _: &str) -> Result<Value, Unavailable> {
        Ok(car_machine::json::from_str(r#"{"last_error":"duplicate_marker"}"#).unwrap())
    }
}

fn value<T>(_: T) -> char {
    'V'
}
fn result<T, E>(reply: Result<T, E>) -> char {
    if reply.is_ok() { 'V' } else { 'E' }
}
fn card(reply: Value) -> char {
    if let Value::Object(fields) = &reply
        && fields.get("done") == Some(&Value::Bool(false))
    {
        return 'N';
    }
    'V'
}

fn exercise(name: &str, a: &Arming<'_>, def: &crate::registry::CapabilityDef) -> char {
    let id = Value::from(ID);
    let actor = Value::from("dashboard");
    let generation = Value::from(1_i64);
    let row =
        car_machine::json::from_str(r#"{"interruption_id":"row","state":"submission_unknown"}"#)
            .unwrap();
    let wrap = Value::from("usage_wrap_up");
    match name {
        "new" => value(a),
        "catalogs" => value(a.catalogs()),
        "why" => value(a.why()),
        "policy" => value(a.policy()),
        "view" => value(a.view()),
        "live_view" => value(a.live_view()),
        "measured" => value(a.measured(None)),
        "checked" => value(a.checked(None)),
        "verdict" => result(a.verdict("m1")),
        "local_standing" => value(a.local_standing(Measurement::M1)),
        "warnings" => value(a.warnings(def, None)),
        "check" => value(a.check(def, None, None, None)),
        "current" => value(a.current(None, None)),
        "read" => {
            if a.read(None, None, &[]).failed {
                'F'
            } else {
                'V'
            }
        }
        "trip" => result(a.trip(ID, OffReason::HookException)),
        "kept" => value(a.kept(ID)),
        "sweep" => {
            a.sweep(&Duplicate);
            'V'
        }
        "resender" => value(a.resender(&row, &States(vec![(ID.into(), ArmingState::Armed)]))),
        "moved" => value(a.moved(&row, "submission_unknown")),
        "arm" => {
            let warnings = Value::Array(
                a.warnings(def, None)
                    .iter()
                    .map(|w| Value::from(w.as_str()))
                    .collect(),
            );
            match a.arm(&ArmRequest {
                capability: id,
                state: Value::from("armed"),
                revision: Value::from(def.revision),
                generation,
                acknowledged_version: Value::Null,
                warnings,
                also: Value::Null,
                keep_on: Value::Bool(false),
                actor,
            }) {
                Ok(v) => card(v),
                Err(_) => 'E',
            }
        }
        "disarm" => card(a.disarm(&id, &actor)),
        "all_off" => card(a.all_off(&actor)),
        "edition_entered" | "without_hook" => match a.edition_entered() {
            Ok(_) => 'V',
            Err(StateFault::State) => 'S',
            Err(StateFault::Stale) => 'G',
            Err(StateFault::Refused(Refusal::InvalidRequest)) => 'R',
            Err(other) => panic!("{other:?}"),
        },
        "set_keep_on" => card(a.set_keep_on(&KeepRequest {
            capability: id,
            keep_on: Value::Bool(false),
            send_again: Value::Bool(false),
            generation,
            confirmed: Value::Array(vec![]),
            actor,
        })),
        "set_global_hourly" => card(a.set_global_hourly(&generation, &generation, &actor)),
        "set_option" => card(a.set_option(
            &wrap,
            &Value::from("wrap_weekly"),
            &generation,
            &generation,
            &actor,
        )),
        "wordings_view" => card(a.wordings_view(&wrap)),
        "set_wording" => card(a.set_wording(
            &wrap,
            &Value::from("wrap_custom_weekly"),
            &Value::Null,
            &generation,
            &actor,
        )),
        "add_rule" => card(a.add_rule(
            &Value::from("tag"),
            &Value::Null,
            &Value::Null,
            &Value::from("timeout"),
            &generation,
            &actor,
        )),
        "remove_rule" => card(a.remove_rule(&generation, &generation, &actor)),
        "rules_view" => card(a.rules_view()),
        "samples_view" => card(a.samples_view()),
        "statement" => result(a.statement(def, None)),
        "goal_tries_view" => value(a.goal_tries_view()),
        "compat_data_view" => value(a.compat_data_view()),
        "tries_goal" => value(a.tries_goal(def)),
        "tried" => value(a.tried(def, &Value::Null, &Table::new(), &Default::default())),
        "listing" => value(a.listing()),
        _ => panic!("{name}"),
    }
}

fn run(
    name: &str,
    script: &Script<'_>,
    registry: &registry::Registry,
    catalogs: &Catalogs,
) -> char {
    let faults = Arc::new(Faults::default());
    let state = Faulted {
        inner: script,
        faults,
    };
    let memo = Memo::default();
    let a = Arming::over(
        &state,
        &NoEdges,
        registry,
        catalogs,
        Lent {
            view: None,
            policy: &|| Ok(crate::policy::none()),
            measured: None,
            clock: &|| NOW,
            live: None,
        },
        &memo,
    );
    match caught::catch(|| exercise(name, &a, registry.get(ID).unwrap())) {
        Ok(answer) => answer,
        Err(payload) => {
            let exception = caught::raised(&*payload).expect("only the scripted exception");
            assert_eq!(exception.message, script.target);
            match exception.class {
                "TypeError" => 'T',
                "OperationalError" => 'O',
                other => panic!("{other}"),
            }
        }
    }
}

#[test]
fn arming_outcomes() {
    let catalogs = catalogs();
    let shipped = registry::shipped(false).unwrap();
    let narrow = registry::Registry::new(vec![shipped.get(ID).unwrap().clone()]).unwrap();
    let mut actual = String::new();
    let mut methods = BTreeSet::new();
    for name in TABLE.lines().map(|row| row.split_once(' ').unwrap().0) {
        let registry = if name == "without_hook" {
            &narrow
        } else {
            &shipped
        };
        let script = Script {
            target: "",
            column: 0,
            calls: Default::default(),
        };
        let normal = run(name, &script, registry, &catalogs);
        actual.push_str(&format!("{name} {normal}"));
        for target in script.calls.into_inner() {
            methods.insert(target);
            actual.push_str(&format!(" {target}="));
            for column in 1..=5 {
                if target == "aggregated" && column < 4 {
                    actual.push('-');
                    continue;
                }
                actual.push(run(
                    name,
                    &Script {
                        target,
                        column,
                        calls: Default::default(),
                    },
                    registry,
                    &catalogs,
                ));
            }
        }
        actual.push('\n');
    }
    assert_eq!(
        methods.len(),
        33,
        "all fallible calls, including aggregation"
    );
    assert_eq!(actual, TABLE);
}

// Normal answer, then for each port method: State, Stale, Refused, TypeError, OperationalError.
// V value, N refused card, F failed read, E other Err, S/G/R returned family, T/O raised.
// The old aggregation API only raised. It had no family errors to inject.
const TABLE:&str="\
new V
catalogs V
why V
policy V
view V
live_view V
measured V
checked V
verdict V
local_standing V
warnings V
check V
current V arming=VVVTO
read V arming=FFFTO
trip V arming=VVVTO note_kept=VVVTO
kept V arming=VVVTO
sweep V arming=VVVTO clear_reading=VVVTO continuations_pending=VVVTO end_continuations=VVVTO end_prompts=VVVTO end_requested_steers=VVVTO end_rule=VVVTO open_overrides=VVVTO reading_has_credits=VVVTO reset_rules=VVVTO send_again_off=VVVTO spends_since=VVVTO use_override=VVVTO
resender V arming=VVVTO payers=VVVTO resent=VVVTO
moved V arming=VVVTO note_kept=VVVTO spends_since=VVVTO
arm V arming=VVVTO ever_moved=VVVTO move_set=NNNTO
disarm V arming=VVVTO ever_moved=VVVTO move_to=NNNTO
all_off V all_off=NNNTO arming=VVVTO ever_moved=VVVTO
edition_entered V all_off=SGRTO arming=VVVTO ever_moved=VVVTO
set_keep_on V arming=NNNTO set_keep_on=NNNTO
set_global_hourly V set_global_hourly=NNNTO
set_option V options=VVVTO set_option=NNNTO
wordings_view V meta=VVVTO wordings=NNNTO
set_wording V set_wording=NNNTO
add_rule V add_rule=NNNTO
remove_rule V remove_rule=NNNTO
rules_view V failure_samples=NNNTO meta=NNNTO rule_hits=NNNTO rules=NNNTO
samples_view V aggregated=---TO failure_samples=NNNTO
statement V
goal_tries_view V
compat_data_view V
tries_goal V
tried V
listing V arming=VVVTO meta=VVVTO options=VVVTO
without_hook V all_off=SGRTO ever_moved=VVVTO
";

#[test]
fn the_state_returns_a_bad_sample_and_only_the_forwarder_raises_it() {
    let home = Home::new("bad-sample");
    let samples = [car_machine::json::from_str(r#"{"at":[]}"#).unwrap()];
    home.plain().runtime().enter(|r| {
        let state: &dyn StatePort = &*r.state;
        let message = "float() argument must be a string or a real number";
        assert_eq!(
            state.aggregated(&samples),
            Err(StateFault::Other {
                class: "TypeError",
                message: message.into()
            })
        );
        let outer = &r.faulted;
        // Even an installed fault cannot turn aggregation into a StateError.
        r.faults.set("aggregated", true);
        let payload = caught::catch(|| outer.aggregated(&samples)).expect_err("raised");
        let exception = caught::raised(&*payload).unwrap();
        assert_eq!(
            (exception.class, exception.message.as_str()),
            ("TypeError", message)
        );
    });
}

#[test]
fn a_planted_failure_precedes_the_state_read() {
    let script = Script {
        target: "meta",
        column: 4,
        calls: Default::default(),
    };
    let faults = Arc::new(Faults::default());
    faults.set("meta", true);
    let state = Faulted {
        inner: &script,
        faults,
    };
    assert_eq!(state.meta(), Err(StateFault::State));
    assert!(script.calls.borrow().is_empty());
}
