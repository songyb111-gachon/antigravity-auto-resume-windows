fn main() {
    // Only comparison builds need publishers for other products.
    println!("cargo:rustc-check-cfg=cfg(aar_standard_release)");
    println!("cargo:rerun-if-env-changed=AAR_STANDARD_RELEASE");
    if std::env::var_os("AAR_STANDARD_RELEASE").is_some() {
        println!("cargo:rustc-cfg=aar_standard_release");
    }
}
