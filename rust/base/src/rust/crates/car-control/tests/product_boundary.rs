//! Exercise the selected table against a recording host, including products with no overrides.
#[path = "product_boundary/registration.rs"]
mod registration;
#[path = "product_boundary/report.rs"]
mod report;
mod twin_common;

use car_control::mcp::{
    panel,
    server::Server,
    tools::{SETTINGS_UI, object, resources, tools},
};
use car_control::ownreport::{evidence, reading};
use car_machine::json::{Map, Value};

fn option(name: &str) -> Option<&'static str> {
    car_config::names::THIS
        .entries()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    let Value::Object(map) = value else {
        panic!("{key}")
    };
    map.get(key).unwrap_or_else(|| panic!("{key}"))
}

fn call(server: &mut Server<'_>, method: &str, params: Value) -> Value {
    server.initialized = true;
    let Value::Object(request) = &object([
        ("jsonrpc", Value::from("2.0")),
        ("id", Value::from(1)),
        ("method", Value::from(method)),
        ("params", params),
    ]) else {
        unreachable!()
    };
    server.handle(request).unwrap()
}

fn tool(server: &mut Server<'_>, name: &str) -> Value {
    call(
        server,
        "tools/call",
        object([
            ("name", Value::from(name)),
            ("arguments", Value::Object(Map::new())),
        ]),
    )
}

#[test]
fn product_boundary_no_direct_launch_when_the_parent_tree_ends() {
    let made = twin_common::made("sample-start");
    let path = car_platform::startup::host_program(std::path::Path::new(&made.control.paths.home));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"host").unwrap();
    let mut server = Server::new(&made.control);
    let reply = tool(&mut server, car_config::names::TOOL_START_WATCHER);
    let apart = option("mcp_apart") == Some("yes");
    assert_eq!(
        made.host.launched.lock().unwrap().len(),
        usize::from(!apart),
        "{reply:?}"
    );
    if apart {
        assert_eq!(
            field(field(&reply, "result"), "isError"),
            &Value::Bool(true)
        );
    }
}

fn meta(value: &Value, key: &str) {
    if let Some(json) = option(key) {
        let expected = car_machine::compat::loads(&json.replace("@URI@", SETTINGS_UI)).unwrap();
        if expected == Value::Null {
            assert!(matches!(value, Value::Object(map) if !map.contains_key("_meta")));
        } else {
            assert_eq!(field(value, "_meta"), &expected);
        }
    } else {
        assert!(format!("{:?}", field(value, "_meta")).contains("openai/"));
    }
}

#[test]
fn product_boundary_page_declarations_and_read_agree() {
    let mime = Value::from(option("panel_mime").unwrap_or("text/html+skybridge"));
    assert_eq!(field(&resources()[0], "mimeType"), &mime);
    meta(&tools()[0], "panel_tool_meta");
    let made = twin_common::made("sample-read");
    let mut server = Server::new(&made.control);
    let read = call(
        &mut server,
        "resources/read",
        object([("uri", Value::from(SETTINGS_UI))]),
    );
    let Value::Array(contents) = field(field(&read, "result"), "contents") else {
        panic!()
    };
    assert_eq!(field(&contents[0], "mimeType"), &mime);
    meta(&contents[0], "panel_resource_meta");
    let html = car_machine::pyval::text(field(&contents[0], "text")).unwrap();
    assert!(html.contains(&panel::style().unwrap()));
    let catalog = car_words::l10n::catalog("en");
    let (keys, prefixes) = panel::panel_keys();
    let words = car_config::names::WORDS;
    if words == "locales/{locale}.json" {
        assert!(car_words::l10n::LEFT_OUT.is_empty());
    } else {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../car-words")
            .join(words.replace("{locale}.json", "left-out.txt"));
        let list = std::fs::read_to_string(path).unwrap();
        assert_eq!(
            car_words::l10n::LEFT_OUT,
            list.lines().map(str::trim).collect::<Vec<_>>()
        );
    }
    let mut omitted = Vec::new();
    for key in car_words::l10n::LEFT_OUT {
        if catalog.contains_key(*key) {
            assert!(!html.contains(&format!("\"{key}\":")), "{key}");
            if keys.iter().any(|k| k == key) || prefixes.iter().any(|p| key.starts_with(p)) {
                omitted.push(key);
            }
        }
    }
    if let Some(key) = keys.iter().find(|k| {
        catalog.contains_key(k.as_str()) && !car_words::l10n::LEFT_OUT.contains(&k.as_str())
    }) {
        assert!(html.matches(&format!("\"{key}\":")).count() >= 2, "{key}");
    }
    eprintln!("Page keys relying on script fallback: {omitted:?}");
    if option("panel_script").is_some() {
        let script = panel::SCRIPT
            .replace("__CODEX_AUTO_RESUME", car_config::names::PANEL_GLOBAL)
            .replace(
                "'open_settings'",
                &format!("'{}'", car_config::names::TOOL_OPEN_SETTINGS),
            );
        assert!(html.contains(&script));
    }
    let open = tool(&mut server, car_config::names::TOOL_OPEN_SETTINGS);
    meta(field(&open, "result"), "panel_result_meta");
}

#[test]
fn product_boundary_page_assets() {
    for (key, text) in [
        ("panel_script", panel::SCRIPT.to_string()),
        ("panel_style", panel::style().unwrap()),
    ] {
        if let Some(path) = option(key) {
            // The row is read where `include_str!` stands, in src/mcp/panel.rs.
            let beside = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp");
            let source = std::fs::read_to_string(beside.join(path)).unwrap();
            assert_eq!(text.lines().next(), source.lines().next());
        } else {
            assert!(!text.is_empty());
        }
    }
}

/// `1.2.3` as the own report writes it.
fn version_of_this_product() -> String {
    match option("report_version_form") {
        Some("bare") => "1.2.3".to_owned(),
        _ => format!("{}1.2.3", car_config::names::APP_CLI),
    }
}

/// A line of the product's log that names 1.2.3 as an app that passed its checks.
fn passing_line() -> String {
    match option("report_log_line") {
        Some(line) => {
            let passes = option("report_log_passes").expect("a line of its own needs its words");
            let word = passes.split_ascii_whitespace().next().unwrap();
            line.replace("@WORD@", word).replace("@VERSION@", "1.2.3")
        }
        None => format!(
            "engine {}1.2.3 {}",
            car_config::names::APP_CLI,
            evidence::ENGINE_LOG_BEFORE_0_6_5
        ),
    }
}

#[test]
fn product_boundary_desktop_version() {
    let key = option("report_engine").unwrap_or("engine");
    let view = object([
        ("status", Value::from("ok")),
        (
            key,
            object([
                ("found", Value::Bool(true)),
                ("version", Value::from("1.2.3")),
            ]),
        ),
    ]);
    let full = version_of_this_product();
    assert_eq!(
        car_control::worked::usable_version(&view),
        Some(full.clone())
    );
    assert_eq!(reading::current_engine(Some(&view), &[]).unwrap().0, full);
    let made = twin_common::made("sample-report");
    car_control::commands::run(
        &made.control,
        car_control::bridge::Command::Status,
        &Map::new(),
    )
    .unwrap();
    let report = made.control.own_report_with(Some(Some(view))).unwrap();
    let text = car_machine::pyval::text(field(&report, "text")).unwrap();
    let document = car_machine::json::from_str(text).unwrap();
    assert_eq!(field(&document, "rule"), &Value::from(option("report_rule").unwrap_or("a record counts for this version only when the product's engine reports before and after it - or the version installed now - name this version and no other")));
    assert_eq!(field(&document, "note"), &Value::from(option("report_note").unwrap_or("Written on this PC from its own records and sent nowhere: counts, states and times, with no conversation text, identifiers, paths or names. progress_items are null: the Dashboard does not read Codex's history.")));
    for key in ["rule", "note"] {
        let mut changed = document.clone();
        let Value::Object(map) = &mut changed else {
            unreachable!()
        };
        map.insert(key.into(), Value::Null);
        assert!(car_control::ownreport::document::check(&changed).is_err());
    }
    let Value::Array(entries) = field(&report, "versions") else {
        panic!("{report:?}")
    };
    assert_eq!(
        field(
            &entries[0],
            option("report_version").unwrap_or("codex_version")
        ),
        &Value::from(full.as_str())
    );
}

#[test]
fn product_boundary_written_reset() {
    let Value::Object(row) = &object([
        ("category", Value::from("usage_limit")),
        ("limit_type", Value::from("sample:day")),
        ("reset_at", Value::from(100)),
    ]) else {
        unreachable!()
    };
    let body = evidence::body("1.2.3", std::slice::from_ref(row), &[], None, &[None]).unwrap();
    let hint = field(field(&body, "capabilities"), "usage_reset_hint");
    assert_eq!(
        field(hint, "confirmed"),
        &Value::from(i64::from(option("report_written_reset") == Some("yes")))
    );
    assert_eq!(
        field(&body, option("report_version").unwrap_or("codex_version")),
        &Value::from("1.2.3")
    );
}

#[test]
fn product_boundary_extra_kinds() {
    use car_policy::classify::needsyou::*;
    let settings = object([
        ("notifications", Value::Bool(true)),
        (EVENT_FIELD, Value::Bool(true)),
        ("notify_needs_you_policy", Value::Bool(true)),
    ]);
    let kinds = kinds(&settings);
    assert!(kinds.contains(&"terminal_policy"));
    assert!(!kinds.contains(&"terminal_not_named"));
    for pair in option("extra_notices")
        .unwrap_or("")
        .split_ascii_whitespace()
    {
        let (kind, original) = pair.split_once('=').unwrap();
        assert_eq!(kind_field(kind), kind_field(original));
        assert_eq!(next_step(kind), next_step(original));
        assert_eq!(kinds.contains(&kind), kinds.contains(&original));
    }
}

#[test]
fn product_boundary_stored_reasons() {
    use car_machine::domain::public::reason_code;
    for word in option("extra_reasons")
        .unwrap_or("")
        .split_ascii_whitespace()
    {
        assert_eq!(reason_code(&Value::from(word)), Value::from(word));
        assert!(car_machine::vocab_beta::is_reason(word));
    }
    assert_eq!(
        reason_code(&Value::from("not_a_reason")),
        Value::from("other")
    );
}

#[test]
fn product_boundary_notices_reach_storage() {
    for kind in option("extra_notices")
        .unwrap_or("")
        .split_ascii_whitespace()
        .map(|pair| pair.split_once('=').unwrap().0)
        .chain(["terminal_policy", "terminal_not_named"])
    {
        let Value::Object(row) = &object([
            ("interruption_id", Value::from("sample")),
            (
                "thread_id",
                Value::from("11111111-1111-4111-8111-111111111111"),
            ),
            ("category", Value::from(kind)),
            ("raised_at", Value::Float(100.)),
            ("seen_at", Value::Null),
        ]) else {
            unreachable!()
        };
        assert_eq!(
            car_store::validate::validated_notice(row.clone()).is_ok(),
            kind != "terminal_not_named",
            "{kind}"
        );
    }
}

#[test]
fn product_boundary_skips_reach_log() {
    for word in option("extra_skips")
        .unwrap_or("")
        .split_ascii_whitespace()
        .chain(["not_named"])
    {
        let line = car_config::logbook::skipped(
            &Value::Null,
            &Value::Null,
            &Value::from(word),
            &Value::Null,
        )
        .unwrap();
        assert_eq!(line.contains(word), word != "not_named", "{line}");
    }
}

#[test]
fn product_boundary_log_names_the_right_engine() {
    let full = version_of_this_product();
    let lines = [(1_700_000_000.0, passing_line())];
    assert_eq!(evidence::latest_engine(&lines), Some(full.clone()));
    let body = evidence::body(&full, &[], &lines, None, &[]).unwrap();
    let checks = field(&body, "local_checks");
    assert_eq!(field(checks, "reports"), &Value::from(1));
    let Value::Array(covers) = field(checks, "covers") else {
        panic!("{checks:?}")
    };
    let mut wanted: Vec<_> = option("report_log_covers")
        .unwrap_or("engine_present exact_thread_recovery")
        .split_ascii_whitespace()
        .map(Value::from)
        .collect();
    wanted.sort_by_key(|name| format!("{name:?}"));
    assert_eq!(covers, &wanted);
}

/// A product's own line of the log is taken to the letter, and a version alone has one spelling.
#[test]
fn product_boundary_own_line_and_bare_version() {
    let line = "compatibility: @WORD@ for Desktop @VERSION@ (";
    let read = |text: &'static str| evidence::logged(line, text);
    let said = "compatibility: VERIFIED for Desktop 2.43.1 (its data; #7)";
    assert_eq!(read(said), Some(("VERIFIED", "2.43.1")));
    let marked = format!("(doctor, pid 4) {said}");
    assert_eq!(
        evidence::logged(line, &marked),
        Some(("VERIFIED", "2.43.1"))
    );
    assert_eq!(
        read("compatibility: the data (old); compatibility: NOT_YET for Desktop 2.43.1.7 (x)"),
        Some(("NOT_YET", "2.43.1.7"))
    );
    for other in [
        "compatibility: VERIFIED for Desktop 2.43.1",
        "compatibility: VERIFIED for Desktop 2.43 (x)",
        "compatibility: VERIFIED for Desktop 2.43.1-beta (x)",
        "compatibility: verified for Desktop 2.43.1 (x)",
        "compatibility:  for Desktop 2.43.1 (x)",
        "VERIFIED for Desktop 2.43.1 (x)",
        "",
    ] {
        assert_eq!(read(other), None, "{other}");
    }
    for broken in [
        "",
        "for @VERSION@",
        "@WORD@ for @VERSION@",
        "is @WORD@@VERSION@",
    ] {
        assert_eq!(evidence::logged(broken, said), None, "{broken}");
    }
    for good in ["0.1.4", "2.43.1", "2.43.1.7", "65535.0.0"] {
        assert!(evidence::bare(good).is_some(), "{good}");
    }
    for bad in [
        "",
        "2.43",
        "2.43.1.0",
        "2.43.01",
        "2.43.1.7.1",
        "2.43.1-a",
        "2..1",
        " 2.43.1",
        "2.43.100000",
        "2.43.\u{0661}",
    ] {
        assert!(evidence::bare(bad).is_none(), "{bad}");
    }
}

#[test]
fn product_boundary_start_uses_the_other_parent_once() {
    use car_control::mcp::server::Apart;
    struct Finished;
    impl car_control::host::Launched for Finished {
        fn pid(&self) -> u32 {
            4242
        }
        fn poll(&mut self) -> Option<i64> {
            Some(0)
        }
    }
    let made = twin_common::made("sample-apart");
    let calls = std::cell::Cell::new(0);
    let launch = |_: &car_control::Control| {
        calls.set(calls.get() + 1);
        Ok(Apart {
            process: Box::new(Finished),
            ends_with_job: Some(false),
        })
    };
    let mut server = Server::new(&made.control).with_start_apart(&launch);
    let reply = tool(&mut server, car_config::names::TOOL_START_WATCHER);
    let apart = option("mcp_apart") == Some("yes");
    assert_eq!(calls.get(), usize::from(apart));
    if apart {
        let data = field(field(&reply, "result"), "structuredContent");
        assert_eq!(field(data, "started"), &Value::Bool(true));
        let key = if car_config::names::IS_CODEX {
            "ends_with_codex"
        } else {
            "ends_with_job"
        };
        assert_eq!(
            field(data, option("mcp_end_key").unwrap_or(key)),
            &Value::Bool(false)
        );
        assert!(made.host.launched.lock().unwrap().is_empty());
    }
}

#[test]
fn product_boundary_windows_build() {
    use car_control::host::{Host, SystemHost};
    let expected = if option("report_windows") == Some("yes") {
        car_platform::measurehands::windows_build()
    } else {
        None
    };
    let host = SystemHost::new(".");
    assert_eq!(host.windows_version(), expected);
    assert_eq!(
        field(&host.system(), "windows"),
        &expected.map_or(Value::Null, Value::from)
    );
}
