#![allow(dead_code)]
include!("../../product/resources.rs");

fn main() -> std::io::Result<()> {
    let names = include!("../../base/src/rust/crates/car-brand/src/product.in");
    let fields = manifest_fields(std::path::Path::new("../../../plugin/plugin.json"));
    resources(
        &fields,
        names.core,
        names.library,
        names.library_title,
        &application(&format!("{}.Core", names.windows)),
    )
}
