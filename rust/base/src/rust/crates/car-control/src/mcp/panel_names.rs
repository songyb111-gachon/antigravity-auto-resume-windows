//! The panel's script is one file for every product. It reads what the page hands it under names of its own, so a
//! product with another table gets the script with those names changed, and the page and the script agree.

use std::borrow::Cow;

/// How `assets/panel.js` spells the beginning of every such name.
const IN_THE_FILE: &str = "__CODEX_AUTO_RESUME";

/// The script as this product's page carries it: the file itself where the names are the file's.
pub(super) fn own(script: &str) -> Cow<'_, str> {
    let mut script = under(script, car_config::names::PANEL_GLOBAL);
    for (key, name) in car_config::names::THIS.entries() {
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
    fn page_and_script_use_one_name() {
        let script = crate::mcp::panel::SCRIPT;
        assert!(script.contains(IN_THE_FILE));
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
