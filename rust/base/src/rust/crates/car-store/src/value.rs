//! Rows as the Python store sees them: a `dict` of column name to `int`, `float`, `str`, `None` (and
//! `bool` for the flags a validated record carries), in the order `SELECT *` gives the columns.
//!
//! The store's rules are written against Python's dynamic values - a REAL column that holds text fails its
//! check, `1 == 1.0`, `x or y` - so a row is car-machine's Python value model, not a typed struct, and the
//! helpers here are Python's own operators on it.

use std::cmp::Ordering;

use car_machine::json::{Int, Map, NULL, Str, Value};
use car_machine::pyval::{Num, compare};
use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, ToSql};

/// One row, or one record: a `dict` in column order.
pub type Row = Map;

/// The key `name` as a row holds it.
pub fn key(name: &str) -> Str {
    Str::new(name)
}

/// `row[name]`, or `None` where the row has no such key (`row.get(name)`).
pub fn get<'a>(row: &'a Row, name: &str) -> &'a Value {
    row.get(name).unwrap_or(&NULL)
}

/// `row[name] = value`.
pub fn set(row: &mut Row, name: &str, value: Value) {
    row.insert(key(name), value);
}

/// Set a column whose name is a literal.
pub fn set_lit(row: &mut Row, name: &'static str, value: Value) {
    row.insert(Str::lit(name), value);
}

/// A `str`'s text, when the value is one (and has no lone surrogate).
pub fn text(value: &Value) -> Option<&str> {
    match value {
        Value::Str(text) => text.as_str(),
        _ => None,
    }
}

/// `row[name]` as text, when it is a `str`.
pub fn text_of<'a>(row: &'a Row, name: &str) -> Option<&'a str> {
    text(get(row, name))
}

/// An `int` value.
pub fn int(number: i64) -> Value {
    Value::Int(Int::from(number))
}

/// A `str` value.
pub fn string(text: &str) -> Value {
    Value::Str(Str::new(text))
}

/// `None`, or the text.
pub fn optional(text: Option<&str>) -> Value {
    text.map_or(Value::Null, string)
}

/// `None`, or the float.
pub fn float_or_null(number: Option<f64>) -> Value {
    number.map_or(Value::Null, Value::Float)
}

/// The number a value is, for arithmetic and comparison: an `int` or a `float`, never a `bool` (as
/// `isinstance(v, (int, float)) and not isinstance(v, bool)`). An `int` beyond f64 comes back infinite.
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Int(number) => Some(int_as_f64(number)),
        Value::Float(number) => Some(*number),
        _ => None,
    }
}

/// An `int`'s value as an f64, as Python's `float(n)` - infinite where that would overflow.
pub fn int_as_f64(number: &Int) -> f64 {
    number
        .as_i64()
        .map(|n| n as f64)
        .or_else(|| number.as_u64().map(|n| n as f64))
        .unwrap_or_else(|| number.to_string().parse::<f64>().unwrap_or(f64::INFINITY))
}

/// The number a value is in Python arithmetic, a `bool` counting as 0 or 1 (`True + 1 == 2`).
pub fn arithmetic(value: &Value) -> Option<f64> {
    match value {
        Value::Bool(on) => Some(f64::from(u8::from(*on))),
        other => number(other),
    }
}

/// `value or 0`, as a number (None, 0 and False all give 0).
pub fn or_zero(value: &Value) -> f64 {
    if truthy(value) {
        arithmetic(value).unwrap_or(0.0)
    } else {
        0.0
    }
}

// A BLOB is car-machine's `pybytes` value (Integration 6: car-codex's `sql::Cell` carries one the same way).
pub use car_machine::pybytes::{BLOB_KEY, blob, blob_bytes};

/// Python's truthiness (a BLOB's is `bool(bytes)`: whether it holds a byte).
pub fn truthy(value: &Value) -> bool {
    if let Some(bytes) = blob_bytes(value) {
        return !bytes.is_empty();
    }
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Int(number) => number.as_i64() != Some(0),
        Value::Float(number) => *number != 0.0,
        Value::Str(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

/// `a or b`.
pub fn or(first: &Value, second: &Value) -> Value {
    if truthy(first) {
        first.clone()
    } else {
        second.clone()
    }
}

/// Python's `==`: numbers by value whatever their type (`1 == 1.0 == True`), text by its code points,
/// containers member by member.
pub fn py_eq(first: &Value, second: &Value) -> bool {
    match (first, second) {
        (Value::Null, Value::Null) => true,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| py_eq(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(name, x)| b.get(name).is_some_and(|y| py_eq(x, y)))
        }
        // An int and a float compare exactly, as Python does (`2**53 + 1 == 2.0**53` is False): never through an f64.
        (a, b) => match (Num::of(a), Num::of(b)) {
            (Some(x), Some(y)) => compare(x, y) == Some(Ordering::Equal),
            _ => false,
        },
    }
}

/// `value in allowed` for a set of words: only a `str` can be in one.
pub fn is_in(value: &Value, allowed: &[&str]) -> bool {
    text(value).is_some_and(|word| allowed.contains(&word))
}

/// A row's value read from SQLite the way Python's sqlite3 reads it: INTEGER `int`, REAL `float`,
/// TEXT `str` (a text that is not UTF-8 fails the read, as Python's decode does), NULL `None`, and a BLOB
/// Python's `bytes` (`blob`): no check of the store accepts it, but a column read for its truth - a
/// heartbeat's `last_tick_ok`, a legacy `enabled` - reads it as `bool(bytes)`, and a value written back keeps it.
pub fn from_sql(value: ValueRef<'_>) -> rusqlite::Result<Value> {
    Ok(match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => int(number),
        ValueRef::Real(number) => Value::Float(number),
        ValueRef::Text(bytes) => match std::str::from_utf8(bytes) {
            Ok(text) => string(text),
            Err(error) => {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                ));
            }
        },
        ValueRef::Blob(bytes) => blob(bytes),
    })
}

/// A parameter bound the way Python's sqlite3 binds it: `int` (and `bool`) as INTEGER, `float` as REAL,
/// `str` as TEXT, `None` as NULL, `bytes` (`blob`) as BLOB. Anything else is refused, as Python refuses an
/// unsupported type.
pub struct Sql<'a>(pub &'a Value);

impl ToSql for Sql<'_> {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        let unsupported = |what: &str| {
            rusqlite::Error::ToSqlConversionFailure(Box::from(format!(
                "Error binding parameter: type '{what}' is not supported"
            )))
        };
        Ok(match self.0 {
            Value::Null => ToSqlOutput::from(rusqlite::types::Null),
            Value::Bool(on) => ToSqlOutput::from(i64::from(*on)),
            Value::Int(number) => match number.as_i64() {
                Some(number) => ToSqlOutput::from(number),
                None => return Err(unsupported("int too large")),
            },
            Value::Float(number) => ToSqlOutput::from(*number),
            Value::Str(text) => match text.as_str() {
                Some(text) => ToSqlOutput::from(text),
                None => return Err(unsupported("str with a surrogate")),
            },
            Value::Array(_) => return Err(unsupported("list")),
            Value::Object(_) => match blob_bytes(self.0) {
                Some(bytes) => ToSqlOutput::from(bytes),
                None => return Err(unsupported("dict")),
            },
        })
    }
}

/// Run one statement as Python's `connection.execute` does - stepping through whatever rows it gives -
/// and answer how many rows it changed (`cursor.rowcount` of a DML statement).
pub fn execute(connection: &Connection, sql: &str, parameters: &[Value]) -> rusqlite::Result<u64> {
    let mut statement = connection.prepare(sql)?;
    let bound: Vec<Sql<'_>> = parameters.iter().map(Sql).collect();
    let mut rows = statement.query(rusqlite::params_from_iter(bound.iter()))?;
    while rows.next()?.is_some() {}
    Ok(connection.changes())
}

/// Every row of a query, each as a `dict` (`sqlite3.Row` read with `dict(row)`).
///
/// The names are read from the statement AFTER a row is stepped to, never before: SQLite re-prepares a statement
/// on its first step when another connection has changed the schema since this connection last read it, so a
/// `SELECT *` prepared on the stale schema is stepped on the new one and the row carries every column the
/// database has now (what Python's `cursor.description` reads), not the names of the schema it was prepared on.
pub fn rows(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
) -> rusqlite::Result<Vec<Row>> {
    let mut found = Vec::new();
    each_row(connection, sql, parameters, |row| found.push(row))?;
    Ok(found)
}

/// [`rows`] of a statement the connection keeps prepared.
pub fn rows_kept(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
) -> rusqlite::Result<Vec<Row>> {
    let mut found = Vec::new();
    let mut statement = connection.prepare_cached(sql)?;
    step(&mut statement, parameters, &mut |row| found.push(row))?;
    Ok(found)
}

/// [`rows`], each handed to `take` as it is read and none held here: for a table that grows with a person's history,
/// where only what `take` keeps should stay in memory.
pub fn each_row(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
    mut take: impl FnMut(Row),
) -> rusqlite::Result<()> {
    step(&mut connection.prepare(sql)?, parameters, &mut take)
}

fn step(
    statement: &mut rusqlite::Statement<'_>,
    parameters: &[Value],
    take: &mut dyn FnMut(Row),
) -> rusqlite::Result<()> {
    let bound: Vec<Sql<'_>> = parameters.iter().map(Sql).collect();
    let mut rows = statement.query(rusqlite::params_from_iter(bound.iter()))?;
    while let Some(row) = rows.next()? {
        let statement = row.as_ref();
        let mut map = Row::with_capacity(statement.column_count());
        for index in 0..statement.column_count() {
            let name = statement.column_name(index)?;
            map.insert(key(name), from_sql(row.get_ref(index)?)?);
        }
        take(map);
    }
    Ok(())
}

/// What `check` makes of every row of a query, a row at a time. The refusal is the one a reading of all the rows before
/// the first is checked would give: a row that cannot be read, wherever it is, before a row `check` refuses.
pub fn checked<T>(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
    mut check: impl FnMut(Row) -> crate::errors::Result<T>,
) -> crate::errors::Result<Vec<T>> {
    judged(&mut |row| check(row).map(Some), |take| {
        each_row(connection, sql, parameters, take)
    })
}

/// Fetch in key order. A malformed primary key (even NULL is possible on an ordinary SQLite table)
/// must get the original query's refusal, including a later failure to decode a column.
pub fn checked_by<T>(
    connection: &Connection,
    keys: &str,
    parameters: &[Value],
    one: &str,
    whole: &str,
    mut check: impl FnMut(Row) -> crate::errors::Result<Option<T>>,
) -> crate::errors::Result<Vec<T>> {
    judged(&mut check, |take| {
        each_by(connection, keys, parameters, one, whole, take)
    })
}

// Share the two statements and fallback across all projections of a record.
fn each_by(
    connection: &Connection,
    keys: &str,
    parameters: &[Value],
    one: &str,
    whole: &str,
    take: &mut dyn FnMut(Row),
) -> rusqlite::Result<()> {
    let mut ids = Vec::new();
    {
        let mut statement = connection.prepare(keys)?;
        let mut rows = statement.query(rusqlite::params_from_iter(parameters.iter().map(Sql)))?;
        while let Some(row) = rows.next()? {
            let Ok(id) = row.get::<_, String>(0) else {
                drop(rows);
                return each_row(connection, whole, parameters, take);
            };
            ids.push(id);
        }
    }
    let mut statement = connection.prepare(one)?;
    let mut bound = vec![Value::Null];
    bound.extend_from_slice(parameters);
    for id in ids {
        bound[0] = Value::from(id);
        step(&mut statement, &bound, take)?;
    }
    Ok(())
}

fn judged<T>(
    check: &mut dyn FnMut(Row) -> crate::errors::Result<Option<T>>,
    read: impl FnOnce(&mut dyn FnMut(Row)) -> rusqlite::Result<()>,
) -> crate::errors::Result<Vec<T>> {
    let (mut found, mut refused) = (Vec::new(), None);
    read(&mut |row| {
        if refused.is_none() {
            match check(row) {
                Ok(kept) => found.extend(kept),
                Err(error) => {
                    found = Vec::new();
                    refused = Some(error);
                }
            }
        }
    })?;
    refused.map_or(Ok(found), Err)
}

/// Every row of a query as its values in column order (a plain tuple row). The count is read after a row is
/// stepped to, as [`rows`] reads the names: a stale prepared count would drop a column a schema change added.
pub fn tuples(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
) -> rusqlite::Result<Vec<Vec<Value>>> {
    let mut statement = connection.prepare(sql)?;
    let bound: Vec<Sql<'_>> = parameters.iter().map(Sql).collect();
    let mut rows = statement.query(rusqlite::params_from_iter(bound.iter()))?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        let count = row.as_ref().column_count();
        let mut values = Vec::with_capacity(count);
        for index in 0..count {
            values.push(from_sql(row.get_ref(index)?)?);
        }
        found.push(values);
    }
    Ok(found)
}

/// The first row's values, or None (`fetchone()`).
pub fn first(
    connection: &Connection,
    sql: &str,
    parameters: &[Value],
) -> rusqlite::Result<Option<Vec<Value>>> {
    Ok(tuples(connection, sql, parameters)?.into_iter().next())
}

/// The first column of the first row (`fetchone()[0]`); None where there is no row.
pub fn scalar(connection: &Connection, sql: &str, parameters: &[Value]) -> rusqlite::Result<Value> {
    Ok(first(connection, sql, parameters)?
        .and_then(|row| row.into_iter().next())
        .unwrap_or(Value::Null))
}

/// A whole number read back from SQLite (a PRAGMA's answer, a count).
pub fn integer(connection: &Connection, sql: &str, parameters: &[Value]) -> rusqlite::Result<i64> {
    Ok(match &scalar(connection, sql, parameters)? {
        Value::Int(number) => number.as_i64().unwrap_or(0),
        Value::Float(number) => *number as i64,
        _ => 0,
    })
}

/// "?,?,?" for `count` parameters.
pub fn marks(count: usize) -> String {
    vec!["?"; count].join(",")
}

/// A list of words as parameters, sorted as Python's `tuple(sorted(...))` gives them.
pub fn words(list: &[&str]) -> Vec<Value> {
    let mut sorted: Vec<&str> = list.to_vec();
    sorted.sort_unstable();
    sorted.into_iter().map(string).collect()
}

/// The words of `all` that are not in `but`, sorted (`sorted(A - B)`).
pub fn words_but(all: &[&str], but: &[&str]) -> Vec<Value> {
    let kept: Vec<&str> = all
        .iter()
        .copied()
        .filter(|word| !but.contains(word))
        .collect();
    words(&kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_that_cannot_be_read_is_refused_before_one_that_does_not_hold_up() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE t (n); INSERT INTO t VALUES (1), (2), (3)")
            .unwrap();
        let asked = std::cell::Cell::new(0);
        let odd = |row: Row| {
            asked.set(asked.get() + 1);
            match get(&row, "n") {
                Value::Int(n) if n.as_i64() == Some(2) => Err(crate::errors::Error::store("two")),
                n => Ok(n.clone()),
            }
        };
        let all = "SELECT n FROM t ORDER BY n";
        let refused = checked(&db, all, &[], odd).unwrap_err();
        assert_eq!(refused.to_string(), "StoreError: two");
        assert_eq!(
            checked(&db, "SELECT n FROM t WHERE n<>2 ORDER BY n", &[], odd).unwrap(),
            [int(1), int(3)]
        );
        assert_eq!(
            asked.get(),
            4,
            "nothing is asked of a row after the first refused"
        );
        db.execute_batch("INSERT INTO t VALUES (CAST(x'ff' AS TEXT))")
            .unwrap();
        assert!(matches!(
            checked(&db, all, &[], odd),
            Err(crate::errors::Error::Sqlite(_))
        ));
    }

    #[test]
    fn an_int_and_a_float_compare_exactly() {
        let big = Value::Int(Int::parse("9007199254740993").unwrap());
        assert!(!py_eq(&big, &Value::Float(9_007_199_254_740_992.0)));
        assert!(py_eq(&int(3), &Value::Float(3.0)));
        assert!(py_eq(&Value::Bool(true), &int(1)));
        assert!(!py_eq(&Value::Float(f64::NAN), &Value::Float(f64::NAN)));
    }

    #[test]
    fn a_blob_is_bytes() {
        assert!(truthy(&blob(&[0])));
        assert!(!truthy(&blob(&[])));
        assert!(py_eq(&blob(&[1, 2]), &blob(&[1, 2])));
        assert!(!py_eq(&blob(&[1, 2]), &blob(&[1])));
        assert!(!py_eq(&blob(&[]), &Value::Array(Vec::new())));
        assert!(!py_eq(&blob(b"x"), &string("x")));
        assert_eq!(blob_bytes(&blob(&[0xab, 0])), Some(vec![0xab, 0]));
        assert_eq!(text(&blob(b"x")), None);
        assert_eq!(number(&blob(b"x")), None);
    }
}
