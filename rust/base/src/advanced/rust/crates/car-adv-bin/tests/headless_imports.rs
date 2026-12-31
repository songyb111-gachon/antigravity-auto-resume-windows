//! The advanced edition's half of car-bin's `headless_imports.rs`: a program that opens no window links no drawing. The
//! Stop hook's is the one that matters most: it is started at the end of every turn.

#[path = "../../../../../rust/crates/car-bin/tests/imports/mod.rs"]
mod imports;

const PROGRAMS: [&str; 4] = [
    env!("CARGO_BIN_EXE_codex-auto-resume"),
    env!("CARGO_BIN_EXE_codex-auto-resume-setup"),
    env!("CARGO_BIN_EXE_codex-auto-resume-hook"),
    env!("CARGO_BIN_EXE_codex-auto-resume-measure"),
];

#[test]
fn a_program_without_a_window_imports_no_drawing() {
    for program in PROGRAMS {
        imports::draws_nothing(program);
    }
}
