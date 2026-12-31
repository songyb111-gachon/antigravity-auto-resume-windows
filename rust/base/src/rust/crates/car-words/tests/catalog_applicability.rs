//! Direct product references in any translation need review when selecting a catalog.
use car_words::l10n::{LOCALES, catalog};
use std::collections::BTreeSet;

#[test]
fn catalog_applicability() {
    if include!("../../car-brand/src/product.in").words != "locales/{locale}.json" {
        return; // the build itself holds another product's words to the same list (`lay_over`)
    }
    let inventory = include_str!("../catalog-keys.txt");
    let expected: BTreeSet<_> = inventory.lines().map(str::to_owned).collect();
    let mut actual = BTreeSet::new();
    for locale in LOCALES {
        for (key, value) in catalog(locale) {
            let text = format!("{key} {value}").to_lowercase();
            if [
                "codex",
                "openai",
                "app_server",
                "app-server",
                "app server",
                "rollout",
                "state_5",
                "agents.md",
            ]
            .iter()
            .any(|name| text.contains(name))
            {
                actual.insert(key);
            }
        }
    }
    assert_eq!(actual, expected);
}
