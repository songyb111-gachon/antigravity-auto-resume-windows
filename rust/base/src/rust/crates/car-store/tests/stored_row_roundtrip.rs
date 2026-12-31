//! Real SQLite storage classes, including the negative cases in app-legacy's row corpus.
#[path = "reservation/common.rs"]
mod common;

use car_machine::{
    domain::ids,
    json::{self, Value},
};
use car_store::{Row, codec::ProductCodec, records::Register, value::*};
use common::*;
use rusqlite::Connection;

fn roundtrip(db: &Connection, product: ProductCodec, input: &Row) -> Result<(), String> {
    let cols = product.columns();
    if cols.len() != input.len() || !cols.iter().all(|name| input.contains_key(*name)) {
        return product
            .decode(input.clone())
            .map(drop)
            .map_err(|e| e.message());
    }
    // No affinities on the fixture. SQLite must leave a deliberately bad cell alone.
    let insert = format!("INSERT INTO interruptions VALUES({})", marks(cols.len()));
    let values: Vec<_> = cols.iter().map(|name| get(input, name).clone()).collect();
    db.execute("DELETE FROM interruptions", []).unwrap();
    execute(db, &insert, &values).unwrap();
    let raw = rows(db, "SELECT * FROM interruptions", &[])
        .unwrap()
        .remove(0);
    let (_, encoded) = product.encode(raw.clone()).map_err(|e| e.message())?;
    db.execute("DELETE FROM interruptions", []).unwrap();
    execute(db, &insert, &encoded).unwrap();
    let copy = rows(db, "SELECT * FROM interruptions", &[])
        .unwrap()
        .remove(0);
    assert_eq!(copy, raw);
    assert_eq!(
        raw.keys().map(|k| k.as_str().unwrap()).collect::<Vec<_>>(),
        cols
    );
    Ok(())
}

fn fixture(home: &Home, product: ProductCodec) -> Connection {
    let db = home.raw();
    db.execute_batch(&format!(
        "PRAGMA user_version={}; CREATE TABLE interruptions({}); BEGIN",
        product.layout(),
        product.columns().join(",")
    ))
    .unwrap();
    db
}

#[test]
fn stored_row_roundtrip() {
    let home = Home::new("record");
    let store = home.store();
    let mut detection = record(0, "usage_limit");
    let digest = ids::interruption_id(
        &detection["thread_id"],
        &detection["turn_id"],
        &detection["completed_at"],
        &detection["ordinal"],
        &string(""),
    )
    .unwrap();
    assert_eq!(
        digest,
        "36d40b2c9966fb942ead4357498ca3f2c0cda1fec6b3ad03c5ee599e7e0228da"
    );
    set(&mut detection, "interruption_id", string(&digest));
    set(&mut detection, "limit_type", string("주간 / 5h"));
    set(&mut detection, "reset_at", Value::Float(1790000012.125));
    let options = Register {
        home_key: string(&"d".repeat(64)),
        task_print: string(&"a".repeat(64)),
        context_tokens: int(12345),
        ..Register::default()
    };
    assert!(store.register(&detection, NOW, &options).unwrap());
    let db = home.raw();
    let raw = rows(&db, "SELECT * FROM interruptions", &[])
        .unwrap()
        .remove(0);
    let codec = ProductCodec::THIS;
    assert_eq!(
        codec.decode(raw.clone()).unwrap(),
        store.get(&digest).unwrap().unwrap()
    );
    assert_eq!(
        raw["marker"],
        string(&format!(
            "{}36d40b2c9966fb94]",
            car_machine::app::ids::ProductId::THIS.marker_prefix()
        ))
    );
    assert_eq!(raw["interruption_id"], string(&digest));
    assert_eq!(raw["home_key"], options.home_key);
    assert_eq!(raw["limit_type"], detection["limit_type"]);
    assert_eq!(raw["reset_at"], detection["reset_at"]);
    assert_eq!(raw["context_tokens"], int(12345));
    let (_, params) = codec.encode(raw.clone()).unwrap();
    db.execute_batch("CREATE TABLE copied AS SELECT * FROM interruptions WHERE 0")
        .unwrap();
    execute(
        &db,
        &format!("INSERT INTO copied VALUES({})", marks(params.len())),
        &params,
    )
    .unwrap();
    assert_eq!(
        rows(&db, "SELECT * FROM copied", &[]).unwrap(),
        vec![raw.clone()]
    );
    for (field, value, message) in [
        ("thread_id", string("bad"), "Invalid thread_id"),
        ("turn_id", string("bad"), "Invalid turn_id"),
        ("limit_type", string(&"x".repeat(161)), "Invalid limit_type"),
        (
            "recovery_client_id",
            string("!"),
            "Invalid recovery_client_id",
        ),
        ("home_key", string("a"), "Invalid home_key"),
        ("queue_id", string("bad"), "Invalid queue_id"),
        ("marker", string("bad"), "Invalid record marker"),
    ] {
        let mut bad = raw.clone();
        set(&mut bad, field, value);
        assert_eq!(codec.decode(bad).unwrap_err().message(), message);
    }
    for (product, name) in [
        (ProductCodec::Codex, "codex"),
        (ProductCodec::Grok, "grok"),
        (ProductCodec::Claude, "claude"),
        (ProductCodec::Antigravity, "antigravity"),
    ] {
        if product == codec {
            continue;
        }
        let copy = Home::new(name);
        let db = fixture(&copy, product);
        let mut row = raw.clone();
        let columns = product.columns();
        row.retain(|cell, _| columns.iter().any(|name| cell.as_str() == Some(*name)));
        if product == ProductCodec::Antigravity {
            set(&mut row, "conversation_pool", string("gemini"));
            set(&mut row, "blocked_pool", string("claude_gpt"));
        }
        assert_eq!(
            product.decode(row.clone()).unwrap_err().message(),
            "Invalid record marker"
        );
        set(
            &mut row,
            "marker",
            string(&format!("[{name}-auto-resume:36d40b2c9966fb94]")),
        );
        roundtrip(&db, product, &row).unwrap();
        if product == ProductCodec::Antigravity {
            set(&mut row, "blocked_pool", string("other"));
            assert_eq!(
                roundtrip(&db, product, &row).unwrap_err(),
                "Invalid blocked_pool"
            );
        }
    }
}

fn array(v: &Value) -> &[Value] {
    let Value::Array(v) = v else { panic!("array") };
    v
}
fn dict(v: &Value) -> &Row {
    let Value::Object(v) = v else { panic!("row") };
    v
}
fn cells(v: &Value) -> Row {
    dict(v)
        .iter()
        .map(|(name, tagged)| {
            let item = array(tagged);
            let cell = match text(&item[0]).unwrap() {
                "n" => Value::Null,
                "x" => blob(&[0xff]),
                "r" => Value::Float(number(&item[1]).unwrap()),
                "i" | "t" => item[1].clone(),
                _ => panic!("bad tag"),
            };
            (name.clone(), cell)
        })
        .collect()
}

#[test]
fn golden_rows() {
    // The private port corpus is supplied explicitly, never searched for on a user's PC.
    let Some(folder) = std::env::var_os("CAR_LEGACY_GOLDEN") else {
        return;
    };
    for (product, name) in [
        (ProductCodec::Grok, "grok"),
        (ProductCodec::Claude, "claude"),
        (ProductCodec::Antigravity, "antigravity"),
    ] {
        let home = Home::new(name);
        let db = fixture(&home, product);
        let path = std::path::Path::new(&folder).join(format!("rows_{name}.json"));
        let data = json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let root = dict(&data);
        let bases: Vec<_> = array(&root["bases"]).iter().map(cells).collect();
        let cols: Vec<_> = array(&root["columns"])
            .iter()
            .map(|v| text(v).unwrap())
            .collect();
        assert_eq!(product.columns(), cols);
        let (mut good, mut bad) = (0, 0);
        for (i, case) in array(&root["cases"]).iter().map(dict).enumerate() {
            let mut row = bases[number(&case["base"]).unwrap() as usize].clone();
            row.extend(cells(&case["set"]));
            if let Some(drop) = text(&case["drop"]) {
                row.swap_remove(drop);
            }
            let error = roundtrip(&db, product, &row).err();
            assert_eq!(
                error.as_deref(),
                text(get(case, "refused")),
                "{name} case {i}"
            );
            if error.is_some() {
                bad += 1;
            } else {
                good += 1;
            }
        }
        eprintln!("{name} {good} accepted {bad} refused");
        assert!(good > 500 && bad > 500);
    }
}
