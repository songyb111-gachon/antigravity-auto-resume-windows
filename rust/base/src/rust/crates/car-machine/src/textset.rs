//! A set of texts in one buffer, in the order they came: what a watcher keeps for as long as it runs so as to say a
//! thing once.
//!
//! A `HashSet<String>` gives each text a block of its own, made in the middle of a tick, on a page that tick's other
//! blocks filled. The tick gives the others back, and the page stays for the one: over simulated days that was most of
//! what the watcher's heap could not give back (seat memclimb, 2026-12-24). Here a text joins the end of one buffer.

use std::collections::VecDeque;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

/// No entry in this slot.
const FREE: Slot = Slot {
    hash: 0,
    entry: u32::MAX,
};
const FIRST_SLOTS: usize = 64;
/// Texts let go are cut off the buffer once there are this many bytes of them, and at least half of it.
const CUT: usize = 4096;

#[derive(Clone, Copy, Debug)]
struct Slot {
    hash: u32,
    /// The entry's number, counted on from the first one held (`TextSet::first`).
    entry: u32,
}

/// See the module.
#[derive(Debug, Default)]
pub struct TextSet {
    text: String,
    /// Where each text begins in `text`, and its length, the oldest first.
    entries: VecDeque<(usize, usize)>,
    /// The number of the oldest entry held.
    first: u32,
    /// A power of two of them, never over three quarters taken, each entry at the first free one from its hash on.
    slots: Vec<Slot>,
    hasher: RandomState,
}

impl TextSet {
    pub fn new() -> TextSet {
        TextSet::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The texts, the oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|entry| self.at(*entry))
    }

    pub fn contains(&self, text: &str) -> bool {
        !self.slots.is_empty() && self.slot_of(self.hash(text), text).1
    }

    /// Whether `text` is new, which it joins.
    pub fn insert(&mut self, text: &str) -> bool {
        let hash = self.hash(text);
        let full = 4 * (self.entries.len() + 1) > 3 * self.slots.len();
        if full || self.first as usize + self.entries.len() >= FREE.entry as usize {
            if self.contains(text) {
                return false;
            }
            let slots = self.slots.len();
            self.spread(if full {
                (2 * slots).max(FIRST_SLOTS)
            } else {
                slots
            });
        }
        let (slot, found) = self.slot_of(hash, text);
        if found {
            return false;
        }
        self.slots[slot] = Slot {
            hash,
            entry: self.first + self.entries.len() as u32,
        };
        self.entries.push_back((self.text.len(), text.len()));
        self.text.push_str(text);
        true
    }

    /// The oldest text is let go.
    pub fn pop_first(&mut self) {
        let Some(&oldest) = self.entries.front() else {
            return;
        };
        let hash = self.hash(self.at(oldest));
        let slot = self.slot_of(hash, self.at(oldest)).0;
        self.free(slot);
        self.entries.pop_front();
        self.first += 1;
        let gone = oldest.0 + oldest.1;
        if gone >= CUT && 2 * gone >= self.text.len() {
            self.text.drain(..gone);
            self.trim_excess();
            for entry in &mut self.entries {
                entry.0 -= gone;
            }
        }
    }

    // A single unusual turn id can dwarf the whole remaining queue. Leave room for ordinary churn.
    fn trim_excess(&mut self) {
        let live = self.text.len().max(CUT);
        if self.text.capacity() / 4 > live {
            self.text.shrink_to(2 * live);
        }
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.trim_excess();
        self.entries.clear();
        self.first = 0;
        self.slots.fill(FREE);
    }

    fn hash(&self, text: &str) -> u32 {
        self.hasher.hash_one(text) as u32
    }

    fn at(&self, (start, length): (usize, usize)) -> &str {
        &self.text[start..start + length]
    }

    /// The slot that holds `text`, or the free one where it would go.
    fn slot_of(&self, hash: u32, text: &str) -> (usize, bool) {
        let last = self.slots.len() - 1;
        let mut slot = hash as usize & last;
        loop {
            let held = self.slots[slot];
            if held.entry == FREE.entry {
                return (slot, false);
            }
            if held.hash == hash
                && self.at(self.entries[(held.entry - self.first) as usize]) == text
            {
                return (slot, true);
            }
            slot = (slot + 1) & last;
        }
    }

    /// The slot is freed, and those a search would no longer reach over it move up.
    fn free(&mut self, mut slot: usize) {
        let last = self.slots.len() - 1;
        let mut next = slot;
        loop {
            next = (next + 1) & last;
            let held = self.slots[next];
            if held.entry == FREE.entry {
                break;
            }
            // How far each stands from where its search begins: it may move to `slot` if that is on its way.
            let wanted = held.hash as usize & last;
            if (next.wrapping_sub(wanted) & last) >= (next.wrapping_sub(slot) & last) {
                self.slots[slot] = held;
                slot = next;
            }
        }
        self.slots[slot] = FREE;
    }

    /// The same entries over `slots` slots, counted from 0 again.
    fn spread(&mut self, slots: usize) {
        self.first = 0;
        let hashes: Vec<u32> = self.iter().map(|text| self.hash(text)).collect();
        self.slots.clear();
        self.slots.resize(slots, FREE);
        for (entry, hash) in hashes.into_iter().enumerate() {
            let mut slot = hash as usize & (slots - 1);
            while self.slots[slot].entry != FREE.entry {
                slot = (slot + 1) & (slots - 1);
            }
            self.slots[slot] = Slot {
                hash,
                entry: entry as u32,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The set beside the two collections it replaces, over the same calls: what each answers, and what each holds.
    #[test]
    fn it_answers_as_a_set_and_a_queue_of_strings() {
        let mut seed = 7_u64;
        let mut next = |most: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % most
        };
        for limit in [1, 3, 48, 49, 700] {
            let mut set = TextSet::new();
            let mut held = std::collections::HashSet::new();
            let mut order = VecDeque::new();
            for turn in 0..20_000 {
                let number = next(2 * limit);
                let text = match number % 4 {
                    0 => format!("{number}"),
                    1 => format!("conversation-{number:036}"),
                    2 => format!("\u{ac00}\u{0}{number}"),
                    _ if number == 3 => String::new(),
                    _ => format!("{number}").repeat(30),
                };
                assert_eq!(set.contains(&text), held.contains(&text));
                if !held.contains(&text) && held.len() as u64 >= limit {
                    let oldest: String = order.pop_front().expect("one held");
                    held.remove(&oldest);
                    set.pop_first();
                    assert!(!set.contains(&oldest));
                }
                let new = held.insert(text.clone());
                assert_eq!(set.insert(&text), new, "{text}");
                if new {
                    order.push_back(text);
                }
                assert_eq!(set.len(), held.len());
                if turn % 500 == 0 {
                    assert!(set.iter().eq(order.iter().map(String::as_str)));
                }
                if turn % 6_999 == 0 {
                    set.clear();
                    held.clear();
                    order.clear();
                    assert!(set.is_empty() && !set.contains("0"));
                }
            }
        }
    }

    #[test]
    fn a_set_at_its_limit_stays_the_size_it_is() {
        let mut set = TextSet::new();
        for number in 0..100_000 {
            if set.len() >= 1_000 {
                set.pop_first();
            }
            assert!(set.insert(&format!("{number:036}")));
        }
        assert!(set.text.capacity() < 4 * 36_000, "{}", set.text.capacity());
        assert!(set.slots.len() <= 4_096, "{}", set.slots.len());
    }

    #[test]
    fn an_oversized_key_does_not_set_the_size_for_good() {
        let mut set = TextSet::new();
        for clear in [false, true] {
            set.insert(&"x".repeat(1024 * 1024));
            set.insert("left");
            if clear {
                set.clear();
            } else {
                set.pop_first();
                assert!(set.contains("left"));
                set.pop_first();
            }
            assert!(set.text.capacity() <= 4 * CUT);
        }
    }

    #[test]
    fn the_numbers_begin_again_before_they_end() {
        let mut set = TextSet::new();
        for text in ["one", "two", "three"] {
            set.insert(text);
        }
        for slot in &mut set.slots {
            if slot.entry != FREE.entry {
                slot.entry += FREE.entry - 4;
            }
        }
        set.first = FREE.entry - 4;
        let slots = set.slots.len();
        for text in ["four", "five", "six", "one"] {
            assert_eq!(set.insert(text), text != "one", "{text}");
        }
        assert_eq!(set.slots.len(), slots);
        assert!(
            set.iter()
                .eq(["one", "two", "three", "four", "five", "six"])
        );
        assert!(["one", "four", "six"].iter().all(|text| set.contains(text)));
    }
}
