use super::*;
use crate::{
    data::tests::golden,
    page::{Fact, Label},
    pages::statistics::audit::{check, matrix, mount, update},
};
use car_ui::tree::Widget;
fn map(s: &str) -> Map {
    car_machine::json::from_str(s)
        .unwrap()
        .into_object()
        .unwrap()
}
#[test]
fn live_ends_at_report_catchup_change_or_age() {
    let view =
        |status: &str, stamp: i32| map(&format!(r#"{{"status":"{status}","checked_at":{stamp}}}"#));
    let old = view("absent", 0);
    let live = Live {
        received: std::time::Instant::now(),
        view: view("ok", 100),
        over: reading(Some(&old)),
    };
    assert!(live.stands(Some(&old), 4599.));
    assert!(live.stands(Some(&view("ok", 99)), 200.));
    assert!(live.stands(None, 200.));
    assert!(!live.stands(Some(&view("ok", 100)), 200.));
    assert!(!live.stands(Some(&view("expired", 0)), 200.));
    assert!(!live.stands(None, 4600.));
    assert!(!live.stands(None, 100. - 86400.));
    let expired = Live {
        received: live.received - std::time::Duration::from_secs(4501),
        ..live
    };
    assert!(!expired.stands(None, 200.));
}
#[test]
fn refresh_is_once_or_refused_before_a_call() {
    let mut d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut c = Compatibility::default();
    let mut reads = Supplements::default();
    let mut out = vec![];
    assert!(c.refresh(&w, || false, &mut out));
    assert!(out.is_empty());
    for _ in 0..2 {
        c.refresh(&w, || true, &mut out);
    }
    assert!(
        matches!(&out[..],[Effect::Call("compat-refresh",call,Work::Action)] if call.mode==Mode::Once&&call.argument.is_empty())
    );
    out.clear();
    c.finish(&w, golden("compat-refresh"), &mut reads, &mut out);
    assert!(out.is_empty());
    assert!(c.note.contains('2'));
    assert!(!c.refreshing);
    c.refresh(&w, || true, &mut out);
    out.clear();
    c.finish(&w, Err(crate::bridge::Error::Lost), &mut reads, &mut out);
    assert_eq!(c.note, w.s("diag.compat_failed"));
    assert!(matches!(out.as_slice(), [Effect::Supplements]));
    assert_eq!(d.drain(), [(Read::Strings, Call::read("strings"))]);
    d.page = "diagnostics".into();
    d.diagnostics();
    d.f5();
    let batch = d.drain();
    assert_eq!(batch.len(), 5);
    for ((read, call), r) in batch.into_iter().zip([
        Read::Plugin,
        Read::Access,
        Read::Host,
        Read::Compatibility,
        Read::Dashboard,
    ]) {
        assert_eq!((read, call), (r, Call::read(r.command())));
        d.complete(r, golden(r.command()), 0);
        if r != Read::Dashboard {
            assert!(reads.get(&d, r).is_some());
        }
    }
    assert_eq!(d.diagnostic_generation, 1);
    assert_eq!(
        reads.get(&d, Read::Compatibility),
        d.results.get(&Read::Compatibility)
    );
}
#[test]
fn reports_local_counts_and_route_do_not_grade_the_registry() {
    let d = Data::new();
    for &locale in car_words::l10n::LOCALES {
        let w = Words { locale, data: &d };
        let mut m = full();
        let read = |m: &Map| model::Report::read(&w, Some(m), false);
        let before = read(&m);
        for k in model::ORDER {
            assert!(
                d.lookup(locale, &format!("compat.capability.{k}"))
                    .is_some(),
                "{locale} {k}"
            )
        }
        for k in model::STATES {
            for prefix in ["compat.state.", "compat.meaning."] {
                assert!(
                    d.lookup(locale, &format!("{prefix}{k}")).is_some(),
                    "{locale} {prefix}{k}"
                )
            }
        }
        for k in [
            "compat.local.counts",
            "compat.reported.counts",
            "compat.route.meaning",
            "compat.local.meaning",
            "compat.reported.meaning",
        ] {
            assert!(d.lookup(locale, k).is_some(), "{locale} {k}")
        }
        let lines = before.legend.lines().collect::<Vec<_>>();
        assert_eq!(
            &lines[6..],
            &[
                w.s("compat.reported.meaning"),
                w.s("compat.local.meaning"),
                w.s("compat.route.meaning")
            ]
        );
        for (state, reported, local) in [
            (
                "none_yet",
                w.s("compat.reported.none_yet"),
                w.s("compat.local.none_yet"),
            ),
            ("rejected", w.s("compat.reported.rejected"), "-".into()),
            ("other", "-".to_string(), "-".into()),
        ] {
            for k in ["reported", "local"] {
                m.insert(
                    k.into(),
                    Value::Object(map(&format!(r#"{{"state":"{state}"}}"#))),
                );
            }
            m.insert(
                "checks".into(),
                Value::Object(map(r#"{"app_server_matched":"FAIL"}"#)),
            );
            let result = read(&m);
            assert_eq!(result.facts[2], reported);
            assert_eq!(result.facts[3], local);
            assert_eq!(result.facts[5], w.s("compat.route.queue"));
            assert_eq!(result.legend.lines().count(), 6);
            assert_eq!(result.notices, before.notices);
            assert_eq!(result.parts, before.parts);
            assert_eq!(result.facts[0], before.facts[0]);
        }
        for (reason, suffix) in [
            ("from_the_future", "future"),
            ("from_newer_product", "newer"),
            ("rollback", "rollback"),
            ("not_a_json_file", "unreadable"),
            ("unreadable", "unreadable"),
            ("write_failed", "not_saved"),
            ("unevidenced_verified", "invalid"),
        ] {
            let part = w.s(&format!("compat.refused.{suffix}"));
            assert!(!part.is_empty());
            let note = model::said(&w, "refused", "?", Some(reason));
            assert!(
                note.contains(&part) && note.contains(reason),
                "{locale} {reason} {note}"
            );
        }
    }
}
fn full() -> Map {
    let mut m = map(
        r#"{"status":"ok","overall":"structurally_compatible","acting":"unknown","engine":{"version":"1.2.3"},"checked_at":100,"data":{"source":"cache","cache_sequence":1234,"cache":"expired"},"reported":{"state":"reported","worked":1,"failed":2,"neither":4,"both":1},"local":{"state":"counted","recovered":42,"failed":1,"neither":2},"checks":{"app_server_matched":"FAIL","protocol_queue_add_method":"PASS","queue_flags":"FAIL"}}"#,
    );
    let mut caps = Map::new();
    for (i, k) in model::ORDER.iter().enumerate() {
        caps.insert(
            (*k).into(),
            Value::Object(map(&format!(r#"{{"state":"{}"}}"#, model::STATES[i % 6]))),
        );
    }
    m.insert("capabilities".into(), Value::Object(caps));
    m
}
#[test]
fn full_ladder_counts_route_notices_and_read_failures() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut m = full();
    let read = |m: &Map| model::Report::read(&w, Some(m), false);
    let all = read(&m);
    assert_eq!(all.notices.len(), 3);
    assert!(all.notices[0].contains(&w.s("compat.state.UNKNOWN")));
    assert_eq!(all.legend.lines().count(), 9);
    assert_eq!(all.parts.len(), 16);
    assert!(all.facts[2].contains("both"));
    assert!(all.facts[3].contains("42"));
    assert_eq!(all.facts[5], w.s("compat.route.app_server"));
    assert!(all.facts[7].contains("1234"));
    for (state, notice, word) in [
        ("PASS", 2, "matched"),
        ("FAIL", 3, "not_matched"),
        ("UNAVAILABLE", 2, "not_checked"),
    ] {
        m.insert(
            "checks".into(),
            Value::Object(map(&format!(r#"{{"app_server_matched":"{state}"}}"#))),
        );
        let r = read(&m);
        assert_eq!(r.notices.len(), notice);
        assert_eq!(r.facts[4], w.s(&format!("compat.server.{word}")));
        assert_eq!(r.facts[5], w.s("compat.route.queue"));
    }
    m.insert("status".into(), "expired".into());
    let stale = read(&m);
    assert!(stale.parts.is_empty() && stale.legend.is_empty());
    assert_eq!(stale.facts[1], "-");
    assert_eq!(stale.notices.len(), 1);
    assert!(model::Report::read(&w, None, true).notices.is_empty());
    assert_eq!(
        model::Report::read(&w, None, false).notices,
        [w.s("pending.unavailable")]
    );
}
#[test]
fn compatibility_audit_all_catalogs_lights_designs_scales_and_longest_notices() {
    let mut d = Data::new();
    d.show("diagnostics", 0);
    d.complete(Read::Dashboard, golden("dashboard"), 0);
    let answer = full();
    matrix(|l, skin, _| {
        d.results.insert(Read::Compatibility, answer.clone());
        d.compat_wait = false;
        let w = Words {
            locale: l.locale,
            data: &d,
        };
        let longest = [
            "refreshed",
            "refused",
            "unavailable",
            "incomplete",
            "failed",
            "busy",
        ]
        .map(|k| model::said(&w, k, "1234", Some("unevidenced_verified")))
        .into_iter()
        .max_by_key(String::len)
        .unwrap();
        let (mut s, mut b) = mount(l, &d);
        let note = s.nodes.id("compat.note").unwrap();
        s.tree.change::<Label>(note, |t| t.set_text(&longest));
        s.tree.arrange_slots(l.room, l.measure, &s.slots);
        check(&s, l, skin);
        let legend = s.nodes.id("compat.legend").unwrap();
        assert_eq!(
            s.tree
                .get::<card::Legend>(legend)
                .unwrap()
                .name()
                .lines()
                .count(),
            9
        );
        let first = s.nodes.id("compat.overall").unwrap();
        assert!(!s.tree.get::<Fact>(first).unwrap().wait.borrow().waiting());
        d.complete(Read::Compatibility, golden("compatibility"), 1);
        update(&mut s, &mut b, l, &d);
        check(&s, l, skin);
        assert!(
            s.tree
                .get::<card::Legend>(legend)
                .unwrap()
                .name()
                .is_empty()
        );
    });
}

#[path = "local_tests.rs"]
mod local;

#[test]
fn product_contract_nine_facts() {
    let mut view = Map::new();
    let rows = (1..=9)
        .map(|n| {
            Value::Object(Map::from_iter([
                ("label".into(), Value::from(format!("Label {n}"))),
                ("value".into(), Value::from(format!("Fact {n}"))),
            ]))
        })
        .collect();
    view.insert("rows".into(), Value::Array(rows));
    let data = Data::new();
    let words = Words {
        data: &data,
        locale: "en",
    };
    let report = model::Report::read(&words, Some(&view), false);
    assert_eq!(report.facts.len(), 9);
    assert_eq!(report.facts.last().unwrap(), "Fact 9");
}

#[test]
fn card_boundary_local_and_callouts() {
    let data = Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let mut out = vec![];
    let mut c = Compatibility::default();
    let local = matches!(car_brand::product_text!(local_card, ""), "yes");
    let download = if local {
        matches!(car_brand::product_text!(card_refresh, ""), "yes")
    } else {
        !car_brand::names::lacks("compatibility")
    };
    for waiting in [true, false] {
        let r = model::Report::read(&w, None, waiting);
        let labels: Vec<_> = car_brand::product_text!(card_labels, "")
            .split_whitespace()
            .take(9)
            .filter(|_| local)
            .map(|k| data.lookup("en", k).unwrap_or_else(|| k.to_owned()))
            .collect();
        assert_eq!(r.labels, labels);
        if local {
            let value = if waiting {
                "-".into()
            } else {
                w.s("diag.unknown")
            };
            assert_eq!(r.facts, vec![value; labels.len()]);
            assert_eq!(r.notices.is_empty(), waiting);
        } else {
            assert_eq!(r.facts.len(), 8);
        }
    }
    c.refresh(
        &w,
        || {
            assert!(download);
            true
        },
        &mut out,
    );
    assert_eq!(!out.is_empty(), download);
    assert_eq!(
        available(),
        local || !car_brand::names::lacks("compatibility")
    );
    let mut view = map(
        r#"{"rows":[{"label":"L","value":"V"}],"notices":["diag.unknown","two","three","four","five"],"meanings":["diag.unknown","two","three","four","five"]}"#,
    );
    let r = model::Report::read(&w, Some(&view), false);
    assert_eq!(r.labels, ["L"]);
    assert_eq!(
        r.notices,
        [
            w.s("diag.unknown"),
            "two".into(),
            "three".into(),
            "four".into()
        ]
    );
    assert_eq!(r.legend, r.notices.join("\r\n"));
    view.insert(
        "meanings".into(),
        Value::Array(vec![Value::from("a".repeat(900))]),
    );
    assert_eq!(
        model::Report::read(&w, Some(&view), false).legend.len(),
        512
    );
    if local {
        let plain = map(r#"{"overall":"VERIFIED"}"#);
        assert_eq!(
            model::Report::read(&w, Some(&plain), false).facts,
            model::Report::read(&w, None, false).facts
        );
    }
}
