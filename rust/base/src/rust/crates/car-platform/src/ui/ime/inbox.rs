//! One mailbox per field. IMM may call back while the window's receiver is
//! borrowed. Only owned values cross this boundary, never a message pointer.
use super::{Feed, Message, Update};
use crate::ui::text::breaks;
use std::{cell::RefCell, collections::VecDeque, ops::Range, rc::Rc};

#[derive(Default)]
struct State {
    next: u64,
    open: Option<u64>,
    closed: bool,
    pending: VecDeque<(u64, Message)>,
    // Synchronous IME_REQUEST must not call back into the page either.
    mirror: Option<String>,
    selection: Range<usize>,
    offered: Option<Feed>,
}

#[derive(Clone, Default)]
pub struct Inbox(Rc<RefCell<State>>);

/// Capture the owner before calling IMM. A nested callback can close it
/// or start a different composition before the outer call returns.
pub(super) struct Owner {
    queue: Inbox,
    generation: u64,
    open: Option<u64>,
}
impl Owner {
    pub(super) fn deliver(&self, msg: Message) {
        let current = self.queue.owner();
        if self.generation == current.generation && self.open == current.open {
            self.queue.post(msg);
        }
    }
}
impl Inbox {
    pub(super) fn owner(&self) -> Owner {
        let s = self.0.borrow();
        Owner {
            queue: self.clone(),
            generation: s.next,
            open: s.open,
        }
    }
    pub(super) fn offer_size(&self) -> Option<usize> {
        self.0
            .borrow()
            .offered
            .as_ref()
            .map(|feed| 32 + 2 * (feed.text.encode_utf16().count() + 1))
    }

    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
    pub fn watch(&self, text: &str, selection: Range<usize>) {
        let mut s = self.0.borrow_mut();
        s.mirror.get_or_insert_with(|| text.to_owned());
        s.selection = selection;
    }
    pub fn reset(&self, text: &str) {
        let mut s = self.0.borrow_mut();
        let watch = s.mirror.is_some();
        let closed = s.open.is_some() || s.closed;
        *s = State {
            next: s.next + 1,
            closed,
            mirror: watch.then(|| text.to_owned()),
            ..Default::default()
        };
    }
    pub fn splice(&self, bytes: Range<usize>, text: &str) {
        let mut s = self.0.borrow_mut();
        s.offered = None;
        if let Some(m) = &mut s.mirror {
            m.replace_range(bytes, text);
        }
    }
    pub fn select(&self, r: Range<usize>) {
        let mut s = self.0.borrow_mut();
        if s.selection != r {
            s.offered = None;
            s.selection = r;
        }
    }
    /// A new physical input may produce a result without START. Until then
    /// notifications after forced completion belong to the retired generation.
    pub fn input(&self) {
        let mut s = self.0.borrow_mut();
        if s.open.is_none() {
            s.next += 1;
        }
        s.closed = false;
    }
    pub fn retire(&self) {
        let mut s = self.0.borrow_mut();
        s.next += 1;
        s.open = None;
        s.closed = true;
        s.offered = None;
    }
    /// Whether something of Windows' is here that the field has not taken yet.
    pub fn waiting(&self) -> bool {
        !self.0.borrow().pending.is_empty()
    }
    pub fn active(&self) -> Option<u64> {
        self.0.borrow().open
    }
    pub fn post(&self, msg: Message) {
        let mut s = self.0.borrow_mut();
        let msg = match msg {
            Message::Change(ref u) if *u == Update::default() => Message::Cancel,
            other => other,
        };
        match msg {
            Message::Start => {
                s.closed = false;
                s.next += 1;
                s.open = Some(s.next);
                s.offered = None;
            }
            Message::Change(_) if s.open.is_none() => {
                if s.closed && !matches!(&msg, Message::Change(u) if u.preedit.is_some()) {
                    return;
                }
                s.closed = false;
                s.next += 1;
                s.open = Some(s.next);
            }
            Message::Complete | Message::End | Message::Cancel => {
                let Some(id) = s.open.take() else { return };
                s.closed = true;
                s.pending.push_back((id, msg));
                return;
            }
            Message::Feed(_) | Message::Confirm(_) => return,
            _ => {}
        }
        let id = s.next;
        s.pending.push_back((id, msg));
    }
    pub fn take(&self) -> VecDeque<(u64, Message)> {
        std::mem::take(&mut self.0.borrow_mut().pending)
    }

    pub fn feed(&self, reconvert: bool) -> Option<Feed> {
        let mut s = self.0.borrow_mut();
        if !s.pending.is_empty() {
            return None;
        }
        let text = s.mirror.as_ref()?;
        let mut target = s.selection.clone();
        if reconvert && target.is_empty() {
            let data: Vec<_> = text.encode_utf16().collect();
            let stops = breaks(&data, true);
            let at = target.start.saturating_sub(1);
            let i = stops.partition_point(|&x| x <= at).saturating_sub(1);
            target = stops[i]..stops.get(i + 1).copied().unwrap_or(stops[i]);
        }
        let feed = Feed {
            text: text.clone(),
            target,
        };
        if reconvert {
            s.offered = Some(feed.clone());
        }
        Some(feed)
    }
    pub fn accept(&self, range: Range<usize>) -> bool {
        let Some(mut sent) = self.0.borrow().offered.clone() else {
            return false;
        };
        if range.start > range.end || range.end > sent.text.encode_utf16().count() {
            return false;
        }
        sent.target = range;
        self.confirm(&sent.bytes())
    }
    pub(super) fn confirm(&self, data: &[u8]) -> bool {
        let mut s = self.0.borrow_mut();
        let Some(sent) = s.offered.take() else {
            return false;
        };
        let Some(range) = sent.confirmed(data) else {
            return false;
        };
        if s.mirror.as_ref() != Some(&sent.text) || !s.pending.is_empty() {
            return false;
        }
        let id = s.next;
        s.closed = false;
        s.pending.push_back((id, Message::Confirm(range)));
        true
    }
}

impl Feed {
    // Microsoft RECONVERTSTRING (imm.h), Unicode form. dwStrOffset is in
    // bytes from the header. Both string offsets are byte displacements
    // into the string buffer. Lengths count WCHARs, excluding the terminator.
    pub(super) fn confirmed(&self, data: &[u8]) -> Option<Range<usize>> {
        let [size, version, len, base, n, offset, target, to] = std::array::from_fn(|i| {
            data.get(4 * i..4 * i + 4)
                .and_then(|a| a.try_into().ok())
                .map(u32::from_le_bytes)
                .unwrap_or(u32::MAX) as usize
        });
        if size != data.len()
            || version != 0
            || base < 32
            || [base, offset, to].iter().any(|n| !n.is_multiple_of(2))
        {
            return None;
        }
        let bytes = data.get(base..base + len * 2)?;
        if !self
            .text
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .eq(bytes.iter().copied())
        {
            return None;
        }
        let start = offset / 2;
        let end = start + n;
        if n == 0 || end > len || to / 2 < start || to / 2 + target > end {
            return None;
        }
        let data: Vec<_> = self.text.encode_utf16().collect();
        let stops = breaks(&data, false);
        if [start, end, to / 2, to / 2 + target]
            .iter()
            .any(|x| stops.binary_search(x).is_err())
        {
            return None;
        }
        Some(start..end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_owners_cannot_change_a_new_start() {
        let q = Inbox::default();
        q.post(Message::Start);
        let old = q.owner();
        q.post(Message::Complete);
        q.post(Message::Start);
        let id = q.active();
        old.deliver(Message::Change(Update {
            result: Some("한".into()),
            ..Default::default()
        }));
        old.deliver(Message::Cancel);
        old.deliver(Message::End);
        assert_eq!(q.active(), id);
        assert_eq!(q.take().len(), 3);
        let before = q.owner();
        q.reset("new");
        before.deliver(Message::End);
        assert!(q.take().is_empty());
    }
    #[test]
    fn the_returned_buffer_must_be_the_one_offered() {
        let q = Inbox::default();
        q.watch("😀 한국", 5..5);
        let b = q.feed(true).unwrap().bytes();
        assert_eq!(
            [b[8], b[12], b[16], b[20], b[24], b[28]],
            [5, 32, 2, 6, 2, 6]
        );
        for i in [0, 4, 8, 12, 20, 28, 32, 38] {
            let mut bad = b.clone();
            bad[i] ^= 1;
            q.feed(true);
            assert!(!q.confirm(&bad));
        }
        q.feed(true);
        q.reset("😀 서울");
        assert!(!q.confirm(&b));
        let b = q.feed(true).unwrap().bytes();
        assert!(q.confirm(&b));
        assert!(!q.confirm(&b));
    }
}
