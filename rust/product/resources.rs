// The plugin, host and command line all ship together. Give Explorer the installed
// filename even when Cargo's target has a different name.
include!("../base/src/rust/crates/car-bin/window_resource.rs");

fn resources(
    fields: &Fields,
    target: &str,
    filename: &str,
    title: &str,
    manifest: &str,
) -> std::io::Result<()> {
    let dll = filename.ends_with(".dll");
    let mut bytes = entry(0, 0, 0, &[]);
    icons(
        &mut bytes,
        include_bytes!("../../assets/antigravity-auto-resume.ico"),
    );
    bytes.extend(entry(
        16,
        1,
        0x30,
        &version_info(fields, title, filename, dll),
    ));
    // Windows reserves ordinal 1 for process startup and 2 for a DLL.
    let xml = manifest.replace("\r\n", "\n").replace('\n', "\r\n");
    bytes.extend(entry(24, if dll { 2 } else { 1 }, 0x30, xml.as_bytes()));
    let path = std::path::PathBuf::from(
        std::env::var_os("OUT_DIR").ok_or_else(|| std::io::Error::other("missing OUT_DIR"))?,
    )
    .join(format!("{target}.res"));
    std::fs::write(&path, bytes)?;
    if dll {
        println!("cargo:rustc-link-arg-cdylib={}", path.display());
    } else {
        println!("cargo:rustc-link-arg-bin={target}={}", path.display());
    }
    Ok(())
}

fn application(identity: &str) -> String {
    include_str!("../base/src/rust/crates/car-bin/app.manifest")
        .replace("CodexAutoResume.Settings", identity)
}
