//! Every program carries the manifest of version_resource.rs (MANIFEST): no elevation, and paths past 260 characters.
//!
//! Every program of this crate that ships carries a version resource made from the manifest, as v0.6.26's C# programs
//! did (scripts/build/make_gui.ps1's Get-VersionInfoSource; the tag's tests/test_reproducible.py VersionResourceTests): the
//! core, the setup program, the MCP launcher (seat gate2twin's, first) and the link program (Integration 16, seat
//! relsmoke's alpha blocker). The writer is version_resource.rs, shared with car-host, car-legacy and the other
//! edition's crates; read back from the built programs by tests/mcp_launcher_image.rs and, through Windows' own reader,
//! tests/test_rust_version_resources.py, tests/test_rust_launcher_twins.py and scripts/build/rust_smoke_archive.py.
use std::path::PathBuf;

include!("version_resource.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=version_resource.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let fields =
        manifest_fields(&here.join(include!("../car-brand/src/product.in").build_manifest));
    for (program, description) in PROGRAMS {
        link_version(&fields, Program::Bin(program), description);
    }
}

/// Each shipped program of this crate and its description (the proof program `car-core-proof` is never shipped).
const PROGRAMS: [(&str, &str); 4] = [
    (
        include!("../car-brand/src/product.in").slug,
        include!("../car-brand/src/product.in").standard_title,
    ),
    (
        include!("../car-brand/src/product.in").setup_stem,
        include!("../car-brand/src/product.in").setup_title,
    ),
    (
        include!("../car-brand/src/product.in").mcp,
        include!("../car-brand/src/product.in").mcp_title,
    ),
    (
        include!("../car-brand/src/product.in").link_stem,
        include!("../car-brand/src/product.in").link_title,
    ),
];
