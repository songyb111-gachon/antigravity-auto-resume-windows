//! car_core.dll of the advanced edition carries a version resource made from the manifest (Integration 16, seat
//! relsmoke's alpha blocker): the standard workspace's car-bin version_resource.rs, as every shipped program of ours.
use std::path::PathBuf;

include!("../../../../rust/crates/car-bin/version_resource.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../../../rust/crates/car-bin/version_resource.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let fields = manifest_fields(&here.join(
        include!("../../../../rust/crates/car-brand/src/product.in").advanced_build_manifest,
    ));
    link_version(
        &fields,
        Program::Dll(include!("../../../../rust/crates/car-brand/src/product.in").core),
        include!("../../../../rust/crates/car-brand/src/product.in").advanced_library_title,
    );
}
