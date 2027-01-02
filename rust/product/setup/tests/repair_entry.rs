//! A private executable replaces both the plugin command and setup answer.
use std::{env, fs, path::PathBuf};

fn main() {
    let home = PathBuf::from(env::var_os("ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME").unwrap());
    assert!(home.starts_with(env::var_os("TEMP").unwrap()));
    let args: Vec<_> = env::args().skip(1).collect();
    let plugin = home.join("plugin.txt");
    let saved = home.join("prior.txt");
    let journal = home.join(".antigravity-auto-resume-install-journal.json");
    let events = home.join("events");
    let append = |word: &str| {
        use std::io::Write;
        writeln!(fs::OpenOptions::new().append(true).create(true).open(&events).unwrap(), "{word}").unwrap();
    };
    if args.first().is_some_and(|word| word == "-X") {
        assert_eq!(&args[..2], ["-X", "disable-remote-debug"]);
        assert_eq!(PathBuf::from(&args[2]), home.join("app/scripts/plugin_setup.py"));
        if args[3] == "watcher-running" {
            assert_eq!(args.len(), 4);
            append("watcher");
            std::process::exit(1);
        }
        assert_eq!(&args[3..], ["setup", "--keep-state"]);
        assert!(env::var_os("ANTIGRAVITY_AUTO_RESUME_SETUP_REPAIR").is_none());
        assert!(journal.is_file());
        assert_eq!(fs::read_to_string(&plugin).unwrap(), "published");
        append("setup");
        println!("state: kept");
        std::process::exit(env::var("TEST_OUTCOME").unwrap().parse().unwrap());
    }
    assert_eq!(PathBuf::from(&args[1]), home);
    match args[0].as_str() {
        "plugin-check" => {
            assert_eq!(&args[2..], ["standard", "same"]);
            assert!(!journal.exists());
            append("check");
            // The stand-in reports the Antigravity holder when the test's
            // exclusive handle denies reading its plugin file.
            if plugin.exists() && fs::read(&plugin).is_err() {
                println!("{}", env::var("TEST_HOLDER").unwrap_or_else(|_| "running".into()));
                std::process::exit(1);
            }
        }
        "plugin-publish" => {
            assert_eq!(&args[2..4], ["standard", "same"]);
            assert!(fs::read_to_string(&journal).unwrap().contains(&args[4]));
            append("publish");
            if plugin.exists() {
                fs::copy(&plugin, &saved).unwrap();
            }
            fs::write(&plugin, "published").unwrap();
        }
        "plugin-restore" => {
            assert!(fs::read_to_string(&journal).unwrap().contains(&args[2]));
            append("restore");
            if saved.exists() {
                fs::rename(&saved, &plugin).or_else(|_| {
                    fs::copy(&saved, &plugin)?;
                    fs::remove_file(&saved)
                }).unwrap();
            } else {
                fs::remove_file(&plugin).unwrap();
            }
        }
        _ => panic!("unexpected stand-in command"),
    }
    println!("ok");
}
