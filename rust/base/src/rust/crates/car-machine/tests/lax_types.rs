//! Seat R1's properties of `Lax`, `Fault` and the id newtypes (RUSTIFY-DESIGN 3.3, car-machine row):
//!
//! * `Lax::<T>::decode(v).to_value()` is `v`, bit for bit and kind for kind, for every value of the float corpus and of
//!   the generated value corpus, for every kind a field can be decoded as;
//! * `Typed` exactly when the value is that kind (a `bool` is not an `int`, an `int` not a `float`, a lone surrogate
//!   not a `String`, a near-miss word not a state);
//! * a `Fault` keeps the class it was given, shows Python's last traceback line, and goes through `Raised` and the
//!   D15 catcher (`caught::class_of`) with its class.

#[path = "support/float_corpus.rs"]
mod float_corpus;
#[path = "support/value_corpus.rs"]
mod value_corpus;

use car_machine::caught::{self, Raised};
use car_machine::domain::newtypes::{HomeKey, InterruptionId, Pid, ThreadId, TurnId, UnixSeconds};
use car_machine::domain::states::RecordState;
use car_machine::json::{Int, Str, Value};
use car_machine::lax::{Decode, Fault, Lax, Number};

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

/// Decodes `value` as a `T`, checks the round trip, and says whether it came out typed.
fn round<T: Decode>(value: &Value) -> bool {
    let lax = Lax::<T>::decode(value.clone());
    assert!(
        identical(&lax.to_value(), value),
        "{} of {value:?}",
        std::any::type_name::<T>()
    );
    !lax.is_odd()
}

fn every_kind(value: &Value) -> Vec<bool> {
    vec![
        round::<bool>(value),
        round::<i64>(value),
        round::<f64>(value),
        round::<Number>(value),
        round::<Str>(value),
        round::<String>(value),
        round::<RecordState>(value),
        round::<ThreadId>(value),
        round::<InterruptionId>(value),
        round::<TurnId>(value),
        round::<HomeKey>(value),
        round::<Pid>(value),
        round::<UnixSeconds>(value),
    ]
}

#[test]
fn every_value_of_both_corpora_comes_back_as_it_was_read() {
    let mut floats = 0;
    for (_, built) in float_corpus::built() {
        for x in built {
            let typed = every_kind(&Value::Float(x));
            assert!(typed[2], "{x:e}");
            assert!(!(typed[0] || typed[1] || typed[4]), "{x:e}");
            floats += 1;
        }
    }
    assert!(floats > 10_000, "{floats}");
    let mut typed_somehow = 0;
    for value in value_corpus::corpus(5_000) {
        let typed = every_kind(&value);
        typed_somehow += usize::from(typed.iter().any(|each| *each));
    }
    assert!(typed_somehow > 1_000, "{typed_somehow}");
}

#[test]
fn typed_exactly_when_the_value_is_that_kind() {
    let int = |n: i64| Value::Int(Int::from(n));
    // bool, i64, f64, Number, Str, String, RecordState, ThreadId, InterruptionId, TurnId, HomeKey, Pid, UnixSeconds
    let cases: Vec<(Value, [bool; 13])> = vec![
        (
            Value::Bool(true),
            [
                true, false, false, false, false, false, false, false, false, false, false, false,
                false,
            ],
        ),
        (
            int(0),
            [
                false, true, false, true, false, false, false, false, false, false, false, true,
                false,
            ],
        ),
        (
            int(-1),
            [
                false, true, false, true, false, false, false, false, false, false, false, false,
                false,
            ],
        ),
        (
            int(4_294_967_296),
            [
                false, true, false, true, false, false, false, false, false, false, false, false,
                false,
            ],
        ),
        (
            Value::Int(Int::from(u64::MAX)),
            [
                false, false, false, true, false, false, false, false, false, false, false, false,
                false,
            ],
        ),
        (
            Value::Float(5.0),
            [
                false, false, true, true, false, false, false, false, false, false, false, false,
                true,
            ],
        ),
        (
            Value::Float(f64::NAN),
            [
                false, false, true, true, false, false, false, false, false, false, false, false,
                true,
            ],
        ),
        (
            Value::lit("queued"),
            [
                false, false, false, false, true, true, true, true, true, true, true, false, false,
            ],
        ),
        (
            Value::lit("Queued"),
            [
                false, false, false, false, true, true, false, true, true, true, true, false, false,
            ],
        ),
        (
            Value::lit(""),
            [
                false, false, false, false, true, true, false, true, true, true, true, false, false,
            ],
        ),
        (
            Value::Str(Str::from_code_points([0x71, 0xD800]).unwrap_or_default()),
            [
                false, false, false, false, true, false, false, true, true, true, true, false,
                false,
            ],
        ),
        (Value::Null, [false; 13]),
        (Value::Array(vec![]), [false; 13]),
    ];
    for (value, expected) in cases {
        assert_eq!(every_kind(&value), expected, "{value:?}");
    }
    for state in RecordState::ALL {
        let lax = Lax::<RecordState>::decode(Value::lit(state.as_str()));
        assert_eq!(lax, Lax::Typed(*state));
        assert_eq!(lax.typed(), Some(state));
    }
}

#[test]
fn an_odd_value_raises_the_fault_its_reader_names_and_a_typed_one_none() {
    let enabled = Lax::<bool>::decode(Value::lit("yes"));
    let fault = enabled
        .require(|_| Fault::of("KeyError", "enabled"))
        .expect_err("odd");
    assert_eq!(fault, Fault::of("KeyError", "enabled"));
    assert_eq!(fault.class(), "KeyError");
    assert_eq!(fault.to_string(), "KeyError: enabled");
    let on = Lax::<bool>::decode(Value::Bool(false));
    assert_eq!(on.require(|_| Fault::from_class("TypeError")), Ok(&false));
}

#[test]
fn a_fault_keeps_its_class_through_raised_and_the_catcher() {
    let classes = [
        "TypeError",
        "ValueError",
        "KeyError",
        "AttributeError",
        "IndexError",
        "OverflowError",
        "RecursionError",
        "OSError",
        "PermissionError",
        "FileNotFoundError",
        "UnicodeDecodeError",
        "JSONDecodeError",
        "sqlite3.OperationalError",
        "Exception",
    ];
    for class in classes {
        let fault = Fault::of(class, "the text");
        assert_eq!(fault.class(), class);
        assert_eq!(fault.message(), "the text");
        assert_eq!(Fault::from_class(class).class(), class);
        assert_eq!(Fault::from_class(class).to_string(), class);
        assert_eq!(fault.to_string(), format!("{class}: the text"));
        // What a port panics with until its seat carries the fault in a Result: the catcher reads the same class.
        let raised = Raised {
            class: fault.class(),
            message: fault.message().to_owned(),
        };
        let payload = caught::catch(|| std::panic::panic_any(raised)).expect_err("panics");
        assert_eq!(caught::class_of(&*payload), class);
        assert_eq!(
            caught::raised(&*payload).map(|each| each.message.as_str()),
            Some("the text")
        );
    }
    assert_ne!(Fault::of("TypeError", "x"), Fault::of("ValueError", "x"));
    assert_ne!(Fault::of("TypeError", "x"), Fault::of("TypeError", "y"));
}

#[test]
fn the_ids_write_back_their_text_and_say_it() {
    let thread = ThreadId::new(Str::new("019a0000-0000-7000-8000-000000000000"));
    assert_eq!(
        thread.to_value(),
        Value::lit("019a0000-0000-7000-8000-000000000000")
    );
    assert_eq!(thread.to_string(), "019a0000-0000-7000-8000-000000000000");
    assert_eq!(InterruptionId::lit("abc").as_text(), &Str::new("abc"));
    assert_eq!(HomeKey::lit("k").into_text(), Str::lit("k"));
    let lone = TurnId::new(Str::from_code_points([0xD800]).unwrap_or_default());
    assert_eq!(lone.to_string(), "\"\\u{d800}\"");
    assert_eq!(Pid(4).to_value(), Value::Int(Int::from(4)));
    assert_eq!(Pid(4).to_string(), "4");
    assert_eq!(UnixSeconds(1.5).to_value(), Value::Float(1.5));
}
