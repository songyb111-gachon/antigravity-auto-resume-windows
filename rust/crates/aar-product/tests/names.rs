//! Check every published row, including the templates whose consumers
//! supply a directory, suffix, or interpolation at a different layer.
use car_brand::names::THIS;
use product_names::ANTIGRAVITY;
use std::collections::BTreeMap;

fn core_form(field: &str, value: &str) -> String {
    match field {
        "home_locks" => format!(r"{{local}}\{value}\homes"),
        "close_event" => format!("{value}{{}}"),
        "setup_temp" => format!("{value}{{token}}"),
        "diagnostic_name" => value.replace("%s", "{stamp}{second:02}"),
        "export_name" => format!("{value}{{}}.json"),
        "backup" => value.replace("%d", "{version}").replace("%s", "{}"),
        "lock_path" => format!(r"{{root}}\{{}}{value}"),
        "identity_lock" => format!(r"{{root}}\{}", value.replace("%s", "{identity}")),
        "cancel_uri" | "open_uri" | "stop_uri" => {
            value.replacen("%s", "{SCHEME}", 1).replace("%s", "{}")
        }
        "open_page" => value.replacen("%s", "{SCHEME}", 1).replace("%s", "{page}"),
        "build_manifest" | "build_icon" => format!("../../../../../../{value}"),
        // Advanced's historical foreign lookup is not a standard launch target.
        "hook" | "hook_stem" | "app_compat_path" => value.replace("codex", "antigravity"),
        // Python's launcher is a script and its setup program carries the version in its name. These are the core's.
        "launcher" => format!("{}.exe", ANTIGRAVITY.slug),
        "setup_stem" => format!("{}-setup", ANTIGRAVITY.slug),
        "setup_prefix" => format!(r"\{value}"),
        _ => value.replace("%s", "{}").replace("%d", "{}"),
    }
}

#[test]
fn every_published_name_has_the_core_spelling() {
    let actual: BTreeMap<_, _> = THIS.entries().collect();
    for (field, value) in ANTIGRAVITY.entries() {
        assert_eq!(actual[field], core_form(field, value), "{field}");
    }
    assert_eq!(
        app_contract::ids::ProductId::THIS,
        app_contract::ids::ProductId::Antigravity
    );
    assert_eq!(
        THIS.marker,
        app_contract::ids::ProductId::THIS.marker_prefix()
    );
    assert_eq!(car_store::SCHEMA_VERSION, 6);
}

#[test]
fn no_foreign_address_or_program() {
    for (field, value) in THIS.entries() {
        // File format identifiers never name a location.
        if matches!(field, "cache_format" | "report_format" | "advanced_format") {
            continue;
        }
        let lower = value.to_ascii_lowercase();
        assert!(
            !lower.contains("codex") && !lower.contains("openai") && !lower.contains("47615"),
            "{field}"
        );
    }
    assert_eq!(THIS.pipe, r"\\.\pipe\antigravity-ipc");
    assert!(THIS.status_api.starts_with("https://example.invalid/"));
    assert_eq!(THIS.panel_global, "__ANTIGRAVITY_AUTO_RESUME");
}
