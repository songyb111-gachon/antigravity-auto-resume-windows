//! `runtime/plugnotices.py`: the notices an edition's plug adds to the icon's snapshot, shown by the watcher.
//!
//! The advanced edition's usage meter, update check and account switch say what happened in the snapshot; the
//! watcher shows each once in its life, under the notifications switch and off the tick path. The standard edition
//! adds none.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use car_machine::json::{Map, Str, Value};
use car_policy::plug::Answer;

use crate::fail::Res;

/// How many notice keys a watcher remembers per part: each sighting moves a key to the newest end, and past this
/// many the OLDEST is forgotten, never a new one refused.
pub const SHOWN_KEYS: usize = 64;

/// Where a click on a notice about one conversation goes, as the edition's plug said it at the last look. A notice is
/// shown on another thread than the watcher's own, so the watcher's events hold it (`events::Events::clicks`).
#[derive(Debug, Default)]
pub struct Clicks {
    open_codex: AtomicBool,
    chat: AtomicBool,
}

impl Clicks {
    /// `self._open_codex`: the click opens Codex at the conversation.
    pub fn open_codex(&self) -> bool {
        self.open_codex.load(Ordering::SeqCst)
    }

    /// `self._chat`: the chat is on, so the person's own choice of a click counts.
    pub fn chat(&self) -> bool {
        self.chat.load(Ordering::SeqCst)
    }
}

/// The watcher's part (App's `_open_codex`, `_chat` and the four `_<part>_shown` memories).
#[derive(Clone, Debug, Default)]
pub struct PlugNotices {
    /// Whether a notice offers Open Codex beside its other buttons (v0.6.18).
    pub open_codex: bool,
    /// Whether the in-app chat is on (v0.6.19, notifier.click_destination).
    pub chat: bool,
    /// The same two, where a notice is shown.
    clicks: Arc<Clicks>,
    /// The keys shown, per memory (`_near_limit_shown`, `_update_shown`, `_account_shown`, `_autoswitch_shown`),
    /// oldest first.
    shown: std::collections::BTreeMap<&'static str, Memory>,
    // Only timestamped warnings survive a restart at the source.
    receipts: Vec<Value>,
}

fn get<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(key),
        _ => None,
    }
}

fn field(notice: &Value, key: &str) -> Value {
    get(notice, key).cloned().unwrap_or(Value::Null)
}

#[derive(Clone, Debug, Default)]
struct Memory {
    keys: Vec<Str>,
    refused: Vec<(Str, f64)>,
}

fn remember<T>(items: &mut Vec<T>, item: T) {
    if items.len() == SHOWN_KEYS {
        items.remove(0);
    }
    items.push(item);
}

fn near_limit(item: &Value) -> Map {
    let mut fields = detail([
        ("minutes", field(item, "window_minutes")),
        ("percent", field(item, "used_percent")),
        ("reset_at", field(item, "reset_at")),
        ("kind", field(item, "kind")),
    ]);
    if let Some(pool) = car_machine::domain::usage::pool(get(item, "bucket")) {
        fields.insert("bucket".into(), Value::from(pool));
    }
    fields
}

fn receipt(key: &Str) -> Option<Value> {
    use car_machine::hash::{hex, sha256};
    Some(Value::from(hex(&sha256(key.as_str()?.as_bytes())[..8])))
}

fn detail<const N: usize>(pairs: [(&str, Value); N]) -> Map {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.into(), value);
    }
    map
}

impl PlugNotices {
    pub fn new() -> PlugNotices {
        PlugNotices::default()
    }

    /// The part of the watcher whose events these are.
    pub fn of(events: &crate::events::Events) -> PlugNotices {
        PlugNotices {
            clicks: events.clicks(),
            ..PlugNotices::default()
        }
    }

    /// `_edition_notices(added)`: what the plug added to the icon's snapshot - the meter's warnings, the update
    /// check's offers and whether a notice offers Open Codex, whether the in-app chat is on, a change of account -
    /// each only while the plug says so. `notice(event, detail)` is `_watcher_notice`; what it raises ends the rest,
    /// as the exception leaves `_edition_notices`.
    pub fn edition_notices(
        &mut self,
        added: &Answer<Value>,
        notice: &mut dyn FnMut(&str, Map) -> Res<()>,
    ) -> Res<()> {
        self.offer(added, crate::clock::wall(), &mut |event, detail| {
            notice(event, detail).map(|_| true)
        })
    }

    pub(crate) fn offer(
        &mut self,
        added: &Answer<Value>,
        now: f64,
        notice: &mut dyn FnMut(&str, Map) -> Res<bool>,
    ) -> Res<()> {
        let found = match added {
            Answer::Is(value @ Value::Object(_)) => get(value, "notice").cloned(),
            _ => None,
        };
        let is_true = |key: &str| {
            matches!(
                found.as_ref().and_then(|notice| get(notice, key)),
                Some(Value::Bool(true))
            ) && matches!(found, Some(Value::Object(_)))
        };
        self.open_codex = is_true("open_codex");
        self.chat = is_true("chat");
        self.clicks
            .open_codex
            .store(self.open_codex, Ordering::SeqCst);
        self.clicks.chat.store(self.chat, Ordering::SeqCst);
        let Answer::Is(added) = added else {
            return Ok(());
        };
        for (part, name, event) in [
            ("meter", "_near_limit_shown", "near_limit"),
            ("update", "_update_shown", "update_offered"),
            ("account", "_account_shown", "account_changed"),
            ("autoswitch", "_autoswitch_shown", "accounts_exhausted"),
        ] {
            let Some(Value::Array(items)) = get(added, part).and_then(|p| get(p, "notices")) else {
                continue;
            };
            let memory = self.shown.entry(name).or_default();
            for item in items {
                let Some(Value::Str(key)) = get(item, "key") else {
                    continue;
                };
                if let Some(at) = memory.keys.iter().position(|k| k == key) {
                    let seen = memory.keys.remove(at);
                    memory.keys.push(seen);
                    continue;
                }
                if let Some(at) = memory.refused.iter().position(|(k, _)| k == key) {
                    let last = memory.refused[at].1;
                    if now >= last && now - last < car_engine::impossible::LOOK_EVERY_SECONDS {
                        continue;
                    }
                    memory.refused.remove(at);
                }
                let stamp = if part == "meter"
                    && matches!(get(item, "at"), Some(Value::Float(_) | Value::Int(_)))
                {
                    receipt(key)
                } else {
                    None
                };
                if stamp.as_ref().is_some_and(|r| self.receipts.contains(r)) {
                    remember(&mut memory.keys, key.clone());
                    continue;
                }
                let fields = match event {
                    "near_limit" => near_limit(item),
                    "update_offered" => detail([
                        ("version", field(item, "version")),
                        (
                            "prerelease",
                            Value::Bool(matches!(get(item, "prerelease"), Some(Value::Bool(true)))),
                        ),
                    ]),
                    "account_changed" => detail([("count", field(item, "count"))]),
                    _ => detail([("why", field(item, "why"))]),
                };
                match notice(event, fields) {
                    Ok(true) => {
                        remember(&mut memory.keys, key.clone());
                        if let Some(stamp) = stamp {
                            remember(&mut self.receipts, stamp);
                        }
                    }
                    failed => {
                        remember(&mut memory.refused, (key.clone(), now));
                        failed?;
                    }
                }
            }
        }
        Ok(())
    }

    // The existing self-check note has a 4096-byte read limit. Never store
    // the underlying names, and restore only on the first look.
    pub(crate) fn label_seen(&self, key: &str) -> bool {
        receipt(&Str::from(key)).is_some_and(|id| self.receipts.contains(&id))
    }

    pub(crate) fn accepted_label(&mut self, key: &str) {
        if let Some(id) = receipt(&Str::from(key)) {
            remember(&mut self.receipts, id);
        }
    }

    pub(crate) fn restore_receipts(&mut self, previous: Option<&Value>) {
        if let Some(Value::Array(saved)) = previous.and_then(|v| get(v, "warning_receipts")) {
            self.receipts = saved
                .iter()
                .take(SHOWN_KEYS)
                .filter(|v| {
                    car_machine::pyval::text(v)
                        .is_some_and(|s| s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                })
                .cloned()
                .collect();
        }
    }

    pub(crate) fn save_receipts(&self, note: &mut Map) {
        if !self.receipts.is_empty() {
            note.insert(
                "warning_receipts".into(),
                Value::Array(self.receipts.clone()),
            );
        }
    }

    /// The keys a memory holds, oldest first (for tests and the diffs).
    pub fn keys(&self, name: &str) -> Vec<Str> {
        self.shown
            .get(name)
            .map(|m| m.keys.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(key: &str, at: Option<f64>) -> Answer<Value> {
        let mut notice = detail([
            ("key", Value::from(key)),
            ("window_minutes", Value::from(300)),
        ]);
        if let Some(at) = at {
            notice.insert("at".into(), Value::Float(at));
        }
        let notices = detail([("notices", Value::Array(vec![Value::Object(notice)]))]);
        Answer::Is(Value::Object(detail([("meter", Value::Object(notices))])))
    }

    fn told(notices: &mut PlugNotices, added: &Answer<Value>) -> usize {
        let mut count = 0;
        notices
            .edition_notices(added, &mut |event, _| {
                assert_eq!(event, "near_limit");
                count += 1;
                Ok(())
            })
            .expect("told");
        count
    }

    #[test]
    fn a_restart_without_admission_still_offers_a_current_warning() {
        let mut restarted = PlugNotices::new();
        restarted.restore_receipts(Some(&Value::Object(Map::new())));
        assert_eq!(told(&mut restarted, &warning("fresh", Some(990.))), 1);
    }

    #[test]
    fn a_failed_warning_has_no_receipt() {
        let mut notices = PlugNotices::new();
        let added = warning("fresh", Some(990.));
        assert!(
            notices
                .edition_notices(&added, &mut |_, _| Err(crate::fail::Fault::named(
                    "OSError", ""
                )))
                .is_err()
        );
        assert!(notices.keys("_near_limit_shown").is_empty());
    }

    #[test]
    fn refused_warning_retries_once_per_minute_and_only_admission_survives_restart() {
        let mut notices = PlugNotices::new();
        let added = warning("fresh", Some(990.));
        let mut attempts = vec![];
        for now in [1000., 1005., 1059., 1060., 1120.] {
            notices
                .offer(&added, now, &mut |_, _| {
                    attempts.push(now);
                    Ok(now >= 1060.)
                })
                .unwrap();
            let mut note = Map::new();
            notices.save_receipts(&mut note);
            let mut restart = PlugNotices::new();
            restart.restore_receipts(Some(&Value::Object(note)));
            assert_eq!(told(&mut restart, &added), usize::from(now < 1060.));
        }
        assert_eq!(attempts, [1000., 1060.]);
    }

    #[test]
    fn receipts_fit_beside_a_full_wait_memory_and_do_not_store_names() {
        let mut notices = PlugNotices::new();
        for n in 0..100 {
            assert_eq!(
                told(&mut notices, &warning(&format!("private-{n}"), Some(990.))),
                1
            );
        }
        assert_eq!(notices.receipts.len(), SHOWN_KEYS);
        let keys = Value::Array(vec![Value::from("a".repeat(32)); 48]);
        let mut note = detail([("all_wait", Value::Object(detail([("told", keys)])))]);
        notices.save_receipts(&mut note);
        let serialized = car_machine::json::to_string(
            &Value::Object(note),
            &car_machine::json::Options::wire().separators(",", ":"),
        )
        .unwrap();
        assert!(serialized.len() < 3200);
        assert!(!serialized.contains("private"));
    }

    #[test]
    fn a_restarted_watcher_does_not_say_the_last_ones_warning_again() {
        let mut before = PlugNotices::new();
        assert_eq!(told(&mut before, &warning("codex:300:1", Some(990.0))), 1);
        let mut note = Map::new();
        before.save_receipts(&mut note);
        let mut restarted = PlugNotices::new();
        restarted.restore_receipts(Some(&Value::Object(note)));
        assert_eq!(
            told(&mut restarted, &warning("codex:300:1", Some(990.0))),
            0
        );
        assert_eq!(
            told(&mut restarted, &warning("codex:300:2", Some(1000.0))),
            1
        );
        assert_eq!(
            told(&mut restarted, &warning("codex:300:2", Some(1000.0))),
            0
        );
        // A notice that does not say when it was made is shown once, as it was.
        assert_eq!(told(&mut restarted, &warning("codex:300:3", None)), 1);
        let mut first = PlugNotices::new();
        assert_eq!(told(&mut first, &warning("codex:300:1", Some(990.0))), 1);
    }
}
