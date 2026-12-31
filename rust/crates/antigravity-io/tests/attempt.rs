//! Which attempt at a turn failed: an edited message takes the numbers of the one before.
mod app;
mod world;
use antigravity_io::reader::Notes;
use app::*;
use app_contract::error::Answer;
use app_contract::evidence::Check;
use app_contract::ids::Time;
use app_contract::traits::Reader;

fn look(app: &App, notes: &Notes, talk: &Talk) -> Check {
    let desktop = app.desktop().with_notes(notes);
    let mut seen = desktop.check(std::slice::from_ref(&talk.request(NOW)));
    seen.remove(0).expect("a look")
}
fn began(notes: &Notes, seen: &Check) -> Option<f64> {
    match notes.began(seen) {
        Answer::Known(at) => Some(at.seconds()),
        Answer::Unknown(_) => None,
    }
}
fn stopped(began: f64) -> Talk {
    let mut talk = Talk::new(1, &[(EVENING - 900.0, None)]);
    let limit = Error::Limit(GEMINI, EVENING + 3600.0);
    talk.turn(began, "Go on.", Some(limit));
    talk
}

#[test]
fn an_edited_message_is_another_attempt_at_the_same_step() {
    let app = App::new("attempt");
    let notes = Notes::default();
    let (first, second) = (stopped(EVENING), stopped(EVENING + 200.0));
    app.write(&first);
    let before = look(&app, &notes, &first);
    let at = began(&notes, &before).expect("the message's time");
    assert!((EVENING..EVENING + 60.0).contains(&at), "{at}");
    assert!(notes.last().unwrap().stop.unwrap().limit);

    let app = App::new("attempt-edited");
    app.write(&second);
    let after = look(&app, &notes, &second);
    let same = before.current.zip(after.current.clone());
    assert!(same.holds(|(one, two)| one == two), "the same number");
    assert_eq!(began(&notes, &after), Some(at + 200.0));
}

#[test]
fn only_the_last_look_is_answered_for() {
    let app = App::new("attempt-last");
    let notes = Notes::default();
    let mine = Talk::stopped(1);
    let other = Talk::stopped(2);
    app.write(&mine);
    app.write(&other);
    let seen = look(&app, &notes, &mine);
    assert!(began(&notes, &seen).is_some());
    look(&app, &notes, &other);
    assert_eq!(began(&notes, &seen), None, "another conversation since");
    let seen = look(&app, &notes, &mine);
    let mut older = seen.clone();
    older.observed_at = Time::new(NOW - 1.0).unwrap();
    assert_eq!(began(&notes, &older), None, "another look");
}
