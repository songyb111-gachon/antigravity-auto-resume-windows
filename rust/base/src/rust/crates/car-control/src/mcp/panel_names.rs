//! The selected script and the page must use the same global and registered tool names.

use std::borrow::Cow;

/// How `assets/panel.js` spells the beginning of every such name.
const IN_THE_FILE: &str = "__CODEX_AUTO_RESUME";

/// The script as this product's page carries it: the file itself where the names are the file's.
pub(super) fn own(script: &str) -> Cow<'_, str> {
    // A replacement script may already name its own global. Decide before linking
    // so the original spelling never enters that program.
    let mut script = if NEEDS_GLOBAL {
        under(script, car_config::names::PANEL_GLOBAL)
    } else {
        Cow::Borrowed(script)
    };
    for (key, name) in car_config::names::TOOLS {
        if let Some(original) = key.strip_prefix("tool_")
            && original != name
        {
            let quoted = format!("'{original}'");
            if script.contains(&quoted) {
                assert!(
                    name.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
                );
                script = Cow::Owned(script.replace(&quoted, &format!("'{name}'")));
            }
        }
    }
    script
}

const NEEDS_GLOBAL: bool = {
    let mut bytes = super::panel::SCRIPT.as_bytes();
    let mut found = false;
    while let [_, rest @ ..] = bytes {
        if matches!(bytes, [b'_', b'_', ..]) && starts_with(bytes, IN_THE_FILE.as_bytes()) {
            found = true;
            break;
        }
        bytes = rest;
    }
    found
};

const fn starts_with(mut text: &[u8], mut prefix: &[u8]) -> bool {
    while let [first, rest @ ..] = prefix {
        let [next, tail @ ..] = text else {
            return false;
        };
        if *next != *first {
            return false;
        }
        text = tail;
        prefix = rest;
    }
    true
}

fn under<'a>(script: &'a str, global: &str) -> Cow<'a, str> {
    if global == IN_THE_FILE {
        Cow::Borrowed(script)
    } else {
        Cow::Owned(script.replace(IN_THE_FILE, global))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_tool_names() {
        let expected: Vec<_> = car_config::names::THIS
            .entries()
            .filter(|(key, _)| key.starts_with("tool_"))
            .collect();
        assert_eq!(car_config::names::TOOLS.as_slice(), expected);
    }

    #[test]
    fn page_and_script_use_one_name() {
        let script = crate::mcp::panel::SCRIPT;
        assert_eq!(NEEDS_GLOBAL, script.contains(IN_THE_FILE));
        if !NEEDS_GLOBAL {
            assert!(own(script).contains(car_config::names::PANEL_GLOBAL));
            return;
        }
        assert!(matches!(under(script, IN_THE_FILE), Cow::Borrowed(_)));
        let other = under(script, "__EXAMPLE_AUTO_RESUME");
        assert!(!other.contains(IN_THE_FILE));
        assert_eq!(
            other.matches("__EXAMPLE_AUTO_RESUME").count(),
            script.matches(IN_THE_FILE).count()
        );
        for row in [
            car_config::names::PANEL_STRINGS,
            car_config::names::PANEL_LOCALE,
            car_config::names::PANEL_DAY,
            car_config::names::PANEL_DATA,
        ] {
            assert!(row.contains(car_config::names::PANEL_GLOBAL), "{row}");
        }
    }
}
