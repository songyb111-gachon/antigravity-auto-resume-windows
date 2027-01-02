//! A stand-in that can fail after its first write. It accepts only the
//! test's scratch directory and never runs another program.
use std::{env, fs, path::PathBuf};

fn main() {
    let home = PathBuf::from(env::var_os("TEMP").unwrap()).join("test home");
    let args: Vec<_> = env::args().skip(1).collect();
    let (word, rest) = args.split_first().unwrap();
    let (folder, params) = rest.split_first().unwrap();
    assert_eq!(PathBuf::from(folder), home);
    let mark = home.join("pending");
    if env::var("STANDIN").unwrap() == "repair" {
        let journal = home.join(".antigravity-auto-resume-install-journal.json");
        match (word.as_str(), params) {
            ("plugin-check", [to, change]) if to == "standard" && change == "same" => {
                assert!(!journal.exists());
            }
            ("plugin-publish", [to, change, id]) if to == "standard" && change == "same" => {
                assert!(fs::read_to_string(journal).unwrap().contains(id));
                let prior = env::var("STANDIN_PRIOR").unwrap_or_else(|_| "original".into());
                assert_eq!(fs::read_to_string(&mark).unwrap(), prior);
                assert_ne!(prior, *id);
                fs::write(mark, id).unwrap();
            }
            ("plugin-restore", [id]) => {
                let prior = fs::read_to_string(&mark).unwrap();
                assert!(prior == "original" || prior == *id);
                fs::write(mark, "original").unwrap();
            }
            _ => std::process::exit(2),
        }
        println!("ok");
        return;
    }
    match env::var("STANDIN").unwrap().as_str() {
        "double" => println!("ok"),
        "wrong" => {
            println!("running");
            std::process::exit(1)
        }
        "noise" => eprintln!("unexpected"),
        "bad-code" => {
            println!("ok");
            std::process::exit(1)
        }
        "skipped" | "saved" => {
            println!("{}", env::var("STANDIN").unwrap());
            return;
        }
        "empty" => return,
        _ => match (word.as_str(), params) {
            ("plugin-check", [to, change]) if to == "standard" && change == "same" => (),
            ("plugin-check", [what]) if what == "remove" => (),
            ("plugin-publish", [to, change, id])
                if to == "standard" && change == "same" && id.len() == 32 =>
            {
                fs::write(mark, id).unwrap();
                if env::var("STANDIN").unwrap() == "hang" {
                    use std::os::windows::fs::OpenOptionsExt;
                    let _held = fs::File::options()
                        .read(true)
                        .share_mode(0)
                        .open(home.join("pending"))
                        .unwrap();
                    std::thread::sleep(std::time::Duration::from_secs(15));
                }
                println!("failed");
                std::process::exit(1);
            }
            ("plugin-restore", [id]) => {
                assert_eq!(fs::read_to_string(&mark).unwrap(), *id);
                fs::write(mark, "restored").unwrap();
            }
            ("plugin-remove", []) => (),
            _ => std::process::exit(2),
        },
    }
    println!("ok");
}
