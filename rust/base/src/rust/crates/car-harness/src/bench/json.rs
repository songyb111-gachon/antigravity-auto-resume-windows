//! `car-harness bench json` (seat R1, RUSTIFY-DESIGN 3.3 car-machine row): JSON read and write per MiB, and
//! allocations per row, on a document of record-shaped rows (the store's columns, a usage reading's windows, texts with
//! non-ASCII and escapes) written as the bridge writes (`Options::wire`).
//!
//! Rows (times in ms, scaled to one MiB of text; `allocs` and `alloc_bytes` per row, the counting allocator on for one
//! more pass after the timed ones; `records` is the number of rows):
//!
//! * `read` - `json::from_str`, car-machine's reader;
//! * `read_tree` - the reader before seat R1, kept here to compare: serde_json's `Value`, then converted;
//! * `write` - `json::to_string` with `Options::wire`;
//! * `clone` - every row cloned (`Value::clone`);
//! * `keys_new` / `keys_lit` - one row built with `Str::new` keys and with `Str::lit` keys.

use std::hint::black_box;
use std::time::Instant;

use car_machine::json::{Int, Map, Options, Str, Value, from_str, to_string};

use super::{Row, alloc, number_flag};

const KEYS: [&str; 14] = [
    "interruption_id",
    "thread_id",
    "turn_id",
    "home_key",
    "state",
    "category",
    "detected_at",
    "reset_at",
    "attempts",
    "queue_id",
    "last_error",
    "title",
    "pinned",
    "windows",
];

/// One record-shaped row, its keys made by `key`.
fn row(index: usize, key: fn(&'static str) -> Str) -> Value {
    let mut map = Map::with_capacity(KEYS.len());
    let mut put = |name: &'static str, value: Value| {
        map.insert(key(name), value);
    };
    put("interruption_id", Value::from(format!("{index:064x}")));
    put(
        "thread_id",
        Value::from(format!("019a{index:04x}-0000-7000-8000-000000000000")),
    );
    put("turn_id", Value::from(format!("turn-{index}")));
    put("home_key", Value::lit("default"));
    put("state", Value::lit("waiting_reset"));
    put("category", Value::lit("usage_limit"));
    put("detected_at", Value::Float(1_764_547_200.25 + index as f64));
    put(
        "reset_at",
        Value::Int(Int::from(1_764_550_800 + index as i64)),
    );
    put("attempts", Value::Int(Int::from((index % 4) as i64)));
    put("queue_id", Value::Null);
    put(
        "last_error",
        Value::from("You've hit your usage limit. \"Try again\" at 3:00\u{a0}PM.\n"),
    );
    put(
        "title",
        Value::from(format!("작업 {index} - 한국어 제목 \u{1F600}")),
    );
    put("pinned", Value::Bool(index.is_multiple_of(3)));
    let windows = (0..2)
        .map(|slot| {
            let mut window = Map::new();
            window.insert(key("bucket"), Value::lit("codex"));
            window.insert(
                key("window_minutes"),
                Value::Int(Int::from(300 * (slot + 1))),
            );
            window.insert(key("used_percent"), Value::Float(42.5));
            window.insert(key("reset_at"), Value::Null);
            Value::Object(window)
        })
        .collect();
    put("windows", Value::Array(windows));
    Value::Object(map)
}

/// The reader as it was at c1344341e: serde_json's tree, then a conversion.
fn read_tree(text: &str) -> Option<Value> {
    fn convert(value: serde_json::Value) -> Value {
        match value {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(on) => Value::Bool(on),
            serde_json::Value::Number(number) => {
                let literal = number.to_string();
                if literal.contains(['.', 'e', 'E']) {
                    Value::Float(literal.parse().unwrap_or(f64::NAN))
                } else {
                    Int::parse(&literal).map_or(Value::Null, Value::Int)
                }
            }
            serde_json::Value::String(text) => Value::Str(Str::from(text)),
            serde_json::Value::Array(items) => {
                Value::Array(items.into_iter().map(convert).collect())
            }
            serde_json::Value::Object(entries) => {
                let mut map = Map::with_capacity(entries.len());
                for (key, item) in entries {
                    map.insert(Str::from(key), convert(item));
                }
                Value::Object(map)
            }
        }
    }
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .map(convert)
}

/// `samples` timings of `body` (after `warmup`), scaled by `scale`, then one counted pass divided by `per`.
fn measure(
    name: &str,
    records: usize,
    (samples, warmup): (usize, usize),
    scale: f64,
    per: f64,
    mut body: impl FnMut(),
) -> Row {
    for _ in 0..warmup {
        body();
    }
    let mut taken = Vec::with_capacity(samples);
    for _ in 0..samples {
        let started = Instant::now();
        body();
        taken.push((started.elapsed().as_nanos() as f64 * scale) as u64);
    }
    alloc::start();
    body();
    let counts = alloc::stop();
    let mut row = Row::of(name, Some(records as u64), &taken);
    row.allocs = Some(counts.allocations as f64 / per);
    row.alloc_bytes = Some(counts.bytes as f64 / per);
    row
}

/// `bench json [--records N] [--samples N] [--warmup N]`: the rows above.
pub fn run(arguments: &[String]) -> Result<Vec<Row>, String> {
    let records: usize = number_flag(arguments, "--records", 2_000)?;
    let samples: usize = number_flag(arguments, "--samples", 50)?;
    let warmup: usize = number_flag(arguments, "--warmup", 5)?;
    if records == 0 || samples == 0 {
        return Err("--records and --samples want at least 1".into());
    }
    let rows: Vec<Value> = (0..records).map(|index| row(index, Str::new)).collect();
    let document = Value::Array(rows.clone());
    let text = to_string(&document, &Options::wire()).map_err(|why| why.to_string())?;
    if from_str(&text).ok().as_ref() != Some(&document)
        || read_tree(&text).as_ref() != Some(&document)
    {
        return Err("the document does not read back as written".into());
    }
    let per_mib = 1_048_576.0 / text.len() as f64;
    let n = records as f64;
    let runs = (samples, warmup);
    println!(
        "bench json: {records} rows, {} bytes of text; read/write times per MiB",
        text.len()
    );
    Ok(vec![
        measure("read", records, runs, per_mib, n, || {
            black_box(from_str(black_box(&text)).ok());
        }),
        measure("read_tree", records, runs, per_mib, n, || {
            black_box(read_tree(black_box(&text)));
        }),
        measure("write", records, runs, per_mib, n, || {
            black_box(to_string(black_box(&document), &Options::wire()).ok());
        }),
        measure("clone", records, runs, 1.0, n, || {
            for each in &rows {
                black_box(each.clone());
            }
        }),
        measure("keys_new", records, runs, 1.0, n, || {
            for index in 0..records {
                black_box(row(index, Str::new));
            }
        }),
        measure("keys_lit", records, runs, 1.0, n, || {
            for index in 0..records {
                black_box(row(index, Str::lit));
            }
        }),
    ])
}
