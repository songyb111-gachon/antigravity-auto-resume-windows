//! A negative number and a refused word, as the bundled Python's argparse takes and says them (CTL-7, CTL-8).

use super::{Exit, Namespace, parse_args};
use crate::parsers_gen::{CLI, PARSERS};

fn logs(value: &str) -> Result<Namespace, Exit> {
    parse_args(PARSERS, CLI, &["logs".into(), "-n".into(), value.into()])
}

fn refusal(value: &str) -> String {
    match logs(value) {
        Err(Exit::Error(message)) => message,
        _ => panic!("{value:?} was not refused"),
    }
}

/// What the bundled Python's `int` and argparse say of each (CTL-05 to CTL-08 of the bug hunt).
#[test]
fn a_count_is_read_and_refused_as_python_does() {
    assert!(logs(&"1".repeat(4300)).is_ok());
    assert!(refusal(&"1".repeat(4301)).contains("invalid int value"));
    assert!(refusal("7\u{1e}").contains(r"invalid int value: '7\x1e'"));
    assert_eq!(logs("-5\n").unwrap().get("lines").int(), Some(-5));
    assert_eq!(logs("-1_0").unwrap().get("lines").int(), Some(-10));
    assert!(refusal("-5x").contains("invalid int value: '-5x'"));
    assert!(refusal("-x5").contains("expected one argument"));
    assert!(refusal("5\u{e0061}").contains(r"'5\U000e0061'"));
}
