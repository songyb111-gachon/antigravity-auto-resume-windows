//! A row opens with a read, even if there is already text to display.
use super::*;
use crate::tools::tests::{build, row};

#[test]
fn the_once_editor_reads_only_its_id_and_shows_the_count_and_both_buttons() {
    let data = Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let mut row = row();
    row.insert("name".into(), "example-project".into());
    row.insert("interruption_id".into(), "pending-one".into());
    let mut draft = Draft::new(&w, "once_words", &row).unwrap();
    let read = draft.read();
    assert_eq!(read.command, "once-words");
    assert_eq!(read.argument, r#"{"interruption_id":"pending-one"}"#);
    draft.current = Some("Then run the tests.\r\nPlease.".into());
    let d = build(&mut draft);
    let parts = draft.parts.as_ref().unwrap();
    assert!(parts.remove.is_none());
    let field = d.tree.pixels(parts.edit);
    assert!(field.x >= 0 && field.y >= 0 && field.w > 0 && field.h > 0);
    assert!(field.x + field.w <= d.room.width && field.y + field.h <= d.room.height);
    let value = d.tree.get::<Editor>(parts.edit).unwrap().value();
    assert_eq!(value.replace("\r\n", "\n"), "Then run the tests.\nPlease.");
    let mut names = vec![];
    d.tree.walk(|n| {
        if let Some(widget) = n.widget {
            names.push(widget.said().name.to_string());
        }
    });
    for expected in [
        "Words for this time - example-project",
        "27 / 2000",
        "Save",
        "Cancel",
    ] {
        assert!(names.iter().any(|s| s == expected), "{expected}: {names:?}");
    }
    row.insert("demo".into(), true.into());
    assert!(Draft::new(&w, "once_words", &row).is_none());
}
