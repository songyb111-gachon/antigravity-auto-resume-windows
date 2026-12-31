use crate::{log, pump, wire::*};
use car_machine::{caught::catch, json::Value, pytext::py_str};
use car_platform::ui::core_dll::{ABI, Core, DLL};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

fn home_of(args: &[String], image: &Path) -> PathBuf {
    if let Some(pair) = args.windows(2).find(|w| w[0] == "--home") {
        return PathBuf::from(&pair[1]);
    }
    image
        .ancestors()
        .nth(3)
        .or_else(|| image.parent())
        .unwrap_or(Path::new("."))
        .into()
}
fn watcher(args: &[String]) -> bool {
    let command = match args {
        [flag, home, rest @ ..] if flag == "--home" && !home.is_empty() => rest,
        _ => args,
    };
    command.is_empty() || command == ["run"] || command == ["run", "--supervised-child"]
}
fn request(args: &[String], image: &Path) -> String {
    encode(&object([
        (
            "argv",
            Value::Array(args.iter().cloned().map(Value::from).collect()),
        ),
        ("home", Value::Null),
        ("image", image.to_string_lossy().as_ref().into()),
    ]))
    .unwrap_or_default()
}
fn refusal(reply: Option<String>) -> Option<String> {
    let answer = decode(reply.as_deref().unwrap_or_default());
    if !matches!(answer, Value::Object(_)) {
        return Some("car_start gave no reply".into());
    }
    let shown = |key: &str, default: &str| match get(&answer, key) {
        Value::Null => default.to_owned(),
        v => py_str(v),
    };
    if number(get(&answer, "abi")) != Some(f64::from(ABI)) {
        return Some(format!(
            "{DLL} speaks another contract (abi {}, the host speaks {ABI})",
            shown("abi", "none")
        ));
    }
    (get(&answer, "ok") != &Value::Bool(true))
        .then(|| format!("car_start refused ({})", shown("error", "no reason")))
}
pub fn run(args: &[String]) -> i32 {
    if let Some(code) = crate::render::asked(args) {
        return code;
    }
    if !watcher(args) {
        return 2;
    }
    let Ok(image) = std::env::current_exe() else {
        return 1;
    };
    let home = home_of(args, &image);
    launch(
        args,
        &image,
        Core::load,
        Core::start,
        |load, line| {
            if load {
                log::complain(&home, line)
            } else {
                log::note(&home, line)
            }
        },
        |core| {
            pump::run(Arc::new(core), &image, &home, |actions| {
                Box::new(crate::surfaces::Host::new(actions).with(Box::new(crate::surfaces::Live)))
            })
        },
    )
}

/// Load, negotiate, then and only then enter the loop. The stand-in tests
/// can exercise all refusal paths without linking a core or creating a window.
fn launch<C>(
    args: &[String],
    image: &Path,
    load: impl FnOnce() -> Result<C, String>,
    start: impl FnOnce(&C, &str) -> Option<String>,
    report: impl FnOnce(bool, &str),
    drive: impl FnOnce(C) -> i32,
) -> i32 {
    let core = match load() {
        Ok(c) => c,
        Err(e) => {
            let dir = image.parent().unwrap_or(Path::new("."));
            report(
                true,
                &format!(
                    "watcher launcher: {DLL} could not be loaded from {} ({e}); not starting",
                    dir.display()
                ),
            );
            return 1;
        }
    };
    let reason = match catch(|| start(&core, &request(args, image))) {
        Ok(reply) => refusal(reply),
        Err(_) => Some("car_start failed (RuntimeError)".into()),
    };
    if let Some(reason) = reason {
        report(false, &format!("watcher host: {reason}; not starting"));
        return 1;
    }
    drive(core)
}
#[test]
fn no_pump_on_load_error_panic_or_refusal() {
    let path = Path::new("D:/ExampleUser/app/bin/CodexAutoResume.exe");
    for stage in 0..=4 {
        let report = std::cell::Cell::new(None);
        let code = launch(
            &[],
            path,
            || {
                if stage == 0 {
                    Err("no such file".into())
                } else {
                    Ok(stage)
                }
            },
            |n, req| {
                assert_eq!(*n, stage);
                assert_eq!(text(&decode(req), "image"), path.to_str().unwrap());
                match n {
                    0 => unreachable!(),
                    1 => panic!("start"),
                    2 => Some(r#"{"abi":1,"ok":false,"error":"panic"}"#.into()),
                    3 => Some(r#"{"abi":0,"ok":true}"#.into()),
                    _ => Some(r#"{"abi":1,"ok":true}"#.into()),
                }
            },
            |load, line| {
                assert!(line.ends_with("; not starting"));
                report.set(Some(load));
            },
            |n| {
                assert_eq!(n, 4);
                7
            },
        );
        assert_eq!(code, if stage == 4 { 7 } else { 1 });
        assert_eq!(report.get(), (stage < 4).then_some(stage == 0));
    }
}
#[test]
fn home_prefix_keeps_all_watcher_forms() {
    for rest in [&[][..], &["run"][..], &["run", "--supervised-child"][..]] {
        let args = ["--home", "D:/ExampleUser"]
            .iter()
            .chain(rest)
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        assert!(watcher(&args));
    }
    assert!(!watcher(
        &["--home", "path", "run", "--unknown"].map(String::from)
    ));
}
#[test]
fn arguments_and_contract_precede_the_message_loop() {
    let image = Path::new("D:/ExampleUser/app/bin/CodexAutoResume.exe");
    assert_eq!(home_of(&[], image), Path::new("D:/ExampleUser"));
    let args = ["--home", "한", "run"].map(String::from);
    assert!(watcher(&args));
    assert!(watcher(&["run".into(), "--supervised-child".into()]));
    assert!(!watcher(&["--probe".into()]));
    assert!(!watcher(&["run".into(), "--unknown".into()]));
    assert_eq!(home_of(&args, image), Path::new("한"));
    let sent = decode(&request(&args, image));
    assert_eq!(get(&sent, "home"), &Value::Null);
    assert_eq!(
        get(&sent, "argv"),
        &Value::Array(args.map(Value::from).to_vec())
    );
    assert_eq!(refusal(Some(r#"{"abi":1,"ok":true}"#.into())), None);
    for reply in [
        "{}",
        "null",
        "bad",
        r#"{"abi":2,"ok":true}"#,
        r#"{"abi":1,"ok":1}"#,
        r#"{"abi":"1","ok":true}"#,
    ] {
        assert!(refusal(Some(reply.into())).is_some())
    }
}
