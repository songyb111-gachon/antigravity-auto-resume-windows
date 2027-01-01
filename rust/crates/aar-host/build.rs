include!("../../base/src/rust/crates/car-bin/version_resource.rs");

fn main() {
    let names = include!("../../base/src/rust/crates/car-brand/src/product.in");
    let fields = manifest_fields(std::path::Path::new("../../../plugin/plugin.json"));
    link_version(&fields, Program::Dll(names.core), names.library_title);
}
