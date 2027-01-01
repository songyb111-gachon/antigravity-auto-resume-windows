// Use the shared resource writer. Its linker helpers address the core workspace's
// Cargo targets, while our targets already have their installed names.
#![allow(dead_code)]
include!("../../base/src/rust/crates/car-bin/window_resource.rs");

fn main() -> std::io::Result<()> {
    let n = include!("../../base/src/rust/crates/car-brand/src/product.in");
    let fields = manifest_fields(std::path::Path::new("../../../plugin/plugin.json"));
    let out = std::path::PathBuf::from(
        std::env::var_os("OUT_DIR").ok_or_else(|| std::io::Error::other("missing OUT_DIR"))?,
    );
    for (stem, title, manifest) in [
        (n.slug, n.standard_title, None),
        (n.setup_stem, n.setup_title, None),
        (n.mcp, n.mcp_title, None),
        (n.link_stem, n.link_title, None),
        ("python", n.legacy_title, None),
        ("pythonw", n.legacy_window_title, None),
        (
            n.windows,
            n.host_title,
            Some(include_str!(
                "../../base/src/rust/crates/car-bin/host.manifest"
            )),
        ),
        (
            n.settings_stem,
            n.settings_title,
            Some(include_str!(
                "../../base/src/rust/crates/car-bin/app.manifest"
            )),
        ),
    ] {
        let filename = format!("{stem}.exe");
        let bytes = if let Some(xml) = manifest {
            println!("cargo:rustc-link-arg-bin={stem}=/DEPENDENTLOADFLAG:0x800");
            let mut bytes = entry(0, 0, 0, &[]);
            icons(
                &mut bytes,
                include_bytes!("../../../assets/antigravity-auto-resume.ico"),
            );
            bytes.extend(entry(
                16,
                1,
                0x30,
                &version_info(&fields, title, &filename, false),
            ));
            let xml = xml
                .replace("\r\n", "\n")
                .replace("CodexAutoResume.", &format!("{}.", n.windows))
                .replace('\n', "\r\n");
            bytes.extend(entry(24, 1, 0x30, xml.as_bytes()));
            bytes
        } else {
            let mut bytes = resource(&fields, title, &filename, false);
            // Setup uses the console manifest but also owns a window.
            if stem == n.setup_stem {
                icons(
                    &mut bytes,
                    include_bytes!("../../../assets/antigravity-auto-resume.ico"),
                );
            }
            bytes
        };
        let path = out.join(format!("{stem}.res"));
        std::fs::write(&path, bytes)?;
        println!("cargo:rustc-link-arg-bin={stem}={}", path.display());
    }
    Ok(())
}
