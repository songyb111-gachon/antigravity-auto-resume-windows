use car_machine::compat::loads;
use car_machine::json::Value;
use car_policy::settings::{self, os::Os};
use std::path::Path;

#[derive(Default)]
struct Writer {
    interleave: bool,
    second: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Os for Writer {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }

    fn replace(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        if self.interleave {
            // The second save, another program's, comes after the first has read and before its atomic replace: here,
            // where the file is held. It is under way before this one goes on, and waits for it.
            let held = car_machine::pyfile::sole(&lock_of(to)).unwrap_err();
            assert_eq!(held.raw_os_error(), Some(car_machine::pyfile::IN_USE));
            let (to, (told, done)) = (to.to_path_buf(), std::sync::mpsc::channel());
            *self.second.lock().unwrap() = Some(std::thread::spawn(move || {
                let changes = loads(r#"{"observe_only":true}"#).unwrap();
                told.send("begun").unwrap();
                settings::update(&Writer::default(), &to, &changes).unwrap();
                let _ = told.send("saved");
            }));
            assert_eq!(done.recv(), Ok("begun"));
            let early = done.recv_timeout(std::time::Duration::from_millis(500));
            assert!(early.is_err(), "saved while the file was held");
        }
        car_machine::pyfile::replace(from, to)
    }
}

fn lock_of(settings: &Path) -> std::path::PathBuf {
    settings.with_file_name("settings.json.lock")
}

/// A lock file left read-only - copied from a backup, or made so by a sync program - neither ends saving nor lets two
/// saves through at once: the attribute is taken off, and the file is held as any other.
#[test]
fn a_read_only_lock_file_still_holds_and_still_saves() {
    let dir = folder("read-only");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    std::fs::write(lock_of(&path), "").unwrap();
    let mut only = std::fs::metadata(lock_of(&path)).unwrap().permissions();
    only.set_readonly(true);
    std::fs::set_permissions(lock_of(&path), only).unwrap();
    let writer = Writer {
        interleave: true,
        ..Writer::default()
    };
    let edit = loads(r#"{"notifications":false}"#).unwrap();
    settings::update(&writer, &path, &edit).unwrap();
    let second = writer.second.lock().unwrap().take().unwrap();
    second.join().unwrap();
    let saved = settings::read(&writer, &path).unwrap();
    let left = lock_of(&path).exists();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(saved.get("notifications"), Some(&Value::Bool(false)));
    assert_eq!(saved.get("observe_only"), Some(&Value::Bool(true)));
    assert!(!left);
}

/// Something that is there and can never be held (a folder of that name) refuses the save, in a save's own words.
#[test]
fn a_lock_that_cannot_be_had_refuses_the_save() {
    let dir = folder("no-lock");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    std::fs::create_dir(lock_of(&path)).unwrap();
    let edit = loads(r#"{"notifications":false}"#).unwrap();
    let refused = settings::update(&Writer::default(), &path, &edit).unwrap_err();
    let kept = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(refused.message().as_str(), Some("cannot save settings"));
    assert_eq!(kept, b"{}");
}

/// What the watcher writes into the state is what the file says as it writes it, not what it read a moment before, and
/// no save comes between the two.
#[test]
fn observe_only_is_written_as_the_file_says_it_while_the_file_is_held() {
    let dir = folder("observed");
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"observe_only":true}"#).unwrap();
    let before = settings::defaults();
    let policy = settings::managed::Managed::default();
    let said = settings::observed(&Writer::default(), &path, &policy, &before, |on| {
        let held = car_machine::pyfile::sole(&lock_of(&path)).unwrap_err();
        (on, held.raw_os_error())
    });
    std::fs::write(&path, "not a setting").unwrap();
    let mut known = before;
    known.insert("observe_only".into(), Value::Bool(true));
    let unread = settings::observed(&Writer::default(), &path, &policy, &known, |on| on);
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(said, (true, Some(car_machine::pyfile::IN_USE)));
    assert!(unread, "a file that cannot be read changes nothing");
}

#[test]
fn changing_notifications_preserves_a_concurrent_observe_only_save() {
    let dir = std::env::temp_dir().join(format!(
        "car-v0629-hunt-plat-settings-{}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    let writer = Writer {
        interleave: true,
        ..Writer::default()
    };
    settings::update(
        &writer,
        &path,
        &loads(r#"{"notifications":false}"#).unwrap(),
    )
    .unwrap();
    let second = writer.second.lock().unwrap().take().unwrap();
    second.join().unwrap();
    let saved = settings::read(&writer, &path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(saved.get("notifications"), Some(&Value::Bool(false)));
    assert_eq!(saved.get("observe_only"), Some(&Value::Bool(true)));
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("car-v0629-fixlim-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    dir
}

/// Eight programs' worth of saves at once, each of a setting of its own, the first of them making the folder: every one
/// is in the file, and nothing is left beside it.
#[test]
fn saves_at_once_all_stay() {
    let dir = folder("many");
    let path = dir.join("config").join("settings.json");
    let edits = [
        r#"{"notifications":false}"#,
        r#"{"observe_only":true}"#,
        r#"{"quiet_hours_start":"22:00"}"#,
        r#"{"quiet_hours_end":"07:00"}"#,
        r#"{"detection_lookback_hours":7}"#,
    ];
    let writers: Vec<_> = edits
        .into_iter()
        .map(|edit| {
            let path = path.clone();
            std::thread::spawn(move || {
                for _ in 0..10 {
                    settings::update(&Writer::default(), &path, &loads(edit).unwrap()).unwrap();
                }
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap();
    }
    let saved = settings::read(&Writer::default(), &path).unwrap();
    let left: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|each| each.unwrap().file_name())
        .collect();
    std::fs::remove_dir_all(dir).unwrap();
    for edit in edits {
        let Ok(edit) = loads(edit).unwrap().into_object() else {
            unreachable!()
        };
        for (name, value) in edit {
            let kept = saved.get(&name).unwrap();
            assert!(car_machine::pyval::eq(kept, &value), "{name:?}");
        }
    }
    assert_eq!(left, ["settings.json"]);
}

/// A wait that ends is a refusal: the settings are as they were, in the words of a save that cannot be written, and the
/// same edit goes through once the file is let go. An edit inside a hold of its own thread never waits.
#[test]
fn a_save_that_waited_too_long_changes_nothing_and_says_so() {
    let dir = folder("wait");
    let path = dir.join("settings.json");
    std::fs::write(&path, "{}").unwrap();
    let edit = loads(r#"{"notifications":false}"#).unwrap();
    let (held, letting) = std::sync::mpsc::channel();
    let (done, over) = std::sync::mpsc::channel::<()>();
    let other = {
        let path = path.clone();
        std::thread::spawn(move || {
            let whole = settings::hold(&path).unwrap();
            let again = settings::hold(&path).unwrap();
            drop(again);
            held.send(()).unwrap();
            let _ = over.recv();
            drop(whole);
        })
    };
    letting.recv().unwrap();
    let since = std::time::Instant::now();
    let refused = settings::update(&Writer::default(), &path, &edit).unwrap_err();
    let waited = since.elapsed().as_secs();
    let kept = std::fs::read(&path).unwrap();
    done.send(()).unwrap();
    other.join().unwrap();
    settings::update(&Writer::default(), &path, &edit).unwrap();
    let saved = settings::read(&Writer::default(), &path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(refused.is_settings_error());
    assert_eq!(refused.message().as_str(), Some("cannot save settings"));
    assert!((4..10).contains(&waited), "waited {waited} s");
    assert_eq!(kept, b"{}");
    assert_eq!(saved.get("notifications"), Some(&Value::Bool(false)));
}
