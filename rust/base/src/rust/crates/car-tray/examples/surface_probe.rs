//! Test-only line protocol for the tray calls of tests/rustdiff/surfaceproxy.py.
use car_brand::tables_gen::ICON_FOR_LIGHT;
use car_machine::json::{Str, Value};
use car_tray::{
    menu,
    plan::list,
    wire::{decode, encode, get, number, object, text},
    words::{self, Parts, Row, flag},
};
use std::io::{self, BufRead, Write};

fn tray_words(task: &Value) -> Value {
    let edition = text(task, "edition");
    let p = words::parts(
        get(task, "snapshot"),
        get(task, "strings"),
        number(get(task, "now")).unwrap_or_default(),
        edition,
    );
    let meter_line = p
        .meter
        .iter()
        .map(|row| row.text.as_str())
        .collect::<Vec<_>>()
        .join(" · ");
    let rows = p
        .meter
        .iter()
        .map(|row| {
            object([
                ("label", row.label.as_str().into()),
                ("percent", row.percent.as_str().into()),
                ("text", row.text.as_str().into()),
                ("fraction", row.fraction.into()),
                ("low", row.low.into()),
            ])
        })
        .collect();
    let parts = object([
        ("title", p.title.as_str().into()),
        (
            "edition",
            if matches!(edition, "" | "standard") {
                Value::Null
            } else {
                p.edition.as_str().into()
            },
        ),
        (
            "line",
            Value::Array(
                p.line
                    .iter()
                    .map(|(t, clock)| Value::Array(vec![t.as_str().into(), (*clock).into()]))
                    .collect(),
            ),
        ),
        ("meter", Value::Array(rows)),
    ]);
    object([
        ("parts", parts),
        ("joined", p.joined().into()),
        ("tooltip", p.tooltip().into()),
        (
            "meter_line",
            if meter_line.is_empty() {
                Value::Null
            } else {
                meter_line.into()
            },
        ),
    ])
}

fn joined(p: &Value) -> Value {
    let parts = Parts {
        title: text(p, "title").into(),
        edition: text(p, "edition").into(),
        line: list(get(p, "line"))
            .iter()
            .map(|pair| {
                (
                    match list(pair).first() {
                        Some(Value::Str(s)) => s.as_str().unwrap_or_default().into(),
                        _ => String::new(),
                    },
                    matches!(list(pair).get(1), Some(Value::Bool(true))),
                )
            })
            .collect(),
        meter: list(get(p, "meter"))
            .iter()
            .map(|r| Row {
                label: text(r, "label").into(),
                percent: text(r, "percent").into(),
                text: text(r, "text").into(),
                fraction: number(get(r, "fraction")).unwrap_or_default(),
                low: flag(r, "low"),
            })
            .collect(),
    };

    parts.joined().into()
}
fn answer(task: &Value) -> Value {
    let snapshot = get(task, "snapshot");
    let now = number(get(task, "now")).unwrap_or_default();
    match text(task, "call") {
        "tray_words" => tray_words(task),
        "tray_joined" => joined(get(task, "parts")),
        "icon_state" if flag(task, "failed") => "failed".into(),
        "icon_state" => ICON_FOR_LIGHT
            .at(words::light(snapshot, now, flag(task, "attention")))
            .s()
            .into(),
        "menu_items" => {
            let mut snapshot = snapshot.clone();
            if let Value::Object(m) = &mut snapshot {
                m.insert(Str::new("power_armed"), get(task, "armed").clone());
            }
            Value::Array(menu::items(
                &snapshot,
                get(task, "strings"),
                now,
                flag(task, "pending"),
                flag(task, "popup"),
            ))
        }
        _ => panic!("unknown surface question"),
    }
}
fn main() -> io::Result<()> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let result = answer(&decode(&line?));
        writeln!(out, "{}", encode(&object([("ok", result)])).unwrap())?;
        out.flush()?;
    }
    Ok(())
}

#[test]
fn snapshot_controls_the_tooltip_state_and_menu() {
    let mut task = decode(
        r#"{"snapshot":{"enabled":true,"waiting":2,"next_at":61},"now":1,"pending":true,"armed":"sleep","popup":true,"strings":{"tray.title":"My tray"}}"#,
    );
    let mut ask = |name: &str| {
        let Value::Object(m) = &mut task else {
            unreachable!()
        };
        m.insert(Str::new("call"), name.into());
        answer(&task)
    };
    let words = ask("tray_words");
    let tip = "My tray\n2 waiting · next check in 1:00";
    assert_eq!(text(&words, "tooltip"), tip);
    assert_eq!(joined(get(&words, "parts")), Value::from(tip));
    assert_eq!(ask("icon_state"), Value::from("watching"));
    let menu = ask("menu_items");
    let labels: Vec<_> = list(&menu).iter().map(|v| text(v, "text")).collect();
    assert_eq!(
        labels,
        [
            "2 waiting · next check in 1:00",
            "",
            "Open Dashboard",
            "Open the popup",
            "Show what is waiting (2)",
            "Pause recovery",
            "Don't sleep after recoveries",
            "",
            "Stop the watcher"
        ]
    );
    assert_eq!(
        answer(&decode(r#"{"call":"icon_state","failed":true}"#)),
        Value::from("failed")
    );
}
