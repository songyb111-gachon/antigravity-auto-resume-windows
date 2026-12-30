//! Stops taken up and passed over against the published Python (`golden/export2_listing.py`).
mod fixtures;
mod listed;
use app_antigravity::{
    errors::{Category, Pool},
    listing::{Read, Row},
    passed::{
        Around, ClaimedStop, Judged, Record, Skip, Told, Why, is_still_at, judge, kind, told,
        window::{
            Inspected, Passed, Window, choose, is_brought, is_scanned, last_turn, passed_over,
            unknown_errors,
        },
    },
};
use listed::{Step, cases, read, text, transcript};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const UUID: &str = "12345678-1234-4234-8234-123456789abc";
const KEY: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";

fn why(found: Option<&Why>) -> Value {
    found.map_or(Value::Null, |w| json!([w.skip.as_str(), w.kind]))
}
fn categories(words: &Value) -> Vec<Category> {
    [
        Category::TerminalPolicy,
        Category::TerminalPermission,
        Category::TerminalAuth,
        Category::TerminalInvalid,
        Category::TerminalFailure,
        Category::TerminalUser,
        Category::Unknown,
    ]
    .into_iter()
    .filter(|c| {
        words
            .as_array()
            .is_some_and(|all| all.iter().any(|w| w == c.as_str()))
    })
    .collect()
}
fn row(world: &Value) -> Option<Row> {
    match read(&world["row"], true) {
        Read::Row(row) => Some(*row),
        _ => None,
    }
}

/// A record as the reference has it.
fn written(record: &Record) -> Value {
    let k = &record.classified;
    let category = k.category.map(Category::as_str);
    json!({
        "thread_id": record.conversation, "turn_id": record.turn_id, "ordinal": record.step_index, "status": "failed",
        "started_at": record.started_at, "completed_at": record.completed_at, "identity_at": record.identity_at,
        "conversation_model": k.conversation_model, "conversation_pool": k.conversation_pool.as_str(),
        "blocked_pool": k.blocked_pool.as_str(), "step_index": record.step_index, "category": category,
        "limit_type": k.limit_type.map(|l| l.as_str()).or(category), "reset_at": k.reset_at,
        "uncertain": k.uncertain.unwrap_or(false), "retry_after": k.retry_after,
    })
}
/// Why this crate looks at a stop again where the reference decides at once: something was not read, or the last look
/// before a send would refuse it.
fn doubt(world: &Value) -> Option<&'static str> {
    let row = &world["row"];
    let turns = transcript(&world["lines"])?.turns.len() as u64;
    if world["latest"].is_null() {
        Some("the newest step was not read")
    } else if ["not_fully_idle", "killed", "nesting_depth"]
        .iter()
        .any(|name| row[name].is_null())
    {
        Some("a flag without a value")
    } else if row["step_count"].as_u64().is_none_or(|n| n < turns) {
        Some("fewer steps than turns")
    } else {
        None
    }
}

#[test]
fn golden_judged_stops() {
    let all = cases(include_str!("golden/passed_judge.json"));
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut differ: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut told_of, mut still) = (0, 0);
    for c in &all {
        let w = &c["world"];
        let (step, lines) = (Step::read(&w["steps"][0]), transcript(&w["lines"]));
        let summary = row(w).filter(|_| c["summary"] == true);
        let ours = judge(
            &step.lend(),
            &Around {
                conversation: UUID,
                transcript: lines.as_ref(),
                summary: summary.as_ref(),
                latest_turn_step: w["latest"].as_u64(),
                allow_subagent: c["allow"] == true,
                now: c["now"].as_f64().expect("now"),
            },
        )
        .expect("a conversation");
        let meta = &c["meta"];
        assert_eq!(ours.turn_id, text(&meta["turn_id"]));
        assert_eq!(json!(ours.step_index), meta["step_index"]);
        assert_eq!(json!(ours.later), meta["later"], "{c}");
        if meta["identity_at"] == json!(5.0) {
            // A message of 1970: the reference makes an ID from it, and here it is no time.
            assert_eq!((ours.identity_at, ours.completed_at), (None, None));
            let early = [Skip::NotRecovered, Skip::ProjectionStale];
            assert!(
                ours.verdict.as_ref().is_err_and(|w| c["record"].is_object()
                    || early.contains(&w.skip)
                    || why(Some(w)) == c["why"]),
                "{c}"
            );
            *differ.entry("a message before 2000").or_default() += 1;
            continue;
        }
        assert_eq!(
            json!(ours.category.map(Category::as_str)),
            meta["category"],
            "{c}"
        );
        assert_eq!(ours.identity_at, meta["identity_at"].as_f64(), "{c}");
        assert_eq!(ours.completed_at, meta["completed_at"].as_f64(), "{c}");
        if let Err(stale) = &ours.verdict
            && stale.skip == Skip::ProjectionStale
            && why(Some(stale)) != c["why"]
        {
            // The reference took it up, or judged the error itself.
            let word = text(&c["why"][0]);
            assert!(
                ["", "not_recovered_kind", "interrupted_app_resumes"].contains(&word),
                "{c}"
            );
            let reason = doubt(w).unwrap_or_else(|| panic!("no doubt in {c}"));
            *differ.entry(reason).or_default() += 1;
            continue;
        }
        // And the other way: what is taken up or judged for its kind has no such doubt.
        if ours.verdict.is_ok() {
            assert_eq!(doubt(w), None, "{c}");
        }
        assert_eq!(
            ours.unknown_code.as_deref(),
            meta["unknown_code"].as_str(),
            "{c}"
        );
        assert_eq!(why(ours.verdict.as_ref().err()), c["why"], "{c}");
        let word = ours
            .verdict
            .as_ref()
            .map_or_else(|w| w.skip.as_str(), |_| "taken up");
        *seen.entry(word.to_owned()).or_default() += 1;
        let r = &c["record"];
        if let Ok(record) = &ours.verdict {
            let mine = written(record);
            for (name, value) in r.as_object().expect("a record") {
                let (mine, theirs) = (&mine[name], value);
                let same = mine == theirs || (mine.is_number() && mine.as_f64() == theirs.as_f64());
                assert!(same, "{name}: {mine} and {theirs} in {c}");
            }
            assert_eq!(
                record.user_turn_id.as_deref(),
                c["told"]["user_turn_id"].as_str(),
                "{c}"
            );
        }
        let ours_told = told(&ours, &categories(&c["needs"]), c["admissible"] == true);
        assert_eq!(
            ours_told.is_some(),
            c["told"].is_object() && r.is_null(),
            "{ours_told:?} {c}"
        );
        if let Some(way) = ours_told {
            assert_eq!(
                way == Told::Admissible,
                c["told"]["admissible"] == true,
                "{c}"
            );
            told_of += 1;
        }
        let claim = &c["claim"];
        let same = is_still_at(
            &ClaimedStop {
                interruption_id: text(&claim["interruption_id"]),
                marker: text(&claim["marker"]),
                turn_id: text(&claim["turn_id"]),
                step_index: claim["ordinal"].as_u64().expect("a step"),
                blocked_pool: match claim["blocked_pool"].as_str() {
                    Some("gemini") => Some(Pool::Gemini),
                    Some("claude_gpt") => Some(Pool::ClaudeGpt),
                    Some(_) => Some(Pool::Unknown),
                    None => None,
                },
            },
            summary.as_ref(),
            lines.as_ref(),
            ours.verdict.as_ref().ok().map(|r| &**r),
            Some(KEY),
        );
        assert_eq!(json!(same), c["same"], "{c}");
        still += usize::from(same);
    }
    println!(
        "judged: {} cases, {seen:?}, {told_of} told of, {still} still there, differ {differ:?}",
        all.len()
    );
    assert!(seen.values().all(|n| *n >= 10) && seen.len() == 11 && told_of >= 20 && still >= 100);
    assert!(
        differ.len() == 4 && differ.values().all(|n| *n <= 70),
        "{differ:?}"
    );
}

fn over(found: &Passed, more: usize) -> Value {
    let lines: Vec<Value> = found
        .lines
        .iter()
        .map(|l| {
            json!({
                "thread_id": l.conversation, "turn_id": l.turn_id, "turns_id": null, "status": l.status.as_str(),
                "category": l.category.map(Category::as_str), "completed_at": l.completed_at,
                "reason": l.why.as_ref().map(|w| w.skip.as_str()), "kind": l.why.as_ref().and_then(|w| w.kind.clone()),
            })
        })
        .collect();
    json!({"seen": found.seen, "passed": lines, "more": more, "unchecked": found.unchecked})
}

#[test]
fn golden_passed_over() {
    let all = cases(include_str!("golden/passed_over.json"));
    let (mut lines, mut codes, mut differ, mut again) = (0, 0, 0, 0);
    for c in &all {
        let number = |name: &str| c[name].as_f64().expect("a number");
        // Every conversation inspected first, in the order of the database.
        let worlds: Vec<(Row, Option<Inspected>)> = c["worlds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| {
                let (row, lines) = (row(w)?, transcript(&w["lines"]));
                let judged = |step: &Value| -> Option<Judged> {
                    judge(
                        &Step::read(step).lend(),
                        &Around {
                            conversation: &row.conversation,
                            transcript: lines.as_ref(),
                            summary: Some(&row),
                            latest_turn_step: w["latest"].as_u64(),
                            allow_subagent: false,
                            now: number("now"),
                        },
                    )
                };
                let inspected = (w["broken"] == false).then(|| Inspected {
                    conversation: row.conversation.clone(),
                    errors: w["steps"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(judged)
                        .collect(),
                    last_turn: last_turn(&row.conversation, lines.as_ref()),
                });
                Some((row, inspected))
            })
            .collect();
        // The one difference in time: a message of 1970.
        let ancient = c["worlds"].to_string().contains("\"created_at\":5.0");
        let doubted = c["worlds"]
            .as_array()
            .is_some_and(|all| all.iter().any(|w| doubt(w).is_some()));
        let rows: Vec<&Row> = worlds.iter().map(|(row, _)| row).collect();
        let newest = c["newest"].as_u64().and_then(|n| usize::try_from(n).ok());
        let (chosen, more) =
            choose(&rows, number("since"), number("before"), newest).expect("a window");
        let known: BTreeSet<String> = c["known"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| text(t).to_owned())
            .collect();
        let window = Window {
            since: number("since"),
            before: number("before"),
            every_status: c["every"] == true,
            known: &known,
        };
        let mut worlds: Vec<Option<(Row, Option<Inspected>)>> =
            worlds.into_iter().map(Some).collect();
        let unknown: Vec<Value> = {
            let all: Vec<(&Row, Option<&Inspected>)> = worlds
                .iter()
                .flatten()
                .map(|(row, one)| (row, one.as_ref()))
                .collect();
            unknown_errors(&all, number("since"))
                .into_iter()
                .map(|(at, code)| json!({"completed_at": at, "code": code}))
                .collect()
        };
        let inspected: Vec<Option<Inspected>> = chosen
            .iter()
            .filter_map(|at| worlds[*at].take())
            .map(|(_, one)| one)
            .collect();
        let found = passed_over(&inspected, &window);
        if ancient && over(&found, more) != c["over"] {
            assert_eq!(json!(unknown), c["unknown"]);
            differ += 1;
            continue;
        }
        let ours = over(&found, more);
        if doubted && (ours != c["over"] || json!(unknown) != c["unknown"]) {
            // Only lines that say so may differ, and an unknown code may only be missing.
            let lines = |of: &Value| of["passed"].as_array().cloned().expect("lines");
            for line in lines(&ours) {
                assert!(
                    line["reason"] == "projection_stale" || lines(&c["over"]).contains(&line),
                    "{line} in {c}"
                );
            }
            assert_eq!(ours["seen"], c["over"]["seen"], "{c}");
            let theirs = c["unknown"].as_array().expect("codes");
            assert!(unknown.iter().all(|code| theirs.contains(code)), "{c}");
            again += 1;
            continue;
        }
        assert_eq!(ours, c["over"], "{c}");
        assert_eq!(json!(unknown), c["unknown"], "{c}");
        lines += found.lines.len();
        codes += unknown.len();
    }
    println!(
        "passed over: {} cases, {lines} lines, {codes} codes, {differ} differ by a message before 2000, {again} by a doubt",
        all.len()
    );
    assert!(lines >= 300 && codes >= 3 && differ == 8 && again == 13);
}

/// A step without a time of its own keeps the message's in `completed_at`, as the reference has it, and says apart
/// that the stop's own time is not known.
#[test]
fn differs_a_stop_without_a_time_says_so() {
    let c = cases(include_str!("golden/passed_judge.json"))
        .into_iter()
        .find(|c| {
            c["record"]["completed_at"].is_number()
                && c["record"]["completed_at"] == c["record"]["identity_at"]
        })
        .expect("a stop with no time of its own");
    let w = &c["world"];
    let (step, lines, summary) = (Step::read(&w["steps"][0]), transcript(&w["lines"]), row(w));
    let ours = judge(
        &step.lend(),
        &Around {
            conversation: UUID,
            transcript: lines.as_ref(),
            summary: summary.as_ref(),
            latest_turn_step: w["latest"].as_u64(),
            allow_subagent: true,
            now: 1.76e9,
        },
    )
    .expect("a conversation");
    assert_eq!(ours.stopped_at, None);
    assert_eq!(ours.completed_at, ours.identity_at);
    let record = ours.verdict.as_ref().expect("still taken up");
    assert!(is_brought(record, None) && is_brought(record, Some(record.completed_at)));
    assert!(!is_brought(record, Some(record.completed_at + 1.0)));
    let summary = summary.expect("a row");
    assert!(is_scanned(&summary, false) && !is_scanned(&summary, true));
}

#[test]
fn kinds_and_windows() {
    for (word, wanted) in [
        (None, "none"),
        (Some("terminal_auth"), "terminal_auth"),
        (Some("a SubAgent x"), "subagent"),
        (Some(""), "other"),
        (Some("C:/x"), "other"),
        (Some("\u{ac00}"), "other"),
    ] {
        assert_eq!(kind(word), wanted);
    }
    assert_eq!(choose(&[], f64::NAN, 1.76e9, None), None);
    assert_eq!(choose(&[], 1.76e9, 5.0, None), None);
    assert_eq!(choose(&[], 1.76e9, 1.7e9, Some(3)), Some((vec![], 0)));
}

/// A first message that stopped, sent again or edited: nothing but the error names a model (`golden/export_reads.py`).
#[test]
fn golden_retried_first_turns() {
    let all = fixtures::read(include_str!("golden/reads.json"));
    let cases = all["retries"].as_array().expect("cases");
    let mut named = 0;
    for c in cases {
        let (step, lines) = (Step::read(&c["step"]), transcript(&c["lines"]));
        let Read::Row(summary) = read(&c["row"], false) else {
            panic!("no summary in {c}")
        };
        let ours = judge(
            &step.lend(),
            &Around {
                conversation: UUID,
                transcript: lines.as_ref(),
                summary: Some(&summary),
                latest_turn_step: c["step"]["index"].as_u64(),
                allow_subagent: false,
                now: c["now"].as_f64().expect("now"),
            },
        )
        .expect("a conversation");
        assert_eq!(why(ours.verdict.as_ref().err()), c["why"], "{c}");
        let Ok(record) = &ours.verdict else { continue };
        let mine = written(record);
        for (name, theirs) in c["record"].as_object().expect("a record") {
            let mine = &mine[name];
            let same = mine == theirs || (mine.is_number() && mine.as_f64() == theirs.as_f64());
            assert!(same, "{name}: {mine} and {theirs} in {c}");
        }
        named += usize::from(record.classified.conversation_model.is_some());
    }
    println!("{} retried, {named} with a model", cases.len());
    assert!(cases.len() == 96 && named >= 40);
}
