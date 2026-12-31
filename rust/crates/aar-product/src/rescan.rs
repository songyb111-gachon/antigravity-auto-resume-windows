//! The Dashboard's read-only judgment of one waiting Desktop recovery.
use crate::Antigravity;
use antigravity_io::{
    clock::SystemClock,
    data::Home,
    reader::rescan::{History, projection_current},
};
use app_antigravity::rescan::{
    self, Decision, Evidence, Reason, Record, StepsRead, TranscriptRead,
};
use app_contract::ids::{ConversationId, ProductId};
use car_control::{
    host::{Host, Judge, Raised},
    parts::shared::reader_clock,
};
use car_engine::Engine;
use car_machine::json::{Map, Value};
use car_watcher::{parts::AppParts, reading::engine, rescan::SECONDS};
use std::{path::Path, sync::Arc};

/// One deadline for the whole batch, with an engine that has neither a store nor a backend.
pub struct DesktopJudge {
    host: Arc<dyn Host>,
    desktop: String,
    home: Option<Home>,
    key: Option<String>,
    engine: Option<Engine>,
    now: f64,
    deadline: f64,
}

impl DesktopJudge {
    pub fn new(host: Arc<dyn Host>, desktop: &str, now: f64) -> Self {
        Self::with_seconds(host, desktop, now, SECONDS)
    }

    pub fn with_seconds(host: Arc<dyn Host>, desktop: &str, now: f64, seconds: f64) -> Self {
        let deadline = reader_clock() + seconds;
        let parts = Antigravity::default();
        let path = Path::new(desktop);
        let home = path
            .is_absolute()
            .then(|| Home::inspection(path).ok())
            .flatten();
        let key = home
            .as_ref()
            .and_then(|home| home.root().to_str())
            .and_then(|path| parts.primary_record_keys(path).into_iter().next());
        Self {
            host,
            desktop: desktop.to_owned(),
            home,
            key,
            engine: None,
            now,
            deadline,
        }
    }

    fn decide(&mut self, row: &Map) -> Decision {
        let text = |name| car_machine::pyval::text(row.get(name)?);
        let ordinal = match row.get("ordinal") {
            Some(Value::Int(n)) => n.as_i64(),
            _ => None,
        };
        let markers: Vec<_> = text("marker").into_iter().collect();
        let mut evidence = Evidence {
            record: Record {
                interruption_id: text("interruption_id"),
                conversation: text("thread_id"),
                turn_id: text("turn_id"),
                anchor_step: ordinal,
                markers: &markers,
            },
            home_known: Some(
                text("home_key")
                    .is_some_and(|key| !key.is_empty() && Some(key) == self.key.as_deref()),
            ),
            deadline: Some(self.deadline),
            monotonic: Some(reader_clock()),
            steps: StepsRead::Unreadable,
            transcript: TranscriptRead::Unreadable,
            history_settled: None,
            fresh_throughout: None,
            valid_interruption: None,
        };
        // Let the pure rule validate the record before opening any conversation.
        let first = rescan::judge(&evidence);
        if first != Decision::Unresolved(Reason::Unreadable) {
            return first;
        }
        let Some(home) = &self.home else {
            return Decision::Unresolved(Reason::Unreadable);
        };
        let Some(id) = evidence
            .record
            .conversation
            .and_then(|id| ConversationId::read(ProductId::Antigravity, id))
        else {
            return Decision::Unresolved(Reason::StopStepMissing);
        };
        let history = History::read(home, &id, &SystemClock);
        evidence.steps = history.steps();
        evidence.transcript = history.transcript();
        evidence.history_settled = Some(history.settled());

        // Ask the engine only if the pure rule could recheck a record with both answers true.
        evidence.fresh_throughout = Some(true);
        evidence.valid_interruption = Some(true);
        let possible = rescan::judge(&evidence);
        if possible != Decision::Rechecked {
            return possible;
        }
        evidence.valid_interruption = None;
        evidence.fresh_throughout = Some(false);
        if projection_current(home, &id, &SystemClock) {
            if self.engine.is_none() {
                let source = Antigravity::default().source(&self.host, "", &self.desktop);
                if let (Ok(source), Some(key)) = (source, self.key.as_deref()) {
                    self.engine = Some(engine(&self.host, None, source, self.now, key));
                }
            }
            if let Some(engine) = self.engine.as_mut() {
                // A read-only join has never scanned this stop. Give it the record's exact anchor and proof.
                engine.source.recorded_turns(&mut std::iter::once(row));
                evidence.fresh_throughout = Some(engine.fresh_throughout(id.as_str(), self.now));
                if evidence.fresh_throughout == Some(true) {
                    evidence.valid_interruption = engine.valid_interruption(row).ok();
                }
            }
        }
        rescan::judge(&evidence)
    }
}

impl Judge for DesktopJudge {
    fn judge(&mut self, row: &Map, _kin: &[Map]) -> Result<(Value, Value), Raised> {
        let decision = self.decide(row);
        Ok((
            Value::from(decision.outcome_str()),
            decision.reason_str().map_or(Value::Null, Value::from),
        ))
    }
}
