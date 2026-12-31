//! A made-up product's parts in Codex's place: one tick of the real loop, then the control layer's answers, over
//! temporary folders. Codex's folder is there too, with a name for the same conversation that must never be seen: the
//! only process started is this test again, with an environment of its own.
#[path = "r7_tick/isolated.rs"]
mod isolated;
#[path = "other_product/madeup.rs"]
mod madeup;
include!("other_product/primary.rs");
include!("other_product/keys.rs");
include!("other_product/pools.rs");
include!("other_product/check.rs");

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use car_control::Control;
use car_control::host::{Host, SystemHost};
use car_machine::json::{Map, NULL, Str, Value};
use car_policy::plug::Guarded;
use car_store::records::Register;
use car_watcher::api::{Act, Watcher};
use car_watcher::app::{App, Start};
use car_watcher::checkhost::WatcherHost;
use car_watcher::parts::AppParts;
use car_watcher::watchloop::{self, Loop, World};
use madeup::{Madeup, THREAD, TURN};

const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn at<'a>(value: &'a Value, key: &str) -> &'a Value {
    match value {
        Value::Object(map) => map.get(key).unwrap_or(&NULL),
        _ => &NULL,
    }
}

/// Codex's own state with another name for the conversation: whoever reads it is found out.
fn trap(codex_home: &str) {
    std::fs::create_dir_all(Path::new(codex_home).join("sessions")).unwrap();
    let db = car_store::session::connect(&Path::new(codex_home).join("state_5.sqlite")).unwrap();
    db.execute_batch(&format!(
        "CREATE TABLE threads(id TEXT PRIMARY KEY, rollout_path TEXT, source TEXT, thread_source TEXT, archived INTEGER,
                              history_mode TEXT, name TEXT, cwd TEXT, project_id TEXT);
         INSERT INTO threads(id, name) VALUES('{THREAD}', 'read from Codex');"
    ))
    .unwrap();
}

fn waiting() -> Map {
    Map::from_iter([
        (Str::from("thread_id"), Value::from(THREAD)),
        ("turn_id".into(), Value::from(TURN)),
        ("completed_at".into(), Value::Float(110.0)),
        ("started_at".into(), Value::Float(105.0)),
        ("ordinal".into(), Value::from(2)),
        ("interruption_id".into(), Value::from(KEY)),
        ("reset_at".into(), Value::Float(150.0)),
        ("limit_type".into(), Value::from("madeup.week")),
        ("uncertain".into(), Value::Bool(false)),
        ("category".into(), Value::from("usage_limit")),
    ])
}

/// The program's parts and hosts as `Watcher::start_app` and car-bin `main_for_app` put them together.
fn program(test: &str) -> Option<(Start, Arc<Madeup>)> {
    let parts = Arc::new(Madeup::default());
    let mut start = isolated::start(test, parts.maker())?;
    trap(&start.codex_home);
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap()).join("madeup data");
    std::fs::create_dir_all(&home).unwrap();
    *parts.home.lock().unwrap() = home.to_string_lossy().into_owned();
    start.host = Arc::new(SystemHost::for_app(&start.project_root, parts.clone()));
    start.codex_home = start.host.codex_home();
    assert_eq!(start.codex_home, home.to_string_lossy());
    Some((start, parts))
}

fn root_of(app: &App) -> String {
    let root = Path::new(&app.paths.home).join("app");
    root.to_string_lossy().into_owned()
}

fn control_of(app: &App, parts: Arc<dyn AppParts>) -> Control {
    let (plug, root) = (Arc::new(Guarded::null()), root_of(app));
    let inner = Arc::new(SystemHost::for_app(&root, parts.clone()));
    let host = WatcherHost::system(inner, plug.clone(), &root).with_parts(parts);
    Control::new(app.paths.clone(), Arc::new(host), plug)
}

#[test]
fn the_loop_and_the_control_layer_run_on_another_products_parts() {
    let Some((start, parts)) =
        program("the_loop_and_the_control_layer_run_on_another_products_parts")
    else {
        return;
    };
    let (events, codex_home) = (
        start.events.clone(),
        std::env::var(car_config::names::ENV_CODEX_HOME).unwrap(),
    );
    let mut app = App::new(start);
    {
        let (store, _) = app.open_store().unwrap();
        store
            .register(&waiting(), 100.0, &Register::default())
            .unwrap();
    }

    // One tick, its engine joined by the product.
    assert_eq!(watchloop::run(&mut app, &mut Loop::new(), false, None), 0);
    let log = std::fs::read_to_string(&app.paths.log_file).unwrap();
    assert!(!log.contains("failed ("), "{log}");
    assert_eq!(parts.count("maker"), 1);
    assert_eq!(parts.count("tick"), 1);
    let mut shown = String::new();
    while let Some(event) = events.next(Duration::ZERO) {
        shown.push_str(&car_machine::json::to_string(&event, &Default::default()).unwrap());
    }
    assert!(
        shown.contains(madeup::NAME),
        "the popup has no names: {shown}"
    );

    // Status, and pause and resume.
    let control = control_of(&app, parts.clone());
    for on in [false, true] {
        control.set_enabled(on).unwrap();
        let status = control.get_status().unwrap();
        assert_eq!(at(&status, "enabled"), &Value::Bool(on), "{status:?}");
    }
    let listed = control
        .list_pending(false, control.labels().as_deref())
        .unwrap();
    assert_eq!(at(&listed[0], "name"), &Value::from(madeup::NAME));

    // What the product has no notion of is refused or said to be missing, never "all is well".
    let view = control.compatibility(&Map::new()).unwrap();
    assert_eq!(at(&view, "status"), &Value::from("not_offered"));
    assert_eq!(at(&view, "overall"), &Value::from("unknown"));
    let live = Map::from_iter([(Str::from("live"), Value::Bool(true))]);
    assert!(control.compatibility(&live).is_err());
    assert!(control.compat_refresh().is_err());
    let check = control.detection_check().unwrap();
    assert_eq!(at(at(&check, "codex"), "engine_found"), &Value::Null);
    if car_config::names::lacks("homes") {
        assert!(matches!(&check, Value::Object(map) if !map.contains_key("homes")));
    } else {
        let Value::Array(homes) = at(&check, "homes") else {
            panic!("no homes: {check:?}")
        };
        assert_eq!(at(&homes[0], "history_written"), &Value::Float(1_000.0));
        assert_eq!(at(&homes[0], "readable"), &Value::Bool(false));
    }

    // Rescan: the product's own records show later work, so the recovery is retired.
    let found = control.rescan("gui", false).unwrap();
    assert_eq!(at(&found, "scanned"), &Value::from(1), "{found:?}");
    assert_eq!(at(&found, "retired"), &Value::from(1), "{found:?}");
    assert_eq!(parts.count("evidence"), 1);

    // The trap would have worked: Codex's own parts read the other name there.
    let codex = car_control::parts::codex::parts();
    let names = codex.names(control.host.os(), &codex_home, None).unwrap();
    assert_eq!(
        names.identities(&[THREAD])[THREAD].get("name"),
        Some(&Value::from("read from Codex"))
    );
    assert!(!shown.contains("read from Codex"));
}

/// The watcher of `car_start` itself, started for the other product: it ticks the engine that product joined.
#[test]
fn a_watcher_started_for_another_product_runs_its_engine() {
    let Some((start, parts)) = program("a_watcher_started_for_another_product_runs_its_engine")
    else {
        return;
    };
    let (home, app) = (start.paths.home.clone(), start.project_root.clone());
    drop(start);
    let image = Path::new(&app).join("bin").join(car_config::names::HOST);
    std::fs::create_dir_all(image.parent().unwrap()).unwrap();
    std::fs::write(&image, b"").unwrap();
    // As an installation says where its home is; without it the launcher starts nothing.
    let named = Value::Object(Map::from_iter([(Str::from("home"), Value::from(&*home))]));
    let named = car_machine::json::to_string(&named, &Default::default()).unwrap();
    std::fs::write(Path::new(&home).join("runtime.json"), named).unwrap();
    let argv = ["--home", &home, "run"].map(Value::from).to_vec();
    let request = Map::from_iter([
        (Str::from("argv"), Value::Array(argv)),
        ("image".into(), Value::from(&*image.to_string_lossy())),
    ]);
    let watcher = Watcher::start_app(
        &Value::Object(request),
        car_watcher::api::null,
        &app,
        parts.clone(),
    )
    .unwrap();
    let (mut asked, mut ended) = (false, Value::Null);
    let until = std::time::Instant::now() + Duration::from_secs(60);
    while std::time::Instant::now() < until && ended == Value::Null {
        if !asked && parts.count("tick") > 0 {
            assert_eq!(watcher.stop(), 1);
            asked = true;
        }
        let Some(event) = watcher.next_event(Duration::from_millis(100)) else {
            continue;
        };
        let Value::Str(kind) = at(&event, "kind") else {
            continue;
        };
        match kind.as_str() {
            Some("surfaces") => drop(watcher.act(Act::TrayStarted(&Map::new()))),
            Some("close") => drop(watcher.act(Act::Closed)),
            Some("ended") => ended = event,
            _ => {}
        }
    }
    let logs = Path::new(&home).join("logs");
    let said = ["launcher.log", "auto-resume.log"]
        .map(|name| std::fs::read_to_string(logs.join(name)).unwrap_or_default());
    assert!(asked, "no tick of the product's engine: {said:?}");
    assert_eq!(at(&ended, "exit_code"), &Value::from(0));
    watcher.join();
    // Once by `program`, once by the watcher.
    assert_eq!(parts.count("maker"), 2);
}

/// A program that hands its parts to the host and forgets the watcher's: Codex's reader refuses, and the recovery stays.
#[test]
fn codexs_reader_refuses_a_host_of_another_product() {
    let Some((start, parts)) = program("codexs_reader_refuses_a_host_of_another_product") else {
        return;
    };
    let mut app = App::new(start);
    let root = root_of(&app);
    let (store, _) = app.open_store().unwrap();
    store
        .register(&waiting(), 100.0, &Register::default())
        .unwrap();
    drop(store);
    let inner = Arc::new(SystemHost::for_app(&root, parts));
    let plug = Arc::new(Guarded::null());
    let host = WatcherHost::system(inner, plug.clone(), &root);
    let control = Control::new(app.paths.clone(), Arc::new(host), plug);
    assert!(control.rescan("gui", false).is_err());
    assert!(control.detection_check().is_err());
    assert_eq!(control.list_pending(false, None).unwrap().len(), 1);
}

#[test]
fn codexs_parts_answer_for_a_host_made_as_before() {
    let host = SystemHost::new("C:/nowhere");
    assert_eq!(host.parts().app(), "codex");
    assert!(host.parts().compatibility().is_some());
    assert!(car_watcher::parts::codex::parts().commands().is_some());
}
