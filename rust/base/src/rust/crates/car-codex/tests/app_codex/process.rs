//! Use the NU11 binary itself as the only engine, with its scratch home.
//! This exercises the public constructor and real transport, without the
//! test-only endpoint or a timing override.
use super::{QUEUED, THREAD, World, plan};
use car_codex::{
    LocalSource,
    app::{ADD, CLI, Codex, POOL, PRODUCT},
    system::PolicyOs,
    transport::Route,
};
use car_machine::{
    app::{
        error::{Answer, Reason},
        evidence::{Conversation, Ownership, QuotaKey, Remaining},
        ids::{ConversationId, RootId, Time},
        traits::CheckRequest,
    },
    json::Value,
};
use rusqlite::Connection;
use std::{fs, sync::Arc};

const EVENT: &str = "019a0000-0000-7000-8000-0000000000ef";
const MARK: &str = "[codex-auto-resume:0123456789abcdef]";

fn files(w: &World) -> LocalSource {
    let sessions = w.home.join("sessions");
    fs::create_dir(&sessions).unwrap();
    let file = sessions.join(format!("rollout-{THREAD}.jsonl"));
    let lines = format!(
        r#"{{"type":"session_meta","payload":{{"id":"{THREAD}","originator":"Codex Desktop","source":"vscode","thread_source":"user"}}}}
{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"{EVENT}"}}}}
"#
    );
    fs::write(&file, &lines).unwrap();
    let state = Connection::open(w.home.join("state_5.sqlite")).unwrap();
    state.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path,source,thread_source,archived,history_mode)").unwrap();
    state
        .execute(
            "INSERT INTO threads VALUES(?,?,'vscode','user',0,'paginated')",
            (THREAD, file.to_str().unwrap()),
        )
        .unwrap();
    let history = Connection::open(w.home.join("thread_history_1.sqlite")).unwrap();
    history.execute_batch("CREATE TABLE thread_turns(thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id);
        CREATE TABLE thread_items(thread_id,turn_id,item_id,item_type,item_json,rollout_ordinal);
        CREATE TABLE thread_history_projection_state(thread_id,next_rollout_byte_offset)").unwrap();
    history.execute("INSERT INTO thread_turns VALUES(?,?,'failed','{\"codexErrorInfo\":\"serverOverloaded\"}',1788627900,1788628000,5,NULL)",(THREAD,EVENT)).unwrap();
    history
        .execute(
            "INSERT INTO thread_history_projection_state VALUES(?,?)",
            (THREAD, lines.len() as i64),
        )
        .unwrap();
    let queue = Connection::open(w.home.join("queue_1.sqlite")).unwrap();
    queue
        .execute_batch("CREATE TABLE queued_items(thread_id,id,payload_json,created_at_ms)")
        .unwrap();
    let body = format!(r#"{{"UserInput":{{"content":[{{"type":"text","text":"{MARK}"}}]}}}}"#);
    queue
        .execute(
            "INSERT INTO queued_items VALUES(?,?,?,1788628000000)",
            (THREAD, QUEUED, body),
        )
        .unwrap();
    LocalSource::new(Arc::new(PolicyOs), w.home.to_str().unwrap(), None).unwrap()
}

// This test has its own home with populated databases.
#[expect(dead_code, reason = "the shared stand also has an empty home builder")]
#[path = "../support/desktop.rs"]
mod desktop;

fn owners() {
    use car_codex::transport::Backend;
    use car_machine::app::{
        evidence::Anchor,
        ids::{EventId, Sequence},
    };
    use desktop::{Stand, main_path, row};
    let w = World::new("boundary-owners", &plan("flags", "pass", "accept"));
    let source = files(&w);
    let exe = w.bin.join("codex.exe");
    let path = exe.to_str().unwrap();
    let folder = w.home.join("thread-writer-locks");
    fs::create_dir(&folder).unwrap();
    let lock = folder.join(format!("{THREAD}.lock"));
    fs::write(&lock, []).unwrap();
    let image = main_path("26.1215.5372.0");
    let start = 134000000000000000_i64;
    let mut stand = Stand::new(
        vec![
            row(10, 1, &image, start, true),
            row(11, 10, &image, start + 1, true),
            row(20, 11, path, start + 2, false),
            row(21, 10, path, start + 3, false),
        ],
        &[20],
    );
    stand.signed_engines = vec![path.to_owned()];
    let stand = Arc::new(stand);
    let mut backend = Backend::new(
        stand.clone(),
        w.home.to_str().unwrap(),
        path,
        true,
        "0.6.29",
    );
    let now = || Time::new(1788629000.0).unwrap();
    for (holders, writer) in [(vec![20], 21), (vec![], 20)] {
        *stand.holders.lock().unwrap() = holders;
        stand.set_lock(
            &lock.to_string_lossy(),
            vec![(writer, if writer == 20 { start + 2 } else { start + 3 })],
        );
        let paired = backend.app_identity().unwrap().is_some();
        assert_eq!(paired, writer == 21);
        let identity = backend.recovery_identity(Some(THREAD)).unwrap();
        assert_eq!(backend.loaded(THREAD, &identity).unwrap(), "loaded");
        let codex = Codex::new(&source, RootId::standard(PRODUCT), &mut backend, &now).unwrap();
        let req = CheckRequest {
            conversation: Conversation::new(
                codex.scope().clone(),
                ConversationId::read(PRODUCT, THREAD).unwrap(),
            )
            .unwrap(),
            stop: Anchor {
                event: EventId::read(PRODUCT, EVENT).unwrap(),
                index: Sequence::new(5).unwrap(),
            },
            not_older_than: now(),
        };
        let check = codex
            .application()
            .reader
            .unwrap()
            .check(&[req])
            .pop()
            .unwrap()
            .unwrap();
        assert!(check.owner.holds(|v| *v == Ownership::Exact));
        let instance = check.instance.needed().unwrap();
        let main = instance.process.needed().unwrap().unwrap();
        assert_eq!((main.pid(), main.ticks()), (10, Some(start as u64)));
        if paired {
            let companion = instance.companion.needed().unwrap().unwrap();
            assert_eq!(
                (companion.pid(), companion.ticks()),
                (20, Some(start as u64 + 2))
            );
        } else {
            assert!(instance.companion.why_unknown().is_some());
        }
    }
    println!("app_codex: sibling writer and second-home recovery agree");
}

pub(super) fn compare() {
    owners();
    for (help, expected) in [("flags", Route::Cli), ("gone", Route::AppServer)] {
        let w = World::new(&format!("app-{help}"), &plan(help, "pass", "accept"));
        let source = files(&w);
        let mut backend = w.backend(true);
        assert!(backend.app_identity().unwrap().is_none());
        assert_eq!(backend.last_route(), Some(expected));
        assert_eq!(backend.holder(THREAD).unwrap(), "none");
        let legacy = backend.usage().unwrap();
        assert_eq!(legacy.get("available"), Some(&Value::Bool(true)));
        let now = || Time::new(1788629000.0).unwrap();
        let root = RootId::standard(PRODUCT);
        let different = source.elsewhere(w.bin.to_str().unwrap()).unwrap();
        assert!(Codex::new(&different, root.clone(), &mut backend, &now).is_err());
        let mut fresh = w.backend(true);
        let codex = Codex::new(&source, root, &mut fresh, &now).unwrap();
        let app = codex.application();
        let reader = app.reader.unwrap();
        let instance = reader.discover().unwrap().items.pop().unwrap();
        assert!(instance.process.holds(Option::is_none));
        let route = if help == "flags" { CLI } else { ADD };
        assert!(
            !reader
                .probe(&instance, &route.id)
                .unwrap()
                .proves(route.evidence)
                .holds(|b| *b)
        );
        let scan = reader
            .scan(codex.scope(), Time::new(1788627900.0).unwrap())
            .unwrap();
        let car_machine::app::evidence::Look::Failure(f) = &scan.items[0].look else {
            panic!("no failure")
        };
        let c = Conversation::new(
            codex.scope().clone(),
            ConversationId::read(PRODUCT, THREAD).unwrap(),
        )
        .unwrap();
        let check = reader
            .check(&[CheckRequest {
                conversation: c.clone(),
                stop: f.occurrence.anchor(),
                not_older_than: now(),
            }])
            .pop()
            .unwrap()
            .unwrap();
        assert!(check.owner.holds(|owner| *owner == Ownership::Closed));
        assert!(check.still_stopped().holds(|b| *b));
        let quota = QuotaKey {
            pool: POOL,
            owner: Answer::Unknown(Reason::NOT_LOOKED_AT),
        };
        let live = app
            .meter
            .unwrap()
            .usage(codex.scope(), &quota)
            .unwrap()
            .live
            .needed()
            .unwrap();
        assert!(
            live.some_left()
                .holds(|b| legacy.get("available") == Some(&Value::Bool(*b)))
        );
        assert!(
            live.windows[0]
                .remaining
                .holds(|v| *v == Remaining::Share(0.9))
        );
        let pending = app.pending.unwrap();
        let row = pending.pending(&c).unwrap().items.pop().unwrap();
        assert_eq!(row.id.as_str(), QUEUED);
        assert_eq!(source.queued_rows(THREAD, MARK).unwrap().len(), 1);
        let prepared = pending.withdraw(&row).unwrap();
        pending.drop_withdrawal(prepared);
        assert!(w.adds().is_empty());
        assert!(
            !w.log()
                .iter()
                .any(|line| line.starts_with("stdin ") && line.contains("thread/queue/delete"))
        );
        drop(codex);
        assert_eq!(fresh.last_route(), Some(expected));
    }
    println!(
        "app_codex: both scripted engines agree on route, owner, scope, usage and pending item"
    );
}
