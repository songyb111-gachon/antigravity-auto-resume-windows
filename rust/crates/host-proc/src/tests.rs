use super::*;
use crate::{antigravity::*, trust::*};
use std::{
    fs::{self, File},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command},
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};
mod apps;

fn hidden(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000);
    cmd
}

fn helper() -> &'static [u8] {
    static BUILT: OnceLock<Vec<u8>> = OnceLock::new();
    BUILT.get_or_init(|| {
        let scratch = Home::new();
        let target = &scratch.0;
        let exe = target.join("host-child.exe");
        let status = hidden(Path::new("rustc"))
            .args(["--edition=2024", "fixtures/child.rs", "-o"])
            .arg(&exe)
            .env("TEMP", target)
            .env("TMP", target)
            .status()
            .unwrap();
        assert!(status.success());
        fs::read(exe).unwrap()
    })
}

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join("scratch")
            .join(format!(
                "proc test {} {}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn copy(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, helper()).unwrap();
        path
    }
    fn tree(&self, label: &str, images: &[&Path], flags: &[&str]) -> Tree {
        let root = self.0.join(label);
        fs::create_dir(&root).unwrap();
        let mut child = None;
        for _ in 0..4 {
            if let Ok(process) = hidden(images[0])
                .arg(&root)
                .arg("0")
                .args(&images[1..])
                .arg("-")
                .args(flags)
                .spawn()
            {
                child = Some(process);
                break;
            }
            sleep(Duration::from_millis(60));
        }
        let mut tree = Tree {
            root,
            child: child.unwrap(),
            ids: vec![],
        };
        for i in 0..images.len() {
            let start = Instant::now();
            loop {
                if let Some(pid) = fs::read_to_string(tree.root.join(i.to_string()))
                    .ok()
                    .and_then(|t| t.parse().ok())
                {
                    tree.ids.push(pid);
                    break;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(4),
                    "child startup {:?}",
                    tree.child.try_wait()
                );
                sleep(Duration::from_millis(8));
            }
        }
        tree
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        for _ in 0..100 {
            if fs::remove_dir_all(&self.0).is_ok() {
                return;
            }
            sleep(Duration::from_millis(20));
        }
        panic!("scratch cleanup failed")
    }
}
struct Tree {
    root: PathBuf,
    child: Child,
    ids: Vec<u32>,
}
impl Drop for Tree {
    fn drop(&mut self) {
        for pid in self.ids.iter().rev() {
            let _ = fs::write(self.root.join(format!("stop-{pid}")), []);
        }
        for _ in 0..100 {
            if self.child.try_wait().unwrap().is_some() {
                break;
            }
            sleep(Duration::from_millis(12));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        sleep(Duration::from_millis(40));
    }
}
fn selected(trees: &[&Tree]) -> Snapshot {
    let mut s = Snapshot::take().unwrap();
    s.0.retain(|pid, _| trees.iter().any(|t| t.ids.contains(pid)));
    s
}
fn id(s: &Snapshot, pid: u32) -> Id {
    let Status::Found(id) = s.identity(pid) else {
        panic!("missing fixture identity")
    };
    id
}

#[test]
fn timing() {
    let mut times = Vec::new();
    let mut counts = Vec::new();
    for _ in 0..31 {
        let start = Instant::now();
        let s = Snapshot::take().unwrap();
        times.push(start.elapsed());
        counts.push(s.count());
    }
    times.sort();
    eprintln!(
        "process count {}..{}, 31 snapshots median {:?} p95 {:?} max {:?}",
        counts.iter().min().unwrap(),
        counts.iter().max().unwrap(),
        times[15],
        times[29],
        times[30]
    );
    // The quickest one says what a look costs; the median says how busy the PC is.
    assert!(times[0] < Duration::from_millis(30));
}

#[test]
fn setup_sees_exit_during_the_image_check() {
    let home = Home::new();
    let mut tree = home.tree("exit", &[&home.copy("python.exe")], &[]);
    let snapshot = Snapshot::take().unwrap();
    let pid = tree.child.id();
    let child = id(&snapshot, pid);
    assert!(matches!(
        snapshot.setup_image(child),
        SetupImage::Readable(_)
    ));
    let observed = snapshot.setup_probe(child, |process| {
        let image = process.image();
        fs::write(tree.root.join(format!("exit-{pid}")), []).unwrap();
        assert!(tree.child.wait().unwrap().success());
        image
    });
    assert!(matches!(observed, SetupImage::Gone));
    assert!(matches!(snapshot.setup_image(child), SetupImage::Gone));
    assert!(snapshot.image(child).is_none());
}

#[test]
fn unreadable_is_not_absent() {
    let home = Home::new();
    let tree = home.tree("private", &[&home.copy("own.exe")], &[]);
    let s = selected(&[&tree]);
    let pid = tree.child.id();
    assert!(matches!(s.identity(pid), Status::Found(_)));
    assert_eq!(selected(&[]).identity(pid), Status::Unknown);
    let child = id(&s, pid);
    win::deny_child(&tree.child);
    let SetupImage::Unreadable(Some(nt)) = s.setup_image(child) else {
        panic!("expected the native image despite the denied handle");
    };
    assert!(
        Path::new(&nt).ends_with(
            home.0
                .strip_prefix(home.0.ancestors().last().unwrap())
                .unwrap()
                .join("own.exe")
        )
    );
    assert_eq!(s.identity(pid), Status::Unknown);
    assert_eq!(selected(&[]).identity(pid), Status::Unknown);
    assert_eq!(s.identity(u32::MAX), Status::Gone);
}

#[test]
fn command_line() {
    let parse = |s: &str| directory(&win::arguments(s).unwrap(), "--user-data-dir");
    assert_eq!(
        parse(r#"test "--user-data-dir=D:\one two\한글""#),
        Status::Found(PathBuf::from(r"D:\one two\한글"))
    );
    assert_eq!(
        parse(r#"test --user-data-dir "D:\one two""#),
        Status::Found(PathBuf::from(r"D:\one two"))
    );
    assert_eq!(parse("test"), Status::Gone);
    for bad in [
        r"test --user-data-dir=relative",
        r"test --user-data-dir=D:\a --user-data-dir=D:\b",
        r"test --user-data-dir=\\host\share",
        r"test --user-data-dir=D:\x\..\y",
        "test --user-data-dir",
        r"test /USER-DATA-DIR=D:\x",
        "test --user-data-dir=",
    ] {
        assert_eq!(parse(bad), Status::Unknown);
    }
}

#[test]
fn tree_and_orphan() {
    let home = Home::new();
    let (top, mid, last) = (home.copy("a.exe"), home.copy("b.exe"), home.copy("c.exe"));
    let mut tree = home.tree(
        "tree",
        &[&top, &mid, &last],
        &["--user-data-dir", home.0.to_str().unwrap()],
    );
    let mut snap = selected(&[&tree]);
    let start = id(&snap, tree.ids[2]);
    let chain = snap.chain(start, 2).unwrap();
    let mut times = Vec::new();
    for _ in 0..31 {
        let begun = Instant::now();
        let fresh = Snapshot::take().unwrap();
        assert_eq!(fresh.chain(start, 2).unwrap().len(), 3);
        times.push(begun.elapsed());
    }
    times.sort();
    eprintln!(
        "inventory plus three details, 31 runs median {:?} p95 {:?} max {:?}",
        times[15], times[29], times[30]
    );
    assert_eq!(chain[0].image, last);
    assert_eq!(chain[1].image, mid);
    assert_eq!(chain[2].image, top);
    assert_eq!(
        chain[2].data_dir("--user-data-dir"),
        Status::Found(home.0.clone())
    );
    assert!(chain[2].command.contains("--user-data-dir"));
    assert!(snap.chain(start, 17).is_none());
    assert_eq!(snap.parent(start), Some(chain[1].id));
    snap.0.get_mut(&tree.ids[1]).unwrap().id.created = start.created;
    assert!(snap.parent(start).is_none());
    assert_eq!(snap.identity(tree.ids[1]), Status::Unknown);
    snap.0.get_mut(&tree.ids[1]).unwrap().id = chain[1].id;
    snap.0.get_mut(&tree.ids[1]).unwrap().session += 1;
    assert!(snap.parent(start).is_none());
    fs::write(tree.root.join(format!("exit-{}", tree.ids[0])), []).unwrap();
    tree.child.wait().unwrap();
    let fresh = selected(&[&tree]);
    assert!(fresh.chain(start, 1).is_some());
    assert!(fresh.chain(start, 2).is_none());
}

/// A pid that another process has now: the row remembers a creation time that is not this process's. One process is
/// enough for that. Starting hundreds until Windows hands a pid out again proves nothing when it does not, and
/// Defender hung twice on the files such a loop wrote.
#[test]
fn reused_pid() {
    const SECOND: u64 = 10_000_000;
    let home = Home::new();
    let tree = home.tree("one", &[&home.copy("own.exe")], &[]);
    let pid = tree.child.id();
    let mut s = selected(&[&tree]);
    let current = id(&s, pid);
    assert!(s.details(current).is_some());
    for created in [
        current.created - 3600 * SECOND,
        current.created - 1,
        current.created + 1,
        current.created + 600 * SECOND,
    ] {
        let stale = Id { pid, created };
        s.0.get_mut(&pid).unwrap().id = stale;
        assert_eq!(s.identity(pid), Status::Unknown);
        assert!(s.details(stale).is_none());
        assert!(s.chain(stale, 0).is_none());
        assert!(s.details(current).is_none());
    }
    s.0.get_mut(&pid).unwrap().id = current;
    assert_eq!(s.identity(pid), Status::Found(current));
}

#[test]
fn windows_signature_and_rename() {
    let home = Home::new();
    let source = std::env::var_os("HOST_SIGNED_TEST_EXE")
        .expect("supply a Windows-signed explorer.exe fixture");
    let file = home.0.join("explorer.exe");
    fs::copy(&source, &file).unwrap();
    let trust = Trust::default();
    let signer = win::signature(&file, &File::open(&file).unwrap())
        .expect("trust provider unavailable")
        .expect("unsigned fixture");
    assert!(signer.contains("Microsoft"));
    assert_eq!(
        trust.check(&file, "explorer.exe", &signer),
        Verdict::Trusted
    );
    assert_eq!(
        trust.check(&file, "explorer.exe", "Google LLC"),
        Verdict::Refused
    );
    assert_eq!(trust.check(&file, "Claude.exe", &signer), Verdict::Refused);
    let renamed = home.0.join("Claude.exe");
    fs::copy(&file, &renamed).unwrap();
    assert_eq!(
        trust.check(&renamed, "Claude.exe", &signer),
        Verdict::Trusted
    );
    fs::write(&file, helper()).unwrap();
    assert_eq!(
        trust.check(&file, "explorer.exe", &signer),
        Verdict::Refused
    );
}

/// A program of Google's that records nothing about itself, as `agy.exe`.
#[test]
#[ignore = "needs a program signed by Google"]
fn a_google_program_is_trusted() {
    let file = PathBuf::from(std::env::var_os("HOST_GOOGLE_TEST_EXE").expect("name the program"));
    let name = file.file_name().unwrap().to_str().unwrap();
    assert_eq!(
        Trust::default().check(&file, name, "Google LLC"),
        Verdict::Trusted
    );
}

#[test]
#[ignore = "needs permission to create a junction"]
fn linked_folder() {
    let home = Home::new();
    let file = home.copy("real/demo.exe");
    let link = home.0.join("alias");
    win::junction(&link, file.parent().unwrap());
    let trust = Trust::fixture(|_, _| Some(Some("Test".into())));
    assert_eq!(trust.check(&file, "demo.exe", "Test"), Verdict::Trusted);
    assert_eq!(
        trust.check(&link.join("demo.exe"), "demo.exe", "Test"),
        Verdict::Unknown
    );
}

#[test]
#[ignore = "needs permission to create a hard link"]
fn hard_link() {
    let home = Home::new();
    let file = home.copy("real/demo.exe");
    let trust = Trust::fixture(|_, _| Some(Some("Test".into())));
    assert_eq!(trust.check(&file, "demo.exe", "Test"), Verdict::Trusted);
    fs::hard_link(&file, home.0.join("double.exe")).unwrap();
    assert_eq!(trust.check(&file, "demo.exe", "Test"), Verdict::Unknown);
}

#[test]
fn reparse_and_update() {
    assert!(plain(0x10));
    assert!(!plain(0x410));
    assert!(!plain(0x420));
    let home = Home::new();
    let file = home.copy("demo.exe");
    let trust = Trust::fixture(|_, _| Some(Some("Test".into())));
    let t = home.tree("run", &[&file], &[]);
    let now = id(&selected(&[&t]), t.ids[0]);
    assert!(trust.running(&file, "demo.exe", "Test", now).is_some());
    assert!(
        trust
            .running(&file, "demo.exe", "Test", Id { created: 1, ..now })
            .is_none()
    );
}

/// An update may keep a file's own times, and Windows gives a new file of the same name the birth of the one before it
/// (file tunnelling). The time of the last change is all that is left to tell a replaced program by.
#[test]
fn a_replacement_with_the_old_times_is_refused() {
    let home = Home::new();
    let file = home.copy("demo.exe");
    let trust = Trust::fixture(|_, _| Some(Some("Test".into())));
    let t = home.tree("run", &[&file], &[]);
    let now = id(&selected(&[&t]), t.ids[0]);
    let was = file.metadata().unwrap();
    let staged = home.copy("staged.exe");
    fs::rename(&file, home.0.join("old.exe")).unwrap();
    fs::rename(&staged, &file).unwrap();
    use std::os::windows::fs::FileTimesExt;
    let times = fs::FileTimes::new()
        .set_modified(was.modified().unwrap())
        .set_created(was.created().unwrap());
    File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_times(times)
        .unwrap();
    let is = file.metadata().unwrap();
    assert_eq!(is.modified().unwrap(), was.modified().unwrap());
    assert_eq!(is.created().unwrap(), was.created().unwrap());
    assert!(trust.running(&file, "demo.exe", "Test", now).is_none());
}

#[test]
fn cache_tracks_file() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let trust = Trust::fixture(|_, _| {
        CALLS.fetch_add(1, Ordering::Relaxed);
        Some(Some("Test".into()))
    });
    let home = Home::new();
    let path = home.copy("demo.exe");
    let check = || assert_eq!(trust.check(&path, "demo.exe", "Test"), Verdict::Trusted);
    check();
    check();
    assert_eq!(CALLS.load(Ordering::Relaxed), 1);
    fs::write(&path, b"new").unwrap();
    check();
    let modified = path.metadata().unwrap().modified().unwrap();
    let other = home.0.join("previous.exe");
    fs::rename(&path, other).unwrap();
    fs::write(&path, b"two").unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    check();
    assert_eq!(CALLS.load(Ordering::Relaxed), 3);
}
