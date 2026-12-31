//! The value model: Python's `str`, `int` and `dict` as JSON sees them.

use std::fmt;

use indexmap::IndexMap;

use super::text::Str;

/// A JSON object: keys in the order they were inserted, as a Python `dict` keeps them.
/// Inserting a key that is already there keeps its place and replaces its value, as a
/// `dict` (and `json.loads` with a repeated key) does.
pub type Map = IndexMap<Str, Value>;

/// A JSON value, as Python's `json` module reads and writes it.
///
/// Cloning and comparing one cost no stack per level (Python's `json.loads` takes nearly 17,000 levels, `json::depth`):
/// destruction also walks nested containers iteratively. Equality is the derived one's: an object
/// equals another with the same keys and equal values in any order (`dict.__eq__`, IndexMap's `PartialEq`), a float
/// compares as an `f64` (a NaN equals nothing).
#[derive(Debug)]
pub enum Value {
    Null,
    Bool(bool),
    Int(Int),
    /// Any f64. A NaN or an infinity is refused when written (`allow_nan=False`).
    Float(f64),
    Str(Str),
    Array(Vec<Value>),
    Object(Map),
}

/// A Python `int`: any size.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Int(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    I64(i64),
    /// Past i64::MAX only.
    U64(u64),
    /// Outside i64 and u64: canonical decimal (`-?[1-9][0-9]*`).
    Big(String),
}

impl Int {
    /// The integer a decimal text says, as Python's `int(text)` reads one: an optional sign,
    /// then digits (leading zeros allowed). `None` for anything else. No digit limit here:
    /// that is the writer's ([`MAX_INT_DIGITS`](crate::json::MAX_INT_DIGITS)) and the reader's.
    pub fn parse(text: &str) -> Option<Int> {
        let (negative, digits) = match text.as_bytes().first()? {
            b'-' => (true, &text[1..]),
            b'+' => (false, &text[1..]),
            _ => (false, text),
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let digits = digits.trim_start_matches('0');
        if digits.is_empty() {
            return Some(Int(Repr::I64(0)));
        }
        let canonical = if negative {
            format!("-{digits}")
        } else {
            digits.to_owned()
        };
        if let Ok(small) = canonical.parse::<i64>() {
            return Some(Int(Repr::I64(small)));
        }
        if let Ok(large) = canonical.parse::<u64>() {
            return Some(Int(Repr::U64(large)));
        }
        Some(Int(Repr::Big(canonical)))
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self.0 {
            Repr::I64(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self.0 {
            Repr::I64(value) => u64::try_from(value).ok(),
            Repr::U64(value) => Some(value),
            Repr::Big(_) => None,
        }
    }

    /// How many decimal digits it has, the sign not counted: what Python's digit limit counts.
    pub fn digits(&self) -> usize {
        match &self.0 {
            Repr::I64(value) => value.unsigned_abs().to_string().len(),
            Repr::U64(value) => value.to_string().len(),
            Repr::Big(text) => text.trim_start_matches('-').len(),
        }
    }
}

impl fmt::Display for Int {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::I64(value) => write!(formatter, "{value}"),
            Repr::U64(value) => write!(formatter, "{value}"),
            Repr::Big(text) => formatter.write_str(text),
        }
    }
}

impl fmt::Debug for Int {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl From<i64> for Int {
    fn from(value: i64) -> Int {
        Int(Repr::I64(value))
    }
}

impl From<u64> for Int {
    fn from(value: u64) -> Int {
        match i64::try_from(value) {
            Ok(small) => Int(Repr::I64(small)),
            Err(_) => Int(Repr::U64(value)),
        }
    }
}

impl From<i32> for Int {
    fn from(value: i32) -> Int {
        Int(Repr::I64(i64::from(value)))
    }
}

impl From<u32> for Int {
    fn from(value: u32) -> Int {
        Int(Repr::I64(i64::from(value)))
    }
}

impl Value {
    /// A text value the program spells: no allocation (see [`Str::lit`]).
    pub const fn lit(text: &'static str) -> Value {
        Value::Str(Str::lit(text))
    }

    /// The list it holds, taken out of it; or the value itself when it is not a list.
    pub fn into_array(mut self) -> Result<Vec<Value>, Value> {
        if let Value::Array(items) = &mut self {
            return Ok(std::mem::take(items));
        }
        Err(self)
    }

    /// The object it holds, taken out of it; or the value itself when it is not an object.
    pub fn into_object(mut self) -> Result<Map, Value> {
        if let Value::Object(map) = &mut self {
            return Ok(std::mem::take(map));
        }
        Err(self)
    }

    /// The text it holds, taken out of it; or the value itself when it is not a text.
    pub fn into_text(mut self) -> Result<Str, Value> {
        if let Value::Str(text) = &mut self {
            return Ok(std::mem::take(text));
        }
        Err(self)
    }

    /// Take the integer, returning the original value unchanged for any other kind.
    pub fn into_int(mut self) -> Result<Int, Value> {
        if let Value::Int(int) = &mut self {
            return Ok(std::mem::replace(int, Int::from(0)));
        }
        Err(self)
    }
}

/// What `Value::Null` is, as a place: `map.get(key).unwrap_or(&NULL)` for a reference that outlives its statement.
pub static NULL: Value = Value::Null;

/// A nested value costs no stack per level: its containers are taken out onto a list and emptied one by one. The
/// compiler's own drop would go one call deeper for each, and a document may be nearly 17,000 levels deep
/// (`json::depth`). A row of leaves is looked over once, allocates nothing and is dropped where it stands.
impl Drop for Value {
    #[inline]
    fn drop(&mut self) {
        if self.holds() {
            self.drop_held();
        }
    }
}

impl Value {
    /// Whether it is a container with something in it.
    #[inline]
    fn holds(&self) -> bool {
        match self {
            Value::Array(items) => !items.is_empty(),
            Value::Object(map) => !map.is_empty(),
            _ => false,
        }
    }

    fn drop_held(&mut self) {
        let mut pending = Vec::new();
        self.take_held(&mut pending);
        while let Some(mut each) = pending.pop() {
            each.take_held(&mut pending);
            if let Value::Object(map) = &mut each {
                map.clear(); // here, so that its own drop has nothing left to look over
            }
        }
    }

    /// Moves the children that hold something themselves onto `out`. A list's leaves are dropped on the way, in the one
    /// walk; an object's stay where they are, for taking its table apart costs more than the row.
    #[inline]
    fn take_held(&mut self, out: &mut Vec<Value>) {
        match self {
            Value::Array(items) => {
                out.extend(std::mem::take(items).into_iter().filter(Value::holds))
            }
            Value::Object(map) => out.extend(
                map.values_mut()
                    .filter(|child| child.holds())
                    .map(|child| std::mem::replace(child, Value::Null)),
            ),
            _ => {}
        }
    }
}

/// A container being copied: the source and the copies made so far.
enum CloneFrame<'a> {
    Array(&'a [Value], Vec<Value>),
    Object(&'a Map, Map),
}

impl<'a> CloneFrame<'a> {
    fn of(value: &'a Value) -> Option<CloneFrame<'a>> {
        match value {
            Value::Array(items) => Some(CloneFrame::Array(items, Vec::with_capacity(items.len()))),
            Value::Object(map) => Some(CloneFrame::Object(map, Map::with_capacity(map.len()))),
            _ => None,
        }
    }

    /// The next source item to copy, or None when every one is copied.
    fn next(&self) -> Option<&'a Value> {
        match self {
            CloneFrame::Array(items, done) => items.get(done.len()),
            CloneFrame::Object(map, done) => map.get_index(done.len()).map(|(_, item)| item),
        }
    }

    fn push(&mut self, item: Value) {
        match self {
            CloneFrame::Array(_, done) => done.push(item),
            CloneFrame::Object(map, done) => {
                if let Some((key, _)) = map.get_index(done.len()) {
                    done.insert(key.clone(), item);
                }
            }
        }
    }

    fn finish(self) -> Value {
        match self {
            CloneFrame::Array(_, done) => Value::Array(done),
            CloneFrame::Object(_, done) => Value::Object(done),
        }
    }
}

/// A value that holds no container: copied as the derived `Clone` copies it.
fn clone_leaf(value: &Value) -> Value {
    match value {
        Value::Null => Value::Null,
        Value::Bool(on) => Value::Bool(*on),
        Value::Int(int) => Value::Int(int.clone()),
        Value::Float(x) => Value::Float(*x),
        Value::Str(text) => Value::Str(text.clone()),
        Value::Array(_) => Value::Array(Vec::new()),
        Value::Object(_) => Value::Object(Map::new()),
    }
}

/// How many levels `Clone` and `==` walk on the stack, as the derived ones did (no allocation of their own), before the
/// rest of a deeper value is walked with a list: about 50 KB of stack at the deepest, so any thread holds it.
const STACK_LEVELS: usize = 256;

impl Clone for Value {
    /// The derived copy for the first [`STACK_LEVELS`] levels, then [`clone_listed`] below them.
    fn clone(&self) -> Value {
        clone_at(self, 0)
    }
}

fn clone_at(value: &Value, depth: usize) -> Value {
    match value {
        Value::Array(_) | Value::Object(_) if depth >= STACK_LEVELS => clone_listed(value),
        Value::Array(items) => {
            Value::Array(items.iter().map(|item| clone_at(item, depth + 1)).collect())
        }
        Value::Object(map) => {
            let mut copy = Map::with_capacity(map.len());
            for (key, item) in map {
                copy.insert(key.clone(), clone_at(item, depth + 1));
            }
            Value::Object(copy)
        }
        _ => clone_leaf(value),
    }
}

/// The same value, its containers copied with a list of the ones being copied instead of the stack.
fn clone_listed(value: &Value) -> Value {
    let Some(root) = CloneFrame::of(value) else {
        return clone_leaf(value);
    };
    let mut stack = vec![root];
    loop {
        let Some(top) = stack.last_mut() else {
            return Value::Null;
        };
        match top.next() {
            Some(item) => match CloneFrame::of(item) {
                Some(frame) => stack.push(frame),
                None => {
                    let copy = clone_leaf(item);
                    top.push(copy);
                }
            },
            None => {
                let Some(done) = stack.pop().map(CloneFrame::finish) else {
                    return Value::Null;
                };
                match stack.last_mut() {
                    Some(parent) => parent.push(done),
                    None => return done,
                }
            }
        }
    }
}

impl PartialEq for Value {
    /// What the derived comparison answers: on the stack for the first [`STACK_LEVELS`] levels, then [`eq_listed`].
    fn eq(&self, other: &Value) -> bool {
        eq_at(self, other, 0)
    }
}

fn eq_at(left: &Value, right: &Value, depth: usize) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::Str(a), Value::Str(b)) => a == b,
        (Value::Array(_), Value::Array(_)) | (Value::Object(_), Value::Object(_))
            if depth >= STACK_LEVELS =>
        {
            eq_listed(left, right)
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(p, q)| eq_at(p, q, depth + 1))
        }
        // IndexMap's equality: the same number of keys, and each key's value equal to the other's under it.
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, item)| {
                    b.get(key)
                        .is_some_and(|found| eq_at(item, found, depth + 1))
                })
        }
        _ => false,
    }
}

/// The derived comparison with a list of the pairs still to compare instead of the stack.
fn eq_listed(left: &Value, right: &Value) -> bool {
    let mut pending: Vec<(&Value, &Value)> = vec![(left, right)];
    while let Some((left, right)) = pending.pop() {
        match (left, right) {
            (Value::Null, Value::Null) => {}
            (Value::Bool(a), Value::Bool(b)) if a == b => {}
            (Value::Int(a), Value::Int(b)) if a == b => {}
            (Value::Float(a), Value::Float(b)) if a == b => {}
            (Value::Str(a), Value::Str(b)) if a == b => {}
            (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
                pending.extend(a.iter().zip(b.iter()));
            }
            // IndexMap's equality: the same number of keys, and each key's value equal to the other's under it.
            (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
                for (key, item) in a {
                    match b.get(key) {
                        Some(found) => pending.push((item, found)),
                        None => return false,
                    }
                }
            }
            _ => return false,
        }
    }
    true
}

impl From<bool> for Value {
    fn from(value: bool) -> Value {
        Value::Bool(value)
    }
}

impl From<Int> for Value {
    fn from(value: Int) -> Value {
        Value::Int(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Value {
        Value::Int(value.into())
    }
}

impl From<u64> for Value {
    fn from(value: u64) -> Value {
        Value::Int(value.into())
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Value {
        Value::Int(value.into())
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Value {
        Value::Int(value.into())
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Value {
        Value::Float(value)
    }
}

impl From<&str> for Value {
    #[inline(never)]
    fn from(value: &str) -> Value {
        Value::Str(value.into())
    }
}

impl From<String> for Value {
    #[inline(never)]
    fn from(value: String) -> Value {
        Value::Str(value.into())
    }
}

impl From<Str> for Value {
    fn from(value: Str) -> Value {
        Value::Str(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Value {
        Value::Array(value)
    }
}

impl From<Map> for Value {
    fn from(value: Map) -> Value {
        Value::Object(value)
    }
}

impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(value: Option<T>) -> Value {
        value.map_or(Value::Null, Into::into)
    }
}
