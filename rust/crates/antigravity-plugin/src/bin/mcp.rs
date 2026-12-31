//! Only the installed plugin supplies the home. No profile or environment fallback.
#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]

use std::{
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{self, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

fn relay(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
) -> io::Result<Receiver<()>> {
    let (done, end) = mpsc::channel();
    thread::Builder::new().spawn(move || {
        let _done = done;
        let mut buf = [0; 8192];
        loop {
            match from.read(&mut buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) | Ok(0) => break,
                Ok(n) => {
                    let Some(bytes) = buf.get(..n) else { break };
                    if to.write_all(bytes).and_then(|_| to.flush()).is_err() {
                        break;
                    }
                }
            }
        }
    })?;
    Ok(end)
}

fn run() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let home = PathBuf::from(args.next()?);
    if args.next().is_some() {
        return None;
    }
    let core = home.join(r"app\bin\antigravity-auto-resume.exe");
    let pins = plug_inst::pin_program(&core).ok()?;
    // No kill-on-close job. A watcher started by a tool must outlive us.
    // Only this process holds the write end of the core's stdin. Even if
    // killed, we leave the server at EOF, where its request loop ends.
    let mut child = Command::new(core)
        .args(["mcp", "--home"])
        .arg(&home)
        .current_dir(&home)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    drop(pins);
    let output = relay(child.stdout.take()?, io::stdout()).ok()?;
    let errors = relay(child.stderr.take()?, io::stderr()).ok()?;
    // Never join a read of Antigravity's input. The server can exit first.
    let _input = relay(io::stdin(), child.stdin.take()?).ok()?;
    let code = child.wait().ok()?.code()?;
    for end in [output, errors] {
        let _ = end.recv_timeout(Duration::from_secs(2));
    }
    Some(code)
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let code = std::panic::catch_unwind(run)
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            let _ = writeln!(
                io::stderr(),
                "Cannot start the Antigravity Auto Resume tools server."
            );
            1
        });
    process::exit(code);
}
