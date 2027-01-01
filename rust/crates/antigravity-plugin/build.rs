#![allow(dead_code)]
include!("../../product/resources.rs");

fn main() -> std::io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(aar_standard_release)");
    println!("cargo:rerun-if-env-changed=AAR_STANDARD_RELEASE");
    if std::env::var_os("AAR_STANDARD_RELEASE").is_some() {
        println!("cargo:rustc-cfg=aar_standard_release");
    }
    let fields = manifest_fields(std::path::Path::new("../../../plugin/plugin.json"));
    for (target, filename, role) in [
        ("mcp", "run_mcp.exe", "MCP"),
        ("on_stop", "on_stop.exe", "Stop"),
        ("relay", "relay.exe", "Relay"),
    ] {
        resources(
            &fields,
            target,
            filename,
            &format!("{} plugin {role}", fields.product),
            &application(&format!("AntigravityAutoResume.Plugin.{role}")),
        )?;
    }
    Ok(())
}
