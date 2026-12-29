use product_names::{ABSENT, ANTIGRAVITY, PORT, RELAY_AND_CLI};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

type Pair = (&'static str, &'static str);

fn names() -> impl Iterator<Item = Pair> {
    ANTIGRAVITY.entries().chain(RELAY_AND_CLI.entries())
}

fn codex() -> impl Iterator<Item = Pair> {
    include_str!("data/codex.tsv").lines().map(|line| {
        let (field, quoted) = line.split_once('\t').unwrap();
        (
            field,
            quoted.strip_prefix('"').unwrap().strip_suffix('"').unwrap(),
        )
    })
}

#[test]
fn shared_shape() {
    let fields: Vec<_> = codex().map(|(field, _)| field).collect();
    let mut missing = BTreeSet::new();
    for &(field, reason) in ABSENT {
        assert!(
            fields.contains(&field) && !reason.trim().is_empty(),
            "{field}"
        );
        assert!(missing.insert(field));
    }
    assert_eq!(fields.len(), 369);
    assert!(
        ANTIGRAVITY
            .entries()
            .map(|(k, _)| k)
            .eq(fields.iter().copied().filter(|k| !missing.contains(k)))
    );
    for (field, _) in RELAY_AND_CLI.entries() {
        assert!(!fields.contains(&field), "{field}");
    }
    assert_eq!(PORT.to_string(), ANTIGRAVITY.port);
}

#[test]
fn published_sources() {
    // The value column is quoted so NUL and line endings survive TSV and Git.
    // The last column is the source line itself, without surrounding whitespace.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = BTreeMap::new();
    let mut expected: BTreeMap<_, _> = names().collect();
    assert_eq!(expected.len(), names().count());
    for row in include_str!("data/sources.tsv").lines() {
        let [key, quoted, path, text]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let value = expected
            .remove(key)
            .unwrap_or_else(|| panic!("unexpected {key}"));
        assert_eq!(
            format!("{value:?}").replace("\\0", "\\u0000"),
            quoted,
            "{key}"
        );
        assert!(
            path.split('/')
                .all(|s| !s.is_empty() && s != ".." && !s.contains([':', '\\']))
        );
        let source = files
            .entry(path)
            .or_insert_with(|| fs::read_to_string(root.join(path)).unwrap());
        assert!(
            source.lines().any(|line| line.trim() == text),
            "{key} in {path}"
        );
        // Python writes LF in text mode. Windows expands it on disk.
        let literal = value
            .replace("\r\n", "\n")
            .replace('\n', "\\n")
            .replace('\0', "\\0");
        let extra = RELAY_AND_CLI;
        let assembled = match key {
            "command_key" => Some(format!(
                "{}{}",
                ANTIGRAVITY.protocol_key, extra.command_suffix
            )),
            "panel_locale" => Some(
                [
                    extra.panel_locale_prefix,
                    extra.catalog_script,
                    extra.rtl_script,
                    extra.sweep_script,
                ]
                .concat(),
            ),
            "settings_title" => Some(
                [
                    extra.settings_title_prefix,
                    extra.settings_edition,
                    extra.settings_edition_suffix,
                ]
                .concat(),
            ),
            "advanced_settings_title" => Some(
                [
                    extra.settings_title_prefix,
                    extra.settings_advanced_edition,
                    extra.settings_edition_suffix,
                ]
                .concat(),
            ),
            _ => None,
        };
        if let Some(name) = assembled {
            assert_eq!(value, name, "{key}");
            continue;
        }
        assert!(
            text.contains(&literal) || text.contains(&literal.replace('\\', "\\\\")),
            "{key}"
        );
    }
    assert!(
        expected.is_empty(),
        "missing references: {:?}",
        expected.keys()
    );
    let extra = RELAY_AND_CLI;
    assert_eq!(extra.server_name, extra.server);
    assert_eq!(extra.plugin, extra.plugin_folder);
    assert_eq!(extra.scheme, ANTIGRAVITY.slug);
    assert_eq!(
        extra.credential_api,
        format!(
            "{}{}/{}",
            ANTIGRAVITY.credential_prefix, extra.api_capability, extra.api_label
        )
    );
    assert_eq!(
        extra.credential_push,
        format!(
            "{}{}/",
            ANTIGRAVITY.credential_prefix, extra.push_capability
        )
    );
    assert_eq!(
        extra.advanced_uninstall,
        format!("{}{}", extra.uninstall, extra.settings_advanced_edition)
    );
    assert_eq!(
        ANTIGRAVITY.app_home,
        format!("{}\\{}", extra.home_parent, extra.desktop_dir)
    );
    assert_eq!(
        ANTIGRAVITY.repo,
        format!("{}/{}", ANTIGRAVITY.publisher, extra.repo_name)
    );
    assert_eq!(
        ANTIGRAVITY.owner_disk,
        ANTIGRAVITY.owner_text.replace('\n', "\r\n")
    );
    assert_eq!(
        ANTIGRAVITY.protocol_key,
        RELAY_AND_CLI
            .scheme_template
            .replace("%s", RELAY_AND_CLI.scheme)
    );
    assert_eq!(
        ANTIGRAVITY.aumid_key,
        RELAY_AND_CLI
            .aumid_template
            .replace("%s", ANTIGRAVITY.aumid)
    );
}

fn fold(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[test]
fn coexistence() {
    // Compare across fields too. An event and a mutex can occupy the same name.
    let other: Vec<_> = codex()
        .map(|(k, v)| {
            // Only the marker rows contain escaped line endings.
            let value = v.trim_end_matches("\\n").trim_end_matches("\\r");
            (k, fold(value))
        })
        .collect();
    let mut allowed = BTreeSet::new();
    for &(ours, theirs, why) in EXCEPTIONS {
        assert!(!why.is_empty() && allowed.insert((ours, theirs)));
    }
    for (ours, value) in names() {
        let id = fold(value);
        if id.is_empty() {
            assert_eq!(ours, "mutex_tag");
            continue;
        }
        for (theirs, candidate) in &other {
            if id == *candidate {
                assert!(allowed.remove(&(ours, *theirs)), "{ours} overlaps {theirs}");
            }
        }
    }
    assert!(allowed.is_empty(), "stale exceptions: {allowed:?}");
}

/// The shared core acts on its table. No row may lead it to the Codex app itself.
#[test]
fn nothing_reaches_codex() {
    for (field, value) in ANTIGRAVITY.entries() {
        let value = value.to_ascii_lowercase();
        for address in [
            "codex://",
            r"\pipe\codex",
            ".codex\\",
            ".codex/",
            "codex.exe",
            "openai",
        ] {
            assert!(!value.contains(address), "{field} names {address}");
        }
        assert_ne!(value, ".codex", "{field}");
    }
}

const EXCEPTIONS: &[(&str, &str, &str)] = &[
    (
        "publisher",
        "publisher",
        "Same release publisher, different repositories.",
    ),
    (
        "policy_flag",
        "policy_flag",
        "Value name under a product-specific key.",
    ),
    (
        "policy_flag",
        "env_disable_auto_resume",
        "Value name under a product-specific key.",
    ),
    (
        "hook",
        "hook",
        "Published Advanced hook basename under separate installation roots.",
    ),
    (
        "entry",
        "entry",
        "Relative name under separate product roots.",
    ),
    ("log", "log", "Relative name under separate product roots."),
    (
        "hook_stem",
        "hook_stem",
        "Published Advanced hook basename under separate installation roots.",
    ),
    (
        "cache_format",
        "cache_format",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "report_format",
        "report_format",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "advanced_format",
        "advanced_format",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "errors",
        "errors",
        "Relative name under separate product roots.",
    ),
    (
        "config_path",
        "config_path",
        "Relative name under separate product roots.",
    ),
    (
        "cache",
        "cache",
        "Relative name under separate product roots.",
    ),
    (
        "reported",
        "reported",
        "Relative name under separate product roots.",
    ),
    (
        "compatibility",
        "compatibility",
        "Relative name under separate product roots.",
    ),
    (
        "runtime",
        "runtime",
        "Relative name under separate product roots.",
    ),
    (
        "unsupervised",
        "unsupervised",
        "Relative name under separate product roots.",
    ),
    (
        "launcher_log",
        "launcher_log",
        "Relative name under separate product roots.",
    ),
    (
        "database",
        "database",
        "Relative name under separate product roots.",
    ),
    (
        "status",
        "status",
        "Relative name under separate product roots.",
    ),
    (
        "uninstall_root",
        "uninstall_root",
        "Windows parent key. Each product has its own entry.",
    ),
    (
        "run_key",
        "run_key",
        "Windows parent key. Each product has its own entry.",
    ),
    (
        "sign_in_left",
        "sign_in_left",
        "Relative name under separate product roots.",
    ),
    (
        "edition_left",
        "edition_left",
        "Relative name under separate product roots.",
    ),
    (
        "mcp_config",
        "mcp_config",
        "Relative name under separate product roots.",
    ),
    (
        "chosen",
        "chosen",
        "Relative name under separate product roots.",
    ),
    (
        "once",
        "once",
        "Relative name under separate product roots.",
    ),
    (
        "settings_file",
        "settings_file",
        "Relative name under separate product roots.",
    ),
    (
        "failure_seen",
        "failure_seen",
        "Relative name under separate product roots.",
    ),
    (
        "self_check",
        "self_check",
        "Relative name under separate product roots.",
    ),
    (
        "split_chains",
        "split_chains",
        "Relative name under separate product roots.",
    ),
    (
        "power_action",
        "power_action",
        "Relative name under separate product roots.",
    ),
    (
        "compat_adv",
        "compat_adv",
        "Relative name under separate product roots.",
    ),
    (
        "compat_download",
        "compat_download",
        "Relative name under separate product roots.",
    ),
    (
        "strings_cache",
        "strings_cache",
        "Relative name under separate product roots.",
    ),
    (
        "plugin_file",
        "plugin_file",
        "Relative name under separate product roots.",
    ),
    (
        "advanced_db",
        "advanced_db",
        "Relative name under separate product roots.",
    ),
    (
        "hooks",
        "hooks",
        "Relative name under separate product roots.",
    ),
    (
        "power_tasks",
        "power_tasks",
        "Relative name under separate product roots.",
    ),
    (
        "autocheck",
        "autocheck",
        "Relative name under separate product roots.",
    ),
    (
        "fleet_seen",
        "fleet_seen",
        "Relative name under separate product roots.",
    ),
    (
        "notes",
        "notes",
        "Relative name under separate product roots.",
    ),
    (
        "tool_open_settings",
        "tool_open_settings",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_get_status",
        "tool_get_status",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_list_pending",
        "tool_list_pending",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_update_settings",
        "tool_update_settings",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_restore_default_settings",
        "tool_restore_default_settings",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_pause_auto_recovery",
        "tool_pause_auto_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_turn_off_power_action",
        "tool_turn_off_power_action",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_resume_auto_recovery",
        "tool_resume_auto_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_cancel_recovery",
        "tool_cancel_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_reset_recovery_budget",
        "tool_reset_recovery_budget",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_start_watcher",
        "tool_start_watcher",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_retry_now",
        "tool_retry_now",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_postpone_recovery",
        "tool_postpone_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_release_hold",
        "tool_release_hold",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_disable_conversation_recovery",
        "tool_disable_conversation_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_enable_conversation_recovery",
        "tool_enable_conversation_recovery",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_get_recovery_statistics",
        "tool_get_recovery_statistics",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_get_recovery_timeline",
        "tool_get_recovery_timeline",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_clear_recovery_history",
        "tool_clear_recovery_history",
        "Tool names are local to the MCP server.",
    ),
    (
        "tool_preview_recovery_message",
        "tool_preview_recovery_message",
        "Tool names are local to the MCP server.",
    ),
    (
        "state_dir",
        "state_dir",
        "Relative name under separate product roots.",
    ),
    (
        "logs_dir",
        "logs_dir",
        "Relative name under separate product roots.",
    ),
    (
        "accounts_dir",
        "accounts_dir",
        "Relative name under separate product roots.",
    ),
    (
        "advanced_dir",
        "advanced_dir",
        "Relative name under separate product roots.",
    ),
    (
        "app_dir",
        "app_dir",
        "Relative name under separate product roots.",
    ),
    (
        "db_journal",
        "db_journal",
        "Relative name under separate product roots.",
    ),
    (
        "db_wal",
        "db_wal",
        "Relative name under separate product roots.",
    ),
    (
        "db_shm",
        "db_shm",
        "Relative name under separate product roots.",
    ),
    (
        "db_restoring",
        "db_restoring",
        "Relative name under separate product roots.",
    ),
    (
        "aside",
        "aside",
        "Relative name under separate product roots.",
    ),
    (
        "unsaved",
        "unsaved",
        "Relative name under separate product roots.",
    ),
    (
        "unsaved",
        "unsaved_stem",
        "Relative name under separate product roots.",
    ),
    (
        "reopen",
        "reopen",
        "Relative name under separate product roots.",
    ),
    (
        "reopen",
        "reopen_stem",
        "Relative name under separate product roots.",
    ),
    (
        "reopen_stem",
        "reopen",
        "Relative name under separate product roots.",
    ),
    (
        "reopen_stem",
        "reopen_stem",
        "Relative name under separate product roots.",
    ),
    (
        "unsaved_stem",
        "unsaved",
        "Relative name under separate product roots.",
    ),
    (
        "unsaved_stem",
        "unsaved_stem",
        "Relative name under separate product roots.",
    ),
    (
        "stop_tag",
        "stop_tag",
        "Hash input only. Kernel object prefixes differ.",
    ),
    (
        "wake_tag",
        "wake_tag",
        "Hash input only. Kernel object prefixes differ.",
    ),
    (
        "demo_tag",
        "demo_tag",
        "Hash input only. Kernel object prefixes differ.",
    ),
    (
        "open_flag",
        "open_flag",
        "Query parameter inside the product URI.",
    ),
    (
        "app_bin",
        "app_bin",
        "Relative directory under the application home.",
    ),
    (
        "settings_file_prefix",
        "settings_file_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "compatibility_prefix",
        "compatibility_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "cache_prefix",
        "cache_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "failure_seen_prefix",
        "failure_seen_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "status_prefix",
        "status_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "power_action_prefix",
        "power_action_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "split_chains_prefix",
        "split_chains_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "once_prefix",
        "once_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "edition_left_prefix",
        "edition_left_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "self_check_prefix",
        "self_check_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "strings_cache_prefix",
        "strings_cache_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "power_tasks_prefix",
        "power_tasks_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "fleet_seen_prefix",
        "fleet_seen_prefix",
        "Relative name under separate product roots.",
    ),
    (
        "short_name",
        "short_name",
        "Panel label inside the registered plugin.",
    ),
    (
        "short_name",
        "entry_command",
        "Panel label inside the registered plugin.",
    ),
    (
        "app_compat_path",
        "app_compat_path",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "url_protocol",
        "url_protocol",
        "Value name under a product-specific key.",
    ),
    (
        "icon_uri",
        "icon_uri",
        "Value name under a product-specific key.",
    ),
    (
        "reg_display_name",
        "reg_display_name",
        "Value name under a product-specific key.",
    ),
    (
        "reg_display_version",
        "reg_display_version",
        "Value name under a product-specific key.",
    ),
    (
        "reg_publisher",
        "reg_publisher",
        "Value name under a product-specific key.",
    ),
    (
        "reg_install_location",
        "reg_install_location",
        "Value name under a product-specific key.",
    ),
    (
        "reg_uninstall_string",
        "reg_uninstall_string",
        "Value name under a product-specific key.",
    ),
    (
        "reg_quiet_uninstall_string",
        "reg_quiet_uninstall_string",
        "Value name under a product-specific key.",
    ),
    (
        "reg_no_modify",
        "reg_no_modify",
        "Value name under a product-specific key.",
    ),
    (
        "reg_no_repair",
        "reg_no_repair",
        "Value name under a product-specific key.",
    ),
    (
        "reg_display_icon",
        "reg_display_icon",
        "Value name under a product-specific key.",
    ),
    (
        "reg_force_observe_only",
        "reg_force_observe_only",
        "Value name under a product-specific key.",
    ),
    (
        "reg_disable_update_check",
        "reg_disable_update_check",
        "Value name under a product-specific key.",
    ),
    (
        "reg_disable_status_file",
        "reg_disable_status_file",
        "Value name under a product-specific key.",
    ),
    (
        "reg_max_recovery_attempts",
        "reg_max_recovery_attempts",
        "Value name under a product-specific key.",
    ),
    (
        "reg_quiet_hours",
        "reg_quiet_hours",
        "Value name under a product-specific key.",
    ),
    (
        "reg_disable_power_action",
        "reg_disable_power_action",
        "Value name under a product-specific key.",
    ),
    (
        "exe_setting",
        "app_exe",
        "Settings key in a product-local file.",
    ),
    (
        "exe_setting",
        "app_bin_suffix",
        "Settings key in a product-local file.",
    ),
    (
        "legacy_env",
        "env_codex_home",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_exe",
        "app_exe",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_exe",
        "app_bin_suffix",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_root",
        "name",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "slug",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "windows",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "install_root",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "marker",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "package",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "archive_name",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_root",
        "setup_prefix",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_home",
        "app",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_home",
        "app_home",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_home",
        "app_scheme",
        "Exclusion only. The path guard rejects this foreign root.",
    ),
    (
        "legacy_measurement",
        "measure_format",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_data",
        "compat_data",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_prefix",
        "compat_prefix",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_format",
        "compat_format",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "cli_settings_flag",
        "settings_file_prefix",
        "agy option, not a file prefix.",
    ),
    (
        "legacy_state",
        "app_state",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_app_id",
        "package_prefix",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_app_id",
        "app_id",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_app_id",
        "app_nt_prefix",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_publisher",
        "app_publisher",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_signer",
        "app_signature",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_desktop",
        "desktop_exe",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_desktop",
        "desktop_lower",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_scheme",
        "host_registry",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "legacy_cli",
        "app_cli",
        "Published Advanced compatibility input for Codex.",
    ),
    (
        "settings_advanced_edition",
        "advanced_dir",
        "Edition label only, not a directory.",
    ),
    (
        "hook_stop",
        "stop_tag",
        "Plugin event label, not a kernel object name.",
    ),
];
