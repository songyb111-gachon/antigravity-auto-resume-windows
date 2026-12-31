//! The window consumes the same ordered replies as the released readers.
use car_machine::json::{self, Map, Options, Str, Value};
use car_machine::lax::{Lax, Number};
use car_surface::wire::*;
use std::path::Path;

fn map(v: &Value) -> &Map {
    let Value::Object(m) = v else {
        panic!("expected an object")
    };
    m
}
fn array(v: &Value) -> &[Value] {
    let Value::Array(a) = v else {
        panic!("expected an array")
    };
    a
}
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    map(v).get(k).unwrap()
}
fn bytes(value: &Value) -> String {
    json::to_string(value, &Options::wire()).unwrap()
}
fn parse(line: &str) -> Value {
    json::from_str(line).unwrap()
}
fn typed<T>(reading: Lax<T>) -> T {
    match reading {
        Lax::Typed(value) => value,
        Lax::Odd(value) => panic!("unexpected {value:?}"),
    }
}

fn check_status(view: &StatusSnapshot) {
    let m = view.as_map();
    assert_eq!(view.version(), Some(value_text(&m["version"])));
    assert!(view.edition().is_some());
    typed(view.enabled());
    typed(view.observe_only());
    typed(view.watcher_running());
    typed(view.startup_enabled());
    typed(view.upgrade_pending());
    typed(view.failure_unseen());
    typed(view.unconfirmed_unseen());
    typed(view.pending());
    assert!(view.settings().is_some() && view.codes().is_some() && view.states().is_some());
    assert_eq!(view.managed(), m.get("managed"));
    assert_eq!(view.codex_homes(), m.get("codex_homes"));
    assert_eq!(view.power_action(), m.get("power_action"));
    assert!(view.edition_extra().is_none());
    let w = view.watcher().unwrap();
    typed(w.running());
    typed(w.ticking());
    typed(w.last_tick_at());
    typed(w.last_tick_ok());
    typed(w.pid());
    typed(w.started_at());
    typed(w.awake_since());
    typed(w.memory_peak());
    typed(w.memory_now());
    typed(w.ended_at());
    assert!(w.engine_state().is_some() && w.code_version().is_some());
    assert!(w.self_check().is_some());
    assert_eq!(w.ended(), None);
    let usage = w.usage().unwrap();
    typed(usage.read_at());
    assert_eq!(
        usage.windows().count(),
        array(at(&w.as_map()["usage"], "windows")).len()
    );
    for window in usage.windows() {
        assert!(window.bucket().is_some() && window.window().is_some());
        typed(window.used_percent());
        typed(window.window_minutes());
        typed(window.reset_at());
    }
}

fn value_text(v: &Value) -> &Str {
    let Value::Str(s) = v else {
        panic!("expected text")
    };
    s
}
fn check_row(item: &PendingRow) {
    typed(item.record().id());
    typed(item.record().thread_id());
    typed(item.record().state());
    typed(item.thread_enabled());
    typed(item.once_words());
    typed(item.attempt_limit());
    typed(item.eligible_at());
    typed(item.terminal());
    typed(item.recovery_attempts());
    for (key, getter) in [
        ("tier", item.tier()),
        ("home", item.home()),
        ("project", item.project()),
        ("name", item.name()),
        ("cwd_basename", item.cwd_basename()),
        ("code", item.code()),
        ("reason", item.reason()),
        ("category", item.category()),
    ] {
        let expected = match item.record().field(key) {
            Value::Null => None,
            v => Some(value_text(v)),
        };
        assert_eq!(getter, expected, "{key}");
    }
    assert_eq!(
        item.usage_check(),
        match item.record().field("usage_check") {
            Value::Null => None,
            v => Some(map(v)),
        }
    );
}

fn check_reply(command: &str, reply: &Value) {
    let parsed = Reply::read(reply.clone()).unwrap();
    assert_eq!(bytes(&parsed.into_value()), bytes(reply), "{command}");
    if at(reply, "ok") == &Value::Bool(false) {
        return;
    }
    match command {
        "status" => {
            let raw = at(reply, "status");
            let view = StatusSnapshot::read(raw.clone()).unwrap();
            check_status(&view);
            assert_eq!(bytes(&view.into_value()), bytes(raw));
        }
        "pending" | "pending-all" | "history" => {
            let key = if command == "history" {
                "history"
            } else {
                "pending"
            };
            for row in array(at(reply, key)) {
                let item = PendingRow::read(row.clone()).unwrap();
                check_row(&item);
                assert_eq!(bytes(&item.into_value()), bytes(row));
            }
        }
        "strings" => {
            let words = Strings::read(reply.clone()).unwrap();
            assert!(!words.strings.is_empty());
            assert_eq!(bytes(&words.into_value()), bytes(reply));
        }
        "dashboard" => {
            let dash = Dashboard::read(reply.clone()).unwrap();
            let Part::Got(status) = &dash.status else {
                panic!("status missing")
            };
            check_status(status);
            for part in [&dash.pending, &dash.history] {
                let Part::Got(rows) = part else {
                    panic!("listing missing")
                };
                rows.iter().for_each(check_row);
            }
            assert!(matches!(dash.week, Part::Got(_)));
            assert_eq!(bytes(&dash.into_value()), bytes(reply));
        }
        _ => {}
    }
}

#[test]
fn every_bridge_golden_round_trips_in_wire_order() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../tests/golden/bridge");
    let mut files = 0;
    let mut replies = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path.extension().is_some_and(|ext| ext == "json") {
            continue;
        }
        let golden = json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let command = path.file_stem().unwrap().to_str().unwrap();
        files += 1;
        for case in array(at(&golden, "cases")) {
            if command == "_framing" {
                for line in array(at(case, "replies")) {
                    let env = Envelope::read(line).unwrap();
                    if !matches!(at(line, "id"), Value::Int(_) | Value::Null) {
                        assert_eq!(env.invalid_id(), Some(at(line, "id")));
                    }
                    assert_eq!(bytes(&env.into_value()), bytes(line));
                    replies += 1;
                }
            } else {
                check_reply(command, at(case, "reply"));
                replies += 1;
            }
        }
    }
    assert_eq!((files, replies), (52, 181));
}

#[test]
fn a_failed_part_keeps_its_position_and_odd_scalars_keep_their_kind() {
    let reply = parse(
        r#"{"ok":true,"status":{"enabled":1},"pending_error":"refused","history":[],"week_error":"failed"}"#,
    );
    let dashboard = Dashboard::read(reply.clone()).unwrap();
    assert!(matches!(dashboard.pending, Part::Failed(_)));
    let Part::Got(view) = &dashboard.status else {
        panic!()
    };
    assert!(matches!(view.enabled(), Lax::Odd(Value::Int(_))));
    assert_eq!(bytes(&dashboard.into_value()), bytes(&reply));
    for number in ["1800002540", "1800002540.0"] {
        let input = parse(&format!(
            r#"{{"watcher":{{"usage":{{"windows":[{{"reset_at":{number}}}]}}}}}}"#
        ));
        let status = StatusSnapshot::read(input.clone()).unwrap();
        let usage = status.watcher().unwrap().usage().unwrap();
        let reset = typed(usage.windows().next().unwrap().reset_at()).unwrap();
        assert_eq!(matches!(reset, Number::Float(_)), number.contains('.'));
        assert_eq!(bytes(&status.into_value()), bytes(&input));
    }
}

#[test]
fn tray_and_popup_keep_the_snapshot_fields() {
    use car_surface::popup::model::{Ctx, PopupModel};
    let input = parse(
        r#"{"enabled":true,"waiting":0,"running":0,"held":0,"unmatched":0,"next_at":null,"failures":{},"blocked":false,"failure_unseen":false,"unconfirmed_unseen":false,"power_armed":null}"#,
    );
    let tray = TraySnapshot::read(input.clone()).unwrap();
    assert!(typed(tray.enabled()));
    assert_eq!(
        typed(tray.waiting())
            + typed(tray.running())
            + typed(tray.held())
            + typed(tray.unmatched()),
        0
    );
    assert_eq!(typed(tray.next_at()), None);
    assert!(
        !typed(tray.blocked())
            && !typed(tray.failure_unseen())
            && !typed(tray.unconfirmed_unseen())
    );
    assert!(tray.failures().is_some() && tray.power_armed().is_none());
    assert_eq!(bytes(&tray.into_value()), bytes(&input));

    let ctx = Ctx {
        current: "en",
        clock: &car_platform::localclock::Crt,
    };
    for (read, failed, status, want) in [
        (false, false, false, Err(NotReady::NeverRead)),
        (true, true, false, Err(NotReady::ReadFailed)),
        (true, false, false, Err(NotReady::NoStatus)),
        (true, false, true, Ok(())),
        (true, true, true, Ok(())),
    ] {
        let mut model = PopupModel::new(Map::new());
        model.read_failed = failed;
        if status {
            model.rows = Some(Vec::new());
            model.status = Some(parse(r#"{"enabled":true,"watcher":{"running":true}}"#));
        }
        let view = model.view(&ctx, &Value::from(10)).unwrap();
        let mut raw = Map::new();
        raw.insert("view".into(), Value::Object(view));
        raw.insert("menus".into(), parse(r#"[["example",[]]]"#));
        raw.insert("read".into(), Value::Bool(read));
        raw.insert("attention".into(), Value::Bool(false));
        let raw = Value::Object(raw);
        let field = PopupField::read(raw.clone()).unwrap();
        assert_eq!(field.ready(), want);
        let v = field.view.as_ref().unwrap();
        assert!(v.title().is_some() && v.state().is_some() && v.light().is_some());
        assert_eq!(v.counts().unwrap().len(), 3);
        assert!(v.tasks().unwrap().is_empty());
        assert_eq!(v.paused(), status.then_some(false));
        assert_eq!(v.notice(), None);
        assert_eq!(bytes(&field.into_value()), bytes(&raw));
    }
}

#[test]
fn views_depend_only_on_machine_data_and_the_standard_library() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/wire");
    for entry in std::fs::read_dir(dir).unwrap() {
        let file = entry.unwrap().path();
        let src = std::fs::read_to_string(&file).unwrap();
        for line in src.lines() {
            let line = line.trim_start();
            if let Some(path) = line
                .strip_prefix("use ")
                .or_else(|| line.strip_prefix("pub use "))
            {
                let root = path.split("::").next().unwrap();
                assert!(
                    matches!(
                        root,
                        "std"
                            | "super"
                            | "car_machine"
                            | "dashboard"
                            | "envelope"
                            | "pending"
                            | "popup"
                            | "status"
                            | "strings"
                            | "tray"
                    ),
                    "{file:?} {line}"
                );
            }
            assert!(!line.contains("crate::"), "{file:?} {line}");
            for part in line.split("car_").skip(1) {
                assert!(part.starts_with("machine::"), "{file:?} {line}");
            }
        }
    }
}
