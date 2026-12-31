use super::*;
use car_config::names;
use car_machine::pyval::text;
use car_policy::{classify::reasons::RECOVERABLE, settings::products};

#[test]
fn product_boundary_refusals_name_the_app() {
    if names::IS_CODEX || option("mcp_end_key") != Some("ends_with_sample") {
        return;
    }
    let made = twin_common::made("sample-refusal");
    let mut server = Server::new(&made.control);
    for (name, arguments, why) in [
        (
            names::TOOL_UPDATE_SETTINGS,
            object([("allow_agent_created_threads", Value::Bool(true))]),
            "not changeable from",
        ),
        (
            names::TOOL_PREVIEW_RECOVERY_MESSAGE,
            object([
                ("category", Value::from("timeout")),
                (
                    "changes",
                    object([("custom_message", Value::from("not allowed"))]),
                ),
            ]),
            "only language and style can be previewed from",
        ),
    ] {
        let reply = call(
            &mut server,
            "tools/call",
            object([("name", Value::from(name)), ("arguments", arguments)]),
        );
        let result = field(&reply, "result");
        assert_eq!(field(result, "isError"), &Value::Bool(true));
        let Value::Array(items) = field(result, "content") else {
            panic!()
        };
        let message = text(field(&items[0], "text")).unwrap();
        assert!(
            message.contains(&format!("{why} {}", names::APP)),
            "{message}"
        );
    }
}

fn preview_schema() -> Value {
    let tool = tools()
        .into_iter()
        .find(|it| text(field(it, "name")) == Some(names::TOOL_PREVIEW_RECOVERY_MESSAGE))
        .unwrap();
    field(field(&tool, "inputSchema"), "properties").clone()
}

fn expected() -> Value {
    let names = products::THIS.recovery;
    Value::Array(
        RECOVERABLE
            .iter()
            .filter(|name| names.contains(*name))
            .map(|word| Value::from(*word))
            .collect(),
    )
}

#[test]
fn product_boundary_preview_offers_only_the_products_reasons() {
    let schema = preview_schema();
    assert_eq!(field(field(&schema, "category"), "enum"), &expected());
    let Value::Object(changes) = field(field(&schema, "changes"), "properties") else {
        panic!()
    };
    assert_eq!(changes.len(), 4);
    for name in [
        "interface_language",
        "continuation_language",
        "continuation_style",
        "custom_message_mode",
    ] {
        assert_eq!(field(&changes[name], "type"), &Value::from("string"));
    }
}

#[test]
fn product_boundary_hidden_reasons_are_not_previewed() {
    let made = twin_common::made("sample-preview");
    let mut server = Server::new(&made.control);
    for word in RECOVERABLE
        .iter()
        .filter(|word| !products::THIS.recovery.contains(*word))
    {
        let reply = call(
            &mut server,
            "tools/call",
            object([
                ("name", Value::from(names::TOOL_PREVIEW_RECOVERY_MESSAGE)),
                ("arguments", object([("category", Value::from(*word))])),
            ]),
        );
        assert_eq!(
            field(field(&reply, "result"), "isError"),
            &Value::Bool(true)
        );
    }
}

#[test]
fn product_boundary_snapshot_matches_the_editors() {
    let made = twin_common::made("sample-snapshot");
    let reply = tool(&mut Server::new(&made.control), names::TOOL_OPEN_SETTINGS);
    let snapshot = field(field(&reply, "result"), "structuredContent");
    assert_eq!(field(snapshot, "reasons"), &expected());
    let Value::Object(settings) = field(snapshot, "settings") else {
        panic!()
    };
    for category in RECOVERABLE {
        for key in ["custom_message_", "recover_"] {
            assert_eq!(
                settings.contains_key(format!("{key}{category}").as_str()),
                products::THIS.recovery.contains(category)
            );
        }
    }
    let schema = car_control::mcp::tools::settings_schema();
    let Value::Object(props) = field(&schema, "properties") else {
        panic!()
    };
    assert_eq!(
        props.contains_key("allow_agent_created_threads"),
        products::THIS
            .fields()
            .any(|f| f.name == "allow_agent_created_threads")
    );
}

#[test]
fn product_boundary_catalog_and_rendering_share_the_selected_script() {
    if option("mcp_end_key") != Some("ends_with_sample") {
        return;
    }
    let (names_seen, prefixes) = panel::panel_keys();
    assert_eq!(names_seen, ["sample.literal"]);
    assert_eq!(prefixes, ["sample.family."]);
    let made = twin_common::made("sample-page");
    let html = panel::settings_page(&*made.host, &panel::Page::default()).unwrap();
    assert!(html.contains(&format!("{} = 'open_example'", names::PANEL_GLOBAL)));
    assert!(!html.contains("@LIGHT@"));
}

#[test]
fn product_boundary_registration() {
    let listed = tools();
    assert_eq!(
        field(&listed[0], "name"),
        &Value::from(names::TOOL_OPEN_SETTINGS)
    );
    assert_eq!(
        field(&listed[0], "inputSchema"),
        &object([
            ("type", Value::from("object")),
            ("properties", Value::Object(Map::new())),
            ("additionalProperties", Value::Bool(false))
        ])
    );
    assert_eq!(field(&resources()[0], "uri"), &Value::from(SETTINGS_UI));
    assert_eq!(
        field(&resources()[0], "name"),
        &Value::from(names::SETTINGS_TITLE_MCP)
    );
    for tool in &listed[1..] {
        assert!(matches!(tool,Value::Object(map) if !map.contains_key("_meta")));
    }
}

#[test]
fn product_boundary_only_the_approved_summary_reaches_the_page() {
    if option("mcp_summary_only") != Some("yes") {
        return;
    }
    use car_control::host::Host;
    let made = twin_common::made("sample-summary");
    let view = object([
        ("status", Value::from("ok")),
        ("private", Value::from("not public")),
    ]);
    *made.host.view.lock().unwrap() = view.clone();
    let public = car_control::mcp::seam::mcp_view(&*made.host.parts(), &view).unwrap();
    let reply = tool(&mut Server::new(&made.control), names::TOOL_OPEN_SETTINGS);
    let snapshot = field(field(&reply, "result"), "structuredContent");
    let watcher = field(field(snapshot, "status"), "watcher");
    assert_eq!(field(watcher, "compatibility"), &public);
}

#[test]
fn product_boundary_user_consent_is_preserved() {
    let offered = tools();
    for name in [
        names::TOOL_RESUME_AUTO_RECOVERY,
        names::TOOL_ENABLE_CONVERSATION_RECOVERY,
    ] {
        let entry = offered
            .iter()
            .find(|v| text(field(v, "name")) == Some(name))
            .unwrap();
        assert_eq!(
            field(field(entry, "annotations"), "destructiveHint"),
            &Value::Bool(true)
        );
    }
    let open = field(&offered[0], "annotations");
    for key in ["readOnlyHint", "idempotentHint"] {
        assert_eq!(field(open, key), &Value::Bool(true));
    }
    for key in ["destructiveHint", "openWorldHint"] {
        assert_eq!(field(open, key), &Value::Bool(false));
    }
}
