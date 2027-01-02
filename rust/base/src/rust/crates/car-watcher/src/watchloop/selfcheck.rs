//! The loop's self-check between ticks and the layout it says (`_self_check`, `_layout_said`).

use super::*;
use car_machine::json::NULL;
use std::collections::BTreeSet;

// The tray and headless surfaces offer notices after the minute note.
// A clean stop may be the last chance to persist an accepted receipt.
pub(super) fn flush_receipts(world: &mut dyn World, state: &mut Loop) {
    let Some(Value::Object(note)) = &mut state.self_check_written else {
        return;
    };
    if let Some(memory) = world.warning_memory() {
        let before = note.get("warning_receipts").cloned();
        memory.save_receipts(note);
        if state.retry.write.is_none() && before.as_ref() == note.get("warning_receipts") {
            return;
        }
    } else {
        return;
    }
    if let Err(failed) = guarded(|| world.write_self_check(&Value::Object(note.clone()))) {
        world.record_failure("writing the self-check", &failed);
    }
}

impl Loop {
    /// Whether the watcher's own judge found that recovery cannot work here (the snapshot's `blocked`).
    pub fn blocked(&self) -> bool {
        self.self_check_written
            .as_ref()
            .and_then(|note| match note {
                Value::Object(map) => map.get("blocked"),
                _ => None,
            })
            .is_some_and(|word| !matches!(word, Value::Null))
    }
}

#[derive(Default)]
pub(super) struct Retry {
    pub(super) notice: Option<f64>,
    write: Option<f64>,
    pub(super) clear: all_wait::Clear,
}

impl Retry {
    pub(super) fn due(last: Option<f64>, now: f64) -> bool {
        last.is_none_or(|at| now < at || now - at >= impossible::LOOK_EVERY_SECONDS)
    }
}

/// `_self_check(store, engine, started)`: one tick of the watcher's judge of its own looks, and what it says written
/// beside the heartbeat, only when that changed.
pub(super) fn self_check(
    world: &mut dyn World,
    state: &mut Loop,
    store: &Store,
    mut engine: Option<&mut Box<dyn TickEngine>>,
    started: f64,
    power: bool,
) {
    let mut samples = Vec::new();
    let mut judge = state.judge.take().unwrap_or_default();
    let now = world.now();
    let mut look = all_wait::Look {
        power,
        ..Default::default()
    };
    let looked = guarded(|| {
        let missing = engine.is_none() && world.settings_good();
        let unreadable = engine
            .as_deref()
            .is_some_and(|engine| engine.detection_failed() == Some(true));
        let runs = history_runs(
            world,
            missing,
            unreadable,
            |w| w.history_expected(),
            |world| {
                let running = state
                    .build_retry
                    .running
                    .unwrap_or_else(|| world.app_runs() == Some(true));
                state.build_retry.was_running = running;
                running
            },
        );
        let mut facts = BTreeMap::new();
        facts.insert("engine_missing", missing);
        facts.insert("history_unreadable", unreadable);
        if runs {
            look.detection = Some(if missing {
                "engine_missing"
            } else {
                "history_unreadable"
            });
        }
        if !state.build_retry.skipped || !runs {
            judge.tick(runs, &facts);
        }
        match &mut engine {
            None => judge.look(now, false, &BTreeMap::new()),
            Some(engine) => {
                if now - state.judged_at >= impossible::LOOK_EVERY_SECONDS || now < state.judged_at
                {
                    state.judged_at = now;
                    let (runs, facts) = world.recovery_facts(store, &mut ***engine)?;
                    look.sampled = true;
                    if runs == Some(true) {
                        look.rule = ["stale_database", "locks_unread", "held_elsewhere"]
                            .into_iter()
                            .find(|key| facts.get(key) == Some(&Some(true)));
                    }
                    judge.look(now, runs == Some(true), &facts);
                    state.unknown_error = unknown_errors(&mut ***engine, now, &state.unknown_error);
                    if let Ok(main) = guarded(|| unknown_labels(&mut ***engine, store, now, "")) {
                        samples.push(main);
                    }
                    for run in state
                        .homes
                        .runs
                        .iter_mut()
                        .filter(|r| !r.retiring)
                        .take(car_policy::settings::homes::MAX_EXTRA)
                    {
                        if let Ok(other) =
                            guarded(|| unknown_labels(&mut *run.engine, store, now, &run.key))
                        {
                            samples.push(other);
                        }
                    }
                }
            }
        }
        Ok(())
    });
    if let Err(failed) = looked {
        state.retry.clear = Default::default();
        world.record_failure("the self-check", &failed);
        judge.look(now, false, &BTreeMap::new());
    }
    let (untested, updated, engine_word) = match guarded(|| layout_said(world)) {
        Ok(found) => found,
        Err(failed) => {
            world.record_failure("the self-check", &failed);
            (Value::Null, Value::Null, Value::Null)
        }
    };
    let word = judge.word(now).map_or(Value::Null, Value::from);
    state.judge = Some(judge);
    let first = state.self_check_written.is_none();
    if first {
        state.self_check_written = world.previous_check();
        if let Some(memory) = world.warning_memory() {
            memory.restore_receipts(state.self_check_written.as_ref());
        }
    }
    let pointer = world.edition_badge().is_some();
    if !samples.is_empty() {
        // One diagnostic slot, but each active home can have a different
        // unfamiliar label. They share the same bounded notice memory.
        let changed = samples.iter().map(|s| s.changed).sum();
        let mut latest = Labels::default();
        let mut offered = BTreeSet::new();
        for sample in samples {
            if !sample.covered && sample.newest != Value::Null {
                let label = labelled(
                    &sample.newest,
                    sample.version.as_ref().unwrap_or(&engine_word),
                    pointer,
                );
                told_label(world, state, &label, &mut offered);
            }
            if sample.at > latest.at {
                latest = sample;
            }
        }
        latest.changed = changed;
        state.labels = latest;
        look.checked_labels = true;
    }
    let label = labelled(
        &state.labels.newest,
        state.labels.version.as_ref().unwrap_or(&engine_word),
        pointer,
    );
    let Ok(mut written) = car_machine::domain::public::self_check_note_with_label(
        &Value::Float(started),
        &word,
        &state.unknown_error,
        &untested,
        &updated,
        &label,
    ) else {
        return;
    };
    if let Value::Object(note) = &mut written {
        if let Some(memory) = world.warning_memory() {
            memory.save_receipts(note);
        }
        if let Some(Value::Object(before)) = &state.self_check_written
            && let Some(cell) = before.get("all_wait")
        {
            note.insert("all_wait".into(), cell.clone());
        }
        match guarded(|| {
            look.apply(
                world,
                store,
                state,
                engine.as_ref().map(|e| &***e),
                note,
                (now, &engine_word),
            )
        }) {
            Ok(Some((detail, key))) => {
                // Only queue admission is a receipt. A crash before saving it can
                // repeat a notice, never silence one the queue refused.
                let result = guarded(|| world.queue_warning("all_wait", detail));
                if matches!(result, Ok(true)) {
                    all_wait::accepted(note, key);
                    state.retry.notice = None;
                } else {
                    state.retry.notice = Some(now);
                    if let Err(error) = result {
                        world.record_failure("the recovery wait notice", &error);
                    }
                }
            }
            Ok(None) => {}
            Err(failed) => {
                state.retry.clear = Default::default();
                world.record_failure("checking due recoveries", &failed);
            }
        }
    }
    if !Retry::due(state.retry.write, now) {
        state.self_check_written = Some(written);
        return;
    }
    if !first
        && state.retry.write.is_none()
        && state
            .self_check_written
            .as_ref()
            .is_some_and(|before| car_machine::pyval::eq(before, &written))
    {
        return;
    }
    match guarded(|| world.write_self_check(&written)) {
        Ok(()) => {
            state.retry.write = None;
            if let Value::Object(map) = &written
                && let Some(blocked) = map.get("blocked")
                && !matches!(blocked, Value::Null)
            {
                world.info(&format!(
                    "self-check: {}",
                    car_machine::pytext::py_str(blocked)
                ));
            }
        }
        Err(failed) => {
            state.retry.write = Some(now);
            world.record_failure("writing the self-check", &failed);
        }
    }
    state.self_check_written = Some(written);
}

/// `_layout_said()`: (Codex's version where the app runs in a layout this version has not been tested on, the
/// version of this product it was updated from where no look since has paired a server), each None; and, v0.6.27
/// beta.2, the Codex engine's version as the same look says it (the engine a label was seen on), or null.
fn layout_said(world: &mut dyn World) -> Res<(Value, Value, Value)> {
    let kept = world.layout()?;
    let Value::Object(kept) = &kept else {
        return Ok((Value::Null, Value::Null, Value::Null));
    };
    let engine =
        car_machine::domain::public::version_word(kept.get("engine_version").unwrap_or(&NULL))
            .map_or(Value::Null, Value::from);
    let found = match kept.get("layout") {
        Some(Value::Object(found)) => found.clone(),
        _ => Map::new(),
    };
    // `type(found.get(name)) is int and found[name] > 0`: a bool is not an int here.
    let app_open = ["mains", "helpers"]
        .iter()
        .any(|name| match found.get(*name) {
            Some(count @ Value::Int(_)) => {
                car_machine::pyval::greater(count, &Value::from(0)).unwrap_or(false)
            }
            _ => false,
        });
    let untested = if app_open && matches!(kept.get("catalogued"), Some(Value::Bool(false))) {
        car_machine::domain::public::version_word(kept.get("app_version").unwrap_or(&NULL))
            .or_else(|| {
                car_machine::domain::public::version_word(
                    kept.get("engine_version").unwrap_or(&NULL),
                )
            })
            .map_or(Value::Null, Value::from)
    } else {
        Value::Null
    };
    let updated = if matches!(kept.get("unpaired_after_update"), Some(Value::Bool(true))) {
        kept.get("updated_from").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let text = |value: Value| match value {
        Value::Str(_) => value,
        _ => Value::Null,
    };
    Ok((text(untested), text(updated), engine))
}

/// NU5 (v0.6.27 beta.2): `_unknown_labels(engine, now)`: the newest label of Codex's (a `thread_source` or an
/// originator) that no list of this version knows, among the conversations passed over for their kind in the last day,
/// with how many conversations carry it - `{kind, word, count}` - or null. A look that fails keeps what was kept.
pub(super) struct Labels {
    newest: Value,
    at: f64,
    version: Option<Value>,
    pub(super) changed: i64,
    covered: bool,
}

impl Default for Labels {
    fn default() -> Self {
        Self {
            newest: Value::Null,
            at: f64::NEG_INFINITY,
            version: None,
            changed: 0,
            covered: false,
        }
    }
}

fn unknown_labels(engine: &mut dyn TickEngine, store: &Store, now: f64, home: &str) -> Res<Labels> {
    use car_control::parts::shared::unknown;
    use car_machine::pyval::text;
    let rows = engine.passed_over((now - 86_400.0).max(0.0))?;
    let newest = unknown::newest(&rows);
    let mut candidates = BTreeMap::new();
    for row in &rows {
        if let Value::Object(row) = row
            && !row.contains_key("history_outdated")
            && let Some(Value::Bool(proved)) = row.get("changed_history")
            && let Some(id) = row.get("thread_id").and_then(text)
            && candidates.len() < 999_999
        {
            *candidates.entry(id).or_insert(false) |= *proved;
        }
    }
    store.check_changed_threads(home, &mut candidates)?;
    // Keep the label in Diagnostics, but do not toast the same failure twice.
    let mut covered = false;
    let mut at = f64::NEG_INFINITY;
    if let Some(top) = &newest {
        let mut latest = None;
        for row in &rows {
            if let Value::Object(m) = row
                && m.get("kind")
                    .and_then(text)
                    .and_then(unknown::unknown_label)
                    .as_ref()
                    == Some(&top.label)
            {
                let time = m
                    .get("completed_at")
                    .and_then(|v| car_machine::pytext::to_float(v).ok())
                    .unwrap_or(0.);
                // Source priority uses max_by, which keeps the last tie.
                if time >= at {
                    at = time;
                    latest = Some(m);
                }
            }
        }
        if let Some(m) = latest {
            covered = m.contains_key("history_outdated");
            if let Some(id) = m.get("thread_id").and_then(text)
                && let Some(proved) = candidates.get(id)
            {
                covered = *proved || !store.thread_enabled(id)?;
            }
        }
    }
    Ok(Labels {
        at,
        version: (!home.is_empty() && newest.is_some()).then(|| {
            car_machine::domain::public::version_word(&engine.version_seen())
                .map_or(Value::Null, Value::from)
        }),
        newest: newest.as_ref().map_or(Value::Null, unknown::cell),
        changed: candidates.values().filter(|v| **v).count() as i64,
        covered,
    })
}

/// NU5: the note's `unknown_label` - the count's `{kind, word, count}` with the Codex version it was seen on and whether
/// the edition has a way to take such a conversation up - or null.
fn labelled(counted: &Value, engine: &Value, pointer: bool) -> Value {
    let Value::Object(cell) = counted else {
        return Value::Null;
    };
    let mut label = cell.clone();
    label.insert("engine".into(), engine.clone());
    label.insert("pointer".into(), Value::Bool(pointer));
    Value::Object(label)
}

/// How many labels' notices a watcher remembers (the plug's notices are held to 64 as well).
const TOLD_LABELS: usize = 64;

/// NU5: one notice per Codex version and label, in this watcher's life: told the first time the label is seen on that
/// engine, never again while it lasts however its count moves.
fn told_label(
    world: &mut dyn World,
    state: &mut Loop,
    label: &Value,
    offered: &mut BTreeSet<String>,
) {
    let Value::Object(cell) = label else {
        return;
    };
    let word = |name: &str| match cell.get(name) {
        Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let key = format!("label|{}|{}|{}", word("engine"), word("kind"), word("word"));
    if !offered.insert(key.clone())
        || state.told_labels.contains(&key)
        || world.warning_memory().is_some_and(|m| m.label_seen(&key))
        || !car_policy::settings::notification_enabled(
            &world.values(),
            crate::notices::governing("unknown_label"),
        )
        .unwrap_or(false)
    {
        return;
    }
    match guarded(|| world.queue_warning("unknown_label", cell.clone())) {
        Ok(true) => {
            if let Some(memory) = world.warning_memory() {
                memory.accepted_label(&key);
            }
            state.told_labels.push(key);
            if state.told_labels.len() > TOLD_LABELS {
                state.told_labels.remove(0);
            }
        }
        Ok(false) => {}
        Err(failed) => world.record_failure("the unknown-label notice", &failed),
    }
}

/// `_unknown_errors(engine, now)`: the newest error code Codex reported in the last day that this version does not
/// know, with how many of the latest turns failed with it, or None.
fn unknown_errors(engine: &mut dyn TickEngine, now: f64, kept: &Value) -> Value {
    let Ok(read) = guarded(|| engine.latest_failures((now - 86_400.0).max(0.0))) else {
        return kept.clone();
    };
    newest_error(&read)
}

fn newest_error(read: &[Value]) -> Value {
    let mut found: Vec<(Value, Value)> = Vec::new();
    for entry in read {
        let code = match entry {
            Value::Object(map) if map.contains_key("native_code") => {
                let Some(Value::Str(code)) = map.get("native_code") else {
                    continue;
                };
                if !code
                    .as_str()
                    .is_some_and(car_policy::classify::failures::tag_shape)
                {
                    continue;
                }
                Value::Str(code.clone())
            }
            _ => match car_policy::classify::failures::unknown_code(entry) {
                Ok(code) => code,
                Err(_) => continue,
            },
        };
        if matches!(code, Value::Null) {
            continue;
        }
        let at = match entry {
            Value::Object(map) => map.get("completed_at").cloned().unwrap_or(Value::Null),
            _ => Value::Null,
        };
        let at = if car_machine::pyval::truthy(&at) {
            at
        } else {
            Value::from(0)
        };
        found.push((at, code));
    }
    if found.is_empty() {
        return Value::Null;
    }
    // max(found): by time, then by code.
    let mut newest = 0;
    for (index, each) in found.iter().enumerate().skip(1) {
        let best = &found[newest];
        let later = car_machine::pyval::greater(&each.0, &best.0).unwrap_or(false)
            || (car_machine::pyval::eq(&each.0, &best.0)
                && car_machine::pyval::greater(&each.1, &best.1).unwrap_or(false));
        if later {
            newest = index;
        }
    }
    let code = found[newest].1.clone();
    let count = found
        .iter()
        .filter(|(_, each)| car_machine::pyval::eq(each, &code))
        .count();
    let mut map = Map::new();
    map.insert("code".into(), code);
    map.insert("count".into(), Value::from(count as i64));
    Value::Object(map)
}

#[cfg(test)]
mod nu5_tests {
    use super::*;

    fn counted() -> Value {
        let mut cell = Map::new();
        cell.insert("kind".into(), Value::from("thread_source"));
        cell.insert("word".into(), Value::from("brand_new"));
        cell.insert("count".into(), Value::from(3_i64));
        Value::Object(cell)
    }

    #[test]
    fn nu5_a_counted_label_carries_its_engine_and_the_editions_pointer() {
        let said = labelled(&counted(), &Value::from("26.1.2"), true);
        let Value::Object(cell) = &said else {
            panic!("a counted label is an object");
        };
        assert_eq!(cell.get("kind"), Some(&Value::from("thread_source")));
        assert_eq!(cell.get("word"), Some(&Value::from("brand_new")));
        assert_eq!(cell.get("count"), Some(&Value::from(3_i64)));
        assert_eq!(cell.get("engine"), Some(&Value::from("26.1.2")));
        assert_eq!(cell.get("pointer"), Some(&Value::Bool(true)));
        let plain = labelled(&counted(), &NULL, false);
        let Value::Object(cell) = &plain else {
            panic!("a counted label is an object");
        };
        assert_eq!(cell.get("engine"), Some(&NULL));
        assert_eq!(cell.get("pointer"), Some(&Value::Bool(false)));
    }

    #[test]
    fn nu5_nothing_counted_is_no_label() {
        assert_eq!(labelled(&NULL, &Value::from("26.1.2"), true), Value::Null);
    }
}

#[test]
fn card_boundary_newest_native_error_and_frequency() {
    let Value::Array(ref rows) = car_machine::json::from_str(r#"[{"native_code":"X","completed_at":5},{"native_code":"X","completed_at":1},{"native_code":"Y","completed_at":4},{"native_code":"private/path","completed_at":6}]"#).unwrap() else { panic!() };
    let Value::Object(ref answer) = newest_error(rows) else {
        panic!()
    };
    assert_eq!(answer.get("code"), Some(&Value::from("X")));
    assert_eq!(answer.get("count"), Some(&Value::from(2)));
}

fn history_runs<T: ?Sized>(
    source: &mut T,
    missing: bool,
    unreadable: bool,
    expected: impl FnOnce(&T) -> Option<Option<bool>>,
    presence: impl FnOnce(&mut T) -> bool,
) -> bool {
    if !missing && !unreadable {
        return false;
    }
    let known = expected(source);
    // Whoever answers here, the next try at a missing adapter waits for the app to start: that look is always made.
    let running = (missing || known.is_none()).then(|| presence(source));
    known.map_or(running == Some(true), |known| known == Some(true))
}

#[test]
fn card_boundary_history_needs_an_affirmative_answer() {
    for (missing, unreadable) in [(true, false), (false, true)] {
        for running in [true, false] {
            assert_eq!(
                history_runs(&mut (), missing, unreadable, |_| None, |_| running),
                running
            );
        }
        for known in [None, Some(false), Some(true)] {
            for running in [true, false] {
                let mut looks = 0;
                let answer = history_runs(
                    &mut looks,
                    missing,
                    unreadable,
                    |_| Some(known),
                    |looks| {
                        *looks += 1;
                        running
                    },
                );
                assert_eq!(answer, known == Some(true));
                assert_eq!(looks, i32::from(missing));
            }
        }
    }
    assert!(!history_runs(
        &mut (),
        false,
        false,
        |_| panic!(),
        |_| panic!()
    ));
}
