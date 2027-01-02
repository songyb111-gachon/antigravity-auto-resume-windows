//! A standalone MCP server has no app plugin for setup to register or remove.
use car_installer::{Mode, progress};

#[test]
fn progress_only_lists_steps_that_can_run() {
    for mode in [Mode::Install, Mode::Update, Mode::Uninstall] {
        let plugin = progress::milestones(mode)
            .iter()
            .any(|m| matches!(m.2, "plugin" | "remove_plugin" | "codex_wait" | "codex"));
        let lines = match mode {
            Mode::Install => car_brand::product_text!(setup_install_lines, ""),
            Mode::Update => car_brand::product_text!(setup_update_lines, ""),
            Mode::Uninstall => car_brand::product_text!(setup_remove_lines, ""),
        };
        let supplied = lines.split(';').any(|row| {
            matches!(
                row.split('|').nth(1),
                Some("plugin" | "remove_plugin" | "codex_wait" | "codex")
            )
        });
        assert_eq!(plugin, car_brand::names::IS_CODEX || supplied);
    }
}
