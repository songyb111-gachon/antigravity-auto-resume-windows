//! `agy usage` beside the looks: never waited for, tried a second time, and never leaned on once it is old.
use super::locks_and_activity::{MoveClock, open_cli};
use super::*;
use antigravity_cli::{Glance, QuotaReader};
use std::sync::Arc;

const SOON: Duration = Duration::from_millis(50);

fn calls(root: &Path) -> usize {
    fs::read(root.join("calls")).map_or(0, |all| all.len())
}
fn mode(root: &Path, mode: &str) {
    fs::write(root.join("mode"), mode).unwrap();
}
fn settled(reader: &QuotaReader) {
    wait_for(|| !reader.newest().refreshing);
}
fn gemini() -> QuotaKey {
    QuotaKey {
        pool: PoolId::lit("gemini"),
        owner: Answer::of(None, "not_said"),
    }
}

#[test]
fn a_look_never_waits_for_a_reading() {
    let a = setup("pause", false);
    let root = &a.scene.root;
    let clock = MoveClock::new(NOW);
    let reader = QuotaReader::new(Arc::new(fake(root)), &clock);
    assert!(!reader.newest().refreshing);
    let first = reader.read(None);
    assert!(first.reading.is_none() && first.refreshing && first.trouble.is_none());
    wait_for(|| calls(root) == 1);
    assert!(reader.read(None).refreshing);
    fs::write(root.join("resume"), []).unwrap();
    settled(&reader);
    assert_eq!(calls(root), 1, "never two at once");

    clock.set(NOW + 300.0);
    let live = reader.read(None);
    assert!(!live.refreshing);
    assert_eq!(live.reading.unwrap().age, Some(300.0));
    // Asked for a younger one, the held one is told with its age while the next is taken.
    let live = reader.read(Some(60.0));
    assert!(live.refreshing);
    assert_eq!(live.reading.unwrap().age, Some(300.0));
    settled(&reader);
    assert_eq!(calls(root), 2);
    assert_eq!(reader.newest().reading.unwrap().age, Some(0.0));
    clock.set(NOW + 1500.0);
    assert!(reader.newest().reading.is_some());
    clock.set(NOW + 1501.0);
    assert!(reader.newest().reading.is_none(), "too old to show");
    clock.set(NOW);
    assert!(reader.newest().reading.is_none(), "from the future");
}

/// A wait that began after the held reading needs another one, and that one starts at once.
#[test]
fn a_wait_needs_a_reading_from_after_it_began() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let clock = MoveClock::new(NOW);
    let reader = QuotaReader::new(Arc::new(fake(root)), &clock);
    reader.read(None);
    settled(&reader);
    clock.set(NOW + 60.0);
    let (since, now) = (Some(time(NOW + 30.0)), time(NOW + 60.0));
    assert!(!reader.read_since(Some(time(NOW))).refreshing);
    let seen = reader.read_since(since);
    assert!(seen.refreshing);
    let why = |since| seen.fresh(now, since).0.pools().gemini.reason;
    assert_eq!(why(since), QuotaReason::AgyReadingPending);
    assert_ne!(why(None), QuotaReason::AgyReadingPending);
    settled(&reader);
    assert_eq!(calls(root), 2);
    let seen = reader.read_since(since);
    assert!(!seen.refreshing);
    let (reading, at) = seen.fresh(now, since);
    assert_ne!(
        reading.pools().gemini.reason,
        QuotaReason::AgyReadingPending
    );
    assert_eq!(at, now);
}

#[test]
fn a_failed_reading_is_tried_once_more_and_says_why() {
    let a = setup("exit", false);
    let root = &a.scene.root;
    let clock = MoveClock::new(NOW);
    let program = Arc::new(fake(root));
    let reader = QuotaReader::new(Arc::clone(&program), &clock).with_second_try(SOON);
    reader.read(None);
    settled(&reader);
    assert_eq!(calls(root), 2);
    let seen = reader.newest();
    assert_eq!(seen.trouble.unwrap().reason, QuotaReason::AgyFailed);

    // Two in a row: nothing is asked for 300 seconds, and a new watcher knows why.
    mode(root, "normal");
    clock.set(NOW + 200.0);
    let next = QuotaReader::new(program, &clock).with_second_try(SOON);
    next.read(None);
    settled(&next);
    assert_eq!(calls(root), 2);
    let seen = next.newest();
    assert_eq!(seen.trouble.unwrap().reason, QuotaReason::AgyFailed);
    let (reading, _) = seen.fresh(time(NOW + 200.0), None);
    assert_eq!(reading.pools().gemini.reason, QuotaReason::AgyFailed);

    clock.set(NOW + 400.0);
    next.read(None);
    settled(&next);
    let seen = next.newest();
    assert_eq!(calls(root), 3);
    assert!(seen.trouble.is_none() && seen.reading.is_some(), "{seen:?}");

    // Failures long ago are not in a row with a new one.
    fs::write(root.join("product/usage.guard"), {
        let mut old = (NOW + 1000.0).to_le_bytes().to_vec();
        old.extend([9, 1]);
        old
    })
    .unwrap();
    mode(root, "exit");
    clock.set(NOW + 9000.0);
    next.read(None);
    settled(&next);
    assert_eq!(calls(root), 5);

    // One that comes right the second time leaves no trouble.
    let b = setup("exit", false);
    let root = &b.scene.root;
    let clock = MoveClock::new(NOW);
    let reader =
        QuotaReader::new(Arc::new(fake(root)), &clock).with_second_try(Duration::from_secs(2));
    reader.read(None);
    wait_for(|| reader.newest().trouble.is_some());
    assert!(reader.newest().refreshing);
    mode(root, "normal");
    settled(&reader);
    // The second reading is as old as it is, counted from the first.
    clock.set(NOW + 60.0);
    let seen = reader.newest();
    assert!(seen.trouble.is_none() && seen.reading.is_some(), "{seen:?}");
    assert_eq!(calls(root), 2);
}

#[test]
fn one_failure_holds_for_a_minute() {
    let a = setup("exit", false);
    let root = &a.scene.root;
    let p = fake(root);
    let limit = Duration::from_secs(30);
    let ask = |at: f64| {
        let reading = p.ask(time(at), limit);
        reading.pools().gemini.available
    };
    assert_eq!(ask(NOW), None);
    mode(root, "normal");
    assert_eq!(ask(NOW + 55.0), None);
    assert_eq!(calls(root), 1);
    assert_eq!(ask(NOW + 95.0), Some(true));
}

#[test]
fn no_send_leans_on_an_old_reading() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    let clock = MoveClock::new(NOW - 400.0);
    let program = Arc::new(fake(root));
    let reader = QuotaReader::new(Arc::clone(&program), &clock).with_second_try(SOON);
    let cli = open_cli(&program, &clock, &|_| true).with_quota_reader(&reader);
    let live = |cli: &Cli| cli.usage(cli.scope(), &gemini()).unwrap().live;
    assert_eq!(
        live(&cli).why_unknown().unwrap().as_str(),
        "refresh_pending"
    );
    settled(&reader);
    assert!(live(&cli).holds(|live| live.read_at == time(NOW - 400.0)));

    clock.set(NOW);
    mode(root, "empty");
    assert_eq!(reader.newest().reading.unwrap().age, Some(400.0));
    assert!(live(&cli).why_unknown().is_some(), "shown, and not used");
    settled(&reader);
    assert!(prepare(&cli).is_none(), "asked anew, it is used up");
    assert!(!root.join("starts").exists());
}

/// The limit's own reset has passed and the last reading is ten minutes old: where it said that nothing is left, that holds
/// until the next one, as in Python. One that failed after it says nothing any more.
#[test]
fn an_old_reading_that_says_empty_still_holds() {
    let a = setup("empty", false);
    let root = &a.scene.root;
    let clock = MoveClock::new(NOW);
    let reader = QuotaReader::new(Arc::new(fake(root)), &clock).with_second_try(SOON);
    let left = |seen: &Glance, at: f64, since: Option<Time>| {
        let (reading, _) = seen.fresh(time(at), since);
        let pools = reading.pools();
        (pools.gemini.available, pools.claude_gpt.available)
    };
    reader.read(None);
    settled(&reader);
    assert_eq!(left(&reader.newest(), NOW, None).0, Some(false));
    mode(root, "exit");
    clock.set(NOW + 600.0);
    let seen = reader.read(None);
    assert!(seen.refreshing);
    assert_eq!(left(&seen, NOW + 600.0, None).0, Some(false));
    assert_ne!(left(&seen, NOW + 600.0, None).1, Some(true));
    assert_eq!(left(&seen, NOW + 600.0, Some(time(NOW + 500.0))).0, None);
    settled(&reader);
    let seen = reader.newest();
    assert!(seen.reading.is_some() && seen.trouble.is_some(), "{seen:?}");
    assert_eq!(left(&seen, NOW + 600.0, None).0, None);
}

#[test]
fn a_busy_pc_gets_its_reading() {
    let a = setup("busy", false);
    let p = fake(&a.scene.root);
    let reading = p.ask(time(NOW), antigravity_cli::USAGE_LIMIT);
    assert_eq!(reading.pools().gemini.available, Some(true));
}
