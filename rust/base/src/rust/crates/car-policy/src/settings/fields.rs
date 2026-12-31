//! The settings' fields: the `Field` table, its lookups, the previews and ranges, and `coerce_field`.

use super::*;

/// What a field's raw value is coerced by (each coercer always answers a valid value).
#[derive(Clone, Copy, Debug)]
pub enum Coerce {
    Boolean,
    Int(i64, i64),
    Number(f64, f64),
    Choice(&'static [&'static str]),
    /// `continuation_style`: a folded style as the one it became, then a choice.
    Style,
    OptionalText,
    Custom,
    ByThread,
    Own(&'static [&'static str], &'static Own),
    Keys,
    Homes,
    Dismissed,
    NoticeKinds,
}

/// A field's default.
#[derive(Clone, Copy, Debug)]
pub enum FieldDefault {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'static str),
    EmptyList,
}

impl FieldDefault {
    pub fn value(self) -> Value {
        match self {
            FieldDefault::Null => Value::Null,
            FieldDefault::Bool(on) => Value::Bool(on),
            FieldDefault::Int(number) => Value::from(number),
            FieldDefault::Float(number) => Value::Float(number),
            FieldDefault::Str(text) => Value::lit(text),
            FieldDefault::EmptyList => Value::Array(Vec::new()),
        }
    }
}

/// One setting: its name, its default and its coercer (`FIELDS[name]`).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    pub default: FieldDefault,
    pub coerce: Coerce,
}

pub use super::products::FIELDS;
use Coerce as C;
use FieldDefault as D;

/// `FIELDS[name]`.
pub fn field_named(name: &str) -> Option<&'static Field> {
    products::THIS
        .fields()
        .find(|field| field.name == name || products::THIS.name(field) == name)
}

/// `OWN[name]`: the drop-downs that also take a value of the person's own.
pub fn own(name: &str) -> Option<&'static Own> {
    match field_named(name)?.coerce {
        C::Own(_, spec) => Some(spec),
        _ => None,
    }
}

/// `is_custom_text(name)`: whether a field holds Custom continuation text (not `custom_message_mode`).
pub fn is_custom_text(name: &str) -> bool {
    name.starts_with("custom_message") && name != "custom_message_mode"
}

/// `defaults()`: every setting at its default, in FIELDS' order.
pub fn defaults() -> Map {
    products::THIS.defaults()
}

/// `field_type(name)`: the JSON type a field's values have.
pub fn field_type(name: &str) -> &'static str {
    if name == continuation::BY_THREAD_FIELD {
        return "object";
    }
    match field_named(name).map(|field| field.default) {
        Some(D::EmptyList) => "array",
        Some(D::Bool(_)) => "boolean",
        Some(D::Int(_)) => "integer",
        Some(D::Float(_)) => "number",
        _ => "string",
    }
}

/// `ladder.previews()` as a surface is told it: each preset's waits, in the presets' order.
fn previews() -> Value {
    Value::Object(
        ladder::previews()
            .into_iter()
            .map(|(name, waits)| {
                (
                    Str::from(name),
                    Value::Array(waits.into_iter().map(Value::from).collect()),
                )
            })
            .collect(),
    )
}

/// `RANGES[name]`: what a surface is told of a field's range or choices.
pub fn ranges(name: &str) -> Option<Map> {
    let mut range = Map::new();
    let mut put = |key: &str, value: Value| {
        range.insert(Str::from(key), value);
    };
    let list = |items: &[&str]| Value::Array(items.iter().map(|each| Value::from(*each)).collect());
    let field = field_named(name)?;
    match (name, field.coerce) {
        (_, C::Int(low, high)) => {
            put("min", Value::from(low));
            put("max", Value::from(high));
            if let Some((_, high)) = HIGH_LIMITS.iter().find(|(limit, _)| *limit == name) {
                put("high", Value::from(*high));
            }
        }
        (_, C::Number(low, high)) => {
            put("min", Value::Float(low));
            put("max", Value::Float(high));
        }
        ("retry_timing", C::Choice(choices)) => {
            put("choices", list(choices));
            put("waits", previews());
        }
        ("notice_click", _) => return None,
        (_, C::Choice(choices)) => put("choices", list(choices)),
        (_, C::Style) => put("choices", list(continuation::STYLES)),
        (_, C::Own(choices, _)) => {
            put("choices", list(choices));
            if ladder::STEP_FIELDS.contains(&name) {
                let mut seconds = Map::new();
                for choice in choices {
                    let wait = ladder::WAIT_SECONDS
                        .iter()
                        .find(|(each, _)| each == choice)
                        .map_or(0, |(_, s)| *s);
                    seconds.insert(Str::from(*choice), Value::from(wait));
                }
                put("seconds", Value::Object(seconds));
            }
        }
        _ => return None,
    }
    Some(range)
}

// ------------------------------------------------------------------------------------------ errors

pub(super) fn is_str_in(value: &Value, allowed: &[&str]) -> bool {
    matches!(value, Value::Str(text) if text.as_str().is_some_and(|text| allowed.contains(&text)))
}

/// The field's coercer: `coercer(raw, default)`, which always answers a valid value.
pub fn coerce_field(os: &dyn Os, field: &Field, raw: &Value) -> Value {
    let default = field.default.value();
    match field.coerce {
        C::Boolean => match raw {
            Value::Bool(_) => raw.clone(),
            _ => default,
        },
        C::Int(low, high) => match raw {
            Value::Int(int)
                if int
                    .as_i64()
                    .is_some_and(|number| low <= number && number <= high) =>
            {
                raw.clone()
            }
            _ => default,
        },
        C::Number(low, high) => match (raw, Num::of(raw)) {
            (Value::Int(_) | Value::Float(_), Some(number)) => {
                let inside = pyval::compare(Num::Real(low), number)
                    .is_some_and(|order| order.is_le())
                    && pyval::compare(number, Num::Real(high)).is_some_and(|order| order.is_le());
                if inside {
                    Value::Float(number.as_f64())
                } else {
                    default
                }
            }
            _ => default,
        },
        C::Choice(allowed) => {
            if is_str_in(raw, allowed) {
                raw.clone()
            } else {
                default
            }
        }
        C::Style => {
            let folded = continuation::fold_style(raw);
            if is_str_in(&folded, continuation::STYLES) {
                folded
            } else {
                default
            }
        }
        C::OptionalText => match raw {
            Value::Str(text) if has_non_space(text) && text.len() <= CODEX_EXE_MAX => raw.clone(),
            _ => default,
        },
        C::Custom => match raw {
            Value::Null => Value::Null,
            _ => match continuation::validate_custom(raw) {
                Ok(_) => raw.clone(),
                Err(_) => default,
            },
        },
        C::ByThread => continuation::coerce_by_thread(raw, &default),
        C::Own(choices, spec) => ownvalues::coerce(raw, &default, choices, spec),
        C::Keys => projects::coerce_keys(raw, &default),
        C::Homes => homes::coerce(os, raw, &default),
        C::Dismissed => homefind::coerce_dismissed(os, raw, &default),
        C::NoticeKinds => notice_kinds::coerce(raw, &default),
    }
}
