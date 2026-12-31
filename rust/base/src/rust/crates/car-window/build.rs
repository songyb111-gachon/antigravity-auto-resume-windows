include!("../car-bin/window_resource.rs");

fn main() {
    let fields = manifest_fields(std::path::Path::new(
        include!("../car-brand/src/product.in").build_manifest,
    ));
    let stem = include!("../car-brand/src/product.in").settings_stem;
    let bytes = window(
        stem,
        include!("../car-brand/src/product.in").settings,
        &fields,
        include!("../car-brand/src/product.in").settings_title,
        include_str!("../car-bin/app.manifest"),
    );
    link(stem, bytes);
}
