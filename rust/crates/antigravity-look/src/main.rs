use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(args) = antigravity_look::Inputs::parse(std::env::args_os().skip(1)) else {
        eprintln!(
            "antigravity-look --desktop DIR [--cli DIR] [--product DIR] [--plugins DIR] [--programs DIR] --now SECONDS"
        );
        return ExitCode::from(2);
    };
    let Ok(mut bytes) = serde_json::to_vec(&args.report()) else {
        return ExitCode::FAILURE;
    };
    bytes.push(b'\n');
    if bytes.len() > 65536 || io::stdout().write_all(&bytes).is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
