//! The released sample scripts. No live names, records, prompts or chat.
use crate::{model::*, status::digits};
use car_machine::json::{Map, Value};
use car_window::display::Words;
pub enum Part {
    Table(Kind, Vec<Map>),
    Line(String),
    Sent(String),
}
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    History,
    Pending,
    Report,
}
use Kind::*;
use Part::*;
const PROJECT: &str = "example-project";
const SERVICE: &str = "example-service";
const APP: &str = "example-app";
const DOCS: &str = "example-docs";
const DETECTED: i32 = -410;
const RESET: i32 = -170;
const AHEAD: i32 = 210;
fn over(mut m: Map, key: &str) -> Map {
    m.insert("overlays".into(), Value::Array(vec![key.into()]));
    m
}
fn mark(mut m: Map, key: &str) -> Map {
    m.insert("example_said".into(), key.into());
    m
}
fn tries(mut m: Map, used: i32, limit: i32) -> Map {
    m.insert("recovery_attempts".into(), used.into());
    m.insert("attempt_limit".into(), limit.into());
    m
}
fn rule(name: &str) -> Map {
    fields([
        ("thread_id", name.into()),
        ("capability", "reset_message".into()),
        ("minutes", 300.into()),
        ("ordinal", 1.into()),
        ("state", "waiting".into()),
        ("rule_id", 1.into()),
    ])
}
fn join(a: String, b: String) -> String {
    format!("{a} · {b}")
}
fn pace(c: &Catalog, w: &Words<'_>) -> String {
    let left = c
        .fill("analytics.left", "window", w.window_name(300.))
        .replace("{percent}", &c.embed(28));
    let change = c.fill("analytics.change", "change", 6);
    let eta = c.fill("analytics.eta", "time", w.clock_time(w.data.now + 4200.));
    format!("{left} · {change} · {eta}")
}
fn tokens(c: &Catalog) -> String {
    let mut line = c.fill("analytics.numbers", "input", digits(1204000));
    for (key, n) in [
        ("cached", 880000),
        ("output", 41000),
        ("reasoning", 12000),
        ("turns", 38),
    ] {
        line = line.replace(&format!("{{{key}}}"), &digits(n))
    }
    join(PROJECT.into(), line)
}
fn usage(w: &Words<'_>, ago: i32, five: i32, resets: i32, weekly: i32) -> String {
    let mut hours = fields([
        ("window_minutes", 300.into()),
        ("used_percent", five.into()),
    ]);
    if resets != 0 {
        hours.insert(
            "reset_at".into(),
            Value::Float(w.data.now + f64::from(resets * 60)),
        );
    }
    let mut windows = vec![Value::Object(hours)];
    if weekly >= 0 {
        windows.push(
            fields([
                ("window_minutes", 10080.into()),
                ("used_percent", weekly.into()),
            ])
            .into(),
        )
    }
    w.usage(&fields([
        (
            "read_at",
            Value::Float(w.data.now - f64::from(ago * 60) - 1.),
        ),
        ("windows", Value::Array(windows)),
    ]))
    .unwrap_or_default()
}
pub fn scenes(c: &Catalog, w: &Words<'_>) -> Option<[Vec<Part>; 2]> {
    let field = |key: &str| {
        c.statement()
            .into_iter()
            .flat_map(|s| maps(s, "fields"))
            .find(|m| get(m, "field") == key && !get(m, "text").is_empty())
            .map(|m| get(m, "text").to_owned())
            .unwrap_or_else(|| {
                if key == "does" {
                    c.w("about")
                } else {
                    String::new()
                }
            })
    };
    let continuation = w.s("continuation.standard.usage_limit");
    let count = |n| {
        c.fill("resets.count", "n", digits(5200))
            .replace("{most}", &digits(n))
    };
    let task = |name: &str, end: &str| {
        c.fill("powertasks.line", "conversation", name)
            .replace("{end}", &c.w(&format!("powertasks.end.{end}")))
    };
    let time = |offset: i32| Value::Float(w.data.now + f64::from(offset * 60));
    let rec = |name: &str, code: &str, category: &str, detected: i32, finished: i32| {
        fields([
            ("name", name.into()),
            ("interruption_id", "sample".into()),
            ("code", code.into()),
            ("category", category.into()),
            ("detected_at", time(detected)),
            ("outcome_at", time(finished)),
        ])
    };
    let due = |mut m: Map, offset| {
        m.insert("eligible_at".into(), time(offset));
        m
    };
    let queued = |name: &str, trigger: &str, offset, id: i32| {
        fields([
            ("thread_id", name.into()),
            ("trigger", trigger.into()),
            ("due_at", time(offset)),
            (
                "while_running",
                if trigger == "after_turn" {
                    "queue"
                } else {
                    "wait"
                }
                .into(),
            ),
            ("prompt_id", id.into()),
            ("state", "waiting".into()),
        ])
    };

    let recovered = || rec(PROJECT, "recovered", "usage_limit", DETECTED, RESET + 1);
    let waiting = || rec(PROJECT, "waiting_thread", "usage_limit", DETECTED, 0);
    let project = |code: &str, category: &str, detected, finished| {
        rec(PROJECT, code, category, detected, finished)
    };
    let pending = |rows| Table(Pending, rows);
    let report = |rows| Table(Report, rows);
    let history = |rows| Table(History, rows);
    Some(match c.open.as_str() {
        "compat_report" => [
            vec![history(vec![
                recovered(),
                rec(SERVICE, "recovered", "server_5xx", -130, -128),
            ])],
            vec![report(vec![
                recovered(),
                rec(SERVICE, "recovered", "server_5xx", -130, -128),
            ])],
        ],
        "start_with_codex" => [
            vec![pending(vec![due(
                over(
                    project("waiting_reset", "usage_limit", DETECTED, 0),
                    "engine_unavailable",
                ),
                AHEAD,
            )])],
            vec![history(vec![recovered()])],
        ],
        "crash_restart" => [
            vec![pending(vec![tries(
                due(
                    over(
                        rec(SERVICE, "scheduled", "server_5xx", -40, 0),
                        "engine_unavailable",
                    ),
                    15,
                ),
                1,
                4,
            )])],
            vec![history(vec![rec(
                SERVICE,
                "recovered",
                "server_5xx",
                -40,
                -14,
            )])],
        ],
        "wake_for_reset" => [
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                -15,
            )])],
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                RESET,
            )])],
        ],
        "every_conversation" => [
            vec![history(vec![recovered()])],
            vec![history(vec![
                recovered(),
                rec(DOCS, "recovered", "usage_limit", -390, RESET + 1),
            ])],
        ],
        "queue_for_open" => [
            vec![pending(vec![waiting()])],
            vec![pending(vec![project(
                "submitted",
                "usage_limit",
                DETECTED,
                0,
            )])],
        ],
        "open_to_send" => [
            vec![pending(vec![waiting()])],
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                RESET + 6,
            )])],
        ],
        "headless_run" => [
            vec![pending(vec![waiting()])],
            vec![history(vec![recovered()])],
        ],
        "other_sessions" => [
            vec![history(vec![recovered()])],
            vec![history(vec![
                recovered(),
                mark(rec(SERVICE, "recovered", "server_5xx", -130, -128), "cli"),
                mark(rec(APP, "recovered", "stream_interrupted", -95, -94), "ide"),
            ])],
        ],
        "marker_free_continuation" => [
            vec![
                history(vec![recovered()]),
                Sent(
                    continuation.clone()
                        + concat!(
                            "\r\n\r\n[",
                            car_brand::product_text!(slug),
                            ":0a1b2c3d4e5f6a7b]"
                        ),
                ),
            ],
            vec![history(vec![recovered()]), Sent(continuation)],
        ],
        "silent_continuation" => [
            vec![
                history(vec![recovered()]),
                Sent(
                    continuation.clone()
                        + concat!(
                            "\r\n\r\n[",
                            car_brand::product_text!(slug),
                            ":0a1b2c3d4e5f6a7b]"
                        ),
                ),
            ],
            vec![history(vec![mark(recovered(), "silent")])],
        ],
        "reset_credit" => [
            vec![pending(vec![due(
                project("waiting_reset", "usage_limit", -30, 0),
                AHEAD,
            )])],
            vec![history(vec![project("recovered", "usage_limit", -30, -26)])],
        ],
        "early_reset" => [
            vec![history(vec![recovered()])],
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                -290,
            )])],
        ],
        "account_auto_switch" => [
            vec![history(vec![recovered()])],
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                DETECTED + 7,
            )])],
        ],
        "parallel_dispatch" => [
            vec![history(vec![
                recovered(),
                rec(SERVICE, "recovered", "usage_limit", -400, RESET + 1),
                rec(APP, "recovered", "usage_limit", -395, RESET + 2),
            ])],
            vec![history(vec![
                recovered(),
                rec(SERVICE, "recovered", "usage_limit", -400, RESET + 1),
                rec(APP, "recovered", "usage_limit", -395, RESET + 1),
            ])],
        ],
        "reset_message" => [
            vec![pending(vec![due(
                project("waiting_reset", "usage_limit", -30, 0),
                AHEAD,
            )])],
            vec![pending(vec![
                due(project("waiting_reset", "usage_limit", -30, 0), AHEAD),
                rule(PROJECT),
            ])],
        ],
        "long_reset_message" => [
            vec![
                Line(count(2000)),
                Line(w.field("custom.refusal.too_long", "max", digits(2000))),
            ],
            vec![pending(vec![rule(PROJECT)]), Line(count(8154))],
        ],
        "usage_meter" => [
            vec![Line(usage(w, 260, 62, 0, -1))],
            vec![Line(usage(w, 0, 88, 95, 41))],
        ],
        "usage_wrap_up" => [
            vec![pending(vec![due(
                project("waiting_reset", "usage_limit", -5, 0),
                AHEAD,
            )])],
            vec![
                Line(usage(w, 0, 90, AHEAD + 5, -1)),
                Sent(c.word("continue.wrap_up.standard")),
                pending(vec![due(
                    project("waiting_reset", "usage_limit", -5, 0),
                    AHEAD,
                )]),
            ],
        ],
        "usage_pause" => [
            vec![
                Line(usage(w, 0, 100, AHEAD, -1)),
                pending(vec![due(
                    project("waiting_reset", "usage_limit", -5, 0),
                    AHEAD,
                )]),
            ],
            vec![
                Line(usage(w, 0, 97, AHEAD, -1)),
                pending(vec![due(
                    project("waiting_reset", "usage_limit", -5, 0),
                    AHEAD,
                )]),
            ],
        ],
        "keep_going" => [
            vec![Line(field("instead"))],
            vec![
                Sent(c.word("continue.keep_going")),
                Line(
                    c.fill("keep.line", "conversation", PROJECT)
                        .replace("{used}", "2")
                        .replace("{allowed}", "3"),
                ),
            ],
        ],
        "prompt_queue" => [
            vec![pending(vec![])],
            vec![pending(vec![
                queued(SERVICE, "at_time", 120, 1),
                queued(SERVICE, "after_turn", 0, 2),
            ])],
        ],
        "codex_chat" => [
            vec![Line(field("instead"))],
            vec![
                Line(join(c.w("chat.you"), c.w("chat.sent"))),
                Line(join(
                    c.w("chat.codex"),
                    c.fill("chat.counts", "commands", 3).replace("{files}", "2"),
                )),
            ],
        ],
        "empty_response" => [
            vec![Line(field("instead"))],
            vec![Sent(c.word("continue.empty_response"))],
        ],
        "once_more_when_unsure" => [
            vec![history(vec![project(
                "submission_unknown",
                "usage_limit",
                DETECTED,
                RESET + 1,
            )])],
            vec![history(vec![project(
                "recovered",
                "usage_limit",
                DETECTED,
                RESET + 20,
            )])],
        ],
        "send_now" => [
            vec![pending(vec![tries(
                due(rec(SERVICE, "scheduled", "server_5xx", -10, 0), 35),
                1,
                4,
            )])],
            vec![history(vec![rec(
                SERVICE,
                "recovered",
                "server_5xx",
                -10,
                -9,
            )])],
        ],
        "open_codex_button" => [
            vec![Line(format!(
                "{}: {}",
                c.w("chat.click"),
                c.w("chat.click.page")
            ))],
            vec![Line(format!(
                "{}: {}",
                c.w("chat.click"),
                c.w("chat.click.codex")
            ))],
        ],
        "capacity_retry" => [
            vec![history(vec![project("exhausted", "server_5xx", -130, -65)])],
            vec![history(vec![project(
                "recovered",
                "server_5xx",
                -130,
                -127,
            )])],
        ],
        "compact_continue" => [
            vec![history(vec![project(
                "failed_terminal",
                "terminal_invalid",
                -60,
                -60,
            )])],
            vec![pending(vec![mark(
                project("waiting_thread", "terminal_invalid", -60, 0),
                "compacting",
            )])],
        ],
        "model_fallback" => [
            vec![history(vec![project("exhausted", "server_5xx", -130, -65)])],
            vec![history(vec![project(
                "recovered",
                "server_5xx",
                -130,
                -100,
            )])],
        ],
        "codex_gave_up" => [
            vec![history(vec![project(
                "handed_over",
                "server_5xx",
                -60,
                -59,
            )])],
            vec![history(vec![project("recovered", "server_5xx", -60, -49)])],
        ],
        "goal_continuation" => [
            vec![pending(vec![waiting()])],
            vec![pending(vec![project(
                "submitted",
                "usage_limit",
                DETECTED,
                0,
            )])],
        ],
        "subagent_parent" => [
            vec![history(vec![project(
                "recovered",
                "server_5xx",
                -130,
                -128,
            )])],
            vec![
                history(vec![project("recovered", "server_5xx", -130, -128)]),
                Sent(
                    c.word("continue.subagent.line")
                        .replace("{child}", &c.embed("0a1b2c3d"))
                        .replace("{kind}", &c.word("continue.subagent.kind.temporary")),
                ),
            ],
        ],
        "sign_in_retry" => [
            vec![history(vec![project(
                "handed_over",
                "terminal_auth",
                -60,
                -60,
            )])],
            vec![history(vec![project(
                "recovered",
                "terminal_auth",
                -60,
                -48,
            )])],
        ],
        "unknown_failure_budget" => [
            vec![history(vec![project("handed_over", "unknown", -60, -60)])],
            vec![history(vec![project("recovered", "unknown", -60, -49)])],
        ],
        "idle_update_check" => [vec![Line(field("instead"))], vec![Line(field("does"))]],
        "structured_rules" => [
            vec![history(vec![project("handed_over", "unknown", -60, -60)])],
            vec![history(vec![project("recovered", "server_5xx", -60, -44)])],
        ],
        "usage_analytics" => [
            vec![Line(usage(w, 260, 72, 0, -1))],
            vec![Line(pace(c, w)), Line(tokens(c))],
        ],
        "window_anchor" => [
            vec![Line(usage(w, 0, 0, 0, -1))],
            vec![
                Line(usage(w, 0, 0, 300, -1)),
                Line(c.fill("anchor.fixed", "time", w.clock_time(w.data.now + 18000.))),
            ],
        ],
        "push_notices" => [
            vec![history(vec![recovered()])],
            vec![
                history(vec![recovered()]),
                Line(c.word("page.watchlog.answer.notice")),
                Line(join(c.w("courier.channel.ntfy"), c.w("push.recovered"))),
            ],
        ],
        "status_feed" => [
            vec![pending(vec![due(
                project("scheduled", "server_5xx", -20, 0),
                15,
            )])],
            vec![
                pending(vec![due(project("scheduled", "server_5xx", -20, 0), 15)]),
                Line(c.word("page.feed.degraded")),
            ],
        ],
        "fleet_view" => [
            vec![Line(field("instead"))],
            vec![
                Line(c.word("page.fleet.title")),
                Line(join(APP.into(), c.w("fleet.state.running"))),
                Line(join(DOCS.into(), c.w("fleet.state.not_seen"))),
            ],
        ],
        "account_switch" => [
            vec![Line(field("instead"))],
            vec![
                Line(c.fill("account.signed_in", "account", "e•••@e•••.com")),
                Line(c.word("page.refused.switch_unmeasured")),
            ],
        ],
        "steer_send" => [
            vec![Line(field("instead"))],
            vec![
                Line(join(c.w("pending.kind.steer"), c.w("steer.state.accepted"))),
                Line(c.word("page.steer.note.accepted")),
                Line(c.word("page.editor.steer.warning")),
            ],
        ],
        "power_after_tasks" => [
            vec![Line(field("instead"))],
            vec![
                Line(task(PROJECT, "completed")),
                Line(task(SERVICE, "running")),
                Line(w.s("power.wait.tasks_running")),
            ],
        ],
        "local_api" => [
            vec![Line(field("instead"))],
            vec![
                pending(vec![due(
                    project("scheduled", "usage_limit", DETECTED, 0),
                    AHEAD,
                )]),
                Line(c.fill("api.address", "url", "http://127.0.0.1:47615/")),
                Line(c.w("api.word.running") + " · task 1"),
            ],
        ],
        "local_api_actions" => [
            vec![pending(vec![due(
                project("scheduled", "usage_limit", DETECTED, 0),
                AHEAD,
            )])],
            vec![Line(c.word("page.api.example.cancelled"))],
        ],
        "local_api_lan" => [
            vec![Line(field("instead"))],
            vec![
                Line(c.fill("api.example.lan", "address", "http://192.168.0.2:47615/")),
                Line(c.word("page.api.lan")),
            ],
        ],
        "telegram_remote" => [
            vec![pending(vec![due(
                project("waiting_reset", "usage_limit", DETECTED, 0),
                AHEAD,
            )])],
            vec![
                Line(c.word("page.remote.command.list")),
                Line(c.fill("remote.answer.cancelled", "n", 1)),
            ],
        ],
        "telegram_continue" => [
            vec![Line(field("instead"))],
            vec![
                Line(c.fill("remote.answer.continued", "n", 1)),
                Line(c.word("page.remote.answer.pause_lifted")),
            ],
        ],
        _ => return None,
    })
}
