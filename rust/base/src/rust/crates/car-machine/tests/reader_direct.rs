//! Seat R1's reader reads straight into `Value`; the reader before it parsed into serde_json's `Value` and converted
//! that. This holds the two to the same answer - the value (kinds, float bits, key order), or the same error with the
//! same words - over the generated corpus written every way the product writes, and over the edges: a key given twice,
//! an integer past the digit limit where a later key replaces it, serde_json's private number key written by hand,
//! nesting at serde_json's limit, syntax errors, trailing text, lone surrogates and the literals Python takes.

#[path = "support/float_corpus.rs"]
mod float_corpus;
#[path = "support/value_corpus.rs"]
mod value_corpus;

use car_machine::json::{
    Int, MAX_INT_DIGITS, Map, Options, ReadError, Str, Value, from_slice, from_str, to_string,
};

/// The reader as it was before seat R1 (json/read.rs at c1344341e), word for word.
fn old_from_str(text: &str) -> Result<Value, ReadError> {
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(ReadError::Syntax)?;
    old_convert(parsed)
}

fn old_from_slice(bytes: &[u8]) -> Result<Value, ReadError> {
    let parsed: serde_json::Value = serde_json::from_slice(bytes).map_err(ReadError::Syntax)?;
    old_convert(parsed)
}

fn old_convert(value: serde_json::Value) -> Result<Value, ReadError> {
    Ok(match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(on) => Value::Bool(on),
        serde_json::Value::Number(number) => old_number_of(number.as_str())?,
        serde_json::Value::String(text) => Value::Str(Str::from(text)),
        serde_json::Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(old_convert)
                .collect::<Result<_, _>>()?,
        ),
        serde_json::Value::Object(entries) => {
            let mut map = Map::with_capacity(entries.len());
            for (key, item) in entries {
                map.insert(Str::from(key), old_convert(item)?);
            }
            Value::Object(map)
        }
    })
}

fn old_number_of(literal: &str) -> Result<Value, ReadError> {
    if literal.contains(['.', 'e', 'E']) {
        let x: f64 = literal
            .parse()
            .expect("serde_json gives only valid number literals");
        return Ok(Value::Float(x));
    }
    let digits = literal.trim_start_matches('-').len();
    if digits > MAX_INT_DIGITS {
        return Err(ReadError::IntTooLong { digits });
    }
    Ok(Value::Int(
        Int::parse(literal).expect("serde_json gives only valid integer literals"),
    ))
}

fn identical(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x.to_bits() == y.to_bits(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| identical(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y)
                    .all(|((k, p), (l, q))| k.as_bytes() == l.as_bytes() && identical(p, q))
        }
        _ => a == b,
    }
}

fn answer(found: &Result<Value, ReadError>) -> String {
    match found {
        Ok(value) => format!("ok {value:?}"),
        Err(ReadError::Syntax(error)) => format!("syntax {error}"),
        Err(ReadError::IntTooLong { digits }) => format!("long {digits}"),
    }
}

fn same(text: &str) {
    let new = from_str(text);
    let old = old_from_str(text);
    match (&new, &old) {
        (Ok(a), Ok(b)) => assert!(identical(a, b), "{text:?}: {a:?} against {b:?}"),
        _ => assert_eq!(answer(&new), answer(&old), "{text:?}"),
    }
    let new = from_slice(text.as_bytes());
    let old = old_from_slice(text.as_bytes());
    match (&new, &old) {
        (Ok(a), Ok(b)) => assert!(identical(a, b), "bytes {text:?}"),
        _ => assert_eq!(answer(&new), answer(&old), "bytes {text:?}"),
    }
}

#[test]
fn the_corpus_written_every_way_reads_as_it_did() {
    let ways = [
        Options::new(),
        Options::wire(),
        Options::wire().indent(2).sort_keys(true),
        Options::wire().separators(",", ":"),
        Options::new().ensure_ascii(false).indent(1),
    ];
    let mut read = 0;
    for value in value_corpus::corpus(4_000) {
        for options in &ways {
            // A NaN or an infinity is refused by the writer; the rest is read back by both readers.
            if let Ok(text) = to_string(&value, options) {
                same(&text);
                read += 1;
            }
        }
    }
    assert!(read > 10_000, "{read}");
}

#[test]
fn the_edges_read_as_they_did() {
    let long = "9".repeat(MAX_INT_DIGITS + 1);
    let longer = "8".repeat(MAX_INT_DIGITS + 7);
    let edges = [
        String::new(),
        " ".into(),
        "null".into(),
        " true ".into(),
        "-0".into(),
        "-0.0".into(),
        "1e400".into(),
        "-1E400".into(),
        "1.5e-330".into(),
        "123456789012345678901234567890".into(),
        "-9223372036854775809".into(),
        "18446744073709551616".into(),
        "0.1e1".into(),
        "01".into(),
        "1.".into(),
        "+1".into(),
        "NaN".into(),
        "Infinity".into(),
        "[1,]".into(),
        "[1 2]".into(),
        "{\"a\" 1}".into(),
        "{\"a\":1,}".into(),
        "{1:2}".into(),
        "\"\\ud800\"".into(),
        "\"\\ud83d\\ude00\"".into(),
        "\"tab\there\"".into(),
        "\"\\u0000\"".into(),
        "[] x".into(),
        "[]\n\t ".into(),
        "{\"b\": 1, \"a\": 2, \"b\": 3}".into(),
        "{\"a\": {\"x\": 1}, \"a\": [2]}".into(),
        long.clone(),
        format!("-{long}"),
        format!("[1, {long}]"),
        format!("{{\"a\": {long}, \"a\": 1}}"),
        format!("{{\"a\": 1, \"b\": {long}, \"a\": {longer}}}"),
        format!("{{\"a\": [{longer}], \"b\": {long}}}"),
        format!("[{long}, x]"),
        format!("[{long}] x"),
        "{\"$serde_json::private::Number\": \"5\"}".into(),
        "{\"$serde_json::private::Number\": \"5.5e3\"}".into(),
        format!("{{\"$serde_json::private::Number\": \"{long}\"}}"),
        "{\"$serde_json::private::Number\": \"x\"}".into(),
        "{\"$serde_json::private::Number\": 5}".into(),
        "{\"$serde_json::private::Number\": \"5\", \"b\": 1}".into(),
        "{\"a\": 1, \"$serde_json::private::Number\": \"5\"}".into(),
        "[".repeat(127) + &"]".repeat(127),
        "[".repeat(128) + &"]".repeat(128),
        "[".repeat(129) + &"]".repeat(129),
        "{\"a\":".repeat(128) + "0" + &"}".repeat(128),
        "{\"a\":".repeat(129) + "0" + &"}".repeat(129),
    ];
    for text in &edges {
        same(text);
    }
    assert!(matches!(
        from_str(&format!("{{\"a\": 1, \"b\": {long}, \"a\": {longer}}}")),
        Err(ReadError::IntTooLong { digits }) if digits == MAX_INT_DIGITS + 7
    ));
    assert!(from_str(&format!("{{\"a\": {long}, \"a\": 1}}")).is_ok());
    assert!(matches!(from_slice(b"[\xff]"), Err(ReadError::Syntax(_))));
    assert_eq!(
        answer(&from_slice(b"\"\xff\"")),
        answer(&old_from_slice(b"\"\xff\""))
    );
}
