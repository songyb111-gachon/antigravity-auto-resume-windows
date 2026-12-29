mod app;
mod pair;
mod world;
use antigravity_io::relay::watcher::Watcher;
use antigravity_io::{
    clock::{Clock, SystemClock},
    data::{Home, summaries::Summaries, transcript},
    files::Stamp,
    nonce,
};
use app::*;
use app_antigravity::{
    models::answer_model,
    relay::{Outcome, Refusal},
};
use std::fs;
use world::*;

#[test]
fn the_claim_and_the_argument_must_agree() {
    for (model, expected) in [
        (Some("claude-b"), Outcome::Sent),
        (Some("gpt-x"), Outcome::Refused(Refusal::Model)),
        (None, Outcome::Refused(Refusal::Model)),
    ] {
        let mut pair = pair::Pair::new("explicit-model");
        pair.ground.chosen = Some("claude-b".into());
        let relay = pair.relay();
        let mark = marker(42);
        let id = nonce().unwrap();
        let mut one = draft(&pair.folders, &pair.ground.home_key(), &id, &mark);
        if let Some(id) = model {
            one = one
                .with_model(id, &pair.folders.status(|| SystemClock.wall()))
                .unwrap();
        }
        let watcher = Watcher::new(&pair.folders, &SystemClock);
        let waiting = watcher.publish(one, Some(true), 25.0).unwrap();
        pair.handle_all(&relay);
        assert_eq!(waiting.finish(), expected);
        let starts = pair.scene.starts(&mark);
        if expected == Outcome::Sent {
            assert_eq!(
                starts,
                [format!("--model=claude-b\n{CONVERSATION}\n{}", text(&mark))]
            );
        } else {
            assert!(starts.is_empty());
        }
    }
}

#[test]
fn visibility_and_answer_come_from_the_same_conversation() {
    let app = App::new("picked");
    let mut talk = Talk::stopped(3);
    talk.turn(NOW, MARK, None);
    app.write(&talk);
    app.write(&Talk::stopped(4));
    let home = Home::open(&app.home()).unwrap();
    let hidden = |id| {
        Summaries::open(&home)
            .unwrap()
            .one(id)
            .unwrap()
            .unwrap()
            .row
            .unwrap()
            .summary
            .kept_out_of_sight
    };
    assert_eq!(hidden(&talk.id), Some(false));
    app.summaries()
        .execute(
            "UPDATE conversation_summaries SET raw_summary=x'7a022001' WHERE conversation_id=?",
            [talk.id.as_str()],
        )
        .unwrap();
    assert_eq!(hidden(&talk.id), Some(true));
    assert_eq!(hidden(&id(4)), Some(false));
    use app_contract::traits::Reader;
    let list = app.desktop().list(&scope()).unwrap();
    for item in list.items {
        assert!(
            item.eligible
                .holds(|e| *e == (item.conversation.id() != &talk.id))
        );
    }
    let read = transcript::read(&home, &talk.id).unwrap().unwrap();
    assert_eq!(answer_model(&read.parsed, MARK), Some(GEMINI));
}

#[test]
fn replacing_a_file_with_identical_times_changes_its_stamp() {
    use std::os::windows::fs::FileTimesExt;
    let scene = Scene::new("stamp");
    let stamp = |name| {
        let path = scene.root.join(name);
        let file = fs::File::create(&path).unwrap();
        let t = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1767225000);
        file.set_times(fs::FileTimes::new().set_created(t).set_modified(t))
            .unwrap();
        drop(file);
        Stamp::read(&path).unwrap()
    };
    let first = stamp("first");
    assert_eq!(first, Stamp::read(&scene.root.join("first")).unwrap());
    assert_ne!(first, stamp("second"));
}

#[test]
fn sqlite_opens_a_long_local_path() {
    let scene = Scene::new("long");
    let dir = scene.root.join("a".repeat(120)).join("b".repeat(110));
    fs::create_dir_all(&dir).unwrap();
    let real = fs::canonicalize(&dir).unwrap();
    let db = rusqlite::Connection::open(real.join("conversation_summaries.db")).unwrap();
    db.execute_batch("CREATE TABLE conversation_summaries (conversation_id TEXT, parent_conversation_id TEXT, nesting_depth INTEGER, status TEXT, step_count INTEGER, last_user_input_step_index INTEGER, not_fully_idle INTEGER, killed INTEGER)").unwrap();
    let home = Home::open(&dir).unwrap();
    assert!(Summaries::open(&home).unwrap().all().unwrap().1);
}
