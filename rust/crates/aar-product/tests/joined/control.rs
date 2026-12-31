//! The control layer of the made-up evening's product: what the window, the panel and the tool server ask.
use crate::evening::*;
use aar_product::Antigravity;
use car_control::{
    Control,
    host::SystemHost,
    mcp::server::Server,
    oncewords::{MAX_ENTRIES, OnceWords},
};
use car_machine::{
    json::{self, Map, Value},
    pyval,
};
use car_policy::plug::Guarded;
use car_watcher::{checkhost::WatcherHost, join::engine::Words, parts::AppParts};
use std::{rc::Rc, sync::Arc};

/// The published product keeps its state in this folder of its own.
const CONFIG: &str = "config";

fn control(evening: &Rc<Evening>) -> Control {
    let root = evening.files.scene.root.to_str().unwrap();
    let product = Arc::new(Antigravity::keeping_data_in(&evening.files.home()));
    let host = SystemHost::for_app(root, product.clone());
    let plug = Arc::new(Guarded::null());
    let host = WatcherHost::system(Arc::new(host), plug.clone(), root)
        .with_parts(product as Arc<dyn AppParts>);
    let paths = car_watcher::app::paths(Some(root), root).unwrap();
    Control::new(paths, Arc::new(host), plug)
}

fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
    pyval::get(value, name).unwrap()
}

fn only(value: &Value) -> &Value {
    let Value::Array(all) = value else {
        panic!("{value:?}")
    };
    assert_eq!(all.len(), 1);
    &all[0]
}

/// The Dashboard's Rescan goes by our own judge: nothing changes while the stop stands, and a person's newer work ends it.
#[test]
fn rescan_is_judged_by_this_products_rules() {
    rescanned(
        "control-rescan",
        "A task of the person's own",
        "superseded_by_user",
    );
}

/// The continuation was delivered: 0.1.4 counts it so (`store/actions.py` `rescan_apply`) and says nothing of a person.
#[test]
#[ignore = "the shared store writes every retired record as a person's newer work"]
fn rescan_of_a_marker_that_arrived_is_a_delivery() {
    rescanned("control-delivered", "", "superseded");
}

/// `words` arrive after the stop. None: the record's own marker.
fn rescanned(name: &str, words: &str, state: &str) {
    let evening = Evening::new(name);
    evening.talk.borrow_mut().over = serde_json::json!({"workspace_uris": "[]"});
    let files = &evening.files;
    files.put_summary(&files.summaries(), &evening.talk.borrow());
    let mut rig = Rig::open(&evening, CONFIG);
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    let control = control(&evening);
    let rescan = || control.rescan("gui", false).unwrap();
    let first = rescan();
    assert_eq!(field(&first, "rechecked"), &1.into(), "{first:?}");
    assert_eq!(rig.state(), "waiting_reset");
    evening.clock.set(RESET - 1800.);
    let marker = text(&rig.records()[0], "marker");
    evening.arrives(if words.is_empty() { &marker } else { words }, None);
    let second = rescan();
    assert_eq!(field(&second, "retired"), &1.into(), "{second:?}");
    assert_eq!(rig.state(), state);
}

/// A record carries the folder's key, the main folder's too, so the list says whose conversation waits.
#[test]
fn the_main_folders_records_are_named() {
    let evening = Evening::new("control-names");
    let mut rig = Rig::open(&evening, CONFIG);
    rig.tick();
    let control = control(&evening);
    let names = control.labels();
    let rows = control.list_pending(false, names.as_deref()).unwrap();
    let row = only(&Value::Array(rows)).clone();
    assert_eq!(field(&row, "name"), &"Sample".into(), "{row:?}");
}

/// What the page's registration says (`assets/panel/REGISTRATION.md`), as 0.1.4 answers it.
#[test]
fn the_settings_page_is_offered_to_antigravity() {
    let evening = Evening::new("control-page");
    drop(Rig::open(&evening, CONFIG));
    let control = control(&evening);
    let mut server = Server::new(&control);
    let mut ask = |method: &str, params: &str| {
        let request =
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{params}}}"#);
        let request = json::from_str(&request).unwrap().into_object().unwrap();
        field(&server.handle(&request).unwrap(), "result").clone()
    };
    let same = |value: &Value, text: &str| assert_eq!(value, &json::from_str(text).unwrap());
    let uri = "ui://antigravity-auto-resume/settings";
    let listed = ask("resources/list", "{}");
    let page = only(field(&listed, "resources"));
    assert_eq!(field(page, "uri"), &uri.into());
    assert_eq!(field(page, "mimeType"), &"text/html;profile=mcp-app".into());
    let tools = ask("tools/list", "{}");
    let Value::Array(tools) = field(&tools, "tools") else {
        panic!()
    };
    let with_meta: Vec<_> = tools
        .iter()
        .filter(|tool| matches!(tool, Value::Object(map) if map.contains_key("_meta")))
        .collect();
    let [open] = with_meta[..] else {
        panic!("one tool opens the page: {}", with_meta.len())
    };
    assert_eq!(
        field(open, "name"),
        &car_brand::names::THIS.tool_open_settings.into()
    );
    same(
        field(open, "_meta"),
        r#"{"ui": {"resourceUri": "ui://antigravity-auto-resume/settings"},
            "com.google.antigravity/ui": {"entrypoints": [
                {"type": "aux_pane", "title": "Auto Resume"}, {"type": "global", "title": "Auto Resume"}]}}"#,
    );
    let read = ask("resources/read", &format!(r#"{{"uri":"{uri}"}}"#));
    let content = only(field(&read, "contents"));
    let Value::Object(content) = content else {
        panic!()
    };
    let mut keys: Vec<_> = content.keys().filter_map(|key| key.as_str()).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["mimeType", "text", "uri"]);
    let html = pyval::text(&content["text"]).unwrap();
    for asset in [
        include_str!("../../assets/panel/panel.js"),
        include_str!("../../assets/panel/panel.css"),
    ] {
        let first = asset.lines().find(|line| line.len() > 40).unwrap();
        assert!(html.contains(first.trim_end()), "{first}");
    }
    assert!(!html.contains("openai"));
}

/// A list that cannot be read is no empty list.
#[test]
fn a_checkup_that_could_not_look_says_so() {
    let evening = Evening::new("control-checkup");
    drop(Rig::open(&evening, CONFIG));
    let control = control(&evening);
    let home = evening.files.scene.root.clone();
    let summary = || {
        let result = control.host.checkup(&home).unwrap();
        pyval::text(field(&result, "summary")).unwrap().to_owned()
    };
    let before = summary();
    assert_ne!(before, "unknown");
    let list = evening.files.summaries();
    list.execute("ALTER TABLE conversation_summaries RENAME TO other", [])
        .unwrap();
    drop(list);
    assert_eq!(summary(), "unknown", "it was {before}");
}

/// Messages for one time, left behind by recoveries that ended, make room for the next one. The main folder has a key here,
/// and the engine sweeps for the main folder only.
#[test]
fn messages_for_recoveries_that_ended_are_swept() {
    let evening = Evening::new("control-drafts");
    let mut rig = Rig::open(&evening, CONFIG);
    rig.tick();
    let control = control(&evening);
    let file = control.paths.once_words_file.clone();
    std::fs::create_dir_all(std::path::Path::new(&file).parent().unwrap()).unwrap();
    let held = OnceWords::of(&file, &*control.host);
    let put = |key: &str| {
        let written = held.put(key, &"For this time".into(), None, || Ok::<(), ()>(()));
        written.is_ok_and(|done| done)
    };
    let waiting = text(&rig.records()[0], "interruption_id");
    assert!(put(&waiting));
    let ended = |n: usize| format!("{n:064x}");
    assert!((1..MAX_ENTRIES).all(|n| put(&ended(n))));
    assert!(!put(&ended(MAX_ENTRIES)), "the file is full");
    rig.engine.once_words = Some(Box::new(Words::of(file.clone(), control.host.clone())));
    rig.tick();
    assert_eq!(held.count(), Ok(1));
    assert!(held.words(&waiting).unwrap().is_some());
    assert!(put(&ended(MAX_ENTRIES)));
}

/// A person's words may begin like an option of the program that carries them.
#[test]
fn words_that_look_like_an_option_go_with_a_space_before_them() {
    let evening = Evening::new("control-option");
    let mut rig = Rig::new(&evening);
    let values = r#"{"continuation_style": "custom", "custom_message_mode": "global", "custom_message": "--go on"}"#;
    rig.engine
        .apply_policy(&json::from_str(values).unwrap(), None);
    rig.run(RESET + 600., 60.);
    let sent = evening.sent.borrow();
    let [words] = &sent[..] else {
        panic!("{sent:?} {:?}", rig.told())
    };
    assert!(words.starts_with(" --go on"), "{words}");
    let row = &rig.records()[0];
    assert!(
        ["turn_completed", "recovered"].contains(&text(row, "state").as_str()),
        "{row:?}"
    );
    let _: &Map = row;
}
