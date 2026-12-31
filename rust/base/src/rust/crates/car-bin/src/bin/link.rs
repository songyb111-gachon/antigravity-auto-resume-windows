//! `app\bin\codex-auto-resume-link.exe`, the link handler's windowless program (seat instfix, review install2 note 3):
//! Windows GUI subsystem. The `codex-auto-resume:` handler Windows starts when a notification's button is pressed
//! names this program, never the console core, which the shell would start with a console window of its own for as
//! long as `activate` runs (no console windows, ever). It starts `codex-auto-resume.exe` beside it with its own words,
//! three NUL streams and no window (car_bin::link_main), and ends with the core's code.
#![windows_subsystem = "windows"]

fn main() {
    std::process::exit(car_bin::link_main(&car_bin::arguments()));
}
