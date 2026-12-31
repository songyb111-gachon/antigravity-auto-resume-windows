include!("../../../../rust/crates/car-bin/window_resource.rs");

fn main() {
    let fields = manifest_fields(std::path::Path::new(
        include!("../../../../rust/crates/car-brand/src/product.in").advanced_build_manifest,
    ));
    let stem = include!("../../../../rust/crates/car-brand/src/product.in").advanced_stem;
    let bytes = window(
        stem,
        include!("../../../../rust/crates/car-brand/src/product.in").settings,
        &fields,
        include!("../../../../rust/crates/car-brand/src/product.in").advanced_settings_title,
        include_str!("../../../../rust/crates/car-bin/app.manifest"),
    );
    link(stem, bytes);
}
