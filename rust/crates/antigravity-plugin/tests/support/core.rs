//! Only the integration test compiles this file.
use std::{env, fs, io::{self, Read, Write}, process, thread, time::Duration};

fn main() {
    thread::spawn(|| {
        thread::sleep(Duration::from_secs(75));
        process::exit(80);
    });
    assert_eq!(env::args_os().skip(1).collect::<Vec<_>>(), [
        "mcp".into(), "--home".into(), env::current_dir().unwrap().into_os_string()
    ]);
    let mut out = io::stdout();
    match env::var("TEST_MODE").unwrap().as_str() {
        "early" => process::exit(42),
        "flood" => {
            io::stderr().write_all(&vec![0xfe; 1024 * 1024]).unwrap();
            io::copy(&mut io::stdin(), &mut out).unwrap();
        }
        "wait" => {
            fs::write("ready", b"").unwrap();
            while !std::path::Path::new("release").exists() {
                thread::sleep(Duration::from_millis(25));
            }
            fs::write("survived", b"").unwrap();
        }
        _ => {
            let mut buf = [0; 3];
            io::stdin().read_exact(&mut buf).unwrap();
            out.write_all(&buf).unwrap();
            out.flush().unwrap();
            assert_eq!(io::stdin().read(&mut buf).unwrap(), 0);
            fs::write("eof", b"closed").unwrap();
        }
    }
    process::exit(37);
}
