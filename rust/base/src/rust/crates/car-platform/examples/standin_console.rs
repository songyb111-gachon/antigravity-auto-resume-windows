//! A stand-in for the console core in the instfix link proof (tests/test_rust_instfix.py): a dev-only example, never
//! shipped, of the console subsystem as `codex-auto-resume.exe` is. Started by the link handler's windowless program, it
//! appends one JSON line to `CAR_STANDIN_LOG` - its words, whether it has a console window and whether that window
//! is visible - and ends with 7, so the proof sees its code come back through the link program. It shows nothing.

use std::io::Write;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetConsoleWindow() -> *mut core::ffi::c_void;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindowVisible(window: *mut core::ffi::c_void) -> i32;
}

fn main() {
    let Some(log) = std::env::var_os("CAR_STANDIN_LOG") else {
        std::process::exit(2);
    };
    // SAFETY: two queries about this process's own console window; a null window is never asked about.
    let (window, visible) = unsafe {
        let window = GetConsoleWindow();
        (
            !window.is_null(),
            !window.is_null() && IsWindowVisible(window) != 0,
        )
    };
    let record = serde_json::json!({
        "words": std::env::args().skip(1).collect::<Vec<_>>(),
        "console_window": window,
        "visible": visible,
        "pid": std::process::id(),
    });
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
    {
        let _ = writeln!(file, "{record}");
    }
    std::process::exit(7);
}
