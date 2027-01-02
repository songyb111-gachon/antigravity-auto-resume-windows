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
use std::{path::Path, rc::Rc, sync::Arc};

/// The published product keeps its state in this folder of its own.
const CONFIG: &str = "config";

fn control(evening: &Rc<Evening>) -> Control {
    control_at(&evening.files.scene.root, &evening.files.home())
}

/// The product installed in `root`, over the Antigravity folder `desktop`.
pub fn control_at(root: &Path, desktop: &Path) -> Control {
    let root = root.to_str().unwrap();
    let product = Arc::new(Antigravity::keeping_data_in(desktop).with_rows());
    let host = SystemHost::for_app(root, product.clone());
    let plug = Arc::new(Guarded::null());
    let host = WatcherHost::system(Arc::new(host), plug.clone(), root)
        .with_parts(product as Arc<dyn AppParts>);
    let paths = car_watcher::app::paths(Some(root), root).unwrap();
    Control::new(paths, Arc::new(host), plug)
}

pub fn field<'a>(value: &'a Value, name: &str) -> &'a Value {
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

/// The plugin beside Antigravity's folder: whose it is, and a sentence of this product for each thing wrong with it.
#[test]
fn the_plugins_copy_is_told_in_this_products_words() {
    let scene = crate::world::Scene::new("control-plugin");
    let product = scene.root.join("product");
    std::fs::create_dir_all(&product).unwrap();
    let control = control_at(&product, &scene.root.join("gemini/antigravity"));
    let folder = scene
        .root
        .join("gemini/config/plugins/antigravity-auto-resume");
    let told = |edition: Option<&str>, home: &Path| {
        if let Some(edition) = edition {
            let relay = folder.join("sidecars/relay");
            std::fs::create_dir_all(&relay).unwrap();
            let name = r#"{"name":"antigravity-auto-resume"}"#;
            std::fs::write(folder.join("plugin.json"), name).unwrap();
            let env = serde_json::json!({"env": {"ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION": edition,
                "ANTIGRAVITY_AUTO_RESUME_RELAY_HOME": home}});
            std::fs::write(relay.join("sidecar.json"), env.to_string()).unwrap();
        }
        let copy = control.plugin_copy();
        assert_eq!(field(&copy, "installed"), &"standard".into());
        let reason = pyval::get(&copy, "reason").ok().and_then(pyval::text);
        if let Some(reason) = reason {
            let key = format!("diag.plugin_copy.{reason}");
            assert!(car_words::l10n::text(&key, "en", &[]).is_some(), "{key}");
        }
        let word = |name| field(&copy, name).clone();
        let reason = reason.map(str::to_owned);
        (word("state"), word("copy"), word("matches"), reason)
    };
    let said = |state: &str, copy: Value, matches: bool, reason: Option<&str>| {
        let reason = reason.map(str::to_owned);
        (state.into(), copy, matches.into(), reason)
    };
    assert_eq!(
        told(None, &product),
        said("missing", Value::Null, false, Some("missing"))
    );
    assert_eq!(
        told(Some("standard"), &product),
        said("present", "standard".into(), true, None)
    );
    assert_eq!(
        told(Some("advanced"), &product),
        said("present", "advanced".into(), false, Some("mismatch"))
    );
    let other = said(
        "other_installation",
        "standard".into(),
        false,
        Some("other_installation"),
    );
    assert_eq!(told(Some("standard"), &scene.root), other);
    assert_eq!(
        told(Some("third"), &product),
        said("unreadable", Value::Null, false, Some("unreadable"))
    );
}

/// The status and the checkup show the relay, and never where the conversations lie.
#[test]
fn the_desktop_is_shown_in_the_status() {
    let evening = Evening::new("control-desktop");
    drop(Rig::open(&evening, CONFIG));
    let control = control(&evening);
    let relay = Path::new(&control.paths.home).join(product_names::RELAY_DIR);
    std::fs::create_dir_all(&relay).unwrap();
    let now = car_watcher::clock::wall().floor();
    let own = app_antigravity::relay::document::Identity {
        pid: 7,
        started_at: now - 60.,
    };
    let beat = app_antigravity::relay::document::beat_document(own, now, "1").unwrap();
    std::fs::write(relay.join("heartbeat.json"), beat.to_string()).unwrap();
    let status = control.get_status().unwrap();
    let Value::Object(desktop) = field(&status, "desktop") else {
        panic!("{status:?}")
    };
    for (name, value) in [
        ("home_found", Value::Bool(true)),
        ("relay_word", "on".into()),
        ("version", Value::Null),
    ] {
        assert_eq!(desktop[name], value, "{name}");
    }
    for name in ["home", "identity", "reported"] {
        assert!(!desktop.contains_key(name), "{name}");
    }
    let checked = control.host.checkup(&evening.files.scene.root).unwrap();
    let Value::Array(lines) = field(&checked, "lines") else {
        panic!("{checked:?}")
    };
    // The checkup speaks the language of the PC it runs on.
    let agy = desktop["quota_found"] == Value::Bool(true);
    let wanted = |locale: &&str| {
        let word = |key: &str| car_words::l10n::text(key, locale, &[]).unwrap();
        let fields = [
            ("version", word("check.unknown")),
            ("relay", word("desktop.relay.on")),
            (
                "quota",
                word(if agy {
                    "check.found"
                } else {
                    "check.not_found"
                }),
            ),
        ];
        car_words::l10n::text("check.desktop", locale, &fields).unwrap()
    };
    let said: Vec<String> = car_words::l10n::LOCALES.iter().map(wanted).collect();
    assert!(
        lines
            .iter()
            .any(|line| said.iter().any(|said| pyval::text(line) == Some(said))),
        "{lines:?}"
    );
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

#[test]
fn display_only_desktop_folder_and_local_evidence() {
    let e = Evening::new("local-card");
    let control = control(&e);
    let view = control.compatibility(&Map::new()).unwrap();
    let Value::Array(rows) = field(&view, "rows") else {
        panic!()
    };
    let expected = [
        "desktop.home",
        "desktop.version",
        "compat.reported",
        "compat.local",
        "desktop.compat",
        "compat.data",
        "desktop.relay",
        "compat.route",
        "desktop.agy",
    ];
    assert_eq!(rows.len(), expected.len());
    for (row, label) in rows.iter().zip(expected) {
        assert_eq!(field(row, "label"), &Value::from(label));
    }
    assert_eq!(
        field(&rows[0], "value"),
        &Value::from(e.files.home().to_str().unwrap())
    );
    assert_eq!(field(&rows[7], "value"), &Value::from("compat.route.relay"));
    let plain = control.bundle_compatibility().into_object().unwrap();
    for key in [
        "rows",
        "home",
        "identity",
        "notices",
        "meanings",
        "card_locale",
        "relay_word",
    ] {
        assert!(!plain.contains_key(key), "{key}");
    }
    let bundle = control
        .collect_bundle(&car_control::diagnostics::Redactor::new(&control))
        .unwrap();
    assert!(pyval::get(&bundle, "compatibility_report").is_ok());
}
