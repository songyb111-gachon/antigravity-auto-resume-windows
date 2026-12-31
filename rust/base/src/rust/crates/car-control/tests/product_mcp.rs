//! Only declarations are needed here. No host, history or watcher.
use car_control::mcp::tools::{resources, tools};

#[test]
fn declarations_follow_the_product() {
    let product = car_config::names::THIS;
    let declarations = format!("{:?} {:?}", tools(), resources());
    assert!(declarations.contains(product.name));
    assert!(declarations.contains(product.mcp_uri));
    for (key, name) in product.entries().filter(|(k, _)| k.starts_with("tool_")) {
        assert!(declarations.contains(name), "{key}");
    }
    if product.id != "codex" {
        assert!(!declarations.contains("Codex"));
        assert!(!declarations.contains("26.915"));
        assert!(!declarations.contains("plugins start"));
    }
}

#[test]
fn refusal_messages_use_the_app_name() {
    use car_control::error::{REFUSALS_RETRY, refusal};
    let app = car_config::names::APP;
    for (code, state) in [("in_flight", "in"), ("observing", "running in")] {
        assert_eq!(
            refusal(REFUSALS_RETRY, Some(code)),
            (format!("that recovery is already {state} {app}"), code)
        );
    }
}

#[cfg(not(car_product_file))]
#[test]
fn codex_tools_match_the_published_declarations() {
    use car_machine::json::Value;
    let golden = include_str!("../../../../../tests/golden/mcp/tools-list.json");
    // The recording predates the v0.6.30 addition in settings/schema.rs and mcp/tools.rs.
    // Require that exact property in its published position as well as the entire recording.
    let released = golden.replacen(
        r#""theme": {"#,
        r#""allow_agent_created_threads": {
            "type": "boolean",
            "description": "Allow recovery of agent-created desktop conversations regardless of the turn trigger. Other eligibility and recovery checks still apply."
        }, "theme": {"#,
        1,
    );
    let value = car_machine::compat::loads(&released).unwrap();
    let mut entry = &value;
    for key in ["response", "result", "tools"] {
        let Value::Object(map) = entry else {
            panic!("{key}")
        };
        entry = map.get(key).unwrap();
    }
    assert_eq!(&Value::Array(tools()), entry);
}
