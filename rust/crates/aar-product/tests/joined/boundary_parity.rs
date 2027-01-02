//! A relay answer can be slow. Pausing recovery must still be possible while it is outstanding.
use crate::{app::*, engine_parity::fixture, evening::*};
use app_contract::traits::Undo;
use car_appjoin::hands::{Answering, Did, Hands, Reply};
use car_appjoin::{AppSource, Filled, Source};
use car_machine::json::{self, Value};
use std::rc::Rc;
use std::time::Duration;

struct Pause(Rc<Evening>, Rc<car_store::Store>, Box<dyn Hands>);
struct WhileWaiting(Rc<Evening>, Rc<car_store::Store>, Box<dyn Answering>);

impl Hands for Pause {
    fn act(&self, what: &Filled) -> Did {
        let Filled::Publish { file, .. } = what else {
            return self.2.act(what);
        };
        let db =
            rusqlite::Connection::open(self.0.files.scene.root.join("state/state.sqlite")).unwrap();
        let count: u32 = db.query_row(
            "SELECT count(*) FROM interruptions WHERE state='submitting' AND submitted_at IS NOT NULL",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(count, 1);
        db.busy_timeout(Duration::ZERO).unwrap();
        assert_eq!(
            db.execute_batch("BEGIN IMMEDIATE")
                .unwrap_err()
                .sqlite_error_code(),
            Some(rusqlite::ErrorCode::DatabaseBusy)
        );
        let Did::Done(pending) = self.2.act(what) else {
            panic!()
        };
        assert!(self.0.files.scene.at(file).is_file());
        Did::Done(Box::new(WhileWaiting(
            self.0.clone(),
            self.1.clone(),
            pending,
        )))
    }
    fn undo(&self, undo: &Undo, wait: Duration) {
        self.2.undo(undo, wait)
    }
}

impl Answering for WhileWaiting {
    fn reply(self: Box<Self>, _: Duration) -> Option<Reply> {
        let db =
            rusqlite::Connection::open(self.0.files.scene.root.join("state/state.sqlite")).unwrap();
        db.busy_timeout(Duration::ZERO).unwrap();
        db.execute_batch("BEGIN IMMEDIATE; ROLLBACK").unwrap();
        self.1.set_enabled(false, self.0.clock.get()).unwrap();
        self.2.reply(Duration::ZERO)
    }
}

#[test]
fn the_claim_is_durable_and_consent_ends_before_the_wait() {
    let e = fixture("pause");
    let mut rig = Rig::with_hands(&e, "state", |hands, store| {
        Box::new(Pause(e.clone(), store, hands))
    });
    rig.tick();
    e.clock.set(RESET + 60.);
    rig.tick();
    assert_eq!(rig.store.settings().unwrap()["enabled"], Value::Bool(false));
    assert!(e.sent.borrow().is_empty());
    assert_ne!(rig.state(), "submission_unknown");
}

#[test]
fn only_the_sources_own_classification_can_be_forwarded() {
    let rig = Rig::new(&fixture("classified"));
    let source = AppSource(rig.join.clone());
    let mut row = serde_json::json!({
        "thread_id":id(1).as_str(), "turn_id":event(&id(1), 1).as_str(),
        "ordinal":1, "status":"failed", "started_at":EVENING, "completed_at":EVENING+1.,
        "codexErrorInfo":"usageLimitExceeded"
    });
    let detect = |value: &serde_json::Value| {
        source
            .detect(&json::from_str(&value.to_string()).unwrap())
            .unwrap()
    };
    assert!(detect(&row).is_none());
    row["category"] = serde_json::json!([]);
    assert!(detect(&row).is_none());
    row["category"] = serde_json::json!("usage_limit");
    assert_eq!(text(&detect(&row).unwrap(), "category"), "usage_limit");
}

#[test]
fn an_auth_notice_from_before_the_step_got_a_completion_time_stays_told() {
    let e = fixture("told");
    let talk = Talk::new(2, &[(EVENING, Some(Error::Code(401)))]);
    e.files.write(&talk);
    let mut rig = Rig::new(&e);
    let previous = car_machine::domain::ids::interruption_id(
        &Value::from(talk.id.as_str()),
        &Value::from(event(&talk.id, 1).as_str()),
        &Value::Float(EVENING),
        &Value::from(1),
        &Value::Null,
    )
    .unwrap();
    assert!(
        rig.store
            .raise_notice(&previous, talk.id.as_str(), "terminal_auth", EVENING + 30.)
            .unwrap()
    );
    let policy = json::from_str(
        r#"{"notifications":true,"notify_needs_you":true,"notify_needs_you_auth":true}"#,
    )
    .unwrap();
    rig.engine.apply_policy(&policy, None);
    rig.tick();
    assert!(!rig.told().contains(&"needs_you_notice".to_owned()));
    assert_eq!(rig.records().len(), 1);
}

#[test]
fn publication_rechecks_the_same_run_and_the_exact_idle_conversation() {
    use app_antigravity::relay::document::REQUEST_FORMAT;
    use app_antigravity::relay::name::HomeKind;
    use app_contract::traits::Claim;
    use serde_json::json;
    let e = fixture("recheck");
    let files = &e.files;
    let parts = e.parts();
    let now = e.clock.get();
    files.beat(now - 1.);
    let name = "0123456789abcdef0123456789abcdef";
    let home = antigravity_io::home::key(HomeKind::Relay, &files.home()).unwrap();
    let row = json!({"format":REQUEST_FORMAT,"request_id":name,"conversation_id":id(1).as_str(),
        "text":format!("Continue. {MARK}"),"relay_identity":[7,EVENING-60.],"target_home_key":home,
        "created_at":now,"expires_at":now+30.});
    let file = format!("requests\\{name}.json");
    let answer = format!("results\\{name}.json");
    let marker = format!("claims\\{name}");
    let publish = |doc: &serde_json::Value| {
        parts.hands.act(&Filled::Publish {
            file: file.clone(),
            answer_at: answer.clone(),
            claim: Claim {
                make: marker.clone(),
                body: Vec::new(),
            },
            body: doc.to_string().into_bytes(),
        })
    };
    for (field, value) in [
        ("relay_identity", json!([7, EVENING - 61.])),
        ("relay_identity", json!([8, EVENING - 60.])),
        ("conversation_id", json!(id(2).as_str())),
        ("conversation_id", json!("not-a-uuid")),
        (
            "conversation_id",
            json!("00000000-0000-4000-8000-000000000000"),
        ),
    ] {
        let mut other = row.clone();
        other[field] = value;
        assert!(matches!(publish(&other), Did::Untouched(_)));
        assert!(!files.scene.at(&file).exists());
    }
    let db = files.summaries();
    let mut talk = e.talk.borrow().clone();
    talk.over["status"] = json!("CASCADE_RUN_STATUS_RUNNING");
    files.put_summary(&db, &talk);
    assert!(matches!(publish(&row), Did::Untouched(_)));
    files.put_summary(&db, &e.talk.borrow());
    let Did::Done(pending) = publish(&row) else {
        panic!()
    };
    // A relay has already taken the message but its child has not answered.
    std::fs::File::create_new(files.scene.at(&marker)).unwrap();
    assert!(pending.reply(Duration::from_millis(750)).is_none());
    assert!(!files.scene.at(&answer).exists());
    assert!(matches!(publish(&row), Did::Unclear(_)));
}

#[test]
fn standard_plugin_names_fit_and_commands_use_the_installed_folder() {
    use antigravity_plugin::payload::{Edition, payload};
    use serde_json::{Value, json};
    let e = fixture("plugin files");
    let root = &e.files.scene.root;
    let target = root.join("installed plugin");
    let files = payload(root, &target, Edition::Standard, b"relay", b"stop", b"mcp").unwrap();
    let read = |key: &str| serde_json::from_slice::<Value>(&files[key]).unwrap();
    let manifest = read("plugin.json");
    assert_eq!(manifest.as_object().unwrap().len(), 5);
    assert_eq!(
        manifest["$schema"],
        "https://antigravity.google/schemas/v1/plugin.json"
    );
    assert_eq!(manifest["name"], "antigravity-auto-resume");
    assert_eq!(manifest["displayName"], "Antigravity Auto Resume");
    assert_eq!(manifest["version"], "0.1.4");
    let description = manifest["description"].as_str().unwrap();
    assert!(description.chars().count() <= 200);
    for word in ["settings panel", "tools", "skill", "relay"] {
        assert!(description.contains(word));
    }
    let side = read("sidecars/relay/sidecar.json");
    assert_eq!(side.as_object().unwrap().len(), 6);
    assert_eq!(side["restart_policy"], "on-failure");
    assert_eq!(
        side["command"],
        json!(target.join("sidecars\\relay\\relay.exe"))
    );
    assert_eq!(side["args"], json!([root.join("app\\src")]));
    assert_eq!(
        side["env"],
        json!({
            "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME":root,
            "ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION":"standard"
        })
    );
    let hooks = read("hooks.json");
    let stop = &hooks["antigravity-auto-resume-passive-stop"]["Stop"][0];
    assert_eq!(stop["timeout"], 10);
    assert_eq!(stop["type"], "command");
    assert_eq!(
        stop["command"],
        format!(
            r#""{}" "{}" "{}""#,
            target.join("scripts\\on_stop.exe").display(),
            root.join("app\\src").display(),
            root.display()
        )
    );
    let servers = read("mcp_config.json");
    let servers = servers["mcpServers"].as_object().unwrap();
    assert_eq!(servers.len(), 1);
    let server = servers.keys().next().unwrap();
    let golden: Value = serde_json::from_str(include_str!("../../golden/mcp_014.json")).unwrap();
    let call = golden["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["case"] == "tools_list")
        .unwrap();
    let tools = call["response"]["result"]["tools"].as_array().unwrap();
    assert!(!tools.is_empty());
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let plugin = manifest["name"].as_str().unwrap();
        let full = format!("mcp_{plugin}_{server}_{name}");
        assert!(full.len() <= 64, "{full}");
    }
}

// Like the Python source check, this guard covers the relay and the stop hook themselves.
#[test]
fn the_relay_names_no_private_service_and_never_reads_the_address() {
    let sources = [
        include_str!("../../../antigravity-plugin/src/lib.rs"),
        include_str!("../../../antigravity-plugin/src/stop.rs"),
        include_str!("../../../antigravity-plugin/src/bin/relay.rs"),
        include_str!("../../../antigravity-plugin/src/bin/on_stop.rs"),
        include_str!("../../../antigravity-plugin/src/desktop.rs"),
        include_str!("../../../antigravity-plugin/src/agentapi.rs"),
        include_str!("../../../antigravity-plugin/src/win.rs"),
    ]
    .join("\n");
    for word in [
        "csrf",
        "token",
        "hub_",
        "retrieveuserquotasummary",
        "x-codeium",
    ] {
        assert!(!sources.to_lowercase().contains(word), "{word}");
    }
    let flat: String = sources.split_whitespace().collect();
    assert_eq!(flat.matches("ANTIGRAVITY_LS_ADDRESS").count(), 1);
    assert!(flat.contains(
        r#"GetEnvironmentVariableW(windows_sys::w!("ANTIGRAVITY_LS_ADDRESS"),ptr::null_mut(),0,"#
    ));
    for call in flat.split("env::var").skip(1) {
        assert!(
            ["_os(key)", "(EDITION)", "_os(\"PATH\")", "_os(\"PATHEXT\")"]
                .iter()
                .any(|prefix| call.starts_with(prefix))
        );
    }
    for call in flat.replace("plain_folder(", "").split("folder(").skip(1) {
        let key = call.split(')').next().unwrap();
        assert!(
            matches!(
                key,
                "key:&str"
                    | "HOME"
                    | "RELAY_HOME"
                    | "\"HOME\""
                    | "\"USERPROFILE\""
                    | "\"ANTIGRAVITY_HOME\""
                    | "\"LOCALAPPDATA\""
            ),
            "{key}"
        );
    }
}

#[test]
fn a_requested_check_and_the_last_check_both_use_the_blocked_pool() {
    use car_appjoin::{AppBackend, Backend};
    let e = fixture("last check");
    e.third_left.set(Some(1.));
    let mut rig = Rig::new(&e);
    rig.tick();
    let row = &rig.records()[0];
    let key = text(row, "interruption_id");
    let thread = text(row, "thread_id");
    assert!(
        rig.store
            .ask_usage_check(&key, e.clock.get(), "gui")
            .unwrap()
    );
    e.clock.set(EVENING + 65.);
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    let shown = rig.store.usage_checks_shown(EVENING).unwrap();
    let Some(Value::Object(shown)) = shown.get(key.as_str()) else {
        panic!("{shown:?}")
    };
    assert_eq!(text(shown, "read"), "still_limited");
    assert_eq!(shown.get("lifted"), Some(&Value::Bool(false)));

    // Both resets passed. The first reading allows the attempt, the second only allows the other pool.
    e.clock.set(OTHER_RESET + 60.);
    e.beat();
    let backend = AppBackend(rig.join.clone());
    let app = backend.app_for_thread(&thread).unwrap();
    backend.usage_about(&thread);
    rig.engine.clear_usage_cache();
    let Value::Object(ref usage) = rig.engine.usage().unwrap() else {
        panic!()
    };
    assert_eq!(usage.get("available"), Some(&Value::Bool(true)));
    e.left.set(Some(0.));
    rig.engine.clear_usage_cache();
    let limits = rig.engine.limits();
    rig.engine
        .dispatch(
            row,
            &app,
            &mut Default::default(),
            &limits,
            None,
            None,
            false,
            false,
        )
        .unwrap();
    assert_eq!(rig.state(), "waiting_for_usage", "{:?}", rig.told());
    assert_eq!(
        text(&rig.records()[0], "last_error"),
        "usage_recheck_failed"
    );
    assert!(e.requests.borrow().is_empty());
}

#[test]
fn the_power_decision_waits_for_each_blocker_in_the_bound_home() {
    use car_policy::settings::poweraction::judge_activity;
    let e = fixture("after work");
    let rig = Rig::new(&e);
    e.beat();
    let source = AppSource(rig.join.clone());
    let decision = || {
        let result = source
            .activity(
                &[id(1).as_str().to_owned()],
                e.clock.get(),
                &Value::Float(EVENING - 3600.),
            )
            .unwrap();
        judge_activity(&Value::Object(result))
    };
    let mut talk = e.talk.borrow().clone();
    let db = e.files.summaries();
    talk.over["status"] = serde_json::json!("CASCADE_RUN_STATUS_RUNNING");
    e.files.put_summary(&db, &talk);
    assert_eq!(decision(), Some("turn_running"));
    e.files.put_summary(&db, &e.talk.borrow());
    let steps = e.files.steps(&talk.id);
    steps
        .execute("UPDATE steps SET status=11 WHERE idx=2", [])
        .unwrap();
    assert_eq!(decision(), Some("queued_input"));
    steps
        .execute("UPDATE steps SET status=3 WHERE idx=2", [])
        .unwrap();
    assert_eq!(decision(), None);
    let request = serde_json::json!({"created_at":e.clock.get()-1.});
    let name = format!("requests_bound/{}.json", "a1".repeat(16));
    std::fs::write(e.files.scene.at(&name), request.to_string()).unwrap();
    assert_eq!(decision(), Some("queued_input"));
    e.files.append(&talk.id, b"{");
    assert_eq!(decision(), Some("codex_unknown"));
}

#[test]
fn two_future_resets_keep_the_engine_from_asking_for_a_reading() {
    let e = fixture("held pools");
    let mut other = Talk::new(2, &[(EVENING, Some(Error::Limit(CLAUDE, OTHER_RESET)))]);
    other.over = serde_json::json!({"workspace_uris":"[]"});
    e.files.write(&other);
    e.other.replace(Some(other));
    let mut rig = Rig::new(&e);
    rig.tick();
    e.clock.set(RESET - 1.);
    rig.tick();
    assert_eq!(rig.records().len(), 2);
    assert!(
        rig.records()
            .iter()
            .all(|row| text(row, "state") == "waiting_reset")
    );
    assert!(e.sent.borrow().is_empty());
    assert_eq!(e.reads.get(), 0);
}

#[test]
fn a_person_can_finish_the_parent_while_a_child_has_its_own_stop() {
    let e = fixture("parent");
    let mut child = Talk::stopped(2);
    child.over = serde_json::json!({
        "parent_conversation_id":id(1).as_str(), "nesting_depth":1, "workspace_uris":"[]"
    });
    e.files.write(&child);
    let mut rig = Rig::new(&e);
    rig.tick();
    assert_eq!(rig.records().len(), 1);
    assert_eq!(text(&rig.records()[0], "thread_id"), id(1).as_str());
    e.clock.set(RESET + 60.);
    e.arrives("Already continued", None);
    rig.tick();
    assert_eq!(rig.state(), "superseded_by_user");
    assert!(e.sent.borrow().is_empty());
}

#[test]
fn unknown_codes_are_health_evidence_only() {
    let evening = fixture("unknown-health");
    evening
        .files
        .write(&Talk::new(2, &[(EVENING, Some(Error::Code(999)))]));
    let mut rig = Rig::new(&evening);
    let source = AppSource(rig.join.clone());
    let since = EVENING - 60.;
    let detected = source.latest_failures(since, &[], true, true).unwrap();
    assert_eq!(detected.len(), 1);
    assert_eq!(text(&detected[0], "thread_id"), id(1).as_str());
    let passed = source
        .passed_over(since, RESET, &Default::default())
        .unwrap();
    let health = source.health_failures(since).unwrap();
    assert_eq!(health.len(), 1, "{health:?}");
    assert_eq!(text(&health[0], "native_code"), "Code999");
    assert!(source.health_failures(RESET).unwrap().is_empty());
    assert_eq!(
        source
            .passed_over(since, RESET, &Default::default())
            .unwrap(),
        passed
    );
    rig.tick();
    assert_eq!(rig.records().len(), 1);
    assert_eq!(text(&rig.records()[0], "thread_id"), id(1).as_str());
    assert!(rig.evening.sent.borrow().is_empty());
}
