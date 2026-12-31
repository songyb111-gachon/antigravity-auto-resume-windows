//! `int(text)`, `int(text, 16)` and `float(text)` at their edges, against what the bundled Python 3.14.10 says of the same
//! texts. U+001C to U+001F are white space to `str.isspace` and to neither reader (bug hunt CTL-06, CORE-7).

use car_machine::pytext::{Parsed, float_from_text, float_hex, parse_int};

/// (text, `int(text)`, `int(text, 16)`, `float(text).hex()`), None where Python raises ValueError.
type Answer = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);

#[rustfmt::skip]
const PYTHON: &[Answer] = &[
    ("7\u{1e}", None, None, None),
    ("\u{1c}7", None, None, None),
    ("7\u{1f}", None, None, None),
    ("\u{1d}7\u{1d}", None, None, None),
    ("7\u{7f}", None, None, None),
    ("\u{85}7", Some("7"), Some("7"), Some("0x1.c000000000000p+2")),
    ("\u{a0}7", Some("7"), Some("7"), Some("0x1.c000000000000p+2")),
    ("\u{2003}7", Some("7"), Some("7"), Some("0x1.c000000000000p+2")),
    ("\u{ff11}7", Some("17"), Some("23"), Some("0x1.1000000000000p+4")),
    ("\u{660}", Some("0"), Some("0"), Some("0x0.0p+0")),
    ("\u{b2}", None, None, None),
    ("7\u{200b}", None, None, None),
    ("_1", None, None, None),
    ("1_", None, None, None),
    ("0x7", None, Some("7"), None),
    ("x7", None, None, None),
    ("-7", Some("-7"), Some("-7"), Some("-0x1.c000000000000p+2")),
    ("+7", Some("7"), Some("7"), Some("0x1.c000000000000p+2")),
    (".7", None, None, Some("0x1.6666666666666p-1")),
    ("7.", None, None, Some("0x1.c000000000000p+2")),
    ("inf", None, None, Some("inf")),
    ("-inf", None, None, Some("-inf")),
    ("nan", None, None, Some("nan")),
    ("a", None, Some("10"), None),
    ("F", None, Some("15"), None),
];

fn shown(parsed: Option<Parsed>) -> Option<String> {
    parsed.map(|each| {
        let digits = each.magnitude.map_or("big".to_owned(), |n| n.to_string());
        if each.negative && digits != "0" {
            format!("-{digits}")
        } else {
            digits
        }
    })
}

#[test]
fn odd_numbers_are_read_as_python_reads_them() {
    for &(text, ten, sixteen, float) in PYTHON {
        assert_eq!(shown(parse_int(text, 10)).as_deref(), ten, "int({text:?})");
        assert_eq!(
            shown(parse_int(text, 16)).as_deref(),
            sixteen,
            "int({text:?}, 16)"
        );
        let read = float_from_text(text).ok().map(float_hex);
        assert_eq!(read.as_deref(), float, "float({text:?})");
    }
}

#[test]
fn more_than_4300_decimal_digits_are_no_number() {
    for (digits, read) in [(4299, true), (4300, true), (4301, false)] {
        assert_eq!(
            parse_int(&"1".repeat(digits), 10).is_some(),
            read,
            "{digits}"
        );
        assert_eq!(
            parse_int(&"0".repeat(digits), 10).is_some(),
            read,
            "{digits} zeros"
        );
        assert_eq!(
            parse_int(&format!("{}1", "1_".repeat(digits - 1)), 10).is_some(),
            read,
            "{digits} with underscores"
        );
        assert!(
            parse_int(&"1".repeat(digits), 16).is_some(),
            "no limit in base 16"
        );
        assert!(float_from_text(&"1".repeat(digits)).is_ok());
    }
}
