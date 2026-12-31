#![windows_subsystem = "windows"]
use std::process::ExitCode;

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|_| {}));
    if std::env::args_os().len() != 2 {
        return ExitCode::FAILURE;
    }
    ExitCode::from(std::panic::catch_unwind(antigravity_plugin::native_sidecar).unwrap_or(1))
}
