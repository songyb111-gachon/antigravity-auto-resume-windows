//! SurfaceRenderWindows.TrayPlaceCase over a job's in-memory keys only.
use super::*;
use car_platform::{
    paths::{normcase, normpath},
    registry::{FakeRegistry, Root::CurrentUser, TYPE_DWORD, TYPE_SZ, Value as Stored},
    ui::tray::Placement,
};
use std::time::{Duration, Instant};

fn same(path: &str) -> Value {
    normcase(&normpath(path)).into()
}
fn numeric(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(x) => Some(f64::from(u8::from(*x))),
        _ => number(v),
    }
}
fn executable(s: &str, folders: &Value) -> Option<String> {
    let path = if s.starts_with('{')
        && let Some(i) = s.find('}')
    {
        let Value::Str(folder) = get(folders, &s[..=i]) else {
            return None;
        };
        folder.as_str()?.to_owned() + &s[i + 1..]
    } else {
        s.to_owned()
    };
    (!path.starts_with('{')).then_some(path)
}
// Translate the supplied values to the types Explorer uses. The live icon
// always has UID 1. Map a match against the supplied UID to that same ID.
fn registry(keys: &Value, folders: &Value, uid: f64) -> FakeRegistry {
    let reg = FakeRegistry::new();
    let Value::Object(keys) = keys else {
        return reg;
    };
    for (path, key) in keys {
        let Some(path) = path.as_str() else { continue };
        if crate::words::flag(key, "broken") {
            reg.deny_key(CurrentUser, path);
            continue;
        }
        let fields = get(key, "values");
        let mut values = vec![];
        if path == Placement::NOTIFY_KEY {
            let name = "SystemTrayChevronVisibility";
            if numeric(get(fields, name)) == Some(0.) {
                values.push((name, Stored::Int(0), TYPE_DWORD))
            }
        } else {
            if numeric(get(fields, "UID")) == Some(uid) {
                values.push(("UID", Stored::Int(1), TYPE_DWORD))
            }
            if get(fields, "IconGuid") != &Value::Null {
                values.push(("IconGuid", Stored::Int(1), TYPE_DWORD))
            }
            if let Value::Str(s) = get(fields, "ExecutablePath")
                && let Some(path) = s.as_str().and_then(|s| executable(s, folders))
            {
                values.push(("ExecutablePath", Stored::Str(path), TYPE_SZ))
            }
            values.push((
                "IsPromoted",
                Stored::Int(u32::from(crate::words::flag(fields, "IsPromoted"))),
                TYPE_DWORD,
            ));
        }
        reg.seed(CurrentUser, path, &values)
    }
    reg
}
fn open(windows: &Value) -> Value {
    [
        "TopLevelWindowForOverflowXamlIsland",
        "NotifyIconOverflowWindow",
    ]
    .into_iter()
    .any(|class| {
        list(windows)
            .iter()
            .filter(|w| string(at(w, 0)) == class)
            .take(16)
            .any(|w| car_machine::pyval::truthy(at(w, 1)) && n(at(w, 2)) == 0)
    })
    .into()
}
pub(super) fn plan(task: &Value) -> Answer<Value> {
    let mut placement = Placement::default();
    let start = Instant::now();
    let exe = text(task, "executable");
    let uid = number(get(task, "uid")).ok_or("uid")?;
    let mut answers = vec![];
    for step in list(get(task, "steps")) {
        let keys = get(step, "keys");
        let reg = registry(keys, get(task, "folders"), uid);
        let dt = Duration::try_from_secs_f64(number(get(step, "clock")).ok_or("clock")?)
            .map_err(|_| "clock")?;
        let entries = match get(get(keys, Placement::SETTINGS_KEY), "subkeys") {
            Value::Array(a) => Some(a.iter().map(|k| string(k).to_owned()).collect()),
            _ => None,
        };
        let answer = placement.recorded(&reg, entries, exe, start.checked_add(dt).ok_or("clock")?);
        answers.push(answer.map_or(Value::Null, Value::Bool))
    }
    Ok(object([
        ("answers", Value::Array(answers)),
        ("executable", same(exe)),
        ("paths", each(get(task, "paths"), |s| same(string(s)))),
        ("open", each(get(task, "overflow"), open)),
    ]))
}
#[test]
fn supplied_folders_only_and_the_sixteen_window_bound() {
    let dirs = object([("{folder}", "D:/ExampleUser".into())]);
    assert_eq!(
        executable("{folder}/app", &dirs).as_deref(),
        Some("D:/ExampleUser/app")
    );
    assert!(executable("{unknown}/app", &dirs).is_none());
    let item = |shown| {
        tuple([
            "NotifyIconOverflowWindow".into(),
            Value::Bool(shown),
            Value::Null,
        ])
    };
    let mut windows = vec![item(false); 16];
    windows.push(item(true));
    assert_eq!(open(&Value::Array(windows.clone())), Value::Bool(false));
    windows.remove(0);
    assert_eq!(open(&Value::Array(windows)), Value::Bool(true));
}

#[test]
fn recorded_placement_tracks_drag_loss_and_replacement_without_the_shell() {
    let image = "D:/ExampleUser/App.exe";
    let entry = |name: &str, promoted: i32| {
        let key = format!(r"{}\{name}", Placement::SETTINGS_KEY);
        (
            key,
            object([(
                "values",
                object([
                    ("UID", 1.into()),
                    ("ExecutablePath", "{folder}/APP.EXE".into()),
                    ("IsPromoted", promoted.into()),
                ]),
            )]),
        )
    };
    let (a, hidden) = entry("17", 0);
    let (_, shown) = entry("17", 1);
    let (b, other) = entry("21", 1);
    let dirs = object([("{folder}", "d:/ExampleUser".into())]);
    let keys = |pairs: Vec<(&str, Value)>| {
        registry(
            &Value::Object(
                pairs
                    .into_iter()
                    .map(|(key, value)| (car_machine::json::Str::new(key), value))
                    .collect(),
            ),
            &dirs,
            1.,
        )
    };
    let mut p = Placement::default();
    let t = Instant::now();
    let read = |p: &mut Placement, reg: &FakeRegistry, names: Option<Vec<String>>, secs| {
        p.recorded(reg, names, image, t + Duration::from_secs(secs))
    };
    let first = || Some(vec!["17".into()]);
    let reg = keys(vec![(&a, hidden.clone())]);
    assert_eq!(read(&mut p, &reg, first(), 0), Some(true));
    assert_eq!(read(&mut p, &reg, None, 1), Some(true));
    assert_eq!(read(&mut p, &keys(vec![(&a, shown)]), None, 2), Some(false));
    assert_eq!(read(&mut p, &keys(vec![]), Some(vec![]), 30), None);
    let changed = keys(vec![(&b, other.clone())]);
    for (s, want) in [(59, None), (60, Some(false))] {
        assert_eq!(read(&mut p, &changed, Some(vec!["21".into()]), s), want);
    }
    let both = keys(vec![(&a, hidden), (&b, other)]);
    assert_eq!(
        read(
            &mut Placement::default(),
            &both,
            Some(vec!["21".into(), "17".into()]),
            0
        ),
        Some(false)
    );
    for fields in [
        r#"{"UID":2,"ExecutablePath":"{folder}/App.exe"}"#,
        r#"{"UID":1,"ExecutablePath":"{folder}/Other.exe"}"#,
        r#"{"UID":1,"ExecutablePath":"{folder}/App.exe","IconGuid":"other"}"#,
        r#"{"UID":1,"ExecutablePath":"{unknown}/App.exe"}"#,
    ] {
        let reg = keys(vec![(&a, object([("values", decode(fields))]))]);
        assert_eq!(read(&mut Placement::default(), &reg, first(), 0), None);
    }
    let denied = keys(vec![(&a, object([("broken", true.into())]))]);
    assert_eq!(read(&mut Placement::default(), &denied, first(), 0), None);
    assert_eq!(read(&mut Placement::default(), &reg, None, 0), None);
}
