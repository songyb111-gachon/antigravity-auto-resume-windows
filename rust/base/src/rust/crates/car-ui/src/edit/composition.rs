use super::{
    Editor, Kind,
    model::{byte, units},
};
#[cfg(test)]
use car_platform::ui::ime::Feed;
use car_platform::ui::ime::{Message, Target};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Preedit {
    active: bool,
    pub(super) text: String,
    cursor: usize,
    attributes: Vec<u8>,
    clauses: Vec<usize>,
    id: u64,
}
impl Editor {
    pub fn composing(&self) -> bool {
        self.compose.active
    }
    pub(super) fn preview(&self) -> Option<String> {
        if self.compose.text.is_empty() {
            return None;
        }
        let r = self.sel.range();
        let mut s = self.value.clone();
        s.replace_range(byte(&s, r.start)..byte(&s, r.end), &self.compose.text);
        Some(s)
    }
    pub(super) fn visible_cursor(&self) -> usize {
        if self.compose.text.is_empty() {
            self.sel.caret
        } else {
            self.sel.range().start + self.compose.cursor
        }
    }
    pub fn clauses(&self) -> Vec<(Range<usize>, u8)> {
        let mut runs = Vec::new();
        let base = self.sel.range().start;
        let p = &self.compose;
        let mut at = 0;
        let end = units(&p.text);
        for i in 1..=end {
            if i == end || p.attributes.get(i) != p.attributes.get(at) || p.clauses.contains(&i) {
                runs.push((
                    base + at..base + i,
                    p.attributes.get(at).copied().unwrap_or_default(),
                ));
                at = i;
            }
        }
        runs
    }
    /// A mailbox follows this field through page borrows. Never bind a
    /// password or a log to the shared context.
    pub fn ime_target(&self) -> Target {
        match self.field.kind {
            Kind::Password => Target::Password,
            Kind::Log => Target::None,
            _ => {
                self.inbox.watch(&self.value, self.sel.range());
                Target::Field(self.inbox.clone())
            }
        }
    }
    /// Whether the input method did something the field has not taken yet ([`Editor::receive`]).
    pub fn waiting(&self) -> bool {
        self.inbox.waiting()
    }
    /// The field as it stands, with what is being composed in it, for the one its page builds in its place.
    pub fn hand_over(&mut self) -> Self {
        let mut to = self.clone();
        to.inbox = std::mem::take(&mut self.inbox);
        to.compose = std::mem::take(&mut self.compose);
        to
    }
    /// Goes on where `was` stood, where it holds the same words: the caret, the selection, the steps to undo and a
    /// composition under way, which the input method knows by the field's mailbox. Whether it did.
    pub fn take_over(&mut self, was: Self) -> bool {
        if self.field.kind != was.field.kind || self.value != was.value {
            return false;
        }
        self.inbox = was.inbox;
        self.compose = was.compose;
        self.sel = was.sel;
        self.history = was.history;
        self.dirty.set(true);
        true
    }
    pub fn finish(&mut self) {
        self.inbox.post(Message::Complete);
        self.receive();
        self.history.typing = false;
    }
    pub fn receive(&mut self) -> bool {
        let events = self.inbox.take();
        let any = !events.is_empty();
        if any {
            self.dirty.set(true);
        }
        for (id, msg) in events {
            self.follow.set(true);
            match msg {
                Message::Start => {
                    self.history.typing = false;
                    self.compose = Preedit {
                        id,
                        active: true,
                        ..Default::default()
                    };
                }
                Message::Confirm(r) => self.select(r.start, r.end),
                Message::Change(change) => {
                    if self.compose.active && self.compose.id != id {
                        continue;
                    }
                    if let Some(s) = change.result {
                        self.compose = Preedit::default();
                        if !s.is_empty() {
                            self.insert(&s);
                        }
                    }
                    let p = &mut self.compose;
                    if let Some(s) = change.preedit {
                        p.id = id;
                        p.text = s;
                        p.active = true;
                        p.cursor = units(&p.text);
                        p.attributes.clear();
                        p.clauses.clear();
                    }
                    if let Some(x) = change.cursor {
                        let units: Vec<_> = p.text.encode_utf16().collect();
                        p.cursor = if x == 0 {
                            0
                        } else {
                            car_platform::ui::text::adjacent(&units, x - 1, true)
                        };
                    }
                    if let Some(a) = change.attributes {
                        p.attributes = a;
                    }
                    if let Some(c) = change.clauses {
                        p.clauses = c;
                    }
                }
                Message::End | Message::Cancel | Message::Complete if self.compose.id == id => {
                    let old = std::mem::take(&mut self.compose);
                    if matches!(msg, Message::Complete) && !old.text.is_empty() {
                        self.insert(&old.text);
                    }
                }
                _ => {}
            }
        }
        any
    }
    #[cfg(test)]
    pub(super) fn ime(&mut self, msg: Message) -> Option<Feed> {
        let Target::Field(q) = self.ime_target() else {
            return None;
        };
        match msg {
            Message::Feed(reconvert) => return q.feed(reconvert),
            Message::Confirm(range) => {
                if !q.accept(range.clone()) {
                    return None;
                }
                self.receive();
                return Some(Feed {
                    text: self.value.clone(),
                    target: range,
                });
            }
            _ => q.post(msg),
        }
        self.receive();
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Field, TextField};
    use car_platform::ui::ime::Update;
    #[test]
    fn result_alone_combined_cancel_and_delayed_completion() {
        let mut e = Editor::new(Field::new(Kind::Multi, ""));
        let result = |s: &str| {
            Message::Change(Update {
                result: Some(s.into()),
                ..Default::default()
            })
        };
        e.ime(result("한"));
        e.ime(Message::Start);
        e.ime(Message::Change(Update {
            preedit: Some("국어".into()),
            attributes: Some(vec![1, 2]),
            ..Default::default()
        }));
        assert_eq!(e.display(), "한국어");
        assert_eq!(e.clauses(), [(1..2, 1), (2..3, 2)]);
        e.ime(Message::End);
        assert_eq!(e.value(), "한");
        e.ime(Message::Change(Update {
            result: Some("국".into()),
            preedit: Some("어".into()),
            ..Default::default()
        }));
        e.finish();
        e.ime(result("어"));
        assert_eq!(e.value(), "한국어");
        assert_eq!(e.ime(Message::Feed(true)).unwrap().target, 0..3);
        e.ime(Message::Confirm(0..2));
        e.ime(result("韓國"));
        assert_eq!(e.value(), "韓國어");
    }
}
