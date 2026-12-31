use car_config::logbook::{Clock, Logbook, MAX_BYTES};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;

struct Fixed;

#[test]
fn a_cr_terminated_log_entry_does_not_leak_into_the_last_line() {
    let file =
        std::env::temp_dir().join(format!("car-v0629-hunt-plat-tail-{}", std::process::id()));
    {
        use std::io::Write;
        File::create_new(&file)
            .unwrap()
            .write_all(b"first\r\nsecond\rthird\r\n")
            .unwrap();
    }
    let lines = car_config::logbook::tail(&file, 1);
    fs::remove_file(file).unwrap();
    assert_eq!(lines, ["third"]);
}

#[test]
fn every_line_end_python_reads_ends_a_line_of_the_tail() {
    let file =
        std::env::temp_dir().join(format!("car-v0629-hunt-plat-ends-{}", std::process::id()));
    let tail = |bytes: &[u8], count: i64| {
        fs::write(&file, bytes).unwrap();
        car_config::logbook::tail(&file, count)
    };
    // As `deque(open(path), maxlen=count)` answers each: a CR last, CRs alone, a blank line of a CR before a CRLF.
    assert_eq!(tail(b"one\rtwo\r", 1), ["two"]);
    assert_eq!(tail(b"one\rtwo\rthree", 2), ["two", "three"]);
    assert_eq!(tail(b"one\r\r\ntwo", 3), ["one", "", "two"]);
    assert_eq!(tail(b"one\n\rtwo\n", 9), ["one", "", "two"]);
    fs::remove_file(file).unwrap();
}

impl Clock for Fixed {
    fn now(&self) -> f64 {
        0.0
    }

    fn utc_offset(&self, _: i64) -> Option<i32> {
        Some(0)
    }
}

#[test]
fn a_busy_second_backup_preserves_the_first_backup() {
    let dir = std::env::temp_dir().join(format!("car-v0629-hunt-plat-log-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let log = dir.join("watch.log");
    let first = dir.join("watch.log.1");
    let second = dir.join("watch.log.2");
    File::create(&log).unwrap().set_len(MAX_BYTES).unwrap();
    fs::write(&first, b"recent history").unwrap();
    fs::write(&second, b"older history").unwrap();
    {
        // A reader allows reads and writes but keeps Windows from moving or deleting .2.
        let _reader = OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&second)
            .unwrap();
        Logbook::open(log.to_str().unwrap(), "", &[]).info("next", &Fixed);
    }
    let saved = fs::metadata(&first).map(|m| m.len()).ok();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(saved, Some(b"recent history".len() as u64));
}

/// Three lines written while one file of a full set is held, then one more when it is let go: what is lost is the
/// oldest backup alone, as any rollover loses it, and every line is in a file.
#[test]
fn a_held_file_costs_the_oldest_backup_and_no_more() {
    for held in 0..=5 {
        let dir = std::env::temp_dir().join(format!(
            "car-v0629-hunt-plat-held-{held}-{}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let log = dir.join("watch.log");
        let place = |i: usize| match i {
            0 => log.clone(),
            i => dir.join(format!("watch.log.{i}")),
        };
        File::create(&log).unwrap().set_len(MAX_BYTES).unwrap();
        for i in 1..=5 {
            fs::write(place(i), format!("backup {i}")).unwrap();
        }
        let book = Logbook::open(log.to_str().unwrap(), "", &[]);
        {
            let _reader = OpenOptions::new()
                .read(true)
                .share_mode(3)
                .open(place(held))
                .unwrap();
            for line in ["first", "second", "third"] {
                book.info(line, &Fixed);
            }
        }
        book.info("fourth", &Fixed);
        drop(book);
        let files: Vec<String> = (0..=5)
            .filter_map(|i| fs::read(place(i)).ok())
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect();
        fs::remove_dir_all(&dir).unwrap();
        for i in 1..=4 {
            assert!(files.contains(&format!("backup {i}")), "{held}: backup {i}");
        }
        for line in ["first", "second", "third", "fourth"] {
            assert_eq!(
                files.iter().filter(|text| text.contains(line)).count(),
                1,
                "{held}: {line}"
            );
        }
        assert!(
            files[0].ends_with("fourth\r\n") && files[0].len() < 200,
            "{held}"
        );
    }
}

/// Hold the first rotation immediately before .4 moves. A competing handler must not
/// move the same files, even if .2 keeps the first rotation from finishing.
#[test]
fn only_one_handler_moves_the_backups() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static MOVES: AtomicUsize = AtomicUsize::new(0);
    fn competing(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        MOVES.fetch_add(1, Ordering::SeqCst);
        fs::rename(from, to)
    }
    fn first(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        if from.ends_with("watch.log.4") {
            let path = from.with_extension("");
            Logbook::open(path.to_str().unwrap(), "", &[])
                .with_rename(competing)
                .info("competing", &Fixed);
        }
        fs::rename(from, to)
    }
    let dir = std::env::temp_dir().join(format!("car-v0629-left-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("watch.log");
    File::create(&path).unwrap().set_len(MAX_BYTES).unwrap();
    for i in 1..=5 {
        fs::write(dir.join(format!("watch.log.{i}")), format!("backup {i}")).unwrap();
    }
    let held = OpenOptions::new()
        .read(true)
        .share_mode(3)
        .open(dir.join("watch.log.2"))
        .unwrap();
    Logbook::open(path.to_str().unwrap(), "", &[])
        .with_rename(first)
        .info("first", &Fixed);
    drop(held);
    let lines = fs::read_to_string(path).unwrap();
    let oldest = fs::read_to_string(dir.join("watch.log.5")).unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert_eq!(MOVES.load(Ordering::SeqCst), 0);
    assert_eq!(oldest, "backup 4");
    assert!(lines.contains("first") && lines.contains("competing"));
}

#[test]
fn history_warning_reports_a_failed_append() {
    use car_machine::json::Value;
    let path = std::env::temp_dir().join(format!("car-v0629-leng3-log-{}", std::process::id()));
    let held = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let mut book = Logbook::open(path.to_str().unwrap(), "", &[]);
    let mut warn = || {
        book.log(
            &Value::Null,
            &Value::from("reconciliation_unavailable"),
            &Value::Null,
            &Fixed,
        )
    };
    let first = warn();
    drop(held);
    let second = warn();
    drop(book);
    let lines = fs::read_to_string(&path).unwrap();
    fs::remove_file(path).unwrap();
    assert!(first.is_err());
    assert!(second.is_ok());
    assert_eq!(lines.lines().count(), 1);
}
