//! One process for the documented switch, independent of other compatibility fixtures.
use car_codex::{
    compat::{build_report, standing::*},
    documented,
};
use car_machine::{
    compat::loads,
    json::{Map, Value},
    vocab_gen::compat_model::CHECKS,
};

const KINDS: [(&str, &str); 2] = [
    ("history_schema", "documented_history_read"),
    ("queue_schema", "documented_queue_read"),
];

/// What needs the file itself: only a recorded recovery can be followed through Codex. A new stop, its reset time and the
/// taking back of a queued message stay as the database's own check says.
fn keeps_the_file(name: &str, db: &str) -> bool {
    matches!(
        (name, db),
        (
            "usage_limit_detection" | "usage_reset_hint",
            "history_schema"
        ) | ("queue_withdraw", "queue_schema")
    )
}

fn good() -> Map {
    CHECKS
        .iter()
        .map(|&key| (key.into(), Value::from(PASS)))
        .collect()
}

fn report(checks: &Map) -> Value {
    build_report(1.9e9, "unknown",
        loads(r#"{"found":true,"version":"0.999.0","signature":null,"path_digest":null,"candidates":1}"#).unwrap(),
        loads(r#"{"bundled":"ok","bundled_sequence":null,"cache":"absent","cache_sequence":null,"cache_origin":null,"fetched_at":null,"source":"none","expired":false}"#).unwrap(),
        checks, Value::Object(evaluate(checks,&Value::Null,&[])),None).unwrap()
}

fn bytes(checks: &Map) -> String {
    car_machine::json::to_string(&report(checks), &Default::default()).unwrap()
}

fn field<'a>(map: &'a Map, key: &str) -> &'a Map {
    let Value::Object(row) = &map[key] else {
        panic!("{key}")
    };
    row
}

static SWITCH: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn rules(index: usize) {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    documented::set_on(true);
    let (db, read) = KINDS[index];
    for database in [FAIL, PASS, UNAVAILABLE] {
        for verdict in [PASS, FAIL, UNKNOWN, UNAVAILABLE] {
            let mut checks = good();
            checks.insert(db.into(), Value::from(database));
            checks.insert(read.into(), Value::from(verdict));
            let capabilities = evaluate(&checks, &Value::Null, &[]);
            for (name, needs, _) in CAPABILITIES {
                let verdict = if keeps_the_file(name, db) {
                    FAIL
                } else {
                    verdict
                };
                let expected = if needs.is_empty() {
                    UNKNOWN
                } else if needs.contains(&db) && database == FAIL && verdict != PASS {
                    INCOMPATIBLE
                } else if needs.contains(&db) && database == UNAVAILABLE && verdict != PASS {
                    UNKNOWN
                } else {
                    COMPATIBLE
                };
                assert_eq!(
                    field(&capabilities, name)["state"],
                    Value::from(expected),
                    "{name} {database} {verdict}"
                );
                if database == FAIL && verdict == PASS && needs.contains(&db) {
                    for &other in needs.iter().filter(|&&k| k != db) {
                        let expected = if db == "history_schema" && other == "projection_table" {
                            COMPATIBLE
                        } else {
                            INCOMPATIBLE
                        };
                        let mut broken = checks.clone();
                        broken.insert(other.into(), Value::from(FAIL));
                        assert_eq!(
                            field(&evaluate(&broken, &Value::Null, &[]), name)["state"],
                            Value::from(expected)
                        );
                    }
                }
            }
        }
    }
}

fn roundtrip(index: usize) {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    documented::set_on(true);
    let (db, read) = KINDS[index];
    for verdict in [FAIL, UNKNOWN, UNAVAILABLE, PASS] {
        let mut checks = good();
        let ordinary = bytes(&checks);
        checks.insert(read.into(), Value::from(verdict));
        assert_eq!(bytes(&checks), ordinary);
        for database in [FAIL, UNAVAILABLE] {
            checks.insert(db.into(), Value::from(database));
            let result = report(&checks).into_object().unwrap();
            let kept = field(&result, "checks");
            assert_eq!(kept[db], Value::from(database));
            assert_eq!(kept.get(read), Some(&Value::from(verdict)));
            assert_eq!(kept.len(), CHECKS.len() + 1);
        }
    }
}

#[test]
fn history_rules() {
    rules(0);
}
#[test]
fn queue_rules() {
    rules(1);
}
#[test]
fn history_report() {
    roundtrip(0);
}
#[test]
fn queue_report() {
    roundtrip(1);
}

#[test]
fn ordinary_reports_keep_every_byte() {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/golden/bridge/compatibility.json");
    let data = loads(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .into_object()
        .unwrap();
    let Value::Array(cases) = &data["cases"] else {
        panic!()
    };
    let mut compared = 0;
    for case in cases {
        let Value::Object(case) = case else { panic!() };
        let Some(Value::Object(view)) = field(case, "reply").get("compatibility") else {
            continue;
        };
        let original = field(view, "checks");
        documented::set_on(false);
        let before = bytes(original);
        let mut extra = original.clone();
        for (db, read) in KINDS {
            if original[db] != Value::from(PASS) {
                continue;
            }
            extra.insert(read.into(), Value::from(PASS));
        }
        documented::set_on(true);
        assert_eq!(bytes(&extra), before);
        documented::set_on(false);
        for (db, read) in KINDS {
            extra.insert(db.into(), Value::from(FAIL));
            extra.insert(read.into(), Value::from(PASS));
        }
        let with = bytes(&extra);
        for (_, read) in KINDS {
            extra.shift_remove(read);
        }
        assert_eq!(with, bytes(&extra));
        compared += 1;
    }
    assert_eq!(compared, 3);
}

#[test]
fn all_read_combinations_keep_their_own_prerequisites() {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    for enabled in [false, true] {
        documented::set_on(enabled);
        for mut combination in 0..9usize.pow(2) {
            let mut checks = good();
            let mut expected = good();
            let mut files = good();
            for (db, read) in KINDS {
                let database = [PASS, FAIL, UNAVAILABLE][combination % 3];
                let answer = [PASS, FAIL, UNKNOWN][combination / 3 % 3];
                combination /= 9;
                checks.insert(db.into(), Value::from(database));
                checks.insert(read.into(), Value::from(answer));
                files.insert(db.into(), Value::from(database));
                files.insert(read.into(), Value::from(FAIL));
                if database != PASS && !(enabled && answer == PASS) {
                    expected.insert(db.into(), Value::from(database));
                }
            }
            // The existing rule with only the satisfied prerequisites replaced.
            let result = evaluate(&checks, &Value::Null, &[]);
            let expected = evaluate(&expected, &Value::Null, &[]);
            let files = evaluate(&files, &Value::Null, &[]);
            assert_eq!(result.len(), CAPABILITIES.len());
            for (name, _, _) in CAPABILITIES {
                let kept = KINDS.iter().any(|(db, _)| keeps_the_file(name, db));
                assert_eq!(
                    result[name],
                    if kept { &files } else { &expected }[name],
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn no_documented_answer_can_substitute_for_state() {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    documented::set_on(true);
    for state in [FAIL, UNAVAILABLE, NOT_APPLICABLE] {
        let mut checks = good();
        checks.insert("state_schema".into(), Value::from(state));
        let expected = bytes(&checks);
        for key in [
            "documented_state_read",
            "documented_history_read",
            "documented_queue_read",
        ] {
            checks.insert(key.into(), Value::from(PASS));
        }
        for (name, needs, _) in CAPABILITIES {
            let result = evaluate(&checks, &Value::Null, &[]);
            if needs.contains(&"state_schema") {
                assert_eq!(
                    field(&result, name)["state"],
                    Value::from(if state == FAIL { INCOMPATIBLE } else { UNKNOWN }),
                    "{name}"
                );
            }
        }
        assert_eq!(bytes(&checks), expected);
    }
}

#[test]
fn documented_history_also_provides_freshness() {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    documented::set_on(true);
    for history in [FAIL, UNAVAILABLE] {
        for projection in [FAIL, UNAVAILABLE] {
            let mut checks = good();
            checks.insert("history_schema".into(), Value::from(history));
            checks.insert("projection_table".into(), Value::from(projection));
            checks.insert("documented_history_read".into(), Value::from(PASS));
            let result = report(&checks).into_object().unwrap();
            assert_eq!(
                field(&result, "checks")["projection_table"],
                Value::from(projection)
            );
            for name in ["projection_freshness", "recovery_turn_tracking"] {
                assert_eq!(
                    field(field(&result, "capabilities"), name)["state"],
                    Value::from(COMPATIBLE)
                );
            }
        }
    }
}

#[test]
fn projection_alone_cannot_switch_history() {
    let _guard = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    documented::set_on(true);
    for projection in [FAIL, UNAVAILABLE] {
        let mut checks = good();
        checks.insert("projection_table".into(), Value::from(projection));
        let expected = bytes(&checks);
        checks.insert("documented_history_read".into(), Value::from(PASS));
        assert_eq!(bytes(&checks), expected);
    }
}
