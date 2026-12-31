use super::*;

#[test]
fn one_home_shares_twenty_seconds_across_conversations() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || source.foreign_queued(ID, &marker()));
    source.begin_documented_look(false);
    assert_eq!(source.foreign_queued(ID, &marker()), Ok(1));
    fake.now.store(79, Relaxed);
    assert_eq!(source.foreign_queued(PERSON, &marker()), Ok(0));
    fake.now.store(80, Relaxed);
    assert!(source.foreign_queued(FAILED, &marker()).is_err());
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    assert_eq!(source.documented_service(), (Some(PERSON.into()), true));
    fake.now.store(120, Relaxed);
    source.begin_documented_look(false);
    assert_eq!(source.documented_service(), (Some(PERSON.into()), false));
    assert_eq!(source.foreign_queued(FAILED, &marker()), Ok(0));
    home.make("queue", QUEUE);
    assert_eq!(source.foreign_queued(FAILED, &marker()), Ok(0));
    assert_eq!(
        source.documented_service(),
        (None, false),
        "repair restores ordinary order"
    );
}

#[test]
fn replacing_the_engine_keeps_two_observations_of_the_same_break() {
    let (home, source, fake) = ready();
    home.conversation();
    let mut breaks = crate::source::BreakHistory::default();
    let source = source.with_break_history(&mut breaks);
    for at in [0, 30] {
        fake.now.store(at, Relaxed);
        source.begin_documented_look(false);
        assert!(source.foreign_queued(ID, &marker()).is_err());
    }
    let replacement = source
        .clone()
        .with_documented(Some(fake.clone()))
        .with_break_history(&mut breaks);
    drop(source);
    fake.now.store(60, Relaxed);
    replacement.begin_documented_look(false);
    assert_eq!(replacement.foreign_queued(ID, &marker()), Ok(1));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn a_different_failure_restarts_the_sixty_seconds() {
    let (home, source, fake) = ready();
    home.conversation();
    wait(&fake, || source.foreign_queued(ID, &marker()));
    home.make("queue", "CREATE TABLE queued_items(id)");
    assert!(source.foreign_queued(ID, &marker()).is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
}
