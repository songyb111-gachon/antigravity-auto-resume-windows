use super::{Action, Editor, Kind, model::units};
use car_platform::ui::{Drawn, Point, edit_words};

pub struct Entry {
    pub label: String,
    pub shortcut: String,
    pub action: Action,
    pub enabled: bool,
    pub rule_before: bool,
}
impl Editor {
    pub fn menu(&self, clipboard_text: bool) -> [Entry; 6] {
        let mut labels = edit_words::words();
        let range = self.sel.range();
        let selected = !range.is_empty();
        let write = self.field.writable();
        let copy = selected && self.field.kind != Kind::Password;
        let choices = [
            (Action::Undo, self.can_undo() && write),
            (Action::Cut, copy && write),
            (Action::Copy, copy),
            (Action::Paste, clipboard_text && write),
            (Action::Delete, selected && write),
            (Action::All, range.len() < units(&self.value)),
        ];
        std::array::from_fn(|i| {
            let (action, enabled) = choices[i];
            let mut label = std::mem::take(&mut labels[i]);
            let shortcut = label
                .find('\t')
                .map(|n| label.split_off(n)[1..].into())
                .unwrap_or_default();
            Entry {
                label,
                shortcut,
                action,
                enabled,
                rule_before: matches!(i, 1 | 5),
            }
        })
    }
    pub fn menu_at(&self, mouse: Option<Point>) -> Drawn<Point> {
        if let Some(at) = mouse {
            return Ok(at);
        }
        let l = self.layout.borrow();
        let r = l.room;
        if l.blocks.is_empty() {
            return Ok(r.at());
        }
        let caret = l.caret(self.visible_cursor(), self.sel.upstream)?;
        Ok(Point::new(
            caret.x.clamp(r.x, r.end_x()),
            caret.end_y().clamp(r.y, r.end_y()),
        ))
    }
}
#[test]
fn states() {
    use super::{Field, TextField};
    for (kind, expected) in [
        (Kind::Log, [false, false, true, false, false, false]),
        (Kind::Password, [false, false, false, true, true, false]),
    ] {
        let mut e = Editor::new(Field::new(kind, ""));
        e.load("abc");
        e.select(0, 3);
        assert_eq!(e.menu(true).map(|m| m.enabled), expected);
    }
}
