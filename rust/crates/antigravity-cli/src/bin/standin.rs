//! Test fixture. All data lives below the synthetic profile.
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::process::CommandExt,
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
    let root = PathBuf::from(env::var_os("USERPROFILE")?);
    let mode = fs::read_to_string(root.join("mode")).ok()?;
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["descendant"] {
        fs::write(root.join("descendant-started"), "yes").ok()?;
        sleep(Duration::from_millis(900));
        fs::write(root.join("survived"), "bad").ok()?;
        return Some(());
    }
    if env::var_os("PATH").is_some() || env::var_os("LEAK").is_some() {
        return None;
    }
    if args == ["--version"] {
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
            "slow" => sleep(Duration::from_secs(12)),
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
        let left = if mode == "empty" { 0.0 } else { 0.8 };
        println!(
            "{}",
            json!({"command":{"data":{"groups":[{"buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":left},{"id":"gemini-weekly","window":"weekly","remaining_fraction":0.5}]}]}}})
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
    if serde_json::from_str::<Value>(&settings).ok()?
        != json!({"useG1Credits":false,"toolPermission":"request-review"})
        || arg("--input-format")? != "stream-json"
        || arg("--output-format")? != "stream-json"
        || arg("--print-timeout")? != "1h"
        || env::current_dir().ok()? != root.join("work 한글")
    {
        return None;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(root.join("starts"))
        .ok()?
        .write_all(b"x")
        .ok()?;
    if mode == "during-init" {
        sleep(Duration::from_secs(10));
        return None;
    }
    if mode == "early" {
        return None;
    }
    if mode == "tree" {
        Command::new(env::current_exe().ok()?)
            .arg("descendant")
            .creation_flags(0x08000000)
            .spawn()
            .ok()?;
    }
    let cli = root.join(".gemini/antigravity-cli");
    let _held = if mode == "held" {
        Some(fs::File::open(cli.join(format!("presence/{id}.lock"))).ok()?)
    } else {
        None
    };
    println!(
        "{}",
        json!({"event":"init","conversation_id":if mode=="wrong"{"other"}else{id},"init":{
        "model":if mode=="model"{"other"}else{arg("--model")?},
        "permission_mode":if mode=="auto"{"auto"}else{"request-review"},
        "cwd":if mode=="cwd"{root.clone()}else{env::current_dir().ok()?}}})
    );
    io::stdout().flush().ok()?;
    if mode == "zero" {
        return None;
    }
    if mode == "during-write" {
        io::stdin().read_exact(&mut [0; 16]).ok()?;
        fs::write(root.join("partial"), "seen").ok()?;
        sleep(Duration::from_secs(10));
        return None;
    }
    if mode == "middle" {
        io::stdin().read_exact(&mut [0; 16]).ok()?;
        return None;
    }
    let mut line = String::new();
    io::stdin().read_to_string(&mut line).ok()?;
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
    .ok()
}
