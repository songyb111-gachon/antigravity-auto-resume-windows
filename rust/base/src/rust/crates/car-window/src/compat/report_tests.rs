//! The compatibility card as a report changes under a mounted page.
use super::*;

#[test]
fn reported_counts_do_not_change_the_grade_or_leave_a_stale_legend() {
    let d = Data::new();
    for locale in ["en", "ko"] {
        let w = Words { locale, data: &d };
        let mut view = report();
        view.insert("overall".into(), "incompatible".into());
        view.insert(
            "data".into(),
            Value::Object(map(
                r#"{"source":"cache","cache_sequence":12,"cache":"expired"}"#,
            )),
        );
        view.shift_remove("reported");
        let read = |m: &Map| model::Report::read(&w, Some(m), false);
        let original = read(&view);
        assert_eq!(original.facts[0], w.s("compat.state.INCOMPATIBLE"));
        assert_eq!(
            original.facts[7],
            w.s("compat.source_sequence")
                .replace("{source}", &w.s("compat.source.cache"))
                .replace("{sequence}", "12")
        );
        assert_eq!(original.facts[2], "-");
        assert!(
            original
                .legend
                .lines()
                .any(|line| line == w.s("compat.meaning.VERIFIED"))
        );
        let counts = |failed: &str, neither: &str| {
            w.s("compat.reported.counts")
                .replace("{worked}", "3")
                .replace("{failed}", failed)
                .replace("{neither}", neither)
        };
        if locale == "en" {
            assert_eq!(counts("1", "1"), "worked 3 · failed 1 · neither 1");
        }
        for (payload, expected, extra) in [
            (
                r#"{"state":"reported","worked":3,"failed":1,"neither":1,"both":0}"#,
                counts("1", "1"),
                true,
            ),
            (
                r#"{"state":"reported","worked":3,"failed":2,"neither":0,"both":1}"#,
                format!(
                    "{} · {}",
                    counts("2", "0"),
                    w.s("compat.reported.both").replace("{both}", "1")
                ),
                true,
            ),
            (
                r#"{"state":"none_yet"}"#,
                w.s("compat.reported.none_yet"),
                false,
            ),
            (
                r#"{"state":"rejected"}"#,
                w.s("compat.reported.rejected"),
                false,
            ),
            (r#"{"state":"other"}"#, "-".into(), false),
        ] {
            view.insert("reported".into(), Value::Object(map(payload)));
            let next = read(&view);
            assert_eq!(next.facts[2], expected);
            assert_eq!(next.facts[0], original.facts[0]);
            assert_eq!(next.parts, original.parts);
            assert_eq!(next.notices, original.notices);
            let mut legend = original.legend.clone();
            if extra {
                legend.push_str("\r\n");
                legend.push_str(&w.s("compat.reported.meaning"));
            }
            assert_eq!(next.legend, legend);
        }
    }
}

#[test]
fn changing_reports_remove_callouts_lists_and_legend_from_the_visible_tree() {
    card(|c, s, l, d| {
        let visible = |s: &Shell| {
            let mut notices = Vec::new();
            let mut shown = Vec::new();
            let root = s.nodes.id("compat.title").unwrap();
            s.tree.walk(|node| {
                if !std::iter::successors(Some(node.id), |id| s.tree.holder(*id))
                    .any(|id| id == root)
                {
                    return;
                }
                shown.push(node.id);
                if let Some(callout) = s.tree.get::<crate::page::Callout>(node.id) {
                    notices.push(callout.name().to_owned());
                }
            });
            let has = |key| shown.contains(&s.nodes.id(key).unwrap());
            (
                notices,
                has("compat.left"),
                has("compat.right"),
                has("compat.legend"),
            )
        };
        let mut rich = report();
        rich.insert(
            "checks".into(),
            Value::Object(map(r#"{"app_server_matched":"FAIL"}"#)),
        );
        rich.insert(
            "data".into(),
            Value::Object(map(r#"{"source":"cache","cache":"expired"}"#)),
        );
        rich.shift_remove("acting");
        for status in ["absent", "engine_changed", "stale"] {
            write(c, s, l, &d, &rich);
            assert_eq!(
                visible(s),
                (
                    vec![
                        english(&d, "compat.server.notice"),
                        english(&d, "compat.cache.expired")
                    ],
                    true,
                    true,
                    true
                )
            );
            let mut stale = rich.clone();
            stale.insert("status".into(), status.into());
            stale.insert("overall".into(), "unknown".into());
            write(c, s, l, &d, &stale);
            assert_eq!(
                visible(s),
                (
                    vec![english(&d, &format!("compat.status.{status}"))],
                    false,
                    false,
                    false
                )
            );
            for key in [
                "compat.engine",
                "compat.reported",
                "compat.data",
                "compat.server",
            ] {
                assert_eq!(said(s, key), "-");
            }
            write(c, s, l, &d, &report());
            assert_eq!(visible(s), (vec![], true, true, true));
        }
    });
}
