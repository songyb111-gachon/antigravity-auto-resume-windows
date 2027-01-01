#![allow(dead_code)]
include!("../../product/resources.rs");

fn main() -> std::io::Result<()> {
    let n = include!("../../base/src/rust/crates/car-brand/src/product.in");
    let fields = manifest_fields(std::path::Path::new("../../../plugin/plugin.json"));
    for (stem, title) in [
        (n.slug, n.standard_title),
        (n.setup_stem, n.setup_title),
        (n.mcp, n.mcp_title),
        (n.link_stem, n.link_title),
        ("python", n.legacy_title),
        ("pythonw", n.legacy_window_title),
        (n.windows, n.host_title),
        (n.settings_stem, n.settings_title),
    ] {
        let xml = if stem == n.windows || stem == n.settings_stem {
            println!("cargo:rustc-link-arg-bin={stem}=/DEPENDENTLOADFLAG:0x800");
            if stem == n.windows {
                // Retain the watcher's segment heap when adding the settings window's DPI policy.
                let dpi: String = application(n.windows)
                    .lines()
                    .filter(|line| line.contains("<dpi"))
                    .map(|line| format!("{line}\n"))
                    .collect();
                include_str!("../../base/src/rust/crates/car-bin/host.manifest")
                    .replace("CodexAutoResume.Host", &format!("{}.Host", n.windows))
                    .replace(
                        "      <longPathAware",
                        &format!("{dpi}      <longPathAware"),
                    )
            } else {
                application(&format!("{}.Settings", n.windows))
            }
        } else {
            application(&format!("{}.{stem}", n.windows))
        };
        resources(&fields, stem, &format!("{stem}.exe"), title, &xml)?;
    }
    Ok(())
}
