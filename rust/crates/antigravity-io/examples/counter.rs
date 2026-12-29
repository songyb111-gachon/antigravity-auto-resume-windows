//! Test support: the program a relay starts in place of the app's launcher. It writes "I was started" as a file of its own and
//! ends with the code it was told, after the time it was told.
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let [
        folder,
        code,
        wait,
        verb,
        flag,
        extra @ ..,
        conversation,
        text,
    ] = words.as_slice()
    else {
        std::process::exit(90);
    };
    assert_eq!(
        (verb.as_str(), flag.as_str()),
        ("send-message", "--as-user")
    );
    let marker = text.rsplit("auto-resume:").next().unwrap_or_default();
    let marker = marker.trim_end_matches(']');
    // One file for each start: the process number makes two starts of one message two files.
    let name = format!("{marker}-{}", std::process::id());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(Path::new(folder).join(name))
        .expect("a start is counted once");
    for model in extra {
        writeln!(file, "{model}").expect("model");
    }
    write!(file, "{conversation}\n{text}").expect("counted");
    drop(file);
    std::thread::sleep(Duration::from_millis(wait.parse().expect("milliseconds")));
    std::process::exit(code.parse().expect("exit code"));
}
