use super::*;

fn failures(source: &LocalSource) -> Result<Vec<Map>> {
    source.latest_failures(&Value::from(1700000000), &BTreeSet::new(), false, false)
}
fn files(home: &Home, n: usize) -> Vec<String> {
    (0..n)
        .map(|i| {
            let id = format!("1a1b2c3d-0001-7000-8000-{i:012x}");
            let file = home.session(&id);
            std::fs::File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1699999999 + i as u64))
                .unwrap();
            id
        })
        .collect()
}
#[test]
fn no_listing_even_after_three_pages_would_have_fit() {
    let (home, source, fake) = ready();
    home.conversation();
    let ids = files(&home, 46);
    wait(&fake, || failures(&source));
    assert!(failures(&source).is_err());
    assert!(failures(&source).is_err());
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert_eq!(ids.len(), 46);
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn no_invented_identity_even_for_a_visible_failure() {
    let (home, source, fake) = ready();
    home.eligible();
    files(&home, 45);
    fake.failed_last.store(true, Relaxed);
    wait(&fake, || failures(&source));
    assert!(failures(&source).is_err());
    assert!(failures(&source).is_err());
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn a_recovered_helper_cannot_answer_a_global_scan() {
    let (home, source, fake) = ready();
    home.conversation();
    files(&home, 25);
    wait(&fake, || failures(&source));
    assert!(failures(&source).is_err());
    fake.refuse.store(true, Relaxed);
    assert!(failures(&source).is_err());
    fake.refuse.store(false, Relaxed);
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn passed_and_stalls_both_require_the_file() {
    let (home, source, fake) = ready();
    home.conversation();
    files(&home, 25);
    wait(&fake, || failures(&source));
    let passed = || {
        source.passed_over(
            &Value::from(1700000020),
            &Value::from(1700000000),
            false,
            &BTreeSet::new(),
            None,
            None,
        )
    };
    assert!(passed().is_err());
    let stalled = source.stalled_turns(
        &Value::from(1700000020),
        &Value::from(300),
        &Value::from(1700000500),
    );
    assert!(stalled.is_err(), "no documented item times");
    assert_eq!(passed(), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn a_missing_state_file_with_rollouts_cannot_switch() {
    let (home, source, fake) = ready();
    home.session(ID);
    wait(&fake, || source.thread_row(ID));
    assert_eq!(
        source.thread_row(ID).unwrap_err(),
        LocalSource::unsupported("state")
    );
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn activity_with_old_requested_ids_never_claims_an_idle_partial() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("thread_history",&format!("{HISTORY}; CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)"));
    let ids = files(&home, 25);
    let check = || {
        source
            .activity(
                &ids[..1],
                &Value::from(1700000024),
                &Value::from(24),
                &Value::from(1700000000),
            )
            .unwrap()
    };
    for t in [0, 30, 60] {
        fake.now.store(t, Relaxed);
        assert_eq!(check()["queued"], Value::Null);
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn a_narrower_window_never_asks_about_expired_files() {
    let (home, source, fake) = ready();
    home.conversation();
    let ids = files(&home, 30);
    wait(&fake, || failures(&source));
    assert!(failures(&source).is_err());
    assert_eq!(ids.len(), 30);
    assert_eq!(
        source.latest_failures(&Value::from(1700000020), &BTreeSet::new(), false, false),
        Err(LocalSource::unsupported("history"))
    );
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn a_split_before_the_window_cannot_authorize_a_listing() {
    let (home, source, fake) = ready();
    home.conversation();
    home.session(ID);
    let old = home.session(&format!("{ID}_{PERSON}"));
    std::fs::File::options()
        .write(true)
        .open(old)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1600000000))
        .unwrap();
    wait(&fake, || failures(&source));
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}
#[test]
fn even_a_short_queue_since_boot_is_unknown() {
    let (home, source, fake) = ready();
    home.conversation();
    home.make("thread_history",&format!("{HISTORY}; CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)"));
    files(&home, 9);
    for t in [0, 30, 60] {
        fake.now.store(t, Relaxed);
        let result = source
            .activity(
                &[],
                &Value::from(1700000024),
                &Value::from(24),
                &Value::from(1700000005),
            )
            .unwrap();
        assert_eq!(result["queued"], Value::Null);
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn widening_a_window_never_returns_a_partial_answer() {
    let (home, source, fake) = ready();
    home.eligible();
    for i in 0..30 {
        home.session(&format!("1a1b2c3d-0001-7000-8000-{i:012x}"));
    }
    let file = home.session(ID);
    std::fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(2000000000))
        .unwrap();
    fake.failed_last.store(true, Relaxed);
    wait(&fake, || failures(&source));
    let narrow =
        || source.latest_failures(&Value::from(1700000002), &BTreeSet::new(), false, false);
    assert!(narrow().is_err());
    // All candidate files remain in both windows, but the SQL now covers more turns.
    assert!(failures(&source).is_err());
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn unavailable_file_scope_keeps_the_original_refusal() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || failures(&source));
    assert_eq!(failures(&source), Err(LocalSource::unsupported("history")));
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn missing_item_times_cannot_trigger_any_page() {
    let (home, source, fake) = ready();
    home.conversation();
    files(&home, 26);
    wait(&fake, || failures(&source));
    for _ in 0..2 {
        assert!(
            source
                .stalled_turns(
                    &Value::from(1700000000),
                    &Value::from(300),
                    &Value::from(1700000500)
                )
                .is_err()
        );
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}

#[test]
fn power_cannot_assume_a_quiet_history() {
    let (home, source, fake) = ready();
    home.eligible();
    home.make("queue", QUEUE);
    wait(&fake, || failures(&source));
    for _ in 0..3 {
        let result = source
            .activity(
                &[],
                &Value::from(1700000024),
                &Value::from(24),
                &Value::from(1700000005),
            )
            .unwrap();
        assert_eq!(result["history"], Value::Null);
        assert_eq!(result["running"], Value::Null);
    }
    assert!(fake.calls.lock().unwrap().is_empty());
}
