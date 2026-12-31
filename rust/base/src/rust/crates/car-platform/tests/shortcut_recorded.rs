//! The path a shortcut file records for what it opens (MS-SHLLINK's LinkInfo), which car-platform reads where the shell
//! answers no path. The Rust lane's core runs on a private, empty registry, and on the CI runner's Windows the shell then
//! built no path from the item list of a shortcut the reference's script made: dev CI 50715923177 saw the Desktop shortcut
//! stay after an uninstall that said "removed: nothing (already clean)". Every shortcut the shell writes here is read back
//! from its own bytes as the path it was told to open; bytes that are not a whole shortcut are no path, never a panic.
//!
//! Every link is in the test's own folder.

use std::path::{Path, PathBuf};
use std::time::Duration;

use car_platform::shortcut::{Ask, Contents, Shell, Shortcut, SystemShell, recorded_target};

const LIMIT: Duration = Duration::from_secs(60);

struct Place(PathBuf);

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn place(name: &str) -> Place {
    let folder = std::env::temp_dir().join(format!("car-recorded-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    Place(folder)
}

/// A shortcut to `target` written by the shell at `link`: its bytes, and the path it was told to open.
fn made(link: &Path, target: &Path) -> (Vec<u8>, String) {
    std::fs::write(target, b"MZ").unwrap();
    let contents = Contents::of(
        link,
        &Shortcut {
            target,
            arguments: "",
            icon: None,
            aumid: None,
            description: "d",
        },
    );
    let opens = contents.target.clone();
    assert_eq!(
        SystemShell.ask(&Ask::Make(contents), LIMIT),
        Ok(0),
        "the shell wrote {link:?}"
    );
    (std::fs::read(link).unwrap(), opens)
}

#[test]
fn every_shortcut_the_shell_writes_records_the_path_it_opens() {
    let place = place("names");
    for name in ["plain", "Ünïcødé 한글 ✓ €"] {
        let folder = place.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let (bytes, opens) = made(
            &place.0.join(format!("{}.lnk", name.len())),
            &folder.join("CodexAutoResumeSettings.exe"),
        );
        assert_eq!(recorded_target(&bytes), Some(opens), "{name}");
    }
}

#[test]
fn bytes_that_are_not_a_whole_shortcut_are_no_path() {
    let place = place("damaged");
    let (bytes, opens) = made(&place.0.join("made.lnk"), &place.0.join("program.exe"));
    assert_eq!(recorded_target(&bytes), Some(opens.clone()));
    // Cut anywhere: no path, or the whole path where the cut is after the record; never a part of it.
    for end in 0..bytes.len() {
        let read = recorded_target(&bytes[..end]);
        assert!(
            read.is_none() || read.as_deref() == Some(opens.as_str()),
            "cut at {end}: {read:?}"
        );
    }
    assert_eq!(recorded_target(&bytes[..0x4C]), None);
    let changed = |at: usize, to: u8| {
        let mut other = bytes.clone();
        other[at] = to;
        recorded_target(&other)
    };
    assert_eq!(changed(0, 0x4D), None, "another header size");
    assert_eq!(changed(4, bytes[4] ^ 0xFF), None, "another class");
    assert_eq!(changed(0x14, bytes[0x14] & !0x2), None, "no LinkInfo");
    assert_eq!(recorded_target(b"not a shortcut at all"), None);
    assert_eq!(recorded_target(&[]), None);
    // Any byte of it changed: an answer or none, never a panic.
    let mut seed: u32 = 0x2545_F491;
    for _ in 0..4000 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let mut other = bytes.clone();
        let at = (seed as usize >> 8) % other.len();
        other[at] = (seed >> 24) as u8;
        let _ = recorded_target(&other);
    }
}
