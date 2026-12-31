//! car_core.dll, the standard edition's core library the watcher host loads, carries a version resource made from the
//! manifest (Integration 16, seat relsmoke's alpha blocker): car-bin's version_resource.rs, as every shipped program of
//! ours. Only with the `exports` feature - the standard edition's own DLL: cargo hands a dependency's
//! `rustc-link-arg-cdylib` on to the cdylib that links it, so the other edition's host crate (which takes car-host
//! without `exports` and gives its own DLL its own resource) would otherwise link two version resources and fail
//! (CVT1100).
use std::path::PathBuf;

include!("../car-bin/version_resource.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../car-bin/version_resource.rs");
    let here = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    if std::env::var_os("CARGO_FEATURE_EXPORTS").is_none() {
        return;
    }
    let fields =
        manifest_fields(&here.join(include!("../car-brand/src/product.in").build_manifest));
    link_version(
        &fields,
        Program::Dll(include!("../car-brand/src/product.in").core),
        include!("../car-brand/src/product.in").library_title,
    );
}
