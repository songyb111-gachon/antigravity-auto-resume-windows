//! Cached listing of `agy models` (`advanced/.../engine/models.py ModelLister`).
//!
//! `fresh(now)` never starts a subprocess. Concurrent `list_models` callers serialize so
//! at most one `agy models` process runs at a time.
use crate::process::Program;
use antigravity_io::{clock::Clock, data::picture::Picture};
use app_antigravity::{
    cli::{gate, run, store},
    errors::{self, Category, Pool},
    models::parse_models,
};
use app_contract::{
    error::{FaultKind, Read, ReadFault},
    evidence::{Anchor, Occurrence},
    traits::{Act, Cause, Place, PrepareRequest, Prepared, Write},
};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

/// Extract and confirm the stop's model and pool from the conversation picture.
pub(crate) fn stop_model(pic: &Picture, anchor: &Anchor) -> Option<(String, Pool)> {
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

pub(crate) fn build_plan(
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

pub(crate) fn helper_id(prepared: &Prepared) -> Option<u64> {
    match prepared.act() {
        Act::Write(Write {
            to: Place::Helper(id),
            ..
        }) => Some(*id),
        _ => None,
    }
}

/// Validated explicit model choice from `prepare_model`, bound to its original stop model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chosen {
    pub(crate) model: String,
    pub(crate) pool: Pool,
    pub(crate) original: String,
    pub(crate) minimum: u8,
    pub(crate) when: app_contract::model::When,
}

/// Check `selected` against `request` using the same rules as `antigravity-io/src/sender.rs::prepare_model`.
pub(crate) fn check_selected(
    r: &PrepareRequest<'_>,
    selected: &app_contract::model::Selected,
) -> Read<Chosen> {
    let choice = selected.choice();
    let unbound = ReadFault::new(FaultKind::Undetermined, "model_unbound");
    let app_contract::model::Target::Named { id, pool, minimum } = &choice.target else {
        return Err(unbound);
    };
    // Only the chosen model goes on a command line. Of the one that is left, its quota has to be known.
    let from = app_antigravity::errors::pool_for_model(Some(&choice.original));
    let to = app_antigravity::models::prefix(id);
    if !matches!(r.cause, Cause::Stop(stop) if stop.anchor() == choice.stop)
        || !selected.requires(&["5h", "weekly"])
        || choice.conversation != r.check.conversation
        || choice.stop != r.check.stop
        || !r
            .check
            .account
            .as_ref()
            .holds(|owner| *owner == &choice.account)
        || !r.check.pool.as_ref().holds(|p| *p == &choice.from)
        || from.as_str() != choice.from.as_str()
        || to.as_str() != pool.as_str()
        || app_antigravity::models::other(from) != Some(to)
    {
        return Err(unbound);
    }
    Ok(Chosen {
        model: id.clone(),
        pool: to,
        original: choice.original.clone(),
        minimum: *minimum,
        when: choice.when.clone(),
    })
}

/// How long a successful `agy models` listing stays fresh (`models.CACHE_SECONDS`).
pub const CACHE_SECONDS: f64 = 600.0;
/// How long to wait before asking `agy models` again after a failure (`models.RETRY_SECONDS`).
pub const RETRY_SECONDS: f64 = 300.0;
/// Hard ceiling on one `agy models` command, matching `agy usage`.
const CAPTURE_LIMIT: Duration = Duration::from_secs(30);

/// A cached model listing and the wall-clock time at which it was taken.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelList {
    pub taken_at: f64,
    pub models: BTreeMap<String, String>,
}

/// Closed reason why no fresh listing is available (`models.ModelLister.fresh`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingProblem {
    Unavailable,
    Stale,
}
impl ListingProblem {
    /// Exact reference word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "listing_unavailable",
            Self::Stale => "listing_stale",
        }
    }
}

#[derive(Default)]
struct CacheState {
    cached: Option<ModelList>,
    failed_at: Option<f64>,
}

/// Caches `agy models` output for 600 s with a 300 s backoff after failure.
pub struct ModelLister<'a> {
    program: &'a Program,
    clock: &'a dyn Clock,
    cache_seconds: f64,
    timeout: Duration,
    state: Mutex<CacheState>,
    refresh: Mutex<()>,
}

impl<'a> ModelLister<'a> {
    pub fn new(program: &'a Program, clock: &'a dyn Clock) -> Self {
        Self {
            program,
            clock,
            cache_seconds: CACHE_SECONDS,
            timeout: CAPTURE_LIMIT,
            state: Mutex::new(CacheState::default()),
            refresh: Mutex::new(()),
        }
    }

    /// Cap the subprocess wait (clamped to at most 30 s).
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout.min(CAPTURE_LIMIT);
        self
    }

    /// Return the cached listing if it is still within `CACHE_SECONDS` and the clock did not go back more than 1 s.
    /// Never starts a subprocess and never waits on a refresh in progress.
    pub fn fresh(&self, now: Option<f64>) -> Result<ModelList, ListingProblem> {
        let at = now.unwrap_or_else(|| self.clock.wall());
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cached) = guard.cached.as_ref() else {
            return Err(ListingProblem::Unavailable);
        };
        if !at.is_finite()
            || at < cached.taken_at - 1.0
            || at - cached.taken_at > self.cache_seconds
        {
            return Err(ListingProblem::Stale);
        }
        Ok(cached.clone())
    }

    /// Return a fresh listing, asking `agy models` only when absent/stale and `refresh` is true.
    /// Two callers arriving together serialize so only one `agy models` process runs.
    pub fn list_models(
        &self,
        now: Option<f64>,
        refresh: bool,
    ) -> Result<ModelList, ListingProblem> {
        let first_at = now.unwrap_or_else(|| self.clock.wall());
        let status = match self.fresh(Some(first_at)) {
            Ok(list) => return Ok(list),
            Err(why) => why,
        };
        if !refresh || !first_at.is_finite() {
            return Err(status);
        }
        let _refresh_guard = self.refresh.lock().unwrap_or_else(|e| e.into_inner());
        let at = now.unwrap_or_else(|| self.clock.wall());
        if !at.is_finite() {
            return Err(status);
        }
        let status = match self.fresh(Some(at)) {
            Ok(list) => return Ok(list),
            Err(why) => why,
        };
        {
            let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(failed) = guard.failed_at
                && (0.0..RETRY_SECONDS).contains(&(at - failed))
            {
                return Err(status);
            }
        }
        let parsed = self
            .program
            .capture(&["models"], self.timeout)
            .ok()
            .and_then(|bytes| parse_models(&bytes));
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match parsed {
            Some(models) => {
                let list = ModelList {
                    taken_at: at,
                    models,
                };
                guard.cached = Some(list.clone());
                guard.failed_at = None;
                Ok(list)
            }
            None => {
                guard.failed_at = Some(at);
                Err(status)
            }
        }
    }

    /// Display name for `model` from the last good listing, or `model` itself.
    pub fn name(&self, model: &str) -> String {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .cached
            .as_ref()
            .and_then(|list| list.models.get(model))
            .cloned()
            .unwrap_or_else(|| model.to_owned())
    }
}
