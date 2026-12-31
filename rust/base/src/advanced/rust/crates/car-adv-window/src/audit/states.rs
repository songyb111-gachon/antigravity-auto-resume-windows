use super::*;

fn capability(i: usize, k: &str) -> Value {
    let mut m = fields([
        ("id", k.into()),
        ("state", "armed".into()),
        ("stored", "armed".into()),
        ("keep_on", (!i.is_multiple_of(3)).into()),
        ("send_again", (i % 3 == 2 && k != REPORT).into()),
        (
            "notice",
            if k == REPORT {
                "hook_exception"
            } else {
                "duplicate_seen"
            }
            .into(),
        ),
    ]);
    if k == REPORT {
        m.insert("kind".into(), "action".into());
    }
    if k == "structured_rules" {
        m.insert("rules_editor".into(), true.into());
        m.insert("samples".into(), true.into());
    }
    let opts = match k {
        "window_anchor" => {
            r#"{"options":[{"key":"anchor_at_1","custom":[2,1441],"choices":[1,2,420],"value":420},{"key":"anchor_after_reset","value":1}]}"#
        }
        "usage_wrap_up" => {
            r#"{"options":[{"key":"wrap_five_hour","value":90,"choices":[85,90],"custom":[1,100]},{"key":"wrap_style","value":5,"choices":[1,2,3,4,5]},{"key":"wrap_reset_time","value":1}]}"#
        }
        "account_auto_switch" => r#"{"options":[{"key":"full_email","value":1}]}"#,
        _ => "{}",
    };

    m.extend(map(opts));
    Value::Object(m)
}
pub(super) fn state(words: &Map, id: &str) -> Features {
    let mut f = Features::default();
    let c = &mut f.c;
    c.words = words.clone();
    if id.is_empty() {
        return f;
    }
    let open = if id == WEB { REPORT } else { id };
    let mut listing = map(
        r#"{"done":true,"policy":{"force_shadow":true,"allowed":["early_reset"]},"global_hourly":6,"global_hourly_default":12}"#,
    );
    let rows = words
        .keys()
        .filter_map(|k| k.as_str()?.strip_prefix("name."))
        .enumerate()
        .map(|(i, k)| capability(i, k))
        .collect();
    listing.insert("capabilities".into(), Value::Array(rows));
    c.requested = Some(open.into());
    c.adopt(listing);
    assert_eq!(c.open, open);
    let mut statement = crate::tests::statement();
    statement.insert(
        "check".into(),
        map(r#"{"grade":"auto_checked","version":"codex-cli 0.166.0-alpha.5.1"}"#).into(),
    );
    statement.insert("capability".into(), open.into());
    let warnings = words
        .iter()
        .filter(|(k, _)| {
            k.as_str().unwrap().starts_with("warning.")
                && !matches!(k.as_str().unwrap(), "warning.title" | "warning.note")
        })
        .map(|(k, v)| {
            Value::Object(fields([
                ("warning", k.as_str().unwrap().into()),
                ("text", v.clone()),
            ]))
        })
        .collect();
    statement.insert(
        "warnings".into(),
        fields([
            ("items", Value::Array(warnings)),
            ("note", c.word("warning.note").into()),
            ("title", c.word("warning.title").into()),
        ])
        .into(),
    );
    let fields_ = words
        .iter()
        .filter(|(k, _)| {
            k.as_str()
                .unwrap()
                .starts_with(&format!("statement.{open}."))
        })
        .map(|(k, v)| {
            Value::Object(fields([
                ("title", k.as_str().unwrap().into()),
                ("text", v.clone()),
            ]))
        })
        .collect();
    statement.insert("fields".into(), Value::Array(fields_));
    c.read_statement(open, statement);
    let kept = map(include_str!("../audit.json"));
    for cmd in [
        "advanced-account",
        "advanced-accounts",
        "advanced-analytics",
        "advanced-fleet",
    ] {
        c.cards.insert(cmd, object(&kept, cmd).unwrap().clone());
    }
    for (cmd, content) in [
        (
            "advanced-resets",
            r#"{"done":true,"count_unproven":true,"reading":{"credits":3},"families":[{"minutes":300,"open_full":true},{"minutes":10080}],"rules":[{"state":"ready","capability":"reset_credit","reason":"ask_first","minutes":300,"rule_id":2},{"state":"held","capability":"reset_message","rule_id":1,"words":"Example","minutes":10080}]}"#,
        ),
        (
            "advanced-keep-going",
            r#"{"done":true,"count_capped":true,"rows":[{"thread_id":"example","state":"on","used":1,"allowed":3}]}"#,
        ),
        (
            "advanced-prompts",
            r#"{"done":true,"after_turn_unproven":true}"#,
        ),
        (
            "advanced-power-tasks",
            r#"{"done":true,"running":[{"thread_id":"example","name":"Example"}]}"#,
        ),
        (
            "advanced-courier",
            r#"{"events":1,"channels":[{"channel":"ntfy","saved":true},{"channel":"webhook","saved":true},{"channel":"telegram","saved":true},{"channel":"email","saved":true}],"telegram":{"token_saved":true},"event_order":["usage_limit_detected","recovered","failed","needs_you","stopped_unexpectedly","restarted","update_offered"]}"#,
        ),
        (
            "advanced-api",
            r#"{"done":true,"state":"running","token_saved":true,"url":"http://127.0.0.1:8080","lan":true,"lan_urls":["http://192.0.2.1:8080"],"port":8080}"#,
        ),
        (
            "advanced-remote-pair-state",
            r#"{"done":true,"state":"running","token_saved":true,"paired":true,"continue":true}"#,
        ),
        (
            "advanced-rules",
            r#"{"limit":16,"rules":[{"tag":"brandNewVariant","known":true,"status_from":500,"status_to":599,"category":"stream_interrupted"}],"tags":["brandNewVariant","seenOnlyInTheSamples"]}"#,
        ),
        (
            "advanced-samples",
            r#"{"samples":[{"tag":"anotherVeryLongCodeOfCodexsOwnNamingSomethingNew","status":503,"form":"tagged","count":12,"last":"2027-01-15"}]}"#,
        ),
        (
            "advanced-watch-log",
            r#"{"done":true,"full":true,"days":30,"entries":[{"answer":null,"points":["schedule"],"count":123456,"last":"2027-01-15"}]}"#,
        ),
    ] {
        c.cards.insert(cmd, map(content));
    }
    if open == "usage_wrap_up" {
        c.cards.insert("advanced-wordings",map(r#"{"done":true,"limit":2000,"previews":{"300":"Example","10080":"Example"},"wordings":{}}"#));
    }
    if open == REPORT {
        let m = maps(&kept, "reports").nth(usize::from(id == WEB)).unwrap();
        f.report.built = object(m, "built").cloned();
        f.report.checked = object(m, "checked").cloned();
        f.report.last = object(m, "last").cloned();
        if let Some(k) = text(m, "job") {
            f.report.report_started_for_audit(k)
        }
        for (k, key) in [("report.login", "login"), ("report.word", "word")] {
            let e = f
                .fields
                .field(k, k, car_ui::edit::Kind::Line, 64, get(m, key));
            f.fields.edits.insert(k, e);
        }
    }
    f
}
