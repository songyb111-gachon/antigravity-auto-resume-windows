use super::*;

// A kept entry still counts against the same file limit. The control can
// show or replace it, but even a reader looking for "text" cannot spend it.
#[derive(Clone, PartialEq)]
pub(super) enum Mark {
    Kept,
    Home(String),
}

pub(super) type Marks = std::collections::BTreeMap<String, Mark>;

// A read-only file can still prove that the same draft is present. Keep
// only exact entries from that file, at most MAX_ENTRIES, until a write
// succeeds. A replacement (including an explicit save) wins.
#[derive(Default)]
pub struct Kept(std::cell::RefCell<std::collections::BTreeMap<String, Saved>>);

struct Saved {
    words: (Str, f64),
    mark: Option<Mark>,
}

impl<'a> OnceWords<'a> {
    pub fn with_kept(mut self, kept: &'a Kept) -> Self {
        self.kept = Some(kept);
        self
    }

    pub(super) fn kept_locally(&self, held: &Held, marks: &Marks, key: &str) -> bool {
        self.kept.is_some_and(|kept| {
            kept.0.borrow().get(key).is_some_and(|saved| {
                saved.mark.as_ref() == marks.get(key)
                    && held
                        .iter()
                        .any(|(id, words)| id == key && *words == saved.words)
            })
        })
    }

    pub(super) fn apply_kept(&self, held: &Held, marks: &mut Marks) {
        for (key, _) in held {
            if self.kept_locally(held, marks, key) {
                marks.insert(key.clone(), Mark::Kept);
            }
        }
    }

    pub fn in_home(mut self, folder: &str) -> Self {
        self.folder = folder.to_owned();
        self
    }

    pub(super) fn bind(&self, marks: &mut Marks, key: &str) {
        marks.remove(key);
        if ids::read_interruption_id(&self.folder).as_deref() == Some(self.folder.as_str()) {
            marks.insert(key.to_owned(), Mark::Home(self.folder.clone()));
        }
    }

    pub(super) fn matches_home(&self, mark: Option<&Mark>) -> bool {
        match mark {
            None => true,
            Some(Mark::Kept) => false,
            Some(Mark::Home(key)) => key == &self.folder,
        }
    }
    /// Check the ticket and the current entry together. Clear revokes the
    /// ticket even if the process has already taken its words off the file.
    pub fn ready(&self, key: &str, spent: bool) -> Result<bool, &'static str> {
        let checked = self.marked(|held, marks| {
            (marks.get(key) == Some(&Mark::Kept)
                || self.kept_locally(held, marks, key)
                || !held.iter().any(|(id, _)| id == key))
                && (!spent || self.ticket(key).is_some_and(|path| path.is_file()))
        })?;
        match checked {
            (Some(ready), true) => Ok(ready),
            _ => Err("OSError"),
        }
    }

    /// None means this look parked a draft. Give the person one opportunity
    /// to save again. Later looks see no sendable words, even after restart.
    pub fn preparing(
        &self,
        key: &str,
        proven: &dyn Fn() -> Result<bool, &'static str>,
    ) -> Result<Option<Value>, &'static str> {
        let mut marks = Marks::new();
        let (why, held) = read_marked(self.host, &self.path, &mut marks)?;
        if why == READ_UNREADABLE {
            return Err("OSError");
        }
        let Some(entry) = held.iter().find(|(id, _)| id == key) else {
            return Ok(Some(Value::Null));
        };
        if marks.get(key) == Some(&Mark::Kept) || self.kept_locally(&held, &marks, key) {
            return Ok(Some(Value::Null));
        }
        if !self.folder.is_empty()
            && self.matches_home(marks.get(key))
            && (marks.contains_key(key) || proven()?)
        {
            return Ok(Some(Value::Str(entry.1.0.clone())));
        }
        // Compare under the writer lock. A more recent save or clear wins.
        let saved = self.marked(|current, latest| {
            if !current.contains(entry) || latest.get(key) != marks.get(key) {
                return false;
            }
            latest.insert(key.into(), Mark::Kept);
            true
        })?;
        match (saved, self.kept) {
            ((Some(true), true), _) => Ok(None),
            ((Some(true), false), Some(kept)) => {
                let mut pending = kept.0.borrow_mut();
                pending.retain(|id, saved| {
                    marks.get(id) == saved.mark.as_ref()
                        && held
                            .iter()
                            .any(|(key, words)| id == key && *words == saved.words)
                });
                pending.insert(
                    key.to_owned(),
                    Saved {
                        words: entry.1.clone(),
                        mark: marks.remove(key),
                    },
                );
                Ok(None)
            }
            _ => Err("OSError"),
        }
    }
}

pub(super) fn marked_entries(document: &Value, marks: &mut Marks) -> Result<Held, &'static str> {
    let Value::Object(map) = document else {
        return Ok(Vec::new());
    };
    if map.len() > MAX_ENTRIES {
        return Ok(Vec::new());
    }
    let mut kept: Held = Vec::new();
    for (key, entry) in map {
        let Some(name) = key.as_str() else { continue };
        if ids::read_interruption_id(name).as_deref() != Some(name) {
            continue;
        }
        let Value::Object(entry) = entry else {
            continue;
        };
        let written = match entry.get("written_at") {
            Some(Value::Float(x)) => *x,
            Some(Value::Int(int)) => match int.as_i64() {
                Some(small) => small as f64,
                None => match int.to_string().parse::<f64>() {
                    Ok(big) if big.is_finite() => big,
                    _ => return Err("OverflowError"),
                },
            },
            _ => continue,
        };
        if !written.is_finite() || written < 0.0 {
            continue;
        }
        let text = if let Some(kept) = entry.get("kept") {
            marks.insert(name.to_owned(), Mark::Kept);
            kept
        } else {
            if let Some(folder) = entry.get("folder") {
                let mark = car_machine::pyval::text(folder)
                    .filter(|key| ids::read_interruption_id(key).as_deref() == Some(*key))
                    .map_or(Mark::Kept, |key| Mark::Home(key.to_owned()));
                marks.insert(name.to_owned(), mark);
            }
            entry.get("text").unwrap_or(&car_machine::json::NULL)
        };
        let Ok(text) = validate_custom(text) else {
            continue;
        };
        kept.retain(|(each, _)| each != name);
        kept.push((name.to_owned(), (Str::from(text), written)));
    }
    Ok(kept)
}
