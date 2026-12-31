//! The bytes .NET Framework's `Console.Error.WriteLine(text)` writes (gui/McpLauncher.cs, v0.6.26), for car-bin's MCP
//! launcher (REVIEW-std N3): the text in `Console.OutputEncoding` - `Encoding.GetEncoding(GetConsoleOutputCP())`, the
//! ANSI code page (`GetACP`) where the process has no console (code page 0 is `Encoding.Default`), UTF-8 without a byte
//! order mark for 65001 - then the line end "\r\n". A character the code page lacks is what `WideCharToMultiByte`'s
//! default (best-fit, else `?`) makes of it, as .NET's code-page encoder does.

use windows::Win32::Globalization::{GetACP, WideCharToMultiByte};
use windows::Win32::System::Console::GetConsoleOutputCP;

/// The code page `Console.Error` writes in now.
pub fn output_code_page() -> u32 {
    // SAFETY: no arguments; each answers a number.
    unsafe {
        let console = GetConsoleOutputCP();
        if console != 0 { console } else { GetACP() }
    }
}

/// `text` encoded in code page `page` (65001 is UTF-8).
pub fn encode(text: &str, page: u32) -> Vec<u8> {
    if page == 65001 || text.is_empty() {
        return text.as_bytes().to_vec();
    }
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut out: Vec<u8>;
    // SAFETY: the size question reads `wide` and writes nothing; `out` then holds the `size` bytes it asked for.
    let written = unsafe {
        let size = WideCharToMultiByte(page, 0, &wide, None, None, None);
        if size <= 0 {
            return text.as_bytes().to_vec();
        }
        out = vec![0u8; size as usize];
        WideCharToMultiByte(page, 0, &wide, Some(&mut out), None, None)
    };
    if written <= 0 {
        return text.as_bytes().to_vec();
    }
    out.truncate(written as usize);
    out
}

/// `Console.Error.WriteLine(text)`'s bytes in this process now.
pub fn error_line(text: &str) -> Vec<u8> {
    let mut line = encode(text, output_code_page());
    line.extend_from_slice(b"\r\n");
    line
}

/// The state folder whose watcher an interrupt of this console stops ([`interrupts_stop`]).
static INTERRUPTED: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// An interrupt came (REVRACE F1's console note): kept, so [`interrupt_again`] signals it once more where the watcher's
/// stop event did not exist yet when it came, or was reset as the watcher made it.
static INTERRUPT_KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn signal_interrupt() {
    if let Some(state_dir) = INTERRUPTED.get()
        && let Ok(event) = crate::sync::StopEvent::new(state_dir)
    {
        let _ = event.signal();
    }
}

extern "system" fn interrupted(_kind: u32) -> windows::core::BOOL {
    handled(|| {
        INTERRUPT_KEPT.store(true, std::sync::atomic::Ordering::SeqCst);
        signal_interrupt();
    })
}

/// A console control handler's answer around its `body` (D15): a panic in it is caught, as v0.6.26's callbacks did
/// `except Exception: pass`, rather than reaching the `extern "system"` frame (an abort with no line). Always
/// handled: this process goes on, and ends once the watcher it waits for has ended.
fn handled(body: impl FnOnce()) -> windows::core::BOOL {
    let _ = car_machine::caught::catch(body);
    true.into()
}

/// The waiting console's look, at every turn of its wait: once an interrupt came, the watcher's stop event is signalled
/// again, so an interrupt that came before the watcher had made it is not lost. Nothing before an interrupt.
pub fn interrupt_again() {
    if INTERRUPT_KEPT.load(std::sync::atomic::Ordering::SeqCst) {
        signal_interrupt();
    }
}

/// Ctrl+C, Ctrl+Break or this console closing, while this process waits for the watcher of `state_dir` running in
/// another (car-watcher cliengine's `run` handed to the host, seat guardfix): that watcher's stop event is signalled -
/// it ends as on `stop`, as v0.6.26's console `run` ended on KeyboardInterrupt - and this process goes on until it has
/// ended. Once per process; false where the handler could not be set.
pub fn interrupts_stop(state_dir: &str) -> bool {
    if INTERRUPTED.set(state_dir.to_owned()).is_err() {
        return false;
    }
    // SAFETY: a handler of the signature Windows asks for, which lives as long as the process.
    unsafe {
        windows::Win32::System::Console::SetConsoleCtrlHandler(Some(interrupted), true).is_ok()
    }
}

#[cfg(test)]
mod tests {
    /// REVRACE F1's console note: Ctrl+C before the watcher made its stop event (or before its reset) is signalled
    /// again at the waiting console's next look. The state folder is this test's own name; no watcher runs.
    #[test]
    fn an_interrupt_before_the_watchers_stop_event_is_not_lost() {
        let state_dir = format!("car-console-interrupt-{}", std::process::id());
        super::interrupt_again();
        assert!(super::INTERRUPTED.set(state_dir.clone()).is_ok());
        let _ = super::interrupted(0);
        let mut stop = crate::sync::StopEvent::new(&state_dir).expect("stop event");
        stop.enter().expect("the watcher makes its stop event");
        assert!(!stop.wait(0.0), "enter resets it");
        super::interrupt_again();
        assert!(stop.wait(0.0), "the interrupt was lost");
    }

    /// D15: a panic in the console control handler's body is caught and the interrupt is still told handled, rather
    /// than aborting the waiting console at the `extern "system"` frame.
    #[test]
    fn a_panic_in_the_interrupt_handler_is_caught_and_told_handled() {
        let answer = super::handled(|| panic!("IndexError: in the handler"));
        assert!(answer.as_bool(), "a caught panic is still handled");
        assert!(super::handled(|| ()).as_bool());
    }
}
