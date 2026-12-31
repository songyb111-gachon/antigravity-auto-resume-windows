//! The advanced edition's `car_core.dll` imports no drawing, as car-host's `abi_exports.rs` holds the standard one.

#[path = "../../../../../rust/crates/car-bin/tests/imports/mod.rs"]
mod imports;

#[test]
fn the_built_dll_imports_no_drawing() {
    imports::draws_nothing(imports::built_dll());
}
