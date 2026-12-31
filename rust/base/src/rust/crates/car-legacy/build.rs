//! car-legacy's python.exe and pythonw.exe (the stand-ins under the old names, D9) carry a version resource made from
//! the manifest (Integration 16, seat relsmoke's alpha blocker): car-bin's version_resource.rs, as every shipped
//! program of ours.
use std::path::PathBuf;

include!("../car-bin/version_resource.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../car-bin/version_resource.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let fields =
        manifest_fields(&here.join(include!("../car-brand/src/product.in").build_manifest));
    for (program, description) in [
        (
            "python",
            include!("../car-brand/src/product.in").legacy_title,
        ),
        (
            "pythonw",
            include!("../car-brand/src/product.in").legacy_window_title,
        ),
    ] {
        link_version(&fields, Program::Bin(program), description);
    }
}
