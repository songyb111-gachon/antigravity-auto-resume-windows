// Cargo's own names of the programs, as the [[bin]] tables of both workspaces spell them. The linker's arguments go by
// these, and cargo refuses one it has no target for. A manifest cannot read the table of names, so another product's
// build keeps these names in its target folder, and its packaging gives each file the name the table has for it.
#[allow(dead_code)] // the build scripts of the two libraries link no program
fn cargo_name(program: &str) -> &str {
    let names = include!("../car-brand/src/product.in");
    let targets = [
        (names.slug, "codex-auto-resume"),
        (names.setup_stem, "codex-auto-resume-setup"),
        (names.mcp, "codex-auto-resume-mcp"),
        (names.link_stem, "codex-auto-resume-link"),
        (names.hook_stem, "codex-auto-resume-hook"),
        (names.measure_stem, "codex-auto-resume-measure"),
        (names.windows, "CodexAutoResume"),
        (names.settings_stem, "CodexAutoResumeSettings"),
        (names.advanced_stem, "CodexAutoResumeSettingsAdvanced"),
    ];
    // The stand-ins and the setup carrier have one name in every product.
    targets
        .iter()
        .find(|(ours, _)| *ours == program)
        .map_or(program, |(_, cargo)| cargo)
}
