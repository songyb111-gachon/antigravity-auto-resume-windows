//! Regression tests for the discovery boundary. No engine is run here.
#[path = "support/desktop.rs"]
mod desktop;

use car_codex::{errors::Error, pairing, system::System};
use desktop::{Stand, home, main_path, row};
use std::{fs, path::PathBuf, sync::Mutex};

// Pairing shares its inventory and signature caches between callers.
static SERIAL: Mutex<()> = Mutex::new(());

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn an_incomplete_home_listing_cannot_prove_a_packaged_writer() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let scratch = Scratch(home());
    let root = &scratch.0;
    let image = root.join("worker.exe");
    fs::write(&image, []).unwrap();
    let engine = image.to_string_lossy();
    let folder = root.join("thread-writer-locks");
    fs::create_dir(&folder).unwrap();
    let lock = folder.join("0a1b2c3d-0001-7000-8000-000000000001.lock");
    fs::write(&lock, []).unwrap();
    let mut stand = Stand::new(
        vec![
            row(10, 1, &main_path("26.1218.6710.0"), 100, true),
            row(20, 10, &engine, 110, true),
        ],
        &[20],
    );
    stand.signed_engines.push(engine.to_string());
    stand.set_lock(&lock.to_string_lossy(), vec![(20, 110)]);
    let main = stand.process_identity(&10.into()).unwrap();
    let writer = || {
        pairing::conversation_writer(&stand, &stand.rows, &main, &lock.to_string_lossy())
            .unwrap()
            .0
    };
    for n in fs::read_dir(root).unwrap().count()..1024 {
        fs::write(root.join(format!("entry{n}")), []).unwrap();
    }
    assert!(writer().is_some(), "the complete listing fits");
    fs::write(root.join("extra"), []).unwrap();
    assert_eq!(writer(), None, "never trust the first part of a listing");
    assert!(matches!(
        pairing::database_holders(&stand, Some(&root.to_string_lossy())),
        Err(Error::Adapter("desktop_server_missing_or_ambiguous"))
    ));
}

use car_codex::compat::probes;
use std::{cell::RefCell, sync::Arc};
#[derive(Debug)]
struct NoLinks;
impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &std::path::Path) -> bool {
        false
    }
}

struct World {
    scratch: Scratch,
    stand: Stand,
    child: String,
    writer: String,
    os: car_config::Os,
}
impl World {
    fn new(child: bool) -> Self {
        let scratch = Scratch(home());
        let root = &scratch.0;
        let file = |name: &str| {
            let p = root.join(name);
            fs::write(&p, []).unwrap();
            p.to_string_lossy().into_owned()
        };
        let writer = file("writer.exe");
        let engine = file("codex.exe");
        let mut rows = vec![
            row(10, 1, &main_path("26.1218.6710.0"), 100, true),
            row(20, 1, &writer, 90, false),
        ];
        if child {
            rows.push(row(21, 10, &engine, 120, false));
        }
        let mut stand = Stand::new(rows, &[21]);
        stand.unlisted = Some(20);
        stand.client_listener = Some((10, 20));
        stand.signed_engines = vec![writer.clone(), engine.clone()];
        fs::create_dir(root.join("thread-writer-locks")).unwrap();
        let mut world = Self {
            scratch,
            stand,
            child: engine,
            writer,
            os: car_config::Os::here(false, Arc::new(NoLinks)),
        };
        world.lock(0, vec![(20, 90)]);
        world
    }
    fn lock(&mut self, n: usize, users: Vec<(i64, i64)>) {
        let file = self
            .scratch
            .0
            .join("thread-writer-locks")
            .join(format!("0a1b2c3d-0001-7000-8000-{n:012}.lock"));
        fs::write(&file, []).unwrap();
        self.stand.set_lock(&file.to_string_lossy(), users);
    }
    fn choose(
        &self,
        pin: Option<&str>,
        previous: Option<&str>,
        check: car_config::codex::Compatible,
    ) -> (Result<String, String>, bool) {
        let (found, asked) = probes::discover_for_recovery(
            (&self.stand, &self.scratch.0.to_string_lossy()),
            pin,
            check,
            previous,
            &|name| (name == "LOCALAPPDATA").then(|| self.scratch.0.to_string_lossy().into_owned()),
            &self.os,
        );
        (
            found
                .map(|s| s.to_lowercase())
                .map_err(|e| format!("{e:?}")),
            asked,
        )
    }
}

#[test]
fn two_roots_can_discover_the_only_writer_without_naming_a_global_main() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut world = World::new(true);
    world
        .stand
        .rows
        .push(row(30, 1, &main_path("26.1229.0.0"), 150, true));
    world.stand.rows.push(row(40, 30, &world.child, 160, true));
    let expected = world.child.to_lowercase();
    world.lock(0, vec![(40, 160)]);
    for previous in [None, Some(expected.as_str())] {
        assert_eq!(
            world.choose(None, previous, &|_| Ok(())).0,
            Ok(expected.clone())
        );
    }
    assert!(
        world
            .choose(None, None, &|_| Err("incompatible".into()))
            .0
            .is_err()
    );
    assert!(
        world
            .choose(Some("missing.exe"), None, &|_| Ok(()))
            .0
            .is_err()
    );
    world.lock(1, vec![(21, 120)]);
    assert!(world.choose(None, None, &|_| Ok(())).0.is_err());
    world.lock(1, vec![]);
    world.lock(0, vec![(40, 161)]);
    assert!(world.choose(None, None, &|_| Ok(())).0.is_err());
}

#[test]
fn only_failed_or_moved_unpinned_discovery_needs_the_outside_writer() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut world = World::new(true);
    let calls = RefCell::new(Vec::new());
    let writer = world.writer.to_lowercase();
    let child = world.child.to_lowercase();
    let check = |path: &str| {
        calls.borrow_mut().push(path.to_lowercase());
        if path.eq_ignore_ascii_case(&writer) {
            Ok(())
        } else {
            Err("codex_binary_unavailable".into())
        }
    };
    assert!(world.choose(Some(&child), None, &check).0.is_err());
    assert_eq!(calls.take(), std::slice::from_ref(&child));
    assert_eq!(world.choose(None, None, &|_| Ok(())).0, Ok(child.clone()));
    assert_eq!(
        world.choose(None, Some(&writer), &|_| Ok(())).0,
        Ok(writer.clone())
    );
    assert_eq!(world.choose(None, None, &check), (Ok(writer.clone()), true));
    assert_eq!(calls.take(), [child.clone(), writer.clone()]);
    world.lock(1, vec![(20, 90)]);
    assert_eq!(
        world.choose(None, Some("stale"), &check).0,
        Ok(writer.clone())
    );
    world.lock(1, vec![(21, 120)]);
    assert!(world.choose(None, None, &check).0.is_err());
}

#[test]
fn discovery_never_uses_an_incomplete_lock_batch() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut world = World::new(false);
    for n in 1..256 {
        world.lock(n, vec![(20, 90)]);
    }
    assert_eq!(
        world.choose(None, None, &|_| Ok(())).0,
        Ok(world.writer.to_lowercase())
    );
    world.lock(256, vec![(20, 90)]);
    assert!(world.choose(None, None, &|_| Ok(())).0.is_err());
}

#[test]
fn a_failed_version_probe_outside_leaves_the_ordinary_report_intact() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for child in [false, true] {
        let world = World::new(child);
        let home = world.scratch.0.to_string_lossy();
        let attempts = RefCell::new(Vec::new());
        let choose = |ok: bool| {
            probes::recorded_recovery(
                (&world.stand, &home),
                None,
                |path| {
                    attempts.borrow_mut().push(path.to_owned());
                    let pass = ok && path.eq_ignore_ascii_case(&world.writer);
                    let checks = car_codex::system::object(vec![(
                        "version_runs",
                        if pass { "PASS".into() } else { "FAIL".into() },
                    )]);
                    (
                        if pass {
                            Ok(())
                        } else {
                            Err("codex_binary_unavailable".into())
                        },
                        checks,
                    )
                },
                None,
                &|name| (name == "LOCALAPPDATA").then(|| home.to_string()),
                &world.os,
            )
        };
        let ((answer, asked), record) = choose(false);
        assert!(answer.is_err() && asked);
        assert_eq!(attempts.take().len(), 1 + usize::from(child));
        let report = |entries: &[(String, car_machine::json::Value)]| {
            probes::engine_from_discovery(&world.stand, entries, Some(i64::from(child))).unwrap()
        };
        let expected: Vec<_> = record
            .iter()
            .filter(|(path, _)| path.eq_ignore_ascii_case(&world.child))
            .cloned()
            .collect();
        assert_eq!(expected.len(), usize::from(child));
        assert_eq!(report(&record), report(&expected));
        assert_eq!(record, expected);
        let ((answer, _), record) = choose(true);
        assert_eq!(answer.unwrap().to_lowercase(), world.writer.to_lowercase());
        assert!(
            record
                .iter()
                .any(|(path, _)| path.eq_ignore_ascii_case(&world.writer))
        );
    }
}

#[test]
fn a_failed_descendant_is_not_a_second_outside_candidate() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut world = World::new(true);
    world.stand.rows[2] = row(21, 10, &world.child, 120, true);
    world.lock(0, vec![(21, 120)]);
    let attempts = std::cell::Cell::new(0);
    let (found, _) = world.choose(None, None, &|_| {
        attempts.set(attempts.get() + 1);
        if attempts.get() == 1 {
            Err("codex_binary_unavailable".into())
        } else {
            Ok(())
        }
    });
    assert!(
        found.is_err(),
        "a tree failure was retried as an outside writer"
    );
    assert_eq!(attempts.get(), 1);
}
