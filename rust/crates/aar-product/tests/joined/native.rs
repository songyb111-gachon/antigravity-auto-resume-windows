//! The watcher releases publication consent before Answering::reply.
//! Take the actual drop there, including when a control wins the gap.
use crate::{
    app::*,
    evening::{Evening, RESET, Rig, text},
};
use antigravity_io::{
    data::Home,
    reader::Desktop,
    relay::{
        Step,
        child::Launcher,
        worker::{Asked, Ground, Handled, Relay, Standing, Wait},
    },
};
use antigravity_plugin::{Model, Store, reservation::Native};
use app_antigravity::relay::{
    Outcome, Refusal,
    worker::{ChildEnd, Evidence, Launch},
};
use app_contract::traits::Undo;
use car_appjoin::{
    Filled,
    hands::{Answering, Did, Hands, Reply},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Mutex, atomic::AtomicBool},
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    MissingPool,
    PlugConflict,
    WrongFolder,
    WrongThread,
    ChangedTurn,
    Advanced,
    Send,
    Pause,
    Cancel,
    Off,
    Observe,
    Person,
    Before,
    After,
    Race,
    Replay,
    Older,
    Home,
    Expired,
    Model,
    Owner,
    NoIndex,
    PlugIndex,
    LongLife,
    Pool,
    Short,
    Long,
    Contend,
    Blocked(blocked::By, bool),
}

struct Host<'a> {
    store: Native<'a>,
    root: PathBuf,
    desktop: Desktop<'a>,
    starts: Mutex<Vec<Vec<String>>>,
}

fn writer(root: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(root.join("config/state.sqlite"))?;
    db.busy_timeout(Duration::ZERO)?;
    db.execute_batch("BEGIN IMMEDIATE")?;
    Ok(db)
}

impl Ground for Host<'_> {
    fn launcher(&self) -> Option<Launcher> {
        Launcher::new(self.root.join("imaginary.exe"), vec![])
    }
    fn start(&self, _: &Launcher, launch: &Launch) -> Option<Wait> {
        let err = writer(&self.root).unwrap_err();
        assert_eq!(
            err.sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
        self.starts.lock().unwrap().push(launch.arguments());
        let root = self.root.clone();
        Some(Box::new(move |_| {
            drop(writer(&root).expect("the watcher can write during the child wait"));
            ChildEnd::Exited(0)
        }))
    }
    fn standing(&self, asked: &Asked) -> Standing {
        self.desktop.standing(asked)
    }
    fn app_alive(&self) -> Option<bool> {
        Some(true)
    }
    fn plugin_enabled(&self) -> Option<bool> {
        Some(true)
    }
    fn model_permitted(&self, asked: &Asked) -> Option<bool> {
        Some(matches!(self.store.model(asked)?, Model::Ordinary))
    }
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        let begun = std::time::Instant::now();
        let held = self.store.under_lock(asked, go);
        if !held {
            // Seen now and then on a busy PC: at once is a file nobody could open, seconds are one of the two limits.
            eprintln!("the store gave no lock after {:?}", begun.elapsed());
        }
        held
    }
}

// Close SQLite before the last Evening drops its scratch tree on Windows.
struct Watch(Rc<car_store::Store>, Rc<Evening>, Scene, Box<dyn Hands>);
struct Published(
    Rc<Evening>,
    Rc<car_store::Store>,
    Scene,
    PathBuf,
    Box<dyn Answering>,
);
impl Hands for Watch {
    fn act(&self, what: &Filled) -> Did {
        match (self.3.act(what), what) {
            (Did::Done(reply), Filled::Publish { file, .. }) => Did::Done(Box::new(Published(
                self.1.clone(),
                self.0.clone(),
                self.2,
                self.1.files.scene.at(file),
                reply,
            ))),
            (did, _) => did,
        }
    }
    fn undo(&self, undo: &Undo, wait: Duration) {
        self.3.undo(undo, wait)
    }
}

fn done(outcome: Outcome) -> Handled {
    Handled::Done {
        outcome,
        answered: true,
    }
}

impl Answering for Published {
    fn reply(self: Box<Self>, wait: Duration) -> Option<Reply> {
        let Self(e, store, scene, path, pending) = *self;
        let mut row: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let thread_id = row["conversation_id"].as_str().unwrap().to_owned();

        let root = &e.files.scene.root;
        let now = e.clock.get();
        let mut index = None;
        let db = || Connection::open(root.join("config/state.sqlite")).unwrap();
        match scene {
            Scene::WrongFolder => db()
                .execute(
                    "INSERT INTO record_folders SELECT interruption_id,?,0 FROM interruptions",
                    ["b".repeat(64)],
                )
                .map(drop)
                .unwrap(),
            Scene::WrongThread => {
                e.files.write(&Talk::stopped(2));
                row["conversation_id"] = json!(id(2).as_str());
            }
            Scene::ChangedTurn => db()
                .execute("UPDATE interruptions SET turn_id=?", [id(4).as_str()])
                .map(drop)
                .unwrap(),
            Scene::PlugConflict => {
                fs::create_dir_all(root.join("config/advanced")).unwrap();
                let plug = Connection::open(root.join("config/advanced/advanced.sqlite")).unwrap();
                plug.execute_batch("CREATE TABLE records(thread_id, state)")
                    .unwrap();
                plug.execute("INSERT INTO records VALUES (?, 'in_flight')", [&thread_id])
                    .unwrap();
            }
            Scene::Pause => store.set_enabled(false, now).unwrap(),
            Scene::Observe => {
                store.set_observe_only(true).unwrap();
            }
            Scene::Off => store
                .set_thread_enabled(&thread_id, false, "gui", Some(now))
                .unwrap(),
            Scene::Cancel => {
                let claimed = store.claimed_on_thread(&thread_id).unwrap();
                store
                    .cancel_interruption(&text(&claimed[0], "interruption_id"), now, "gui")
                    .unwrap();
            }
            Scene::Person => e.arrives("Another question", None),
            Scene::Owner => db()
                .execute_batch("DELETE FROM sqlite5_one_open_reservation")
                .unwrap(),
            Scene::PlugIndex => db()
                .execute_batch(
                    "UPDATE sqlite5_one_open_reservation SET ledger='plug', generation=1",
                )
                .unwrap(),
            Scene::NoIndex => {
                let db = db();
                let table: String = db
                    .query_row(
                        "SELECT sql FROM sqlite_master WHERE name='sqlite5_one_open_reservation'",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                db.execute_batch(
                    "CREATE TABLE sqlite5_kept AS SELECT * FROM sqlite5_one_open_reservation;
                     DROP TABLE sqlite5_one_open_reservation",
                )
                .unwrap();
                index = Some(format!(
                    "{table}; INSERT INTO sqlite5_one_open_reservation SELECT * FROM sqlite5_kept; DROP TABLE sqlite5_kept"
                ));
            }
            // More recoveries in one conversation than anybody will have, each long over.
            Scene::LongLife => {
                let db = db();
                let columns: Vec<String> = db
                    .prepare("SELECT name FROM pragma_table_info('interruptions')")
                    .unwrap()
                    .query_map([], |r| r.get(0))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect();
                let values: Vec<_> = columns
                    .iter()
                    .map(|name| match name.as_str() {
                        "interruption_id" => "printf('%064x', n)".to_owned(),
                        "chain_origin_id" => "printf('%064x', n)".to_owned(),
                        "turn_id" => "printf('00000000-0000-4000-8000-%012x', n)".to_owned(),
                        "marker" => "printf('[antigravity-auto-resume:%016x]', n)".to_owned(),
                        "state" => "'recovered'".to_owned(),
                        _ => format!("i.{name}"),
                    })
                    .collect();
                db.execute(
                    &format!(
                        "INSERT INTO interruptions ({}) WITH RECURSIVE one(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM one
                         WHERE n<1100) SELECT {} FROM interruptions i, one WHERE i.thread_id=?",
                        columns.join(","),
                        values.join(",")
                    ),
                    [&thread_id],
                )
                .unwrap();
            }
            Scene::MissingPool => db()
                .execute_batch("UPDATE interruptions SET blocked_pool=''")
                .unwrap(),
            Scene::Pool => db()
                .execute_batch("UPDATE interruptions SET blocked_pool='claude_gpt'")
                .unwrap(),
            Scene::Home => row["target_home_key"] = json!("f".repeat(64)),
            Scene::Expired => row["expires_at"] = row["created_at"].clone(),
            Scene::Model => row["model"] = json!("claude-sample"),
            _ => {}
        }
        fs::write(&path, row.to_string()).unwrap();
        let folders = e.files.scene.folders();
        let host = Host {
            root: root.clone(),
            store: Native::new(
                root,
                Some(&e.files.home()),
                scene != Scene::Advanced,
                e.clock.as_ref(),
            ),
            desktop: Desktop::new(
                scope(),
                Home::open(&e.files.home()).unwrap(),
                e.clock.as_ref(),
            ),
            starts: Mutex::new(vec![]),
        };
        let stop = AtomicBool::new(false);
        let run = || Relay::new(&folders, &host, e.clock.as_ref(), "1", &stop);
        let relay = run();
        let name = path.file_name().unwrap().to_str().unwrap();
        let take = || relay.handle(name);
        let refused = |why| done(Outcome::Refused(why));
        let sent = done(Outcome::Sent);
        match scene {
            Scene::Blocked(by, long) => {
                blocked::check(by, long, root, &e, &row);
                assert_eq!(take(), sent);
            }
            Scene::Before | Scene::After => {
                let cut = if scene == Scene::Before {
                    Step::Attempted
                } else {
                    Step::Started
                };
                let crash = |step| {
                    if step == cut {
                        std::panic::panic_any(cut)
                    }
                };
                let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    relay.telling(&crash).handle(name)
                }))
                .unwrap_err();
                assert_eq!(error.downcast_ref::<Step>(), Some(&cut));
                assert!(!e.files.scene.at("results").join(name).exists());
                fs::write(&path, row.to_string()).unwrap();
                assert_eq!(run().handle(name), Handled::EndedBefore);
            }
            Scene::Older => {
                e.clock.set(now + 1.);
                let newer = run();
                assert!(newer.beat());
                assert_eq!(take(), Handled::NotTaken);
                assert_eq!(newer.handle(name), refused(Refusal::RelayChanged));
            }
            Scene::Race => thread::scope(|s| {
                let other = run();
                let rival = s.spawn(move || other.handle(name));
                let both = [take(), rival.join().unwrap()];
                assert!(
                    both.contains(&sent) && both.contains(&Handled::NotTaken),
                    "{both:?}"
                );
            }),
            Scene::Replay => {
                assert_eq!(take(), sent);
                fs::write(&path, row.to_string()).unwrap();
                assert_eq!(take(), Handled::EndedBefore);
                let fresh = "abcd".repeat(8);
                row["request_id"] = json!(fresh);
                let copy = format!("{fresh}.json");
                fs::write(path.with_file_name(&copy), row.to_string()).unwrap();
                assert_eq!(relay.handle(&copy), done(Outcome::Unanswered));
            }
            Scene::Short | Scene::Long => {
                let db = writer(root).unwrap();
                let (answered, wait) = std::sync::mpsc::channel();
                thread::scope(|s| {
                    // The long one lets go once it is answered, and after a minute whatever happens.
                    let release = s.spawn(move || {
                        let seconds = if scene == Scene::Short { 1 } else { 60 };
                        let held = wait.recv_timeout(Duration::from_secs(seconds)).is_ok();
                        drop(db);
                        held
                    });
                    let handled = take();
                    let _ = answered.send(());
                    // The short one is waited for. The long one is not: the relay gives up by its own three seconds.
                    let held = release.join().unwrap();
                    if scene == Scene::Short {
                        assert_eq!((handled, held), (sent, false));
                    } else {
                        assert_eq!((handled, held), (refused(Refusal::Consent), true));
                    }
                });
            }
            Scene::Contend => {
                contend(&store, &host, &row);
                assert_eq!(take(), sent);
            }
            Scene::Person | Scene::Pool | Scene::Home | Scene::ChangedTurn | Scene::MissingPool => {
                assert_eq!(take(), refused(Refusal::ConversationUnavailable))
            }
            Scene::Expired => assert_eq!(take(), done(Outcome::Expired)),
            Scene::Model | Scene::Advanced => assert_eq!(take(), refused(Refusal::Model)),
            Scene::Send | Scene::Owner | Scene::LongLife => assert_eq!(take(), sent),
            Scene::NoIndex => {
                assert_eq!(take(), sent);
                db().execute_batch(&index.unwrap()).unwrap();
            }
            _ => assert_eq!(take(), refused(Refusal::Consent)),
        }
        for args in host.starts.into_inner().unwrap() {
            assert_eq!(&args[..3], ["send-message", "--as-user", &thread_id]);
            assert_eq!(args.len(), 4);
            let words = &args[3];
            assert_eq!(row["text"], *words);
            e.sent.borrow_mut().push(words.clone());
            if scene != Scene::After {
                if thread_id == e.talk.borrow().id.as_str() {
                    e.arrives(words, None);
                } else {
                    let mut other = e.other.borrow_mut();
                    let talk = other.as_mut().unwrap();
                    assert_eq!(talk.id.as_str(), thread_id);
                    e.append(talk, words, None);
                }
            }
        }
        // The engine catches panics from a backend. Count only fully checked scenes.
        e.requests.borrow_mut().push(thread_id);
        pending.reply(wait)
    }
}

/// Only its own time limit may keep the relay from a lock nobody holds. On a PC that has no time left it is asked again, as
/// the engine does (`consent.rs`: such a refusal costs no try).
pub fn patient(mut take: impl FnMut() -> bool) {
    for _ in 0..20 {
        let began = std::time::Instant::now();
        if take() {
            return;
        }
        let took = began.elapsed();
        assert!(took >= Duration::from_secs(3), "refused after {took:?}");
    }
    panic!("never in time");
}

// One real reservation per conversation. Take and release the same lock
// 25 times each before letting the normal worker spend either claim.
fn contend(store: &car_store::Store, host: &Host<'_>, row: &Value) {
    let asked = Asked {
        conversation: row["conversation_id"].as_str().unwrap().into(),
        text: row["text"].as_str().unwrap().into(),
        created_at: row["created_at"].as_f64().unwrap(),
        model: None,
        record_claim: None,
    };
    let claimed = store.claimed_on_thread(&asked.conversation).unwrap();
    let key = text(&claimed[0], "interruption_id");
    let consent = || store.submission_consent(&key, |answer| answer).unwrap();
    for _ in 0..25 {
        patient(|| {
            host.store.under_lock(&asked, &mut |proof| {
                assert!(matches!(
                    proof,
                    Evidence::Recovery {
                        permitted: Some(true),
                        same_stop: Some(true),
                        ..
                    }
                ));
                assert_eq!(consent(), None);
            })
        });
        assert_eq!(consent(), Some(true));
    }
}

fn start(scene: Scene) -> Rig {
    let e = Evening::new(&format!("native-{scene:?}"));
    e.native.set(true);
    if scene == Scene::Contend {
        let other = Talk::stopped(2);
        e.files.write(&other);
        e.other.replace(Some(other));
    }
    let mut rig = Rig::with_hands(&e, product_names::STATE_DIR, |hands, store| {
        Box::new(Watch(store, e.clone(), scene, hands))
    });
    rig.tick();
    if scene != Scene::Contend {
        assert_eq!(rig.state(), "waiting_reset");
    }
    assert!(e.sent.borrow().is_empty());
    e.clock.set(RESET + 60.);
    rig.tick();
    assert!(
        !e.requests.borrow().is_empty(),
        "{scene:?} {:?}",
        rig.told()
    );
    rig
}

fn later(rig: &mut Rig) {
    for delta in [180., 600., 7200.] {
        rig.evening.clock.set(RESET + delta);
        rig.tick();
    }
}

#[path = "native_blocked.rs"]
mod blocked;

#[path = "native_cases.rs"]
mod cases;
