include!("../car-bin/window_resource.rs");

fn main() {
    let fields = manifest_fields(std::path::Path::new(
        include!("../car-brand/src/product.in").build_manifest,
    ));
    let stem = include!("../car-brand/src/product.in").windows;
    let bytes = window(
        stem,
        include!("../car-brand/src/product.in").host,
        &fields,
        include!("../car-brand/src/product.in").host_title,
        include_str!("../car-bin/host.manifest"),
    );
    link(stem, bytes);
}
