//! The heap the watcher has (v0.6.28, DESIGN-REPLACE-24H.md part C). The host's manifest (src/gui/host.manifest) asks
//! Windows for the segment heap; a test program has none, so what it commits would be the default heap's, which a day of
//! small blocks of every size leaves in pieces (from 16.0 to 22.5 MiB in a 24-hour run of v0.6.27). So the program
//! runs again from a copy of itself with the host's own manifest in it; `CAR_REPEAT_HEAP=default` leaves the manifest
//! out, which is that cause put back.
#![allow(dead_code)]

use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicU64, Ordering};

const ASKED: &str = "CAR_REPEAT_HEAP";
const MANIFEST: &[u8] = include_bytes!("../../../car-bin/host.manifest");

static NEXT_COPY: AtomicU64 = AtomicU64::new(0);

/// Runs this whole program again as `heap` (`segment` or `default`) has it, with these variables too; what it printed.
pub fn again(heap: &str, with: &[(&str, &str)]) -> (bool, String) {
    // Beside this program, in its build folder: the advanced edition finds its source tree, and with it its words,
    // from where the program is.
    let this = std::env::current_exe().expect("this");
    let folder = this.parent().expect("a folder").join(format!(
        "car-heap-{heap}-{}-{}",
        std::process::id(),
        NEXT_COPY.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&folder).expect("a folder for the copy");
    let copy = folder.join("repeat.exe");
    std::fs::copy(&this, &copy).expect("the copy");
    if heap == "segment" {
        car_platform::memprobe::write_manifest(&copy, MANIFEST)
            .expect("the host's manifest was not written into the copy");
    }
    let mut child = std::process::Command::new(&copy)
        .args(["--nocapture", "--test-threads=1"])
        .env(ASKED, heap)
        .envs(with.iter().copied())
        .creation_flags(0x0800_0000)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("the copy runs");
    let mut said = String::new();
    for line in
        std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().expect("piped")))
            .map_while(Result::ok)
    {
        println!("{line}");
        said.push_str(&line);
        said.push('\n');
    }
    let ended = child.wait().expect("the copy ends").success();
    let _ = std::fs::remove_dir_all(&folder);
    (ended, said)
}

/// The heap this process was started to have, or None where it is the first and starts the others. A heap that is not
/// the one asked for fails here.
pub fn mine() -> Option<String> {
    let asked = std::env::var(ASKED).ok()?;
    assert_eq!(
        car_platform::memprobe::segment_heap(),
        asked == "segment",
        "this process's heap is not the {asked} one"
    );
    Some(asked)
}
