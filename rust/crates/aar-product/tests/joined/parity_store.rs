//! Parity tests for single-pass summaries reading and retired multi-home settings.
use crate::{
    app::EVENING,
    control::{control_at, field},
    evening::{NoLinks, Paths as TestOs},
    world::Scene,
};
use antigravity_io::home;
use app_antigravity::relay::name::HomeKind;
use car_control::{bridge::Command, commands, mcp::server::Server, parts::Names};
use car_machine::{
    json::{self, Map, Value},
    pyval,
};
use car_policy::settings;
use car_store::{Options, Store};
use std::{
    collections::BTreeMap,
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Pending and History read Antigravity's conversation_summaries.db once across 150 recoveries and tolerate unreadability.
#[test]
fn pending_and_history_read_summaries_once_and_tolerate_unreadable() {
    struct CountingNames {
        inner: Box<dyn Names>,
        calls: Arc<AtomicUsize>,
    }
    impl Names for CountingNames {
        fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.inner.identities(threads)
        }
        fn project_key(&self, thread: &str) -> Option<String> {
            self.inner.project_key(thread)
        }
        fn elsewhere(&self, home: &str) -> Option<Box<dyn Names>> {
            self.inner.elsewhere(home)
        }
    }

    let scene = Scene::new("parity-read-once");
    let desktop = scene.root.join("desktop");
    let product = scene.root.join("product");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(product.join("config")).unwrap();
    let db = rusqlite::Connection::open(desktop.join("conversation_summaries.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE conversation_summaries (\
         conversation_id TEXT PRIMARY KEY, title TEXT, workspace_uris TEXT, status TEXT, \
         step_count INTEGER, last_user_input_step_index INTEGER, last_modified_time TEXT, \
         created_time TEXT, source TEXT, nesting_depth INTEGER, parent_conversation_id TEXT)",
    )
    .unwrap();
    let cid = |n: usize| format!("00000000-0000-4000-8000-{:012}", n + 1);
    for n in 0..3 {
        db.execute(
            "INSERT INTO conversation_summaries VALUES (?1, ?2, ?3, 'CASCADE_RUN_STATUS_IDLE', 4, 2, \
             '2026-12-20T00:00:00Z', '2026-12-20T00:00:00Z', 'CORTEX_TRAJECTORY_SOURCE_IDE', 0, NULL)",
            rusqlite::params![
                cid(n),
                format!("Conversation {n}"),
                format!(r#"["file:///C:/work/project-{n}"]"#)
            ],
        )
        .unwrap();
    }
    drop(db);

    let key = home::key(HomeKind::Record, &desktop).unwrap();
    let store = Store::open_with(
        &product.join("config"),
        Options {
            migrate: true,
            check: true,
            clock: Box::new(|| EVENING),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap();
    for n in 0..150usize {
        let where_ = n % 4;
        let rec = json::from_str(&format!(
            r#"{{"interruption_id":"{:064x}","thread_id":"{}","turn_id":"00000000-0000-4000-8000-{:012}",
                "started_at":{},"completed_at":{},"ordinal":{n},"reset_at":{},
                "limit_type":"usage_limit","uncertain":false,"category":"usage_limit"}}"#,
            n + 1,
            cid(where_),
            10_000 + n,
            EVENING - 30.0,
            EVENING,
            EVENING + 3600.0
        ))
        .unwrap()
        .into_object()
        .unwrap();
        let reg = car_store::records::Register {
            home_key: if where_ == 2 {
                "0".repeat(64).into()
            } else {
                key.clone().into()
            },
            ..Default::default()
        };
        assert!(store.register(&rec, EVENING + 1.0, &reg).unwrap());
    }
    drop(store);

    let control = control_at(&product, &desktop);
    let calls = Arc::new(AtomicUsize::new(0));
    let reader = CountingNames {
        inner: control.labels().unwrap(),
        calls: calls.clone(),
    };
    let pending = control.list_pending(false, Some(&reader)).unwrap();
    assert_eq!(pending.len(), 150);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let history = control.history(Some(&reader)).unwrap();
    assert_eq!(history.len(), 150);
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    // Names match single-thread lookups; foreign home_key and missing conversation stay null.
    let single = control.labels().unwrap();
    for row in &pending[..8] {
        let thread = pyval::text(field(row, "thread_id")).unwrap();
        let expected = if thread != cid(2) {
            single.identities(&[thread]).remove(thread)
        } else {
            None
        };
        assert_eq!(
            field(row, "name"),
            expected
                .as_ref()
                .and_then(|m| m.get("name"))
                .unwrap_or(&Value::Null)
        );
        assert_eq!(
            field(row, "project"),
            expected
                .as_ref()
                .and_then(|m| m.get("project"))
                .unwrap_or(&Value::Null)
        );
    }

    // Damaged summaries DB costs the names alone; all 150 rows are still returned.
    fs::write(desktop.join("conversation_summaries.db"), b"not a db").unwrap();
    let degraded = control
        .list_pending(false, control.labels().as_deref())
        .unwrap();
    assert_eq!(degraded.len(), 150);
    assert!(degraded.iter().all(|r| field(r, "name") == &Value::Null));
}

/// Retired multi-home settings are absent from defaults/schema, dropped on read (even malformed), and refused on write.
#[test]
fn retired_multi_home_settings_dropped_on_read_and_refused_on_write() {
    let scene = Scene::new("parity-retired-homes");
    let product = scene.root.join("product");
    let desktop = scene.root.join("desktop");
    fs::create_dir_all(product.join("config")).unwrap();
    fs::create_dir_all(&desktop).unwrap();
    let control = control_at(&product, &desktop);

    let retired = [
        "codex_homes",
        "home_suggestions",
        "home_suggestions_dismissed",
    ];
    let defaults = settings::defaults();
    let described: Vec<String> = control
        .describe_settings()
        .iter()
        .map(|entry| pyval::text(field(entry, "name")).unwrap().to_owned())
        .collect();
    for key in retired {
        assert!(settings::field_named(key).is_none(), "{key}");
        assert!(!defaults.contains_key(key), "{key}");
        assert!(!described.iter().any(|n| n == key), "{key}");
    }

    // Valid and malformed retired keys both load cleanly and are dropped everywhere.
    for stored in [
        r#"{"config_version":2,"max_no_progress":5,"codex_homes":[{"path":"C:\\Users\\Example User\\.codex-work","alias":"Work"}],"home_suggestions":false,"home_suggestions_dismissed":["C:\\Users\\Example User\\.codex-other"]}"#,
        r#"{"config_version":2,"max_no_progress":5,"codex_homes":"not-a-list","home_suggestions":42,"home_suggestions_dismissed":{"bad":true}}"#,
    ] {
        let path = control.settings_path();
        fs::write(&path, stored).unwrap();
        let loaded = settings::load(&TestOs, &path).unwrap();
        let kept = settings::kept(&TestOs, &path).unwrap();
        let shown = control.get_settings().unwrap();
        assert_eq!(loaded["max_no_progress"], Value::from(5));
        for key in retired {
            assert!(!loaded.contains_key(key), "{key}");
            assert!(!kept.contains_key(key), "{key}");
            assert!(!shown.contains_key(key), "{key}");
        }
    }

    // Writing any retired key is refused across settings, Control, bridge, and MCP.
    let payloads = [
        (
            "codex_homes",
            r#"[{"path":"C:\\Users\\Example User\\.codex-work","alias":"Work"}]"#,
        ),
        ("home_suggestions", "false"),
        (
            "home_suggestions_dismissed",
            r#"["C:\\Users\\Example User\\.codex-other"]"#,
        ),
    ];
    let mut mcp = Server::new(&control);
    mcp.initialized = true;
    for (key, val) in payloads {
        let raw = json::from_str(&format!(r#"{{"{key}":{val}}}"#)).unwrap();
        let err = settings::validate_update(&TestOs, &raw).unwrap_err();
        assert!(
            err.message()
                .as_str()
                .unwrap()
                .contains(&format!("unknown setting: {key}"))
        );

        assert!(control.update_settings(&raw).is_err(), "control {key}");
        let map = raw.clone().into_object().unwrap();
        assert!(
            commands::run(&control, Command::Update, &map).is_err(),
            "bridge {key}"
        );

        let req = json::from_str(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"update_settings","arguments":{{"{key}":{val}}}}}}}"#
        ))
        .unwrap()
        .into_object()
        .unwrap();
        let reply = mcp.handle(&req).unwrap();
        assert_eq!(
            field(field(&reply, "result"), "isError"),
            &Value::Bool(true)
        );
    }

    // Restore defaults works cleanly without retired home keys.
    control
        .update_settings(&json::from_str(r#"{"max_no_progress":5}"#).unwrap())
        .unwrap();
    let restored = control.restore_defaults().unwrap();
    assert_eq!(
        restored["max_no_progress"],
        settings::defaults()["max_no_progress"]
    );
    for key in retired {
        assert!(!restored.contains_key(key));
    }
}

/// What a power cut leaves beside a state file of ours goes with a purge.
#[test]
fn an_unfinished_state_file_is_the_products_own() {
    let scene = Scene::new("unfinished");
    let root = scene.root.to_str().unwrap();
    let os = car_config::Os::here(false, Arc::new(car_watcher::app::Probe));
    let paths = car_config::Paths::new(Some(root), root, &|_| None, os).unwrap();
    paths.ensure().unwrap();
    for stem in ["relay-seen", "desktop-compat"] {
        let name = antigravity_io::files::temporary(stem).unwrap();
        let file = std::path::Path::new(&paths.state_dir).join(&name);
        fs::write(&file, "{}").unwrap();
        let owned = paths.owned_state_files();
        assert!(owned.iter().any(|one| one.ends_with(&name)), "{name}");
    }
}
