use super::*;
use crate::models::{Chosen, build_plan, check_selected, helper_id, stop_model};
use antigravity_io::meter::Reading;
use app_antigravity::{
    cli::run,
    delivery,
    errors::{self, Pool},
    folder,
};
use attempt::{Attempt, Empty, Refusal};
use serde_json::json;
use std::{
    fs::File,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub(crate) fn model(pic: &Picture, anchor: &Anchor) -> Option<(String, Pool)> {
    stop_model(pic, anchor)
}

pub(super) struct Pending {
    id: u64,
    stop: Occurrence,
    target: gate::Target,
    claim: gate::Claim,
    identity: process::Identity,
    chosen: Option<Chosen>,
    hours: u8,
    reading: Reading,
    reading_seq: u64,
    at: Time,
    until: Instant,
    steady_until: Duration,
    stopped: Arc<AtomicBool>,
    tree: job::Tree,
    init: run::Init,
    attempt: Attempt,
    _lock: File,
    _settings: File,
}
/// What the looks before a start found, with `run.guard` held.
struct Ready<'r> {
    stop: &'r Occurrence,
    marker: &'r str,
    lock: File,
    target: gate::Target,
    pool: Pool,
    identity: process::Identity,
    chosen: Option<Chosen>,
    at: Time,
    reading_seq: u64,
    reading: Reading,
}
impl Cli<'_> {
    /// Prepare an explicit model choice for this recovery only (`antigravity-io/src/sender.rs::prepare_model`).
    /// The engine still consumes `Selected::recheck` under the launch lock.
    pub fn prepare_model(
        &self,
        r: &PrepareRequest<'_>,
        selected: &app_contract::model::Selected,
    ) -> Read<Prepared> {
        let chosen = check_selected(r, selected)?;
        let (prepared, p) = self
            .begin(r, Some(chosen))
            .map_err(|why| no(why.as_str()))?;
        *self.pending.try_borrow_mut().map_err(|_| no("busy"))? = Some(p);
        Ok(prepared)
    }

    fn allows_choice(
        &self,
        chosen: Option<&Chosen>,
        blocked_pool: Pool,
        reading: &Reading,
        at: Time,
    ) -> bool {
        match chosen {
            Some(c) => self.allows_sending(c.pool, c.minimum, reading, at),
            None => self.allows(blocked_pool, reading, at),
        }
    }

    fn target(
        &self,
        stop: &Occurrence,
        marker: &str,
        chosen: Option<&Chosen>,
        expected: Option<process::Identity>,
    ) -> Option<(gate::Target, Pool, Check, process::Identity)> {
        let c = stop.conversation();
        let id = c.id();
        let req = CheckRequest {
            conversation: c.clone(),
            stop: stop.anchor(),
            not_older_than: self.now().ok()?,
        };
        let check = self.checked(&req).ok()?;
        if !check.still_stopped().holds(|y| *y)
            || !check.open_to(Ownership::Exact).holds(|y| *y)
            || !check.app_continues.holds(|y| !*y)
        {
            return None;
        }
        let pic = self.picture(c).ok()?;
        let now = self.now().ok()?;
        let Look::Failure(f) = look(c, &pic, Time::new(0.)?, now)? else {
            return None;
        };
        let current = &f.occurrence;
        let require_reset = chosen.is_none_or(|c| c.when == app_contract::model::When::DueReturn);
        if current.anchor() != stop.anchor()
            || current.identity_at() != stop.identity_at()
            || !current
                .initiated_by()
                .holds(|a| stop.initiated_by().holds(|b| a == b))
            || !current
                .stopped_at()
                .holds(|a| stop.stopped_at().holds(|b| a == b))
            || (require_reset && !matches!(f.reset, Answer::Known(Reset::At(t)) if t <= now))
        {
            return None;
        }
        let parsed = &pic.transcript.as_ref().ok()?.as_ref()?.parsed;
        if !delivery::marker_rows(id.as_str(), marker, parsed)?.is_empty() {
            return None;
        }
        let (model, pool) = model(&pic, &stop.anchor())?;
        if !f
            .blocked_pool
            .as_ref()
            .holds(|p| p.as_str() == pool.as_str())
            || errors::pool_for_model(Some(&model)) != pool
        {
            return None;
        }
        if let Some(c) = chosen
            && (model != c.original || app_antigravity::models::other(pool) != Some(c.pool))
        {
            return None;
        }
        let summary = pic.summary.as_ref().ok()?.as_ref()?;
        let row = summary.row.as_deref()?;
        let folder = PathBuf::from(folder::workspace(
            &json!({"workspace_uris":row.column("workspace_uris")}),
        )?);
        if !plain(&folder) || !folder.is_dir() || row.is_subagent() {
            return None;
        }
        let folder = home::resolved(&folder).ok()?;
        let target = gate::Target::new(true, Some(&model), folder.to_str())?;
        let current_id = self.program.checked_identity();
        let same = match (current_id, expected) {
            (Some(cur), Some(exp)) => Some(cur == exp),
            (Some(_), None) => Some(true),
            (None, _) => Some(false),
        };
        let facts = gate::Facts {
            conversation: id.as_str(),
            live_run: self.has_live_run(),
            same_engine: same,
            desktop_history: Some(self.collision(id)),
            listed: Some(true),
            holder: store::holder(id.as_str(), self.lock(id)),
            idle: Some(summary.is_idle()),
            credits_safe: gate::credits_safe(None, current_id.map(|id| id.version)),
            target: Some(&target),
        };
        if gate::hold(&facts).is_some() {
            return None;
        }
        Some((target, pool, check, current_id?))
    }
    fn in_time(&self, until: Instant, steady_until: Duration) -> bool {
        Instant::now() < until && self.clock.steady() < steady_until
    }

    fn current_reading(&self, at: Time, seq: u64, initial: &Reading) -> (Time, Reading) {
        self.program
            .latest_reading_since(at, seq)
            .unwrap_or_else(|| (at, initial.clone()))
    }

    fn remember(&self, id: u64, answer: run::RunAnswer) -> run::RunAnswer {
        if let Ok(mut map) = self.outcomes.try_borrow_mut() {
            map.insert(id, answer);
        }
        answer
    }

    fn refuse_prepared(&self, p: Pending, why: Empty, answer: run::RunAnswer) -> run::RunAnswer {
        self.runs.clear_prepared(p.id);
        let answer = if p.attempt.close(why).is_ok() {
            answer
        } else {
            run::RunAnswer::Unknown
        };
        self.remember(p.id, answer)
    }

    fn begin(
        &self,
        r: &PrepareRequest<'_>,
        chosen: Option<Chosen>,
    ) -> Result<(Prepared, Pending), Refusal> {
        let ready = self.ready(r, chosen).ok_or(Refusal::Refused)?;
        self.start(r, ready)
    }
    /// Every look that comes before a file is written or `agy` is started.
    fn ready<'r>(&self, r: &'r PrepareRequest<'_>, chosen: Option<Chosen>) -> Option<Ready<'r>> {
        let (Cause::Stop(stop), Proof::Marker(marker)) = (r.cause, r.proof) else {
            return None;
        };
        if r.now < r.not_before
            || r.route.as_argument
            || r.route.surface != self.scope.surface
            || r.check.stop != stop.anchor()
            || (chosen.is_none() && !matches!(r.check.account, Answer::Unknown(_)))
            || !(1..=12).contains(&self.hours)
            || self.pending.try_borrow().ok()?.is_some()
            || self.has_live_run()
            || !(self.guard)(stop)
        {
            return None;
        }
        let lock = process::exclusive(&self.program.state.join("run.guard"))?;
        let marker = marker.as_str();
        let (target, pool, _, identity) = self.target(stop, marker, chosen.as_ref(), None)?;
        let at = self.now().ok()?;
        if chosen.is_some() && (stop.stopped_at().holds(|s| at < *s) || at < stop.identity_at()) {
            return None;
        }
        // Always ask `agy` anew on the send path, BEFORE starting the 45-second launch clock.
        let (reading_seq, reading) = self.program.ask_tracked(at, Duration::from_secs(30));
        if !self.allows_choice(chosen.as_ref(), pool, &reading, at)
            || self
                .target(stop, marker, chosen.as_ref(), Some(identity))?
                .0
                != target
        {
            return None;
        }
        Some(Ready {
            stop,
            marker,
            lock,
            target,
            pool,
            identity,
            chosen,
            at,
            reading_seq,
            reading,
        })
    }
    fn start(
        &self,
        r: &PrepareRequest<'_>,
        ready: Ready<'_>,
    ) -> Result<(Prepared, Pending), Refusal> {
        let Ready {
            stop,
            marker,
            lock,
            target,
            pool,
            identity,
            chosen,
            at,
            reading_seq,
            reading,
        } = ready;
        // What fails from here is no guard's word: it would fail again at every look.
        let failed = Refusal::NoRun;
        let start_limit = Duration::from_secs_f64(cli::START_SECONDS);
        let until = Instant::now().checked_add(start_limit).ok_or(failed)?;
        let steady_until = self.clock.steady().checked_add(start_limit).ok_or(failed)?;
        let id = antigravity_io::nonce()
            .and_then(|n| u64::from_str_radix(n.get(..16)?, 16).ok())
            .ok_or(failed)?;
        let conversation = stop.conversation().id().as_str();
        // The runner addresses the helper. Only the inner event goes to agy.
        let body = Text {
            encoding: Encoding::JsonString,
            pieces: vec![
                Piece::Fixed(format!("{conversation}\n\"")),
                Piece::Words,
                Piece::Fixed("\"".into()),
            ],
        };
        let act = Act::Write(Write {
            to: Place::Helper(id),
            body,
        });
        let prepared = Prepared::new(r, act, None, None).map_err(|_| Refusal::Refused)?;
        let claim = gate::Claim {
            interruption_id: stop.failed().as_str().into(),
            conversation: conversation.into(),
            home_key: self.scope.root.as_str().into(),
            marker: marker.into(),
            blocked_pool: pool,
            ordinal: u64::try_from(stop.position().index.get()).map_err(|_| failed)?,
        };
        let hours = self.hours;
        let planned = build_plan(stop, marker, &claim, &target, hours, chosen.as_ref())
            .ok_or(Refusal::Refused)?;
        let settings = self.program.state.join("cli-run-settings.json");
        let file = attempt::write_settings(&settings).ok_or(failed)?;
        if !self.in_time(until, steady_until) || !(self.guard)(stop) {
            return Err(Refusal::Refused);
        }
        // A claim that stands means an earlier try whose end nobody knows: no look will ever change that.
        let attempt = Attempt::begin(self.program, stop, marker).ok_or(failed)?;
        let stopped = self.runs.arm_prepared(id);
        let start = || {
            if !(self.guard)(stop)
                || !self.in_time(until, steady_until)
                || stopped.load(Ordering::Acquire)
            {
                return Err(Empty::LastLook);
            }
            if self.program.checked_identity() != Some(identity) {
                return Err(Empty::Recheck);
            }
            let (tree, line) = self
                .program
                .launch(
                    &planned,
                    settings.to_str().ok_or(Empty::Start)?,
                    until,
                    |stopper| self.runs.attach_stopper(id, stopper),
                )
                .ok_or_else(|| {
                    // A person's stop ends the child too.
                    if stopped.load(Ordering::Acquire) {
                        Empty::LastLook
                    } else {
                        Empty::Start
                    }
                })?;
            if stopped.load(Ordering::Acquire) {
                return Err(Empty::LastLook);
            }
            let init = run::read_init(&line).ok_or(Empty::Init)?;
            let matched = planned
                .start(Some(true), self.in_time(until, steady_until), true)
                .map_err(|_| Empty::Start)?
                .matches(Some(&init))
                .map_err(|_| Empty::Init)?;
            let (again, _, _, _) = self
                .target(stop, marker, chosen.as_ref(), Some(identity))
                .ok_or(Empty::Recheck)?;
            let (read_at, latest) = self.current_reading(at, reading_seq, &reading);
            matched
                .still(
                    Some(&again),
                    self.allows_choice(chosen.as_ref(), pool, &latest, read_at),
                )
                .map_err(|_| Empty::Recheck)?;
            Ok((tree, init))
        };
        let (tree, init) = match start() {
            Ok(pair) => pair,
            Err(why) => {
                self.runs.clear_prepared(id);
                let _ = attempt.close(why);
                return Err(why.refusal());
            }
        };
        Ok((
            prepared,
            Pending {
                id,
                stop: stop.clone(),
                target,
                claim,
                identity,
                chosen,
                hours,
                reading,
                reading_seq,
                at,
                until,
                steady_until,
                stopped,
                tree,
                init,
                attempt,
                _lock: lock,
                _settings: file,
            },
        ))
    }
    /// Call under the core's launch guard. Consumes `Prepared` so one preparation cannot be reused;
    /// a cloned duplicate returns the first outcome (or `Unknown` when none was recorded).
    pub fn write_once(&self, prepared: Prepared, body: &[u8]) -> run::RunAnswer {
        let Some(id) = helper_id(&prepared) else {
            return run::RunAnswer::Unknown;
        };
        let Some(mut p) = self
            .pending
            .try_borrow_mut()
            .ok()
            .and_then(|mut slot| slot.take_if(|p| p.id == id))
        else {
            return self
                .outcomes
                .try_borrow()
                .ok()
                .and_then(|m| m.get(&id).copied())
                .unwrap_or(run::RunAnswer::Unknown);
        };
        let ready = || {
            if p.stopped.load(Ordering::Acquire) || body.len() > 256 * 1024 {
                return None;
            }
            let (dest, encoded) = std::str::from_utf8(body).ok()?.split_once('\n')?;
            let text: String = serde_json::from_str(encoded).ok()?;
            if dest != p.claim.conversation
                || text.chars().count() > 30100
                || !text.ends_with(&p.claim.marker)
            {
                return None;
            }
            let plan = build_plan(
                &p.stop,
                &text,
                &p.claim,
                &p.target,
                p.hours,
                p.chosen.as_ref(),
            )?;
            let matched = plan
                .start(Some(true), self.in_time(p.until, p.steady_until), true)
                .ok()?
                .matches(Some(&p.init))
                .ok()?;
            let (read_at, reading) = self.current_reading(p.at, p.reading_seq, &p.reading);
            let quota =
                self.allows_choice(p.chosen.as_ref(), p.claim.blocked_pool, &reading, read_at);
            let (target, _, check, _) = self.target(
                &p.stop,
                &p.claim.marker,
                p.chosen.as_ref(),
                Some(p.identity),
            )?;
            let started_at = self.now().ok()?;
            if prepared.timing(&check, started_at) != Timing::Act {
                return None;
            }
            let ends_by = Time::new(started_at.seconds() + f64::from(p.hours) * 3600.0)?;
            let writing = matched
                .last_look(run::LastLook {
                    permitted: Some((self.guard)(&p.stop)),
                    target: Some(&target),
                    quota,
                    in_time: self.in_time(p.until, p.steady_until),
                })
                .ok()?;
            Some((writing, started_at, ends_by))
        };
        let Some((writing, started_at, ends_by)) = ready() else {
            // A run that came up too late counts as a try. A guard's or a person's no comes before it (`CliBackend.send`).
            let late = !p.stopped.load(Ordering::Acquire)
                && (self.guard)(&p.stop)
                && !self.in_time(p.until, p.steady_until);
            let answer = if late {
                run::RunAnswer::NoRun
            } else {
                run::RunAnswer::Refused
            };
            return self.refuse_prepared(p, Empty::LastLook, answer);
        };
        if !self.runs.begin_submit(id) {
            return self.refuse_prepared(p, Empty::LastLook, run::RunAnswer::Refused);
        }
        let live = crate::run::LiveSlot::enter(self.runs.live_counter());
        let submitted = process::submit(&mut p.tree, writing.line(), p.until);
        if p.stopped.load(Ordering::Acquire) {
            self.runs.clear_prepared(id);
            drop(p);
            live.leave();
            return self.remember(id, run::RunAnswer::Unknown);
        }
        let ok = match submitted {
            process::Submission::Empty => {
                self.runs.clear_prepared(id);
                live.leave();
                let answer = if p.attempt.close(Empty::Pipe).is_ok() {
                    run::RunAnswer::NoRun
                } else {
                    run::RunAnswer::Unknown
                };
                return self.remember(id, answer);
            }
            process::Submission::Complete => true,
            process::Submission::Unknown => false,
        };
        if ok {
            let cap = Duration::from_secs(u64::from(p.hours) * 3600);
            let run_id = p.stop.failed().clone();
            let tree = p.tree;
            let keep = (p.attempt, p._lock, p._settings);
            // The follower takes the stop slot over: until then a stop still reaches the child through it.
            self.runs
                .follow(id, run_id, started_at, ends_by, cap, live, tree, keep);
        } else {
            self.runs.clear_prepared(id);
            drop(p);
            live.leave();
        }
        self.remember(id, writing.done(ok))
    }
    /// Recovery is observation only. No negative answer authorizes a retry.
    pub fn proven(&self, stop: &Occurrence, marker: &Marker) -> Answer<bool> {
        let found = || {
            if !Attempt::occupied(self.program, stop, marker.as_str()) {
                return None;
            }
            let pic = self.picture(stop.conversation()).ok()?;
            let parsed = &pic.transcript.ok()??.parsed;
            let rows =
                delivery::marker_rows(stop.conversation().id().as_str(), marker.as_str(), parsed)?;
            let [row] = rows.as_slice() else { return None };
            let after = u64::try_from(stop.position().index.get()).ok()?;
            (pic.settled
                && row.ordinal > after
                && row.starts_turn
                && parsed.users.iter().any(|u| {
                    u.step_index == Some(row.ordinal)
                        && u.content_complete
                        && u.source.as_deref() == Some("USER_EXPLICIT")
                }))
            .then_some(true)
        };
        Answer::of(found(), "unproven")
    }
}
impl Drop for Cli<'_> {
    fn drop(&mut self) {
        // Only a helper still in the slot has never reached the pipe writer.
        if !thread::panicking()
            && let Some(p) = self.pending.get_mut().take()
        {
            self.runs.clear_prepared(p.id);
            let _ = p.attempt.close(Empty::Discarded);
        }
        self.runs.stop(self.clock.wall());
    }
}

impl Sender for Cli<'_> {
    fn prepare(&self, r: &PrepareRequest<'_>) -> Read<Prepared> {
        let (prepared, p) = self.begin(r, None).map_err(|why| no(why.as_str()))?;
        *self.pending.try_borrow_mut().map_err(|_| no("busy"))? = Some(p);
        Ok(prepared)
    }
    fn drop_prepared(&self, prepared: Prepared) {
        if let Ok(mut slot) = self.pending.try_borrow_mut()
            && let Some(p) = slot.take_if(|p| Some(p.id) == helper_id(&prepared))
        {
            let _ = self.refuse_prepared(p, Empty::Discarded, run::RunAnswer::Refused);
        }
    }
    fn receipt(&self, p: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        // Internal writer's result, never process stdout or an exit status.
        Answer::of(
            (helper_id(p).is_some() && reply.exit.is_none() && reply.bytes == b"accepted")
                .then_some(Receipt::Accepted(None)),
            "no_write_receipt",
        )
    }
}
