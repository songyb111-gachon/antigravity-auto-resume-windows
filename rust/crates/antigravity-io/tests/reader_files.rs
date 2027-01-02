//! The files as they really are: rows that stand in the write-ahead log alone, a writer in the middle of its work, one that
//! was ended, a half line, a held, damaged, foreign or huge file. One conversation's fault stays its own.
mod app;
mod world;
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::data::{Home, allowed};
use antigravity_io::files::Fault;
use antigravity_io::reader::Desktop;
use app::*;
use app_contract::error::Coverage;
use app_contract::evidence::{Check, Later, Look, Ownership};
use app_contract::ids::Time;
use app_contract::traits::{HistoryRequest, Reader};
use rusqlite::{Connection, OpenFlags};
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

fn look(app: &App, talk: &Talk) -> Look {
    let found = app
        .desktop()
        .scan(&scope(), Time::new(0.0).unwrap())
        .expect("a scan");
    assert_eq!(found.coverage, Coverage::Whole);
    let mut all = found.items.into_iter();
    all.find(|one| one.conversation == talk.conversation())
        .expect("named")
        .look
}
fn unread(app: &App, talk: &Talk) -> &'static str {
    match look(app, talk) {
        Look::Unread(fault) => fault.reason.as_str(),
        other => panic!("{other:?}"),
    }
}
fn check(app: &App, talk: &Talk) -> Check {
    app.desktop()
        .check(&[talk.request(NOW)])
        .remove(0)
        .expect("a look")
}
fn ready(check: &Check) -> bool {
    check.still_stopped().holds(|yes| *yes) && check.open_to(Ownership::Exact).holds(|yes| *yes)
}
/// Whether every other conversation is still read.
fn neighbour(app: &App) {
    assert!(matches!(look(app, &Talk::stopped(1)), Look::Failure(_)));
    assert!(ready(&check(app, &Talk::stopped(1))));
}
fn log(path: &Path) -> std::path::PathBuf {
    path.with_extension("db-wal")
}

#[test]
fn a_row_that_is_in_the_log_alone_is_seen() {
    let app = App::new("log");
    let mut talk = Talk::stopped(1);
    app.write(&talk);
    assert!(ready(&check(&app, &talk)));
    let before = talk.steps.len();
    talk.turn(EVENING + 60.0, "Again.", None);
    // The app still has it open, and nobody has moved the row out of the log.
    let writer = app.steps(&talk.id);
    app.put_steps(&writer, &talk.steps[before..]);
    let path = app.database(&talk.id);
    let bytes = |path: &Path| fs::read(path).unwrap();
    let kept = (bytes(&path), bytes(&log(&path)));
    assert!(!kept.1.is_empty());
    // A read of the file alone does not find it: this is what the reader must never do.
    let uri = format!(
        "file:///{}?immutable=1",
        path.display().to_string().replace('\\', "/")
    );
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI;
    let old = Connection::open_with_flags(uri, flags).unwrap();
    let count: i64 = old
        .query_row("SELECT COUNT(*) FROM steps", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 4);
    let mut stop = Talk::stopped(1);
    let said = check(&app, &stop);
    assert!(
        said.current.holds(|now| *now == event(&stop.id, 5)),
        "{said:?}"
    );
    assert!(!ready(&said));
    assert!(matches!(look(&app, &stop), Look::PassedOver(_)));
    // Reading changed neither.
    assert_eq!(kept, (bytes(&path), bytes(&log(&path))));
    // The same after the app was ended in the middle: its log is there, and nobody has it open.
    let other = App::new("ended");
    stop.steps = talk.steps.clone();
    other.put_summary(&other.summaries(), &Talk::stopped(1));
    other.put_lines(&stop, &Talk::stopped(1).steps);
    let ended = other.database(&stop.id);
    fs::write(&ended, &kept.0).unwrap();
    fs::write(log(&ended), &kept.1).unwrap();
    let said = check(&other, &Talk::stopped(1));
    assert!(
        said.current.holds(|now| *now == event(&stop.id, 5)),
        "{said:?}"
    );
    assert_eq!(kept, (bytes(&ended), bytes(&log(&ended))));
    drop(writer);
}

#[test]
fn a_writer_in_its_work_holds_nobody_up_and_is_not_seen_early() {
    let app = App::new("writer");
    let mut talk = Talk::stopped(1);
    app.write(&talk);
    talk.turn(EVENING + 60.0, "Again.", None);
    let writer = app.steps(&talk.id);
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    app.put_steps(&writer, &talk.steps[4..]);
    let begun = Instant::now();
    assert!(ready(&check(&app, &Talk::stopped(1))));
    assert!(begun.elapsed() < Duration::from_secs(10));
    writer.execute_batch("COMMIT").unwrap();
    assert!(!ready(&check(&app, &Talk::stopped(1))));
}

#[test]
fn a_database_that_cannot_be_read_costs_only_its_own_conversation() {
    let app = App::new("databases");
    app.write(&Talk::stopped(1));
    let made = |number: u32| {
        let talk = Talk::stopped(number);
        app.write(&talk);
        talk
    };
    // Held by a writer that lets nobody in.
    let held = made(2);
    let writer = app.steps(&held.id);
    writer
        .pragma_update(None, "locking_mode", "EXCLUSIVE")
        .unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE; COMMIT").unwrap();
    // The log and its index are held together, and SQLite waits for them.
    let why = unread(&app, &held);
    assert!(
        matches!(why, "held_by_another" | "windows_refused"),
        "{why}"
    );
    drop(writer);
    assert!(matches!(look(&app, &held), Look::Failure(_)));
    // Opened by somebody who shares it with nobody.
    let path = app.database(&held.id);
    let alone = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert_eq!(unread(&app, &held), "held_by_another");
    drop(alone);
    assert!(ready(&check(&app, &held)));
    let garbage = made(3);
    fs::write(app.database(&garbage.id), vec![7u8; 9000]).unwrap();
    let _ = fs::remove_file(log(&app.database(&garbage.id)));
    assert_eq!(unread(&app, &garbage), "damaged");
    let foreign = Talk::stopped(4);
    app.put_summary(&app.summaries(), &foreign);
    let open = App::writer(app.database(&foreign.id));
    open.execute_batch("CREATE TABLE steps (idx INTEGER PRIMARY KEY, step_type INTEGER)")
        .unwrap();
    assert_eq!(unread(&app, &foreign), "unknown_shape");
    // An empty file is a database without a table.
    let empty = Talk::stopped(5);
    app.put_summary(&app.summaries(), &empty);
    fs::write(app.database(&empty.id), "").unwrap();
    assert_eq!(unread(&app, &empty), "unknown_shape");
    // One index twice: which came first cannot be said.
    let twice = Talk::stopped(6);
    app.put_summary(&app.summaries(), &twice);
    app.put_lines(&twice, &twice.steps);
    let open = App::writer(app.database(&twice.id));
    open.execute_batch(
        "CREATE TABLE steps (idx INTEGER, step_type INTEGER, status INTEGER, step_payload BLOB, metadata BLOB)",
    )
    .unwrap();
    app.put_steps(&open, &twice.steps);
    app.put_steps(&open, &twice.steps[3..]);
    assert_eq!(unread(&app, &twice), "steps_have_no_order");
    assert!(!ready(&check(&app, &twice)));
    // A step that is no number.
    let odd = made(7);
    app.steps(&odd.id)
        .execute("UPDATE steps SET step_type = 'odd' WHERE idx = 1", [])
        .unwrap();
    assert_eq!(unread(&app, &odd), "damaged");
    // A folder in the place of the file.
    let folder = Talk::stopped(8);
    app.put_summary(&app.summaries(), &folder);
    fs::create_dir(app.database(&folder.id)).unwrap();
    unread(&app, &folder);
    neighbour(&app);
}

#[test]
fn a_table_without_the_later_column_is_read() {
    let app = App::new("older");
    let talk = Talk::stopped(1);
    app.write(&talk);
    // The payload has the times too, as an older version wrote them; without either the stop has its message's time
    // (`passed.stop_time`), for the core takes up none without a time.
    app.steps(&talk.id)
        .execute_batch("ALTER TABLE steps DROP COLUMN metadata")
        .unwrap();
    let Look::Failure(failure) = look(&app, &talk) else {
        panic!()
    };
    let occurrence = &failure.occurrence;
    assert!((occurrence.stopped_at()).holds(|at| *at == occurrence.identity_at()));
    assert!(ready(&check(&app, &talk)));
}

#[test]
fn a_transcript_that_is_not_whole_answers_nothing() {
    let app = App::new("transcripts");
    app.write(&Talk::stopped(1));
    let made = |number: u32| {
        let talk = Talk::stopped(number);
        app.write(&talk);
        talk
    };
    // The app is in the middle of a line.
    let half = made(2);
    app.append(&half.id, br#"{"type":"USER_INPUT","source":"USER_EXP"#);
    assert_eq!(unread(&app, &half), "transcript_incomplete");
    let said = check(&app, &half);
    assert_eq!(
        said.later.why_unknown().unwrap().as_str(),
        "transcript_incomplete"
    );
    // An empty line is none.
    let blank = made(3);
    app.append(&blank.id, b"\n  \n");
    assert!(ready(&check(&app, &blank)));
    let none = made(4);
    fs::remove_file(app.transcript(&none.id)).unwrap();
    assert_eq!(unread(&app, &none), "no_transcript");
    assert!(!ready(&check(&app, &none)));
    let held = made(5);
    let alone = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(app.transcript(&held.id))
        .unwrap();
    assert_eq!(unread(&app, &held), "held_by_another");
    drop(alone);
    // Held by the app for writing, as it always is.
    let app_has = OpenOptions::new()
        .append(true)
        .open(app.transcript(&held.id))
        .unwrap();
    assert!(ready(&check(&app, &held)));
    drop(app_has);
    // A long one is read whole; one that is longer than what is read is not read in part.
    let long = made(6);
    let step = r#"{"type":"TOOL","step_index":4,"content":""#;
    app.append(
        &long.id,
        format!("{step}{}\"}}\n", "x".repeat(20 << 20)).as_bytes(),
    );
    assert!(ready(&check(&app, &long)));
    let step = r#"{"type":"TOOL","step_index":5,"content":""#;
    app.append(
        &long.id,
        format!("{step}{}\"}}\n", "x".repeat(13 << 20)).as_bytes(),
    );
    assert_eq!(unread(&app, &long), "too_large_to_read");
    assert!(!ready(&check(&app, &long)));
    neighbour(&app);
}

#[test]
fn what_is_never_opened_is_refused_by_its_name_and_by_where_it_leads() {
    let app = App::new("guard");
    assert_eq!(
        allowed(&app.home().join("oauth_creds.json")).unwrap_err(),
        Fault::Forbidden
    );
    assert_eq!(
        allowed(&app.home().join("..").join("x")).unwrap_err(),
        Fault::Forbidden
    );
    // A harmless name that leads to one that is not.
    let secret = app.home().join("tokens");
    fs::create_dir(&secret).unwrap();
    let talk = Talk::stopped(1);
    app.write(&talk);
    let brain = app.home().join("brain").join(talk.id.as_str());
    fs::rename(&brain, secret.join("real")).unwrap();
    use std::os::windows::process::CommandExt;
    let link = std::process::Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(&brain)
        .arg(secret.join("real"))
        .output()
        .unwrap();
    assert!(link.status.success(), "junction failed: {link:?}");
    assert_eq!(unread(&app, &talk), "never_opened");
    fs::remove_dir(&brain).unwrap();
    // A plain one is opened, also by its short or other-case name.
    let shouted = app.home().display().to_string().to_uppercase();
    assert!(Home::open(Path::new(&shouted)).is_ok());
    assert_eq!(
        Home::open(&app.home().join("nowhere")).unwrap_err(),
        Fault::NotFound
    );
    let file = app.home().join("conversation_summaries.db");
    assert_eq!(Home::open(&file).unwrap_err(), Fault::NotPlain);
}

#[test]
fn a_missing_list_or_folder_is_a_fault_and_no_empty_answer() {
    let app = App::new("missing");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let folder = app.home().join("conversations");
    fs::rename(&folder, app.home().join("away")).unwrap();
    assert_eq!(unread(&app, &talk), "not_there");
    fs::rename(app.home().join("away"), &folder).unwrap();
    assert!(ready(&check(&app, &talk)));
    let list = app.home().join("conversation_summaries.db");
    for end in ["db", "db-wal", "db-shm"] {
        let _ = fs::remove_file(list.with_extension(end));
    }
    let desktop = app.desktop();
    assert!(desktop.scan(&scope(), Time::new(0.0).unwrap()).is_err());
    assert!(desktop.list(&scope()).is_err() && desktop.check(&[talk.request(NOW)])[0].is_err());
    assert!(desktop.discover().unwrap().items.is_empty());
}

/// Antigravity makes the list with the first conversation. Beside a conversation's own file its absence is still a fault.
#[test]
fn a_data_folder_before_its_first_conversation_is_read_as_empty() {
    let app = App::new("first");
    for end in ["db", "db-wal", "db-shm"] {
        let _ = fs::remove_file(
            app.home()
                .join("conversation_summaries")
                .with_extension(end),
        );
    }
    let empty = || {
        let desktop = app.desktop();
        let seen = desktop.scan(&scope(), Time::new(0.0).unwrap())?;
        let listed = desktop.list(&scope())?;
        assert_eq!(seen.coverage, Coverage::Whole);
        assert_eq!(listed.coverage, Coverage::Whole);
        Ok::<_, app_contract::error::ReadFault>(seen.items.is_empty() && listed.items.is_empty())
    };
    assert_eq!(empty(), Ok(true));
    let folder = app.home().join("conversations");
    fs::remove_dir(&folder).unwrap();
    assert_eq!(empty(), Ok(true));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("0a1b2c3d-0001-4000-8000-000000000001.db"), b"").unwrap();
    assert!(empty().is_err());
}

#[test]
fn more_conversations_than_are_read_are_said_to_be_there() {
    let app = App::new("many");
    let open = app.summaries();
    let query = "WITH RECURSIVE n(i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < ?1) INSERT INTO conversation_summaries
        (conversation_id, nesting_depth, killed) SELECT printf('0a1b2c3d-0001-4000-8000-%012x', i), 0, 0 FROM n";
    open.execute(query, [20_000]).unwrap();
    let found = app.desktop().list(&scope()).unwrap();
    assert_eq!(found.items.len(), 20_000);
    assert_eq!(
        found.coverage.clone(),
        Coverage::Partial(app_contract::error::Reason::new("more_conversations"))
    );
    open.execute(
        "DELETE FROM conversation_summaries WHERE conversation_id LIKE '%4e20'",
        [],
    )
    .unwrap();
    assert_eq!(
        app.desktop().list(&scope()).unwrap().coverage,
        Coverage::Whole
    );
}

/// Files that never come to rest: what was seen in them is told, and that nothing came after the stop is not.
#[test]
fn a_conversation_that_changes_all_the_time_is_never_said_to_stand() {
    let app = App::new("restless");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let done = AtomicU64::new(0);
    let mut changed = 0;
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let open = app.steps(&talk.id);
            // Another value each time: SQLite writes nothing where nothing changes.
            while done.load(Ordering::SeqCst) == 0 {
                open.execute("UPDATE steps SET has_subtrajectory = COALESCE(has_subtrajectory, 0) + 1 WHERE idx = 0", [])
                    .unwrap();
            }
        });
        let begun = Instant::now();
        while changed == 0 && begun.elapsed() < Duration::from_secs(60) {
            let said = check(&app, &talk);
            let why = said.later.why_unknown().map(|why| why.as_str());
            changed += u32::from(why == Some("changed_while_read"));
        }
        done.store(1, Ordering::SeqCst);
    });
    assert!(changed > 0);
    assert!(ready(&check(&app, &talk)));
}

/// The app writes all the time: first the database, then the transcript, then its list. Whatever the reader finds in between,
/// a stop never stands once something later was committed before the look began.
#[test]
fn a_look_during_the_apps_own_writing_never_misses_what_was_committed() {
    let app = App::new("busy");
    let home = app.home();
    // No relay runs: the conversations are nobody's, which leaves the question of what came later alone.
    fs::remove_file(app.scene.at("heartbeat.json")).unwrap();
    let committed = AtomicU64::new(0);
    let done = AtomicU64::new(0);
    let looks = AtomicU64::new(0);
    let (mut stood, mut over, mut open) = (0, 0, 0);
    let begun = Instant::now();
    std::thread::scope(|threads| {
        threads.spawn(|| {
            for number in 1..=40u32 {
                let mut talk = Talk::stopped(number);
                app.write(&talk);
                committed.store(u64::from(number) * 2, Ordering::SeqCst);
                // Every other time a whole look falls between the two, and else the second write falls into a look.
                let (seen, since) = (looks.load(Ordering::SeqCst), Instant::now());
                std::thread::sleep(Duration::from_millis(u64::from(number) * 7 % 40));
                while number % 2 == 0
                    && looks.load(Ordering::SeqCst) < seen + 2
                    && since.elapsed() < Duration::from_secs(5)
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                talk.turn(EVENING + 60.0, "Again.", None);
                app.put_steps(&app.steps(&talk.id), &talk.steps[4..]);
                committed.store(u64::from(number) * 2 + 1, Ordering::SeqCst);
                app.put_lines(&talk, &talk.steps[4..]);
                app.put_summary(&app.summaries(), &talk);
            }
            done.store(1, Ordering::SeqCst);
        });
        // A clock of its own: the reader waits between its looks here.
        let clock = SystemClock;
        while done.load(Ordering::SeqCst) == 0 && begun.elapsed() < Duration::from_secs(240) {
            let before = committed.load(Ordering::SeqCst);
            if before == 0 {
                continue;
            }
            let desktop = Desktop::new(scope(), Home::open(&home).unwrap(), &clock)
                .with_relay(app.scene.folders());
            let talk = Talk::stopped((before / 2) as u32);
            let said = desktop.check(&[talk.request(clock.wall())]).remove(0);
            looks.fetch_add(1, Ordering::SeqCst);
            let Ok(said) = said else { continue };
            let stands = said.still_stopped();
            if stands.holds(|yes| *yes) {
                assert_eq!(before % 2, 0, "{before} {said:?}");
                assert!(said.later.holds(|later| *later == Later::Nothing));
                stood += 1;
            } else if stands.holds(|yes| !yes) {
                over += 1;
            } else {
                open += 1;
            }
            let history = desktop.history(&HistoryRequest {
                proof: None,
                conversation: talk.conversation(),
                after: anchor(&talk.id, 3),
                outcome_of: None,
            });
            if before % 2 == 1
                && let Ok(history) = history
                && history.messages.coverage == Coverage::Whole
            {
                assert_eq!(history.messages.items.len(), 1);
            }
        }
    });
    println!("stood {stood}, over {over}, open {open}");
    assert!(done.load(Ordering::SeqCst) == 1 && stood > 0);
}
