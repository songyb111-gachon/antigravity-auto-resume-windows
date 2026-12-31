//! Every program carries the manifest of version_resource.rs (MANIFEST): no elevation, and paths past 260 characters.
//!
//! Every program of this crate carries a version resource made from the manifest (Integration 16, seat relsmoke's alpha
//! blocker): the standard workspace's car-bin version_resource.rs, as every shipped program of ours.
use std::path::PathBuf;

include!("../../../../rust/crates/car-bin/version_resource.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../../../rust/crates/car-bin/version_resource.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let fields = manifest_fields(&here.join(
        include!("../../../../rust/crates/car-brand/src/product.in").advanced_build_manifest,
    ));
    for (program, description) in [
        (
            include!("../../../../rust/crates/car-brand/src/product.in").slug,
            include!("../../../../rust/crates/car-brand/src/product.in").advanced_title,
        ),
        (
            include!("../../../../rust/crates/car-brand/src/product.in").setup_stem,
            include!("../../../../rust/crates/car-brand/src/product.in").advanced_setup_title,
        ),
        (
            include!("../../../../rust/crates/car-brand/src/product.in").hook_stem,
            include!("../../../../rust/crates/car-brand/src/product.in").hook_title,
        ),
        (
            include!("../../../../rust/crates/car-brand/src/product.in").measure_stem,
            include!("../../../../rust/crates/car-brand/src/product.in").measure_title,
        ),
    ] {
        link_version(&fields, Program::Bin(program), description);
    }
}
