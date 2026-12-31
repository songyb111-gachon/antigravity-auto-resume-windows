//! Gate of v0.6.29's window step W0b (WINDOW-DESIGN.md 3.1 and 6.2): a program that opens no window links no drawing.
//!
//! car-platform's `ui` is off by default, but cargo turns a feature on for every crate it builds together, so a build of
//! the whole workspace gives these programs a car-platform that has it. They call none of it, so nothing of it may be in
//! their import tables: each DLL named there is loaded when the program starts.

mod imports;

const PROGRAMS: [&str; 4] = [
    env!("CARGO_BIN_EXE_codex-auto-resume"),
    env!("CARGO_BIN_EXE_codex-auto-resume-setup"),
    env!("CARGO_BIN_EXE_codex-auto-resume-mcp"),
    env!("CARGO_BIN_EXE_codex-auto-resume-link"),
];

#[test]
fn a_program_without_a_window_imports_no_drawing() {
    for program in PROGRAMS {
        imports::draws_nothing(program);
    }
}
