//! What tests/test_failure_seen.py and test_motion_time_flows.py held of the C# window's data (ledger LED4).
use super::{
    tests::{golden, good},
    *,
};

const FAILED: &str = r#"{"ok":true,"status":{"enabled":true,"failure_unseen":true}}"#;

#[test]
fn the_settings_page_still_reads_whether_a_failure_is_unseen_and_seen_reads_again() {
    let commands = |d: &mut Data| d.drain().into_iter().map(|(r, _)| r).collect::<Vec<_>>();
    let mut d = Data::new();
    d.drain();
    d.complete(Read::Dashboard, golden("dashboard"), 0);
    d.show("settings", 0);
    d.drain();
    assert_eq!(d.unseen, (false, false));
    d.complete(Read::Failure, good(FAILED), 1);
    assert_eq!(d.unseen, (true, false), "read without the Dashboard's rows");
    // Acknowledged: Settings asks for the failure again, a page with rows reads them again.
    d.complete(Read::Seen, good(r#"{"ok":true}"#), 2);
    assert_eq!(commands(&mut d), [Read::Failure]);
    d.complete(Read::Failure, good(FAILED), 3);
    d.show("overview", 4);
    d.complete(Read::Dashboard, golden("dashboard"), 5);
    d.drain();
    d.complete(Read::Seen, good(r#"{"ok":true}"#), 6);
    assert_eq!(commands(&mut d), [Read::Dashboard]);
}

#[test]
fn the_frames_clock_is_now_in_a_picture() {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.complete(Read::Dashboard, golden("dashboard"), 0);
    let before = d.snapshot_revision;
    d.frame_time(1800000000.);
    assert_eq!(
        d.snapshot_revision, before,
        "the same moment changes nothing"
    );
    d.frame_time(1800000007.);
    assert_eq!(d.now, 1800000007.);
    assert_eq!(d.snapshot_revision, before + 1, "the pages write again");
    assert!(d.status.is_some(), "the recorded answer is applied again");
}
