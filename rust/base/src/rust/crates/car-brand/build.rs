//! A path module keeps sibling modules relative to the product file.
#[macro_use]
#[path = "src/literal.rs"]
mod literal;
// Keep the names table's guard when --target hides RUSTFLAGS from build scripts.
#[allow(dead_code)]
#[path = "src/names.rs"]
mod names;

fn main() -> std::io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(car_own_look)");
    if let Some(file) = Some(product_text!(look, "")).filter(|s| !s.is_empty()) {
        let path = std::env::current_dir()?.join(file);
        let out = std::env::var("OUT_DIR").map_err(std::io::Error::other)?;
        std::fs::write(
            std::path::Path::new(&out).join("look.rs"),
            format!("#[path = {path:?}] mod look;\n"),
        )?;
        println!("cargo:rustc-cfg=car_own_look");
    }
    Ok(())
}
