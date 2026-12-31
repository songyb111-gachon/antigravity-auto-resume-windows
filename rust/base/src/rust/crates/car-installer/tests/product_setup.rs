//! A standalone MCP server has no app plugin for setup to register or remove.
use car_installer::{Mode, progress};

#[test]
fn progress_only_lists_steps_that_can_run() {
    for mode in [Mode::Install, Mode::Update, Mode::Uninstall] {
        let plugin = progress::milestones(mode)
            .iter()
            .any(|m| matches!(m.2, "plugin" | "remove_plugin" | "codex_wait" | "codex"));
        assert_eq!(plugin, car_brand::names::ID == "codex");
    }
}
