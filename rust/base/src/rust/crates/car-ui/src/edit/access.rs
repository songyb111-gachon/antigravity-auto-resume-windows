use super::{Editor, Kind};
use crate::access::{Act, Content, Document, Edit, Focus, Part, Role, Said, Value};
use car_platform::ui::{Drawn, Point};
use std::rc::Rc;

impl Editor {
    pub(super) fn accessible(&self) -> Said<'_> {
        let mut said = Said::new(Role::Edit, &self.field.name);
        said.focus = Focus::Can;
        said.help = self.field.placeholder.as_str().into();
        if self.field.kind == Kind::Password {
            said.value = Value::Secret;
            return said;
        };
        let edit = if self.field.kind == Kind::Log {
            Edit::ReadOnly
        } else {
            Edit::Open
        };
        said.value = Value::Text(self.display(), edit);
        if self.refresh().is_err() {
            return said;
        }
        let at = self.visible_cursor();
        let selection = if self.compose.text.is_empty() {
            self.sel.range()
        } else {
            at..at
        };
        let l = self.layout.borrow();
        if !l.blocks.is_empty() {
            let parts = l
                .blocks
                .iter()
                .map(|b| {
                    let content = b
                        .content
                        .get_or_init(|| Rc::new(Content::new(b.text.clone(), l.rtl())))
                        .clone();
                    Part {
                        start: b.start,
                        top: b.top,
                        len: b.len,
                        content,
                    }
                })
                .collect();
            said.text = Some(Rc::new(Document {
                parts,
                selection,
                caret: at,
                origin: Point::new(l.room.x - l.dx, l.room.y - l.dy),
                clip: l.room,
                scale: self.scale.get(),
            }));
        }
        said
    }
    /// Dispatch after access::perform has resolved the window's node key.
    pub fn perform(&mut self, act: Act) -> Drawn<bool> {
        self.receive();
        if self.composing() && matches!(act, Act::Write(_) | Act::SelectText(_)) {
            return Ok(false);
        }
        match act {
            Act::Write(s) if self.field.writable() => {
                let before = self.sel;
                self.select(0, super::model::units(&self.value));
                if !self.insert(&s) {
                    self.sel = before;
                    self.inbox.select(before.range());
                    return Ok(false);
                }
            }
            Act::SelectText(range) if self.field.kind != Kind::Password => {
                self.select(range.start, range.end)
            }
            Act::ShowText(range, top) if self.field.kind != Kind::Password => {
                self.refresh()?;
                let mut l = self.layout.borrow_mut();
                if l.blocks.is_empty() {
                    return Ok(false);
                }
                let r = l.caret(if top { range.start } else { range.end }, !top)?;
                let y = l.dy
                    + if top {
                        r.y - l.room.y
                    } else {
                        r.end_y() - l.room.end_y()
                    };
                l.scroll(y);
                if !self.field.multiline() {
                    let a = l.caret(range.start, false)?.x;
                    let b = l.caret(range.end, true)?.x;
                    let (lo, hi) = (a.min(b), a.max(b));
                    l.dx += if hi - lo >= l.room.w {
                        r.x - if top { l.room.x } else { l.room.end_x() }
                    } else {
                        (hi - l.room.end_x()).max(0.) + (lo - l.room.x).min(0.)
                    };
                }
                self.follow.set(false);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        edit::{Field, TextField},
        theme::{Role as Font, TextSize},
        tree::Widget,
    };
    use car_platform::ui::{
        Drawing, Rect,
        text::{Reading, Typesetter},
    };
    #[test]
    fn only_the_changed_paragraph_needs_new_runs() {
        let mut e = Editor::new(Field::new(Kind::Multi, "Custom"));
        let t = Typesetter::new(&Drawing::new().unwrap(), "ko", Reading::LeftToRight);
        let set = |e: &Editor| {
            e.arrange(
                &t,
                Font::Body.style(TextSize::default()),
                Rect::new(0., 0., 100., 40.),
            )
            .unwrap()
        };
        e.load("한글\nabc");
        set(&e);
        assert!(e.layout.borrow().blocks[0].content.get().is_none());
        let old = e.said().text.unwrap();
        assert!(e.perform(Act::SelectText(3..6)).unwrap());
        e.insert("hello");
        set(&e);
        let new = e.said().text.unwrap();
        assert!(Rc::ptr_eq(&old.parts[0].content, &new.parts[0].content));
        assert!(!Rc::ptr_eq(&old.parts[1].content, &new.parts[1].content));
        e.select(0, 2);
        assert_eq!(e.selected(), Some("한글"));
        assert_eq!(
            e.said().value,
            Value::Text("한글\nhello".into(), Edit::Open)
        );
        let mut secret = Editor::new(Field::new(Kind::Password, "Password"));
        secret.load("abc");
        set(&secret);
        assert_eq!(secret.said().value, Value::Secret);
        assert!(secret.said().text.is_none());
    }
}
