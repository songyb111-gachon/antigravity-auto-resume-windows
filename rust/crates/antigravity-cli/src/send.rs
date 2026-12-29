use super::*;
use crate::models::{Chosen, check_selected};
use antigravity_io::meter::Reading;
use app_antigravity::{
    cli::run,
    delivery,
    errors::{self, Category, Pool},
    folder,
};
use attempt::{Attempt, Empty};
use serde_json::json;
use std::{
    fs::File,
    io::{Read as _, Write as _},
    thread,
    time::{Duration, Instant},
};

pub(crate) fn model(pic: &Picture, anchor: &Anchor) -> Option<(String, Pool)> {
    let steps = pic.steps.as_ref().ok()?.as_ref()?;
    let err = steps.error.as_ref()?;
    let newest = steps.newest.as_ref()?.index;
    let index = u64::try_from(anchor.index.get()).ok()?;
    let again = errors::classify_error(
        Some(&errors::ErrorRow {
            payload: err.payload.as_deref(),
            step_index: &json!(err.index),
            step_status: &err.status,
            summary_cut_off: false,
            summary_refusal: None,
        }),
        None,
        true,
    );
    let stop = store::Stop {
        step_index: index,
        category: Category::UsageLimit,
        blocked_pool: again.blocked_pool,
        reset_at: again.reset_at,
    };
    let name = store::confirm_stop(&stop, newest, Some(err.index), &again)??;
    Some((name, again.blocked_pool))
}

pub(super) struct Pending {
    id: u64,
    stop: Occurrence,
    target: gate::Target,
    claim: gate::Claim,
    chosen: Option<Chosen>,
    hours: u8,
    reading: Reading,
    at: Time,
    until: Instant,
    tree: job::Tree,
    init: run::Init,
    attempt: Attempt,
    _lock: File,
    _settings: File,
}
fn plan(
    stop: &Occurrence,
    text: &str,
    claim: &gate::Claim,
    target: &gate::Target,
    hours: u8,
    chosen: Option<&Chosen>,
) -> Option<run::Planned> {
    let planned = run::Planned::new(run::Plan {
        conversation: stop.conversation().id().as_str(),
        text,
        claim: Some(claim),
        home_key: stop.conversation().scope().root.as_str(),
        credits_safe: true,
        target: Some(target),
        hours: i64::from(hours),
    })
    .ok()?;
    match chosen {
        Some(c) => planned.with_model(&c.model).ok(),
        None => Some(planned),
    }
}
fn helper(prepared: &Prepared) -> Option<u64> {
    match prepared.act() {
        Act::Write(Write {
            to: Place::Helper(id),
            ..
        }) => Some(*id),
        _ => None,
    }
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
            .ok_or(no("cli_not_prepared"))?;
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
    ) -> Option<(gate::Target, Pool, Check)> {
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
        let require_reset =
            chosen.is_none_or(|c| c.when == app_contract::model::When::DueReturn);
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
        let facts = gate::Facts {
            conversation: id.as_str(),
            live_run: self.has_live_run(),
            same_engine: Some(gate::engine_state(true, self.version) == gate::EngineState::Checked),
            desktop_history: Some(self.collision(id)),
            listed: Some(true),
            holder: store::holder(id.as_str(), self.lock(id)),
            idle: Some(summary.is_idle()),
            credits_safe: gate::credits_safe(None, self.version),
            target: Some(&target),
        };
        if gate::hold(&facts).is_some() {
            return None;
        }
        Some((target, pool, check))
    }
    fn begin(&self, r: &PrepareRequest<'_>, chosen: Option<Chosen>) -> Option<(Prepared, Pending)> {
        let until = Instant::now().checked_add(Duration::from_secs_f64(cli::START_SECONDS))?;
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
        let (target, pool, _) = self.target(stop, marker, chosen.as_ref())?;
        let at = self.now().ok()?;
        if chosen.is_some()
            && (stop.stopped_at().holds(|s| at < *s) || at < stop.identity_at())
        {
            return None;
        }
        let reading = self.program.ask(at, Duration::from_secs(30));
        if !self.allows_choice(chosen.as_ref(), pool, &reading, at)
            || self.target(stop, marker, chosen.as_ref())?.0 != target
        {
            return None;
        }
        let id = u64::from_str_radix(antigravity_io::nonce()?.get(..16)?, 16).ok()?;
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
        let prepared = Prepared::new(r, act, None, None).ok()?;
        let claim = gate::Claim {
            interruption_id: stop.failed().as_str().into(),
            conversation: conversation.into(),
            home_key: self.scope.root.as_str().into(),
            marker: marker.into(),
            blocked_pool: pool,
            ordinal: u64::try_from(stop.position().index.get()).ok()?,
        };
        let hours = self.hours;
        let planned = plan(stop, marker, &claim, &target, hours, chosen.as_ref())?;
        let settings = self.program.state.join(format!("{id:x}.json"));
        let document = gate::settings_document().to_string();
        let mut file = File::create_new(&settings).ok()?;
        file.write_all(document.as_bytes()).ok()?;
        file.sync_all().ok()?;
        drop(file);
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&settings)
            .ok()?;
        let mut saved = String::new();
        std::io::Read::by_ref(&mut file)
            .take(1024)
            .read_to_string(&mut saved)
            .ok()?;
        if !plain(&settings) || saved != document || Instant::now() >= until || !(self.guard)(stop)
        {
            return None;
        }
        let attempt = Attempt::begin(self.program, stop, marker)?;
        let start = || {
            if !(self.guard)(stop) || Instant::now() >= until {
                return Err(Empty::LastLook);
            }
            let (tree, line) = self
                .program
                .launch(&planned, settings.to_str().ok_or(Empty::Start)?, until)
                .ok_or(Empty::Start)?;
            let init = run::read_init(&line).ok_or(Empty::Init)?;
            let matched = planned
                .start(Some(true), Instant::now() < until, true)
                .map_err(|_| Empty::Start)?
                .matches(Some(&init))
                .map_err(|_| Empty::Init)?;
            let (again, _, _) = self
                .target(stop, marker, chosen.as_ref())
                .ok_or(Empty::Recheck)?;
            matched
                .still(
                    Some(&again),
                    self.allows_choice(chosen.as_ref(), pool, &reading, at),
                )
                .map_err(|_| Empty::Recheck)?;
            Ok((tree, init))
        };
        let (tree, init) = match start() {
            Ok(pair) => pair,
            Err(why) => {
                let _ = attempt.close(why);
                return None;
            }
        };
        Some((
            prepared,
            Pending {
                id,
                stop: stop.clone(),
                target,
                claim,
                chosen,
                hours,
                reading,
                at,
                until,
                tree,
                init,
                attempt,
                _lock: lock,
                _settings: file,
            },
        ))
    }
    /// Call under the core's launch guard. Consumes this helper even on a broken pipe.
    pub fn write_once(&self, prepared: &Prepared, body: &[u8]) -> run::RunAnswer {
        let Some(id) = helper(prepared) else {
            return run::RunAnswer::Refused;
        };
        let Some(mut p) = self
            .pending
            .try_borrow_mut()
            .ok()
            .and_then(|mut slot| slot.take_if(|p| p.id == id))
        else {
            return run::RunAnswer::Refused;
        };
        let ready = || {
            if body.len() > 256 * 1024 {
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
            let plan = plan(
                &p.stop,
                &text,
                &p.claim,
                &p.target,
                p.hours,
                p.chosen.as_ref(),
            )?;
            let matched = plan
                .start(Some(true), Instant::now() < p.until, true)
                .ok()?
                .matches(Some(&p.init))
                .ok()?;
            let quota =
                self.allows_choice(p.chosen.as_ref(), p.claim.blocked_pool, &p.reading, p.at);
            let (target, _, check) = self.target(&p.stop, &p.claim.marker, p.chosen.as_ref())?;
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
                    in_time: Instant::now() < p.until,
                })
                .ok()?;
            Some((writing, started_at, ends_by))
        };
        let Some((writing, started_at, ends_by)) = ready() else {
            return if p.attempt.close(Empty::LastLook).is_ok() {
                run::RunAnswer::Refused
            } else {
                run::RunAnswer::Unknown
            };
        };
        let live = crate::run::LiveSlot::enter(self.runs.live_counter());
        let ok = match process::submit(&mut p.tree, writing.line(), p.until) {
            process::Submission::Empty => {
                live.leave();
                return if p.attempt.close(Empty::Pipe).is_ok() {
                    run::RunAnswer::NoRun
                } else {
                    run::RunAnswer::Unknown
                };
            }
            process::Submission::Complete => true,
            process::Submission::Unknown => false,
        };
        if ok {
            let cap = Duration::from_secs(u64::from(p.hours) * 3600);
            let run_id = p.stop.failed().clone();
            let tree = p.tree;
            let keep = (p.attempt, p._lock, p._settings);
            self.runs
                .follow(run_id, started_at, ends_by, cap, live, tree, keep);
        } else {
            drop(p);
            live.leave();
        }
        writing.done(ok)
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
            let _ = p.attempt.close(Empty::Discarded);
        }
        self.runs.stop(self.clock.wall());
    }
}

impl Sender for Cli<'_> {
    fn prepare(&self, r: &PrepareRequest<'_>) -> Read<Prepared> {
        let (prepared, p) = self.begin(r, None).ok_or(no("cli_not_prepared"))?;
        *self.pending.try_borrow_mut().map_err(|_| no("busy"))? = Some(p);
        Ok(prepared)
    }
    fn drop_prepared(&self, prepared: Prepared) {
        if let Ok(mut slot) = self.pending.try_borrow_mut()
            && let Some(p) = slot.take_if(|p| Some(p.id) == helper(&prepared))
        {
            let _ = p.attempt.close(Empty::Discarded);
        }
    }
    fn receipt(&self, p: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        // Internal writer's result, never process stdout or an exit status.
        Answer::of(
            (helper(p).is_some() && reply.exit.is_none() && reply.bytes == b"accepted")
                .then_some(Receipt::Accepted(None)),
            "no_write_receipt",
        )
    }
}
