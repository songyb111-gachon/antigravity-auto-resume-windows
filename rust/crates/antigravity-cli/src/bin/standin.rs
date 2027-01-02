//! Test fixture. All data lives below the synthetic profile.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::PathBuf,
    process::Command,
    thread::sleep,
    time::Duration,
};

fn main() -> OptionExit {
    OptionExit(play())
}
struct OptionExit(Option<()>);
impl std::process::Termination for OptionExit {
    fn report(self) -> std::process::ExitCode {
        if self.0.is_some() {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        }
    }
}
fn play() -> Option<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("hold-lock") {
        let lock_path = args.get(1)?;
        let ready_path = args.get(2)?;
        let release_path = args.get(3)?;
        let exclusive = args.get(4).map(String::as_str) == Some("exclusive");
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        if exclusive {
            opts.share_mode(0);
        }
        let _file = opts.open(lock_path).ok()?;
        fs::write(ready_path, "held").ok()?;
        for _ in 0..3000 {
            if PathBuf::from(release_path).exists() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        return Some(());
    }
    let root = PathBuf::from(env::var_os("USERPROFILE")?);
    let mode = fs::read_to_string(root.join("mode")).ok()?;
    if args == ["descendant"] {
        fs::write(root.join("descendant-started"), "yes").ok()?;
        sleep(Duration::from_millis(900));
        fs::write(root.join("survived"), "bad").ok()?;
        return Some(());
    }
    if args == ["descendant-hold"] {
        fs::write(
            root.join("descendant-started"),
            std::process::id().to_string(),
        )
        .ok()?;
        for _ in 0..3000 {
            if root.join("run-release").exists() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        fs::write(root.join("survived"), "bad").ok()?;
        return Some(());
    }
    // The person's own environment, as Python passes it on: tools and a proxy are found by it.
    if env::var_os("PATH").is_none()
        || ["TEMP", "TMP"]
            .iter()
            .any(|name| env::var_os(name).is_some_and(|at| at == root.join("product")))
        || (root.join("wants-env").exists()
            && env::var_os("PASSED_ON").is_none_or(|said| said != "to the child"))
    {
        return None;
    }
    if args == ["models"] {
        if env::current_dir().ok()? != root.join("product") {
            return None;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("model-calls"))
            .ok()?
            .write_all(b"m")
            .ok()?;
        match mode.as_str() {
            "models-pause" => {
                while !root.join("models-resume").exists() {
                    sleep(Duration::from_millis(20));
                }
            }
            "models-fail" => return None,
            "models-bad" => {
                println!("other-model\tIgnored");
                return Some(());
            }
            "models-slow" => {
                sleep(Duration::from_secs(12));
                return Some(());
            }
            "models-updated" => {
                println!("gemini-4-hydrogen-low\tGemini 4 Low");
                println!("claude-next\tClaude Next");
                return Some(());
            }
            _ => {}
        }
        println!("gemini-4-hydrogen-low\tGemini 4 Low");
        println!("claude-sample\tClaude Sample");
        println!("gpt-5\tGPT 5");
        println!("other-model\tIgnored");
        return Some(());
    }
    if args == ["--version"] {
        let _ = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("version-calls"))
            .and_then(|mut f| f.write_all(b"v"));
        println!(
            "{}",
            if mode == "old" {
                "agy 1.6.0"
            } else {
                "agy 1.6.1"
            }
        );
        return Some(());
    }
    if args == ["usage", "--json"] {
        if env::current_dir().ok()? != root.join("product") {
            return None;
        }
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("calls"))
            .ok()?
            .write_all(b"x")
            .ok()?;
        match mode.as_str() {
            "slow" => sleep(Duration::from_secs(60)),
            "busy" => sleep(Duration::from_secs(33)),
            "usage-pause" => {
                fs::write(root.join("usage-started"), "yes").ok()?;
                while !root.join("usage-resume").exists() {
                    sleep(Duration::from_millis(20));
                }
            }
            "pause" => {
                // The parent releases the first reader once the second has answered.
                while !root.join("resume").exists() {
                    sleep(Duration::from_millis(25));
                }
            }
            "exit" => std::process::exit(23),
            "endless" => loop {
                io::stdout().write_all(&[1; 8192]).ok()?;
            },
            "errors" => loop {
                io::stderr().write_all(&[2; 8192]).ok()?;
            },
            "both" => {
                io::stderr().write_all(&[1; 80000]).ok()?;
                io::stdout().write_all(&[1; 80000]).ok()?;
            }
            "login" => {
                println!("Please login");
                return Some(());
            }
            "notice" => {
                eprintln!("Fetching available models...");
            }
            "credits" => {
                eprintln!("AI credits required");
                return None;
            }
            "bom" => print!("\u{feff}"),
            "cp949" => io::stdout().write_all(&[0xc7, 0xd1]).ok()?,
            "child"
                if Command::new(env::current_exe().ok()?)
                    .arg("descendant")
                    .creation_flags(0x08000000)
                    .spawn()
                    .is_ok() =>
            {
                return None;
            }
            _ => (),
        }
        let buckets = match mode.as_str() {
            "claude-ready" | "claude-ready-wrong-init" => json!([
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.0},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5},
                {"id":"3p-5h","window":"5h","remaining_fraction":0.6},
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.7}
            ]),
            "claude-low" => json!([
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.0},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5},
                {"id":"3p-5h","window":"5h","remaining_fraction":0.05},
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.7}
            ]),
            "claude-spent" => json!([
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.0},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5},
                {"id":"3p-5h","window":"5h","remaining_fraction":0.0},
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.7}
            ]),
            "both-ready" => json!([
                {"id":"gemini-5h","window":"5h","remaining_fraction":0.8},
                {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5},
                {"id":"3p-5h","window":"5h","remaining_fraction":0.6},
                {"id":"3p-weekly","window":"weekly","remaining_fraction":0.7}
            ]),
            _ => {
                let left = if mode == "empty" { 0.0 } else { 0.8 };
                json!([
                    {"id":"gemini-5h","window":"5h","remaining_fraction":left},
                    {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5}
                ])
            }
        };
        println!(
            "{}",
            json!({"command":{"data":{"groups":[{"buckets":buckets}]}}})
        );
        return Some(());
    }
    let arg = |key: &str| {
        args.windows(2)
            .find(|a| a.first().is_some_and(|s| s == key))
            .and_then(|a| a.last())
    };
    let id = arg("--conversation")?;
    let settings = fs::read_to_string(arg("--settings")?).ok()?;
    let timeout_arg = arg("--print-timeout")?;
    let timeout_hours = timeout_arg
        .strip_suffix('h')
        .and_then(|s| s.parse::<u8>().ok())
        .filter(|h| (1..=12).contains(h));
    if serde_json::from_str::<Value>(&settings).ok()?
        != json!({"useG1Credits":false,"toolPermission":"request-review"})
        || arg("--input-format")? != "stream-json"
        || arg("--output-format")? != "stream-json"
        || timeout_hours.is_none()
        || env::current_dir().ok()? != root.join("work 한글")
    {
        return None;
    }
    let _ = fs::write(root.join("print-timeout"), timeout_arg);
    let _ = fs::write(root.join("sent-model"), arg("--model")?);
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("starts"))
        .ok()?
        .write_all(b"x")
        .ok()?;
    if mode == "usage-pause" {
        fs::write(root.join("init-started"), "yes").ok()?;
        while !root.join("init-resume").exists() {
            sleep(Duration::from_millis(20));
        }
    }
    if mode == "during-init" {
        sleep(Duration::from_secs(10));
        return None;
    }
    if mode == "early" {
        return None;
    }
    if mode == "tree" {
        Command::new(env::current_exe().ok()?)
            .arg("descendant-hold")
            .creation_flags(0x08000000)
            .spawn()
            .ok()?;
    }
    let _ = fs::write(root.join("prepared-pid"), std::process::id().to_string());
    let cli = root.join(".gemini/antigravity-cli");
    let _held = if mode == "held" {
        Some(fs::File::open(cli.join(format!("presence/{id}.lock"))).ok()?)
    } else {
        None
    };
    let init_model = if mode == "model" {
        "other"
    } else if mode == "claude-ready-wrong-init" {
        "gemini-4-hydrogen-low"
    } else {
        arg("--model")?
    };
    println!(
        "{}",
        json!({"event":"init","conversation_id":if mode=="wrong"{"other"}else{id},"init":{
        "model":init_model,
        "permission_mode":if mode=="auto"{"auto"}else{"request-review"},
        "cwd":if mode=="cwd"{root.clone()}else{env::current_dir().ok()?}}})
    );
    io::stdout().flush().ok()?;
    if mode == "zero" {
        return None;
    }
    if mode == "during-write" {
        let mut buf = [0u8; 16];
        io::stdin().read_exact(&mut buf).ok()?;
        fs::write(root.join("received-byte"), &buf[..1]).ok()?;
        fs::write(root.join("partial"), "seen").ok()?;
        sleep(Duration::from_secs(10));
        return None;
    }
    if mode == "middle" {
        let mut buf = [0u8; 16];
        io::stdin().read_exact(&mut buf).ok()?;
        fs::write(root.join("received-byte"), &buf[..1]).ok()?;
        return None;
    }
    let mut first = [0u8; 1];
    if io::stdin().read(&mut first).ok()? == 0 {
        return None;
    }
    // Mark the very first byte received on stdin before waiting for a full JSON line.
    fs::write(root.join("received-byte"), first).ok()?;
    let mut raw = vec![first[0]];
    io::stdin().read_to_end(&mut raw).ok()?;
    let line = String::from_utf8(raw).ok()?;
    let msg: Value = serde_json::from_str(&line).ok()?;
    let text = msg.get("message")?.get("content")?.as_str()?;
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("received"))
        .ok()?
        .write_all(text.as_bytes())
        .ok()?;
    if mode == "lost" {
        return None;
    }
    let path = cli.join(format!(
        "brain/{id}/.system_generated/logs/transcript_full.jsonl"
    ));
    let row = json!({"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","step_index":4,"created_at":"2026-12-20T14:00:01Z","content":text});
    writeln!(
        fs::OpenOptions::new().append(true).open(path).ok()?,
        "{row}"
    )
    .ok()?;
    if mode == "fail-exit" {
        std::process::exit(7);
    }
    if mode == "hold-run" || mode == "hold-run-tree" {
        if mode == "hold-run-tree" {
            Command::new(env::current_exe().ok()?)
                .arg("descendant-hold")
                .creation_flags(0x08000000)
                .spawn()
                .ok()?;
        }
        fs::write(root.join("run-live"), std::process::id().to_string()).ok()?;
        for _ in 0..3000 {
            if root.join("run-release").exists() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
    }
    Some(())
}
