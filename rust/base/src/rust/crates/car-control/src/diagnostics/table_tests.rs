//! tests/data/redaction_table.json, which tests/test_diagnostics_redaction.py holds the Python reference to: the two
//! languages of the rule hide the same, line by line.

use std::time::{Duration, Instant};

use car_machine::json::{Map, Str, Value, from_str};

use super::Redactor;

fn redactor(user: &str) -> Redactor {
    Redactor {
        key: vec![0; 16],
        user: Some(user.into()),
    }
}

fn table() -> Map {
    let text = include_str!("../../../../../../tests/data/redaction_table.json");
    from_str(text)
        .unwrap()
        .into_object()
        .expect("the table is an object")
}

fn items<'a>(map: &'a Map, name: &str) -> &'a [Value] {
    match map.get(&Str::from(name)) {
        Some(Value::Array(items)) => items,
        _ => panic!("{name} is a list"),
    }
}

fn said(value: &Value) -> &str {
    match value {
        Value::Str(text) => text.as_str().expect("text"),
        _ => panic!("not a text"),
    }
}

#[test]
fn every_line_of_the_table() {
    let table = table();
    let lines = items(&table, "lines");
    assert!(lines.len() >= 80);
    let mut wrong = Vec::new();
    for row in lines {
        let Value::Array(row) = row else {
            panic!("a row is a list")
        };
        let hidden = redactor(said(&row[0])).text(said(&row[1]));
        if hidden != said(&row[2]) {
            wrong.push(format!(
                "{}\n  became {hidden}\n  not    {}",
                said(&row[1]),
                said(&row[2])
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_made_lines_are_hidden_as_the_python_reference_hides_them() {
    let table = table();
    let Some(Value::Object(made)) = table.get(&Str::from("made")) else {
        panic!("made is an object")
    };
    let number = |name: &str| match made.get(&Str::from(name)) {
        Some(Value::Int(number)) => number.to_string().parse::<u32>().expect("a number"),
        _ => panic!("{name} is a number"),
    };
    let (users, pieces) = (items(made, "users"), items(made, "pieces"));
    let mut seed = number("seed");
    let mut pick = |count: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize % count
    };
    let mut all = String::new();
    for _ in 0..number("count") {
        let user = said(&users[pick(users.len())]);
        let line: String = (0..1 + pick(9))
            .map(|_| said(&pieces[pick(pieces.len())]))
            .collect();
        all.push_str(&redactor(user).text(&line));
        all.push('\n');
    }
    let digest = car_machine::hash::hex(&car_machine::hash::sha256(all.as_bytes()));
    assert_eq!(digest, said(&made[&Str::from("sha256")]));
}

#[test]
fn two_keys_hidden_alike_keep_their_values() {
    let read = |text: &str| from_str(text).expect("JSON");
    assert_eq!(
        redactor("ana").redacted(&read(
            r#"{"C:\\A": 1, "D:\\B": 2, "<path> (2)": 3, "/home/c": 4}"#
        )),
        read(r#"{"<path>": 1, "<path> (2)": 2, "<path> (2) (2)": 3, "<path> (3)": 4}"#)
    );
}

/// A line made of anything that a slower reader would go over again and again. Measured on 2026-12-23 at a megabyte, in an
/// unoptimised build on a busy PC: 78 lines, 1.5 to 8 seconds each. Read once more per character, this quarter of a
/// megabyte would take minutes.
#[test]
fn a_long_line_is_read_in_one_pass() {
    for piece in [
        "\\",
        "\"",
        "'",
        "\\\"",
        "a@",
        "=%40",
        "' ",
        "'C:\\a b",
        "/a",
        " a\\n",
        "\"\\n\" ",
        "https://a@",
        "${a",
        "Li",
    ] {
        let line = format!("\"C:\\{}@example.org", piece.repeat(250_000 / piece.len()));
        let began = Instant::now();
        redactor("Li").text(&line);
        let took = began.elapsed();
        assert!(took < Duration::from_secs(60), "{piece}: {took:?}");
    }
}
