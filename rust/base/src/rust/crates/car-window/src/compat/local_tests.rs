//! Values, order and scope of the two supplementary compatibility facts.
use super::*;

#[test]
fn local_counts_and_route_follow_the_view_in_every_language() {
    let d = Data::new();
    for &locale in car_words::l10n::LOCALES {
        let w = Words { locale, data: &d };
        let read = |m: &Map| model::Report::read(&w, Some(m), false);
        let mut view = full();
        view.shift_remove("reported");
        view.shift_remove("local");
        view.shift_remove("checks");
        let base = read(&view);
        assert_eq!(base.facts[3], "-");
        assert_eq!(base.legend.lines().count(), 6);
        for (checks, app) in [
            (r#"{}"#, false),
            (r#"{"queue_flags":"PASS"}"#, false),
            (r#"{"queue_flags":"FAIL"}"#, false),
            (
                r#"{"protocol_queue_add_method":"FAIL","queue_flags":"FAIL"}"#,
                false,
            ),
            (
                r#"{"protocol_queue_add_method":"PASS","queue_flags":"PASS"}"#,
                false,
            ),
            (
                r#"{"protocol_queue_add_method":"PASS","queue_flags":"FAIL"}"#,
                true,
            ),
        ] {
            view.insert("checks".into(), Value::Object(map(checks)));
            for (local, expected, counted) in [
                (
                    r#"{"state":"none_yet"}"#,
                    w.s("compat.local.none_yet"),
                    false,
                ),
                (r#"{"state":"unavailable"}"#, "-".into(), false),
                (r#"{"state":"other"}"#, "-".into(), false),
                (
                    r#"{"state":"counted","recovered":7,"failed":1,"neither":2,"last_day":"2026-12-01"}"#,
                    w.s("compat.local.counts")
                        .replace("{recovered}", "7")
                        .replace("{failed}", "1")
                        .replace("{neither}", "2"),
                    true,
                ),
            ] {
                view.insert("local".into(), Value::Object(map(local)));
                let result = read(&view);
                assert_eq!(
                    result.facts[3].replace(['\u{202a}', '\u{202b}', '\u{202c}'], ""),
                    expected,
                    "{locale}"
                );
                let key = if app {
                    "compat.route.app_server"
                } else {
                    "compat.route.queue"
                };
                assert_eq!(result.facts[5], w.s(key), "{locale} {checks}");
                let mut lines = vec![base.legend.clone()];
                if counted {
                    lines.push(w.s("compat.local.meaning"));
                }
                if app {
                    lines.push(w.s("compat.route.meaning"));
                }
                assert_eq!(result.legend, lines.join("\r\n"));
                assert_eq!(result.notices, base.notices);
                assert_eq!(result.parts, base.parts);
                for i in [0, 1, 2, 4, 6, 7] {
                    assert_eq!(result.facts[i], base.facts[i]);
                }
            }
        }
        view.insert("status".into(), "expired".into());
        let stale = read(&view);
        assert_eq!(stale.facts[3], "-");
        assert_eq!(stale.facts[5], "-");
        assert!(stale.legend.is_empty());
    }
}

#[test]
fn local_counts_are_plain_digits_even_over_a_million() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut view = full();
    for (count, expected) in [
        (
            r#"{"state":"counted","recovered":7,"failed":1,"neither":2}"#,
            "recovered 7 · failed 1 · neither 2",
        ),
        (
            r#"{"state":"counted","recovered":1234567,"failed":0,"neither":0}"#,
            "recovered 1234567 · failed 0 · neither 0",
        ),
    ] {
        view.insert("local".into(), Value::Object(map(count)));
        let report = model::Report::read(&w, Some(&view), false);
        assert_eq!(report.facts[3], expected);
    }
}

#[test]
fn documented_read_explains_only_a_failed_database_with_a_working_alternative() {
    let data = Data::new();
    for &locale in car_words::l10n::LOCALES {
        let w = Words {
            locale,
            data: &data,
        };
        let mut v = full();
        v.shift_remove("checks");
        let read = |view: &Map| model::Report::read(&w, Some(view), false);
        let base = read(&v);
        for kind in ["state", "history", "queue"] {
            for db in ["FAIL", "PASS", "UNAVAILABLE", "NOT_APPLICABLE"] {
                for verdict in ["PASS", "FAIL", "UNKNOWN", "UNAVAILABLE"] {
                    let mut checks = Map::new();
                    checks.insert(format!("{kind}_schema").into(), Value::from(db));
                    checks.insert(
                        format!("documented_{kind}_read").into(),
                        Value::from(verdict),
                    );
                    v.insert("checks".into(), Value::Object(checks));
                    let report = read(&v);
                    let mut expected = base.legend.clone();
                    if kind != "state" && matches!(db, "FAIL" | "UNAVAILABLE") && verdict == "PASS"
                    {
                        expected.push_str("\r\n");
                        expected.push_str(&w.field(
                            "compat.read.documented",
                            "what",
                            w.s(&format!("compat.read.{kind}")),
                        ));
                    }
                    assert_eq!(report.legend, expected, "{kind} {locale} {db} {verdict}");
                    assert_eq!(report.facts, base.facts);
                    assert_eq!(report.parts, base.parts);
                    assert_eq!(report.notices, base.notices);
                }
            }
        }
    }
}
