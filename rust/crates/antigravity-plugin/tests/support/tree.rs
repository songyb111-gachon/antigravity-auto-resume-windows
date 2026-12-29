//! Stand-ins for both parents and the child that records its argument vector.
use std::{
    env, fs,
    io::Write,
    os::windows::process::CommandExt,
    path::Path,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let verb = args[0].as_str();
    if verb == "quick" {
        std::io::copy(&mut std::io::stdin(), &mut std::io::sink()).unwrap();
        return;
    }
    if verb == "agentapi" || args.len() > 3 && args[3] == "send-message" {
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open("starts")
            .unwrap();
        for word in &args {
            file.write_all(word.as_bytes()).unwrap();
            file.write_all(&[0]).unwrap();
        }
        return;
    }
    let [_, tag, relay, mode] = args.as_slice() else {
        panic!()
    };
    let app = verb == "desktop";
    let mut command = if app {
        let server = if mode == "misplaced" {
            "language_server.exe"
        } else {
            "Programs/Antigravity/resources/bin/language_server.exe"
        };
        let mut cmd = Command::new(env::current_dir().unwrap().join(server));
        cmd.args(["server", tag, relay, mode]);
        cmd
    } else {
        let mut cmd = Command::new(relay);
        if mode == "test" {
            cmd.args(["--ignored", "--exact", "store_side"])
                .env("PLUGIN_TEST_SIDE", "1");
        } else {
            cmd.arg("source");
        }
        cmd
    };
    sleep(Duration::from_millis(40));
    let mut child = command.creation_flags(0x08000000).spawn().unwrap();
    let level = if app { "server" } else { "relay" };
    fs::write(format!("{tag}-{level}"), child.id().to_string()).unwrap();
    let kill = format!("{tag}-kill-{level}");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(100)
        && !Path::new(&kill).exists()
        && !Path::new("end").exists()
    {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    if app && Path::new("end").exists() && !Path::new(&kill).exists() {
        let _ = child.wait();
    } else {
        let _ = child.kill();
        let _ = child.wait();
    }
    fs::write(format!("{tag}-{level}-ended"), "").unwrap();
}
