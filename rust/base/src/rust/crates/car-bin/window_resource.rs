// Included by each window's build script. Use the same neutral version table as the core,
// with the installed filename even when Cargo's target has a different name.
include!("version_resource.rs");

// The icon's row, as a literal: the file is read while this is compiled. A sister gives a full path, or one from here.
#[macro_use]
#[path = "../car-brand/src/literal.rs"]
mod literal;

fn icons(out: &mut Vec<u8>, ico: &[u8]) {
    assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    let count = u16::from_le_bytes(ico[4..6].try_into().unwrap());
    assert!(count > 0);
    let mut group = ico[..6].to_vec();
    for id in 1..=count {
        let start = 6 + 16 * usize::from(id - 1);
        let row = &ico[start..start + 16];
        let length = u32::from_le_bytes(row[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(row[12..16].try_into().unwrap()) as usize;
        // RT_GROUP_ICON uses the RT_ICON ordinal in place of the ICO file offset.
        group.extend(&row[..12]);
        group.extend(id.to_le_bytes());
        out.extend(entry(3, id, 0x30, &ico[offset..offset + length]));
    }
    out.extend(entry(14, 1, 0x30, &group));
}

fn window(
    stem: &str,
    filename: &str,
    fields: &Fields,
    description: &str,
    manifest: &str,
) -> Vec<u8> {
    let mut out = entry(0, 0, 0, &[]);
    icons(&mut out, include_bytes!(product_text!(build_icon)));
    out.extend(entry(
        16,
        1,
        0x30,
        &version_info(fields, description, filename, false),
    ));
    // The manifests are files, with Codex's name in their identity: another product puts its own there.
    let identity = format!(
        "name=\"{}.",
        include!("../car-brand/src/product.in").windows
    );
    out.extend(entry(
        24,
        1,
        0x30,
        manifest
            .replace("\r\n", "\n")
            .replace("name=\"CodexAutoResume.", &identity)
            .replace('\n', "\r\n")
            .as_bytes(),
    ));
    let target = cargo_name(stem);
    println!("cargo:rustc-link-arg-bin={target}=/DEPENDENTLOADFLAG:0x800");
    out
}

fn link(stem: &str, bytes: Vec<u8>) {
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("window.res");
    std::fs::write(&path, bytes).expect("write window resources");
    let target = cargo_name(stem);
    println!("cargo:rustc-link-arg-bin={target}={}", path.display());
}
