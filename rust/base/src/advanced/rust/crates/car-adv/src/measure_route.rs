//! Seat nu11p (v0.6.27 beta.3, NU11-13-DESIGN 1.6): `measure.py` has no counterpart - MQR, the probe of the queue route:
//! does CORE's own App Server send (`Backend::send_within` on the second route) and its own `delete_queue` do what the
//! route's design rests on, on the Codex in force. A child of [`crate::measure`].
//!
//! Release evidence made once, never a runtime switch: nothing reads the record at run time and no capability rests on
//! it (`registry` holds no `mqr`; `autocheck::CHECKS` and `measured` are the tag's), so no UNMEASURED or
//! MEASUREMENT_FAILED warning can come of it. What it drives is core's, not a copy: the Backend the run's `route` seam
//! makes (the probe sets the second route and the probe-only forced route on it), `send_within` inside a stub launch
//! guard that permits - handed on by `Engine::dispatch_measurement` as every send is (A1, seat mqrdisp) -, `delete_queue`, and the helper's own add for R4's numeric code; what it reads is core's readers
//! (`LocalSource::queue_row`, `queued_rows`, `marker_rows`) and the schema as `schema::ask_schema_with` reads it.
//!
//! One run does R5 (the schema), R4 (an add refused) and ONE conversation step, chosen by what the run finds: nothing
//! holds the throwaway conversation (R2), the app holds it idle (R1), the app holds it and a turn of the person's runs
//! (R3). The three need three different states of the app, so a run carries the other steps' passes from the record
//! of the same Codex it finds in the evidence directory; the run that completes the set is the PASS. A step that did
//! not hold, an add that was not accepted or an item not taken in time is blocked (nothing is concluded); a FAIL is
//! only what the design names: a double delivery, a missing marker, a queue id that is not the row's, a delete not
//! confirmed, the schema not listing the add. R4 decides only design 1.3's error row (`error_row_holds`), never the
//! verdict; so does R4b (`r4b_error_row_holds`: an add refused in the throwaway conversation itself, run before the
//! step in R2's and R3's states, where nothing takes the queue at once). No item of the probe's own is left queued
//! where a step ends early: it is withdrawn by core's `delete_queue`, and a run that could not see it go is not a pass.
//!
//! A home that is not under the temporary folder is a real one: it is driven only with the maintainer's yes (the run's
//! `may_spend`, the maintainer's yes for the throwaway conversation's small turns - never a credit). The record is
//! content-free: booleans, counts, a bucket and the refusal's number.

use std::path::Path;
use std::sync::{Arc, Mutex};

use car_codex::appserver::{AddAnswer, PendingAdd, Protocol};
use car_codex::schema::{QUEUE_ADD, QUEUE_DELETE};
use car_codex::source::LocalSource;
use car_codex::transport::{Backend, Route};
use car_machine::domain::ids;
use car_machine::json::{Map, Value};

use super::MQR_ABSENT_THREAD as ABSENT_THREAD;
use super::held::{holds, look, seconds};
use super::{Context, Found, M2B_PROMPT, Raised, Res, blocked, get, is_str_eq, key, observed};
use crate::vocabulary::{Measurement, Verdict};

#[path = "measure_route_refusals.rs"]
mod refusals;
use refusals::*;

#[path = "measure_route_send.rs"]
mod send;
use send::{Shared, add, lock, withdrawn};

pub const PORTED: [Measurement; 1] = [Measurement::Mqr];

/// The steps' pass flags a record carries, in order R1, R2, R3.
pub const STEP_FLAGS: [&str; 3] = ["r1_ok", "r2_ok", "r3_ok"];

// ------------------------------------------------------------------------------------------------ small helpers
fn put(map: &mut Map, name: &str, value: Value) {
    map.insert(key(name), value);
}

fn flag(value: bool) -> Value {
    Value::Bool(value)
}

fn count(value: usize) -> Value {
    Value::from(i64::try_from(value).unwrap_or(i64::MAX))
}

/// A marker of this probe's own: the first 16 hex digits of an id, in the marker's shape.
fn marker_of(id: &str) -> String {
    let digits: String = id
        .chars()
        .filter(char::is_ascii_hexdigit)
        .take(16)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    ids::marker(&format!("{digits:0<16}"))
}

/// Whether `home` is under the temporary folder (a scratch home); anything else is the person's.
fn scratch_home(home: &str) -> bool {
    let canon = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    canon(Path::new(home)).starts_with(canon(&std::env::temp_dir()))
}

/// What a step ended in.
enum End {
    Ok,
    /// A condition the design names as a FAIL, with the note saying which.
    Fail(&'static str),
    /// Nothing concluded: what the person does, then runs it again.
    Blocked(&'static str),
}

struct Step {
    seen: Map,
    end: End,
}

impl Step {
    fn new(seen: Map, end: End) -> Step {
        Step { seen, end }
    }
}

/// The reads of the run's one conversation, core's own readers over the Codex home.
struct Reads<'a> {
    source: Option<&'a LocalSource>,
    thread: &'a str,
    marker: &'a str,
}

impl Reads<'_> {
    /// `queue_row`: (the item with this id is queued, it holds our marker), None where the queue cannot be read.
    fn row(&self, queue_id: &str) -> Option<(bool, bool)> {
        let found = self
            .source?
            .queue_row(self.thread, queue_id, self.marker)
            .ok()?;
        let on = |name: &str| matches!(found.get(name), Some(Value::Bool(true)));
        Some((on("exists"), on("has_marker")))
    }

    /// `queued_rows`: the ids of our queued items.
    fn queued(&self) -> Option<Vec<String>> {
        let rows = self.source?.queued_rows(self.thread, self.marker).ok()?;
        Some(
            rows.iter()
                .filter_map(|row| match row.get("id") {
                    Some(Value::Str(id)) => id.as_str().map(str::to_owned),
                    _ => None,
                })
                .collect(),
        )
    }

    /// `marker_rows`: the history rows that hold our marker.
    fn marked(&self) -> Option<Vec<Map>> {
        self.source?.marker_rows(self.thread, self.marker).ok()
    }
}

/// Withdraws every item of this run's that may still be queued, by core's `delete_queue`: the ids the adds answered,
/// then every queued row that holds the marker (an item queued under another id, or by an add that answered an error).
/// Some(true) when the queue reads with none of them left, Some(false) when one is still there, None when the queue
/// cannot be read after the deletes. An item left queued would be delivered later and spend a real turn.
fn withdraw_ours(backend: &mut Backend, reads: &Reads<'_>, answered: &[String]) -> Option<bool> {
    for id in answered {
        let _ = backend.delete_queue(reads.thread, id);
    }
    for id in reads.queued().unwrap_or_default() {
        if !answered.contains(&id) {
            let _ = backend.delete_queue(reads.thread, &id);
        }
    }
    let marked_left = !reads.queued()?.is_empty();
    let mut answered_left = false;
    for id in answered {
        if ids::is_uuid(&Value::from(id.as_str())) {
            answered_left |= reads.row(id)?.0;
        }
    }
    Some(!marked_left && !answered_left)
}

/// How many times a step reads Codex's queue for its item before it stops looking.
const QUEUE_READS: usize = 3;

/// `row`, read again a poll apart, up to [`QUEUE_READS`] times, where the queue cannot be read (its database busy or
/// being replaced): what was found, and how many reads it took.
fn row_read_again(
    ctx: &mut Context<'_>,
    reads: &Reads<'_>,
    queue_id: &str,
) -> (Option<(bool, bool)>, usize) {
    let mut tries = 0;
    loop {
        tries += 1;
        let found = reads.row(queue_id);
        if found.is_some() || tries >= QUEUE_READS {
            return (found, tries);
        }
        let poll = ctx.timing.m2b_poll;
        ctx.world.sleep(poll);
    }
}

/// What [`withdraw_ours`] found, in the record: `withdrawn` (none of ours left queued) and `withdrawal_checked`.
fn note_withdrawn(seen: &mut Map, prefix: &str, found: Option<bool>) {
    put(
        seen,
        &format!("{prefix}withdrawal_checked"),
        flag(found.is_some()),
    );
    put(
        seen,
        &format!("{prefix}withdrawn"),
        flag(found == Some(true)),
    );
}

// ------------------------------------------------------------------------------------------------ R5 - the schema
struct Facts {
    add_listed: bool,
    add_params: bool,
    delete_listed: bool,
}

/// What the schema lists of the queue's add and delete, read from the document the engine wrote.
fn schema_facts(document: &Value) -> Facts {
    use car_codex::schema::{offered, properties};
    let client = offered(document, "ClientRequest").unwrap_or_default();
    let find = |name: &str| {
        client
            .iter()
            .find(|(method, _)| method == name.as_bytes())
            .map(|(_, params)| params.clone())
    };
    let add = find(QUEUE_ADD);
    let names = add
        .as_ref()
        .and_then(|params| properties(document, Some(params), 0).ok().flatten())
        .unwrap_or_default();
    let has = |name: &str| names.iter().any(|field| field == name.as_bytes());
    Facts {
        add_listed: add.is_some(),
        add_params: has("threadId") && has("input") && has("clientUserMessageId"),
        delete_listed: find(QUEUE_DELETE).is_some(),
    }
}

// ------------------------------------------------------------------------------------------------ R1 and R2 - delivery
/// R1 (the app holds the idle conversation) and R2 (nothing holds it: the person opens it in time): one add through
/// core's route, found under the id it answered, taken, and delivered once with the marker, as the person's message.
fn deliver(
    ctx: &mut Context<'_>,
    backend: &Shared,
    reads: &Reads<'_>,
    words: &str,
    step: u8,
) -> Step {
    let mut seen = Map::new();
    let began = ctx.world.monotonic();
    let (accepted, queue_id) = add(backend, reads.thread, words);
    put(&mut seen, "add_accepted", flag(accepted));
    let Some(queue_id) = queue_id else {
        // An add refused may still have left a row, which would run unasked: withdrawn all the same.
        note_withdrawn(&mut seen, "", withdrawn(backend, reads, &[]));
        return Step::new(
            seen,
            End::Blocked(
                "the add was not accepted: check the throwaway conversation is a real one, then run mqr again",
            ),
        );
    };
    let canonical = ids::is_uuid(&Value::from(queue_id.as_str()));
    put(&mut seen, "queue_id_canonical", flag(canonical));
    if !canonical {
        return Step::new(
            seen,
            End::Fail("the add answered an id that is not a canonical queue id"),
        );
    }
    let Some((exists, has_marker)) = reads.row(&queue_id) else {
        return Step::new(
            seen,
            End::Blocked("Codex's queue could not be read, so the item could not be found"),
        );
    };
    let found = exists && has_marker;
    put(&mut seen, "queue_row_found", flag(found));
    if exists && !has_marker {
        return Step::new(seen, End::Fail("the queued item does not carry the marker"));
    }
    if step == 2 {
        put(&mut seen, "queued_while_not_held", flag(found));
    }
    if !found {
        let others = reads.queued().unwrap_or_default();
        if others.iter().any(|id| *id != queue_id) {
            return Step::new(
                seen,
                End::Fail("the queue id the add answered is not the id of the queued item"),
            );
        }
        // R1: a holding app may have taken the item before it was read; R2: nothing holds it, so it must be there.
        if step == 2 {
            return Step::new(
                seen,
                End::Fail("the item is not queued under the id the add answered"),
            );
        }
    }
    let poll = ctx.timing.m2b_poll;
    let bound = if step == 1 {
        ctx.timing.mc1_queue
    } else {
        ctx.timing.mqo_open
    };
    let deadline = ctx.world.monotonic() + bound;
    let (taken, mut marked) = loop {
        let rows = reads.marked().unwrap_or_default();
        let gone = reads.row(&queue_id).is_some_and(|(exists, _)| !exists);
        if !rows.is_empty() || gone {
            break (true, rows);
        }
        if ctx.world.monotonic() >= deadline {
            break (false, rows);
        }
        ctx.world.sleep(poll);
    };
    let waited = ctx.world.monotonic() - began;
    put(&mut seen, "taken", flag(taken));
    put(&mut seen, "taken_seconds", seconds(waited));
    if !taken {
        return Step::new(
            seen,
            End::Blocked(if step == 1 {
                "the app did not take the item in time: keep the throwaway conversation open and idle in the Codex app, then run mqr again"
            } else {
                "the item was not taken in time: open the throwaway conversation in the Desktop within five minutes of starting this, then run mqr again"
            }),
        );
    }
    // The queue row can leave before its history row shows.
    let find = ctx.world.monotonic() + ctx.timing.mqo_find;
    while marked.is_empty() && ctx.world.monotonic() < find {
        ctx.world.sleep(poll);
        marked = reads.marked().unwrap_or_default();
    }
    if marked.is_empty() {
        put(&mut seen, "marker_rows", count(0));
        return Step::new(
            seen,
            End::Fail("the item left the queue and no history row holds the marker"),
        );
    }
    // A second delivery would show by now.
    let settle = ctx.timing.mqg_settle;
    ctx.world.sleep(settle);
    marked = reads.marked().unwrap_or_default();
    put(&mut seen, "marker_rows", count(marked.len()));
    if marked.len() > 1 {
        return Step::new(seen, End::Fail("the item was delivered more than once"));
    }
    let on = |row: &Map, name: &str| matches!(row.get(name), Some(Value::Bool(true)));
    let started = marked
        .iter()
        .any(|row| on(row, "starts_turn") && matches!(row.get("status"), Some(Value::Str(_))));
    let client = marked
        .iter()
        .any(|row| matches!(row.get("client_id"), Some(Value::Str(_))));
    put(&mut seen, "turn_started", flag(started));
    put(&mut seen, "client_id_on_user_item", flag(client));
    let ok = marked.len() == 1 && started && client && (step == 1 || found);
    Step::new(
        seen,
        if ok {
            End::Ok
        } else {
            End::Blocked(
                "the item was delivered once with its marker, but no turn of its own started or no client id was kept: look at the conversation, then run mqr again",
            )
        },
    )
}

// ------------------------------------------------------------------------------------------------ R3 - withdrawal
/// R3 (the app holds the conversation while a long turn of the person's runs): one add, found, withdrawn by core's
/// `delete_queue`, gone from the queue, and never delivered.
fn withdraw(ctx: &mut Context<'_>, backend: &Shared, reads: &Reads<'_>, words: &str) -> Step {
    let mut seen = Map::new();
    let (accepted, queue_id) = add(backend, reads.thread, words);
    put(&mut seen, "add_accepted", flag(accepted));
    let Some(queue_id) = queue_id else {
        // An add refused may still have left a row: whatever holds the marker is withdrawn all the same.
        note_withdrawn(&mut seen, "", withdrawn(backend, reads, &[]));
        return Step::new(
            seen,
            End::Blocked(
                "the add was not accepted: check the throwaway conversation is a real one, then run mqr again",
            ),
        );
    };
    // From here on every early end withdraws the item first: one left queued runs once the person's turn ends.
    let answered = [queue_id.clone()];
    let canonical = ids::is_uuid(&Value::from(queue_id.as_str()));
    put(&mut seen, "queue_id_canonical", flag(canonical));
    if !canonical {
        note_withdrawn(&mut seen, "", withdrawn(backend, reads, &answered));
        return Step::new(
            seen,
            End::Fail("the add answered an id that is not a canonical queue id"),
        );
    }
    let (row, tries) = row_read_again(ctx, reads, &queue_id);
    put(&mut seen, "queue_reads", count(tries));
    let Some((exists, has_marker)) = row else {
        let withdrawn = withdrawn(backend, reads, &answered);
        note_withdrawn(&mut seen, "", withdrawn);
        return Step::new(
            seen,
            End::Blocked(if withdrawn == Some(true) {
                "Codex's queue could not be read, so the item could not be found: it was withdrawn by the id the add answered and nothing is proven; run mqr again"
            } else {
                "Codex's queue could not be read and the item could not be seen withdrawn: remove the probe's message from the throwaway conversation's queue in the Codex app, then run mqr again"
            }),
        );
    };
    put(&mut seen, "queue_row_found", flag(exists && has_marker));
    if exists && !has_marker {
        note_withdrawn(&mut seen, "", withdrawn(backend, reads, &answered));
        return Step::new(seen, End::Fail("the queued item does not carry the marker"));
    }
    if !exists {
        let others = reads.queued().unwrap_or_default();
        if others.iter().any(|id| *id != queue_id) {
            note_withdrawn(&mut seen, "", withdrawn(backend, reads, &answered));
            return Step::new(
                seen,
                End::Fail("the queue id the add answered is not the id of the queued item"),
            );
        }
        // The long turn ended and the app took the item at once: nothing to withdraw.
        return Step::new(
            seen,
            End::Blocked(
                "the item was taken before it could be withdrawn: start a longer turn in the throwaway conversation, then run mqr again",
            ),
        );
    }
    let deleted = lock(backend)
        .delete_queue(reads.thread, &queue_id)
        .unwrap_or(false);
    put(&mut seen, "deleted", flag(deleted));
    let still = reads.row(&queue_id).is_some_and(|(exists, _)| exists);
    if !deleted {
        return Step::new(
            seen,
            if still {
                End::Fail("core's delete was not confirmed and the item is still queued")
            } else {
                End::Blocked(
                    "the item left the queue before the delete was confirmed: start a longer turn in the throwaway conversation, then run mqr again",
                )
            },
        );
    }
    put(&mut seen, "queue_row_gone", flag(!still));
    if still {
        return Step::new(
            seen,
            End::Fail("the delete was confirmed but the item is still queued"),
        );
    }
    let settle = ctx.timing.m2b_try_settle;
    ctx.world.sleep(settle);
    let rows = reads.marked().map_or(0, |rows| rows.len());
    put(&mut seen, "marker_rows_after", count(rows));
    put(&mut seen, "turn_of_ours", flag(rows > 0));
    Step::new(
        seen,
        if rows == 0 {
            End::Ok
        } else {
            End::Fail("the item ran after core's delete was confirmed")
        },
    )
}

// ------------------------------------------------------------------------------------------------ the carry
/// The steps' pass flags the evidence directory's record of the same Codex holds (none where it holds no record of
/// this Codex): what an earlier run of mqr completed.
fn carried(ctx: &Context<'_>) -> [bool; 3] {
    let none = [false; 3];
    let path = crate::evidence::path_for(Measurement::Mqr, ctx.directory.as_deref());
    let Ok(raw) = std::fs::read(&path) else {
        return none;
    };
    let Ok(raw) = String::from_utf8(raw) else {
        return none;
    };
    let Ok(Value::Object(record)) = &car_machine::compat::loads(&raw.replace("\r\n", "\n")) else {
        return none;
    };
    let version = |value: Option<&Value>| value.map(car_surface::py::str_of);
    if version(record.get("codex_version")) != version(ctx.versions.get(&key("codex_version"))) {
        return none;
    }
    let Some(Value::Object(seen)) = record.get("observed") else {
        return none;
    };
    let mut flags = none;
    for (at, name) in STEP_FLAGS.iter().enumerate() {
        flags[at] = matches!(seen.get(*name), Some(Value::Bool(true)));
    }
    flags
}

// ------------------------------------------------------------------------------------------------ the probe
/// The record's answer: what was seen, the schema's verdict and the steps' flags (this run's own, or carried).
fn end(
    mut seen: Map,
    flags: [bool; 3],
    schema_ok: bool,
    verdict: Verdict,
    note: Option<&str>,
) -> Res<Found> {
    put(&mut seen, "schema_ok", flag(schema_ok));
    for (at, name) in STEP_FLAGS.iter().enumerate() {
        put(&mut seen, name, flag(flags[at]));
    }
    Ok((verdict, seen, note.map(str::to_owned)))
}

pub(super) fn mqr(ctx: &mut Context<'_>) -> Res<Found> {
    if !ctx.thread_given {
        return blocked(
            "name the throwaway conversation with the thread argument, then run mqr again",
            observed(vec![("thread_named", flag(false))]),
        );
    }
    let Some(home) = ctx.home_text() else {
        return blocked(
            "the Codex home could not be read",
            observed(vec![("home_read", flag(false))]),
        );
    };
    if !scratch_home(&home) && !ctx.may_spend {
        return blocked(
            "this drives the Codex home with small real turns on the throwaway conversation: give the maintainer's yes (the may-spend switch), then run mqr again",
            observed(vec![("owner_yes", flag(false))]),
        );
    }
    let mut backend = match ctx.seams.route.as_mut() {
        Some(make) => make()?,
        None => return Err(Raised::Unavailable("no route was provided")),
    };
    // The probe-only argument: core's own App Server route, whatever `codex queue` still offers.
    backend.second_route = true;
    backend.force_app_server = true;
    let source = LocalSource::new(ctx.os(), &home, None).ok();
    let mut seen = Map::new();
    let mut flags = carried(ctx);

    // R5: the schema the engine writes lists the add with its parameters and the delete.
    let (asked, facts) = car_codex::schema::ask_schema_with(&backend, schema_facts);
    let Some(facts) = facts else {
        put(&mut seen, "schema_read", flag(false));
        return end(
            seen,
            flags,
            false,
            Verdict::Blocked,
            Some("the engine's schema could not be read, so the route was not looked at"),
        );
    };
    put(&mut seen, "schema_read", flag(true));
    put(&mut seen, "add_listed", flag(facts.add_listed));
    put(&mut seen, "add_params_listed", flag(facts.add_params));
    put(&mut seen, "delete_listed", flag(facts.delete_listed));
    put(&mut seen, "form_experimental", flag(asked.experimental));
    if asked.verdict == car_codex::transport::UNAVAILABLE {
        return end(
            seen,
            flags,
            false,
            Verdict::Blocked,
            Some("the engine's schema is not Codex's whole schema, so the route was not looked at"),
        );
    }
    let listed = asked.verdict == car_codex::transport::PASS
        && facts.add_listed
        && facts.add_params
        && facts.delete_listed;
    if !listed {
        return end(
            seen,
            flags,
            false,
            Verdict::Fail,
            Some(
                "the engine's schema does not list the queue add with its parameters and the delete",
            ),
        );
    }

    // Core's own backend, taken to the App Server route by the probe's argument.
    let taken = backend.compatible().is_ok() && backend.last_route() == Some(Route::AppServer);
    put(&mut seen, "route_taken", flag(taken));
    if !taken {
        return end(
            seen,
            flags,
            true,
            Verdict::Blocked,
            Some(
                "core's backend did not take the App Server route on this engine, so nothing was sent",
            ),
        );
    }

    let thread = ctx.probe_thread.clone();
    // R4: an add to a conversation nobody has; it decides only design 1.3's error row.
    let r4 = refused(ctx, &mut backend, source.as_ref(), &thread);
    seen.extend(r4);

    // The conversation step the state calls for.
    let state = look(ctx, &thread);
    if state.1.is_none() && !state.0 {
        put(&mut seen, "holders_read", flag(false));
        return end(
            seen,
            flags,
            true,
            Verdict::Blocked,
            Some("who holds the conversation could not be read"),
        );
    }
    put(&mut seen, "holders_read", flag(true));
    let held = holds(&state);
    let running = held
        && matches!(
            ctx.latest_of(&home, &ctx.thread_value()),
            Ok(Some(turn)) if turn.status == "inProgress"
        );
    let which: u8 = if !held {
        2
    } else if running {
        3
    } else {
        1
    };
    put(&mut seen, "ran_step", Value::from(i64::from(which)));
    put(&mut seen, "held_before", flag(held));
    // R4b: a refusal in the throwaway conversation, where nothing takes the queue at once (not R1's holding app).
    if which == 1 {
        put(&mut seen, "r4b_ran", flag(false));
    } else {
        let (r4b, stop) = refused_in_thread(ctx, &mut backend, source.as_ref(), &thread);
        seen.extend(r4b);
        match stop {
            Some(End::Fail(note)) => return end(seen, flags, true, Verdict::Fail, Some(note)),
            Some(End::Blocked(note)) => {
                return end(seen, flags, true, Verdict::Blocked, Some(note));
            }
            Some(End::Ok) | None => {}
        }
    }
    let marker = marker_of(&ctx.world.uuid4());
    let words = format!("{M2B_PROMPT}\n\n{marker}");
    let reads = Reads {
        source: source.as_ref(),
        thread: &thread,
        marker: &marker,
    };
    // The step's add is handed on by the engine's dispatch (A1), whose channel shares the backend with the step.
    let backend: Shared = Arc::new(Mutex::new(backend));
    let step = match which {
        3 => withdraw(ctx, &backend, &reads, &words),
        other => deliver(ctx, &backend, &reads, &words, other),
    };
    seen.extend(step.seen);
    let at = usize::from(which) - 1;
    flags[at] = matches!(step.end, End::Ok);
    match step.end {
        End::Fail(note) => end(seen, flags, true, Verdict::Fail, Some(note)),
        End::Blocked(note) => end(seen, flags, true, Verdict::Blocked, Some(note)),
        End::Ok if flags.iter().all(|done| *done) => end(seen, flags, true, Verdict::Pass, None),
        End::Ok => end(
            seen,
            flags,
            true,
            Verdict::Blocked,
            Some(match flags {
                [false, false, false] => "this step held; still to run: R1, R2 and R3",
                [false, false, true] => "this step held; still to run: R1 and R2",
                [false, true, false] => "this step held; still to run: R1 and R3",
                [true, false, false] => "this step held; still to run: R2 and R3",
                [false, true, true] => "this step held; still to run: R1",
                [true, false, true] => "this step held; still to run: R2",
                _ => "this step held; still to run: R3",
            }),
        ),
    }
}
