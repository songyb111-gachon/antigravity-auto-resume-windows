//! What the relay's files are beside the sends: the heartbeat, old files, links, faults of a read, and the traces of a request.
mod pair;
mod world;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::files::{self, Fault, Sharing};
use antigravity_io::nonce;
use antigravity_io::relay::worker::Relay;
use antigravity_io::relay::{Folders, traces, watcher::Watcher};
use app_antigravity::relay::Outcome;
use app_antigravity::relay::crash::{Aftermath, aftermath};
use app_antigravity::relay::document::RelayStatus;
use app_antigravity::relay::name::Reservation;
use pair::*;
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::process::CommandExt;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime};
use world::*;

#[test]
fn the_heartbeat_is_the_newer_relays_and_a_reader_never_ends_it() {
    let pair = Pair::new("beat");
    assert_eq!(pair.folders.status(|| SystemClock.wall()), RelayStatus::Off);
    let older = pair.relay();
    std::thread::sleep(Duration::from_millis(20));
    let newer = pair.relay();
    assert!(!older.beat(), "a newer relay is running");
    assert_eq!(
        pair.folders.status(|| SystemClock.wall()).identity(),
        Some(newer.identity())
    );
    // As the published watcher reads it: not shared for replacing. The beat waits for it, and the next one is on its own.
    let path = pair.scene.at("heartbeat.json");
    let reads = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(&path)
        .unwrap();
    std::thread::scope(|threads| {
        threads.spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(reads);
        });
        assert!(newer.beat());
    });
    // Nobody can see whose it is while it is held: the older relay leaves it alone, and does not take it when it is let go.
    let holds = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    std::thread::scope(|threads| {
        threads.spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(holds);
        });
        assert!(!older.beat());
    });
    let status = pair.folders.status(|| SystemClock.wall());
    assert_eq!(status.identity(), Some(newer.identity()));
    // One from the future bars nobody.
    let clock = Moved::new(1);
    *clock.wall_by.lock().unwrap() = 3600.0;
    let future = Relay::new(&pair.folders, &pair.ground, &clock, "0.1.4", &GO);
    assert!(future.beat());
    assert!(older.beat());
    pair.ground.alive.store(false, Ordering::SeqCst);
    assert!(!older.beat(), "the app is gone");
}

#[test]
fn the_clean_up_removes_what_is_old_and_nothing_else() {
    let pair = Pair::new("clean");
    let relay = pair.relay();
    let (id, other) = (nonce().unwrap(), nonce().unwrap());
    let files = [
        // folder, name, age that stays, age that goes
        ("requests_bound", format!("{id}.json"), 9e5, None),
        ("requests_bound", format!("{id}.part"), 3000.0, Some(3700.0)),
        // How a watcher of the published version leaves a request it did not finish.
        (
            "requests",
            "tmpab12_d34.part".to_owned(),
            3000.0,
            Some(3700.0),
        ),
        ("requests", "tmpab-12d34.part".to_owned(), 9e5, None),
        ("requests", "tmpfile.part".to_owned(), 9e5, None),
        ("claims", id.clone(), 90_000.0, None),
        ("claims", format!("{id}-{other}.part"), 20.0, Some(40.0)),
        ("claims", "notes.part".to_owned(), 9e5, None),
        ("results", format!("{id}.json"), 80_000.0, Some(90_000.0)),
        ("results", "mine.json".to_owned(), 9e5, None),
    ];
    for (folder, name, stays, goes) in files {
        let path = pair.scene.at(folder).join(name);
        for (age, there) in [(Some(stays), true), (Some(-500.0), true), (goes, false)] {
            let Some(age) = age else { continue };
            let at = SystemClock.wall() - age;
            File::create(&path)
                .and_then(|file| {
                    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs_f64(at))
                })
                .unwrap();
            relay.clean_up();
            assert_eq!(path.exists(), there, "{path:?} {age}");
        }
    }
}

#[test]
fn a_link_in_place_of_a_folder_is_refused() {
    let scene = Scene::new("link");
    let elsewhere = scene.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(scene.root.join("relay")).unwrap();
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(scene.at("claims"))
        .arg(&elsewhere)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    assert!(made.status.success(), "junction failed: {made:?}");
    assert_eq!(
        Folders::open(&scene.root.join("relay")).err(),
        Some(Fault::NotPlain)
    );
    assert_eq!(
        files::take(&scene.at("claims"), &scene.at("taken")),
        Err(Fault::NotPlain)
    );
    fs::remove_dir(scene.at("claims")).unwrap();
    assert!(Folders::open(&scene.root.join("relay")).is_ok());
    let missing = scene.root.join("no").join("relay");
    assert_eq!(Folders::open(&missing).err(), Some(Fault::NotFound));
}

#[test]
fn a_read_tells_its_faults_apart() {
    let scene = Scene::new("faults");
    let path = scene.root.join("file");
    let read = |limit| files::read(&path, limit, Sharing::Everyone);
    assert_eq!(read(10), Err(Fault::NotFound));
    fs::write(&path, b"0123456789").unwrap();
    assert_eq!(read(10).as_deref(), Ok(&b"0123456789"[..]));
    assert_eq!(read(9), Err(Fault::TooLarge));
    let alone = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(read(10), Err(Fault::Busy));
    drop(alone);
    // Somebody writes it: a reader that shares with all still reads, one that shares with readers alone does not.
    let writes = OpenOptions::new()
        .write(true)
        .share_mode(7)
        .open(&path)
        .unwrap();
    assert!(read(10).is_ok());
    assert_eq!(
        files::read(&path, 10, Sharing::ReadersOnly),
        Err(Fault::Busy)
    );
    drop(writes);
    assert_eq!(
        files::read(&scene.root, 10, Sharing::Everyone),
        Err(Fault::Refused)
    );
}

/// A watcher that starts again makes its request once more from what the core kept, and reads the files.
#[test]
fn the_traces_of_a_request_say_how_far_it_came() {
    let pair = Pair::new("traces");
    let relay = pair.relay();
    let id = nonce().unwrap();
    let again = || draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
    let watcher = Watcher::new(&pair.folders, &SystemClock);
    let waiting = watcher.publish(again(), Some(true), 5.0).unwrap();
    let created = waiting.request().created_at();
    let kept = again().publish(Some(true), created, 5.0).unwrap();
    assert_eq!(&kept, waiting.request());
    drop(waiting);
    let reservation = Reservation::new(digits(&marker(1)), CLAIMED);
    let look = |only| {
        aftermath(&traces::read(
            &pair.folders,
            &kept,
            reservation.as_ref(),
            only,
        ))
    };
    assert_eq!(look(true), Aftermath::StillInDrop);
    pair.handle_all(&relay);
    assert_eq!(look(true), Aftermath::Accepted);
    fs::remove_file(pair.scene.at("results").join(format!("{id}.json"))).unwrap();
    assert_eq!(look(true), Aftermath::Unclear);
}

/// Windows refused to give the request its name. What is then said is proved by the marker and not by the fault.
#[test]
fn a_request_that_got_no_name_is_ended_by_its_marker() {
    let pair = Pair::new("no-name");
    let relay = pair.relay();
    let id = nonce().unwrap();
    let place = pair.scene.at("requests_bound").join(format!("{id}.json"));
    fs::create_dir(&place).unwrap();
    let one = draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
    let end = Watcher::new(&pair.folders, &SystemClock).publish(one, Some(true), 5.0);
    assert_eq!(end.err(), Some(Outcome::Withdrawn));
    assert!(pair.scene.at("claims").join(&id).is_file());
    let left = pair.scene.names("requests_bound");
    assert!(left.iter().all(|name| !name.ends_with(".part")), "{left:?}");
    fs::remove_dir(&place).unwrap();
    assert_eq!(pair.send(&relay, 2).0, Outcome::Sent);
}

fn delete_as_python(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeleteFileW(name: *const u16) -> i32;
    }
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // The name ends with a zero and lives through the call.
    unsafe { DeleteFileW(name.as_ptr()) != 0 }
}

#[test]
fn a_restart_days_later_can_still_prove_a_refusal() {
    let pair = Pair::new("days");
    let relay = pair.relay();
    pair.ground.idle.store(false, Ordering::SeqCst);
    let id = nonce().unwrap();
    let again = || draft(&pair.folders, &pair.ground.home_key(), &id, &marker(1));
    let waiting = Watcher::new(&pair.folders, &SystemClock)
        .publish(again(), Some(true), 5.0)
        .unwrap();
    let created = waiting.request().created_at();
    let name = format!("{id}.json");
    let path = pair.scene.at("requests_bound").join(&name);
    let copy = fs::read(&path).unwrap();
    drop(waiting);
    pair.handle_all(&relay);
    let result = pair.scene.at("results").join(&name);
    let mut document: serde_json::Value =
        serde_json::from_slice(&fs::read(&result).unwrap()).unwrap();
    document["finished_at"] = (created + 432000.0).into();
    fs::write(&result, document.to_string()).unwrap();
    let claim = pair.scene.at("claims").join(&id);
    let saved = pair.scene.at("claims").join("saved");
    fs::rename(&claim, &saved).unwrap();
    fs::write(&claim, "").unwrap();
    let kept = again().publish(Some(true), created, 5.0).unwrap();
    let look = || aftermath(&traces::read(&pair.folders, &kept, None, true));
    assert_eq!(
        look(),
        Aftermath::Unclear,
        "a legacy claim could have replaced an older one"
    );
    fs::remove_file(&claim).unwrap();
    fs::rename(saved, claim).unwrap();
    assert!(matches!(look(), Aftermath::NotStarted(Outcome::Refused(_))));
    let clock = Moved::new(1);
    *clock.wall_by.lock().unwrap() = 432000.0;
    Relay::new(&pair.folders, &pair.ground, &clock, "0.1.4", &GO).clean_up();
    assert_eq!(look(), Aftermath::Unclear);
    // The older sidecar tries to unlink claims by age, even in a shared folder. Python asks Windows with DeleteFileW, which
    // refuses a read-only file. Rust's own `fs::remove_file` goes on to a second way that does not.
    assert!(!delete_as_python(&pair.scene.at("claims").join(&id)));
    pair.ground.idle.store(true, Ordering::SeqCst);
    fs::write(path, copy).unwrap();
    assert_eq!(
        relay.handle(&name),
        antigravity_io::relay::worker::Handled::EndedBefore
    );
    assert!(pair.scene.starts(&marker(1)).is_empty());
    assert_eq!(pair.send(&relay, 1).0, Outcome::Sent);
    assert_eq!(pair.scene.starts(&marker(1)).len(), 1);
}

#[test]
fn test_claims_leave_no_files_after_the_scene() {
    let scene = Scene::new("test-cleanup");
    let _folders = scene.folders();
    let claim = scene.at("claims").join(nonce().unwrap());
    files::make_marker(&claim);
    assert!(claim.metadata().unwrap().permissions().readonly());
    drop(scene);
    assert!(!claim.exists());
}

#[test]
fn one_of_two_takes_a_request_and_a_reader_is_in_nobodys_way() {
    let pair = Pair::new("take");
    let folder = &pair.scene.root.join("taking");
    fs::create_dir_all(folder).unwrap();
    let from = folder.join("request.json");
    for round in 0..300 {
        fs::write(&from, round.to_string()).unwrap();
        let both = std::sync::Barrier::new(2);
        let taken = std::thread::scope(|s| {
            [0, 1]
                .map(|who| {
                    let (from, both) = (&from, &both);
                    let to = folder.join(format!("{round}.{who}"));
                    s.spawn(move || {
                        both.wait();
                        files::take(from, &to).is_ok().then_some(to)
                    })
                })
                .map(|hand| hand.join().unwrap())
        });
        let [to] = taken.iter().flatten().collect::<Vec<_>>()[..] else {
            panic!("round {round}: {taken:?}")
        };
        assert_eq!(fs::read_to_string(to).unwrap(), round.to_string());
        assert!(!from.exists());
    }
    fs::write(&from, "read").unwrap();
    let reader = File::open(&from).unwrap();
    let to = folder.join("read");
    files::take(&from, &to).unwrap();
    drop(reader);
    // Nothing that stands there is replaced, and one that holds the file for its removal is waited for.
    fs::write(&from, "second").unwrap();
    assert!(files::take(&from, &to).is_err());
    assert_eq!(fs::read_to_string(&to).unwrap(), "read");
    let remover = OpenOptions::new()
        .access_mode(0x0001_0000)
        .share_mode(7)
        .open(&from)
        .unwrap();
    assert_eq!(files::take(&from, &folder.join("third")), Err(Fault::Busy));
    drop(remover);
}

#[test]
fn take_checks_the_open_handle_even_after_listing() {
    let scene = Scene::new("take-folder");
    let from = scene.root.join("folder");
    fs::create_dir(&from).unwrap();
    assert_eq!(
        files::take(&from, &scene.root.join("taken")),
        Err(Fault::NotPlain)
    );
    assert!(from.is_dir());
}

#[test]
fn take_skips_non_files_in_both_drops() {
    let pair = Pair::new("skip-folders");
    let relay = pair.relay();
    let folder = pair
        .scene
        .at("requests_bound")
        .join(format!("{}.json", nonce().unwrap()));
    fs::create_dir(&folder).unwrap();
    let other = pair
        .scene
        .at("requests")
        .join(format!("{}.json", nonce().unwrap()));
    fs::create_dir(&other).unwrap();
    assert_eq!(relay.look(), 0);
    assert!(folder.is_dir() && other.is_dir());
    assert!(pair.scene.names("claims").is_empty());
}

#[test]
fn take_renames_to_a_long_claim_path() {
    let scene = Scene::new("long-claim");
    let dir = scene
        .root
        .join("folder".repeat(25))
        .join("nested".repeat(18));
    fs::create_dir_all(&dir).unwrap();
    let from = dir.join("request");
    let to = dir.join("claim");
    assert!(to.to_str().unwrap().len() > 260);
    fs::write(&from, b"one").unwrap();
    files::take(&from, &to).unwrap();
    assert_eq!(fs::read(to).unwrap(), b"one");
    assert!(!from.exists());
}
