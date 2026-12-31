//! Exercise P11 through the real store, authorizer, attachment, spend and launch.
use car_adv_store::ledger::{Answer as Decision, ClaimLedger};
use car_adv_store::state::{seam::Tokens, session::AdvancedState};
use car_machine::json::{Map, Value};
use car_policy::plug::{Alternative, Answer, Guarded, Hook, Ledger, Plug, Point};
use car_store::{
    Store,
    claims::Claim,
    records::Register,
    value::{set, string, text_of},
};
use rusqlite::Connection;
use std::{path::Path, sync::Arc};

const NOW: f64 = 1_800_000_000.0;

#[derive(Debug)]
struct Fixture;
impl car_config::Links for Fixture {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}
impl car_store::session::Links for Fixture {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}
impl Tokens for Fixture {
    fn hex(&self, _: usize) -> String {
        panic!("no generated id")
    }
}

struct Edition(Arc<AdvancedState>);
impl Plug for Edition {
    fn claim_ledger(
        &self,
        db: &mut dyn Ledger,
        record: &Value,
        now: f64,
        _: &[Point],
    ) -> Hook<Alternative> {
        let mut decision = None;
        assert!(db.lend(&mut |handle| {
            let connection = handle.downcast_ref::<Connection>().unwrap();
            let ledger = ClaimLedger { state: &self.0 };
            let Value::Object(row) = record else {
                panic!("record")
            };
            let answer = if text_of(row, "phase").is_some() {
                ledger.record(connection, record, now)
            } else {
                ledger.claim(
                    connection,
                    record,
                    now,
                    &Value::Array(Vec::new()),
                    &Value::Null,
                    false,
                )
            }
            .unwrap();
            decision = Some(answer);
        }));
        Ok(match decision.unwrap() {
            Decision::Defer => Answer::Defer,
            Decision::Hold => Answer::Is(Alternative::Hold),
        })
    }
}

fn seed(state: &AdvancedState, cap: &str, thread: &str, id: &str) {
    state.writing(|db|{
        db.execute("INSERT INTO arming(capability,state,since,actor) VALUES(?,'armed',1,'test')",[cap])?;
        db.execute("INSERT INTO records(record_id,capability,thread_id,state,created_at,claims) VALUES(?,?,?,'waiting',1,0)",[id,cap,thread])?;
        match cap {
            "codex_chat"=>db.execute("INSERT INTO chat_messages(thread_id,state,record_id,created_at) VALUES(?,'waiting',?,1)",[thread,id])?,
            "prompt_queue"=>db.execute("INSERT INTO prompts(thread_id,trigger,occurrences,sent_count,depends,position,state,record_id,created_at) VALUES(?,'after_turn',1,0,0,0,'ready',?,1)",[thread,id])?,
            "reset_message"=>db.execute("INSERT INTO reset_rules(capability,bucket,minutes,ordinal,repeat,ask_first,record_id,created_at,state) VALUES('reset_message','codex',1,1,0,0,?,1,'ready')",[id])?,
            "empty_response"=>db.execute("INSERT INTO continuations(answer_id,capability,kind,thread_id,record_id,chain,created_at) VALUES(?1,'empty_response','empty_response',?2,?1,0,1)",[id,thread])?,
            _=>panic!("unexpected cause"),
        };
        Ok(())
    }).unwrap();
}

#[test]
fn one_open_reservation_across_the_real_ledgers() {
    let root = std::env::temp_dir().join(format!("p11-test-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let text = root.to_str().unwrap();
    let paths = car_config::Paths::new(
        Some(text),
        text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Fixture)),
    )
    .unwrap();
    let home = std::path::PathBuf::from(&paths.state_dir);
    let registry =
        car_adv_policy::registry::Registry::new(car_adv_policy::registry::definitions()).unwrap();
    let state = Arc::new(
        AdvancedState::new(
            paths,
            Arc::new(registry),
            Box::new(|| NOW),
            Arc::new(Fixture),
        )
        .with_reservation_index(),
    );
    let guard = Guarded::new(Box::new(Edition(state.clone())));
    let store = Store::open_indexed(&home, car_store::Options::new(Arc::new(Fixture))).unwrap();
    store.set_enabled(true, NOW).unwrap();
    let claim = Claim {
        plugged: true,
        ..Default::default()
    };
    for (n, cap) in [
        "reset_message",
        "empty_response",
        "prompt_queue",
        "codex_chat",
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("{:064x}", n + 1);
        let thread = format!("0a1b2c3d-0001-7000-8000-{n:012}");
        seed(&state, cap, &thread, &id);
        let mut request = Map::new();
        set(&mut request, "record_id", string(&id));
        set(&mut request, "thread_id", string(&thread));
        let core = format!("{:064x}", n + 100);
        let mut row = Map::new();
        for (field, value) in [
            ("thread_id", string(&thread)),
            ("turn_id", string("0a1b2c3d-0002-7000-8000-000000000001")),
            ("completed_at", Value::Float(110.0)),
            ("started_at", Value::Null),
            ("ordinal", Value::from(1)),
            ("interruption_id", string(&core)),
            ("reset_at", Value::Null),
            ("limit_type", Value::Null),
            ("uncertain", Value::Bool(false)),
            ("category", string("server_5xx")),
        ] {
            set(&mut row, field, value);
        }
        assert!(store.register(&row, NOW, &Register::default()).unwrap());
        let take = |at| {
            store
                .reserve_ledgered(&core, at, &claim, Some(&guard))
                .unwrap()
                .0
        };
        assert!(take(NOW));
        assert!(
            !store
                .reserve_record(&request, NOW + 1000.0, &guard, None)
                .unwrap()
                .0
        );
        assert!(
            store
                .release_claim(&core, "waiting_retry", "test", NOW, None, "engine")
                .unwrap()
        );
        let got = store
            .reserve_record(&request, NOW + 1000.0, &guard, None)
            .unwrap();
        assert!(got.0, "{cap} {got:?}");
        assert!(!take(NOW + 2000.0));
        assert!(
            store
                .record_guard(&request, &guard, NOW + 2000.0, |ok| ok)
                .unwrap()
        );
        let other = Store::open_indexed(&home, car_store::Options::new(Arc::new(Fixture))).unwrap();
        assert!(
            !other
                .reserve(&core, NOW + 2000.0, &Claim::default())
                .unwrap()
        );
        assert!(
            state
                .move_record(
                    &string(&id),
                    &string("finished"),
                    &Value::Float(NOW + 2001.0)
                )
                .unwrap()
        );
        assert!(take(NOW + 90000.0));
    }
    let spent = state
        .read(|db| {
            Ok(db
                .unwrap()
                .query_row("SELECT count(*) FROM spend", [], |r| r.get::<_, i64>(0))?)
        })
        .unwrap();
    assert_eq!(spent, 4);
    drop((store, guard));
    state.close();
    std::fs::remove_dir_all(root).unwrap();
}

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

fn state_for(root: &Path) -> AdvancedState {
    let text = root.to_str().unwrap();
    let paths = car_config::Paths::new(
        Some(text),
        text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Fixture)),
    )
    .unwrap();
    AdvancedState::new(
        paths,
        Arc::new(
            car_adv_policy::registry::Registry::new(car_adv_policy::registry::definitions())
                .unwrap(),
        ),
        Box::new(|| NOW),
        Arc::new(Fixture),
    )
}

fn carry_fixture(root: &Path) -> (Store, AdvancedState) {
    let state = state_for(root).with_reservation_index();
    let store = Store::open_indexed(
        Path::new(&state.paths.state_dir),
        car_store::Options::new(Arc::new(Fixture)),
    )
    .unwrap();
    (store, state)
}

fn wait_for(root: &Path, name: &str) {
    let start = std::time::Instant::now();
    while !root.join(name).exists() {
        assert!(start.elapsed().as_secs() < 30, "waiting for {name}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn carry_worker() {
    let Some(path) = std::env::var_os("CAR_TEST_CARRY_HOME") else {
        return;
    };
    let root = Path::new(&path);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("carry-proof-")
    );
    let (store, state) = carry_fixture(root);
    std::fs::write(root.join("ready"), "").unwrap();
    wait_for(root, "go");
    std::fs::write(root.join("attempting"), "").unwrap();
    let sent = store
        .errand_guard(None, |allowed| {
            allowed && state.carry_message(&1.into(), &Value::Null).unwrap()
        })
        .unwrap();
    std::fs::write(root.join("result"), if sent { "sent" } else { "held" }).unwrap();
    state.close();
}

fn ready(state: &AdvancedState) -> i64 {
    let id = "a".repeat(64);
    let rule = state
        .add_reset_rule(
            &"reset_message".into(),
            &"codex".into(),
            &300.into(),
            &1.into(),
            &Value::Bool(false),
            &Value::Bool(false),
            &THREAD.into(),
            &"Continue".into(),
            &string(&id),
            &Value::Null,
        )
        .unwrap();
    assert_eq!(rule, 1);
    assert!(
        state
            .change_rule(
                &rule.into(),
                &Value::Null,
                &vec![("state".to_owned(), "ready".into())]
            )
            .unwrap()
    );
    rule
}

#[test]
fn carry_uses_the_builds_guard() {
    let root = std::env::temp_dir().join(format!("carry-build-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let state = state_for(&root);
    let rule = ready(&state);
    let claimed = state.carry_message(&rule.into(), &Value::Null).unwrap();
    assert_eq!(claimed, !car_store::schema::RESERVATION_INDEX);
    state.close();
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn carry_against_a_reserved_core_turn() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("carry-proof-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let (store, state) = carry_fixture(&root);
    store.set_enabled(true, NOW).unwrap();
    let rule = ready(&state);
    let core = "b".repeat(64);
    let mut row = Map::new();
    for (field, value) in [
        ("thread_id", string(THREAD)),
        ("turn_id", string("0a1b2c3d-0002-7000-8000-000000000001")),
        ("completed_at", Value::Float(110.0)),
        ("started_at", Value::Null),
        ("ordinal", 1.into()),
        ("interruption_id", string(&core)),
        ("reset_at", Value::Null),
        ("limit_type", Value::Null),
        ("uncertain", Value::Bool(false)),
        ("category", string("server_5xx")),
    ] {
        set(&mut row, field, value);
    }
    assert!(store.register(&row, NOW, &Register::default()).unwrap());
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .args(["--exact", "carry_worker"])
        .env("CAR_TEST_CARRY_HOME", &root)
        .spawn()
        .unwrap();
    wait_for(&root, "ready");
    assert!(store.reserve(&core, NOW, &Claim::default()).unwrap());
    store
        .submission_guard(&core, |allowed| {
            assert!(allowed);
            fs::write(root.join("go"), "").unwrap();
            wait_for(&root, "attempting");
        })
        .unwrap();
    let start = std::time::Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed().as_secs() > 40 {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("carry timeout");
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(child.wait().unwrap().success());
    assert_eq!(fs::read_to_string(root.join("result")).unwrap(), "held");
    assert!(
        store
            .release_claim(&core, "waiting_retry", "test", NOW, None, "engine")
            .unwrap()
    );
    assert!(!state.carry_message(&rule.into(), &Value::Null).unwrap());
    assert!(
        store
            .errand_guard(None, |ok| ok
                && state.carry_message(&rule.into(), &Value::Null).unwrap())
            .unwrap()
    );
    assert!(!store.reserve(&core, NOW, &Claim::default()).unwrap());
    assert!(
        state
            .carried_message(&rule.into(), &Value::Bool(false), &Value::Null)
            .unwrap()
    );
    assert!(store.reserve(&core, NOW, &Claim::default()).unwrap());
    state.close();
    drop(store);
    fs::remove_dir_all(root).unwrap();
}
