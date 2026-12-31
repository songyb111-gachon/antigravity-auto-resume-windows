// For tests that read a source file: its text with every row of the table spelled out again, as upstream writes it.
// tools/apply_names.py puts the rows in; the tests go on quoting the names. Not a test target: include it with #[path].

/// `entries` are the rows, `THIS.entries()`.
pub fn spelled(
    source: &str,
    entries: impl Iterator<Item = (&'static str, &'static str)>,
) -> String {
    let mut text = source.replace("\r\n", "\n");
    // The longest first: LOG is the beginning of LOGS.
    let mut rows: Vec<_> = entries.filter(|(field, _)| *field != "port").collect();
    rows.sort_by_key(|(field, _)| std::cmp::Reverse(field.len()));
    // `include!("../../car-brand/src/product.in").field`, whatever the way up.
    while let Some(start) = text.find("include!(\"../") {
        let Some(tail) = text[start..].find("product.in\").") else {
            break;
        };
        text.replace_range(start..start + tail + "product.in\").".len(), "@row@");
    }
    for (field, value) in rows {
        let literal = format!("{value:?}");
        for package in [
            "car_config::",
            "car_brand::",
            "car_machine::",
            "car_legacy::",
            "crate::",
            "",
        ] {
            text = text.replace(&format!("{package}product_text!({field})"), &literal);
            if !package.is_empty() {
                text = text.replace(
                    &format!("{package}names::{}", field.to_uppercase()),
                    &literal,
                );
            }
        }
        text = text.replace(&format!("@row@{field}"), &literal);
    }
    text
}
