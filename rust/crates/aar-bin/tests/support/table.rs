//! Print the expanded table for the packaging checks without saving a second copy.
#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "../../../../base/src/rust/crates/car-brand/src/names.rs"]
mod names;

fn main() -> std::io::Result<()> {
    use std::io::Write;
    let mut stream = std::io::stdout().lock();
    for (key, value) in names::THIS.entries() {
        writeln!(stream, "{key} {value:?}")?;
    }
    Ok(())
}
