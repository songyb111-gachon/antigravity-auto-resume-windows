//! SettingsPage.TextJson, UpdateCount and SwitchPerReason. Keep the exact draft,
//! even when it would currently serialize as null. Placeholder validation and
//! the localized refusal belong to the existing preview/Save bridge.
use super::TextField;
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq)]
pub struct Counter {
    pub used: usize,
    pub limit: usize,
}

impl Counter {
    pub fn custom(value: &str) -> Self {
        Self {
            used: value.replace("\r\n", "\n").chars().count(),
            limit: 2000,
        }
    }
    pub fn over(&self) -> bool {
        self.used > self.limit
    }
    pub fn label(&self) -> String {
        format!("{} / {}", self.used, self.limit)
    }
}

#[derive(Default)]
pub struct Drafts {
    saved: BTreeMap<String, String>,
    shown: Option<String>,
}

impl Drafts {
    pub fn put(&mut self, key: &str, value: &str) {
        self.saved.insert(key.into(), value.replace("\r\n", "\n"));
    }
    pub fn switch(&mut self, key: Option<&str>, editor: &mut dyn TextField) {
        if let Some(old) = self.shown.take() {
            self.saved
                .insert(old, editor.public_value().unwrap_or_default().into());
        }
        self.shown = key.map(str::to_owned);
        editor.load(
            key.and_then(|k| self.saved.get(k))
                .map_or("", String::as_str),
        );
    }
    pub fn stored<'a>(&'a self, key: &str, editor: &'a dyn TextField) -> Option<&'a str> {
        let value = if self.shown.as_deref() == Some(key) {
            editor.public_value()?
        } else {
            self.saved.get(key)?
        };
        (!value.trim().is_empty()).then_some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Editor, Field, Kind, Maker, drawn};
    #[test]
    fn drafts_keep_spacing_and_take_the_visible_reason_from_the_box() {
        let make: Maker = drawn;
        let mut edit = make(Field::new(Kind::Multi, "Custom"));
        let mut book = Drafts::default();
        book.put("one", "  {reason}\r\n");
        book.switch(Some("one"), edit.as_mut());
        assert_eq!(edit.value(), "  {reason}\n");
        edit.load("  {PROMPT}  ");
        book.switch(Some("two"), edit.as_mut());
        edit.load(" \r\n");
        assert_eq!(book.stored("two", &*edit), None);
        assert_eq!(book.stored("one", &*edit), Some("  {PROMPT}  "));
        book.switch(Some("one"), edit.as_mut());
        assert_eq!(edit.value(), "  {PROMPT}  ");
        assert_eq!(Counter::custom(&"😀".repeat(2000)).label(), "2000 / 2000");
        assert!(Counter::custom(&("😀".repeat(2000) + "\r\n")).over());
    }

    #[test]
    fn kinds_choose_breaks_masking_and_numeric_commit() {
        for kind in [
            Kind::Line,
            Kind::Number,
            Kind::Password,
            Kind::Multi,
            Kind::Log,
        ] {
            let mut e = Editor::new(Field::new(kind, "Name"));
            e.load("45\r\nx");
            assert_eq!(
                e.value(),
                if e.field().multiline() { "45\nx" } else { "45" }
            );
            assert_eq!(e.public_value().is_none(), kind == Kind::Password);
            if kind == Kind::Password {
                assert_eq!(e.display(), "●●");
            }
            if kind == Kind::Number {
                assert_eq!(e.number(2, 1, 10), 10);
            }
        }
    }
}
