//! Checkup and Rescan only read. A bad conversation costs one unchecked
//! line and does not prevent the rest of the check.
use antigravity_io::{
    data::{
        Home,
        steps::{Conversation, ErrorStep as Error},
        summaries::Summaries,
        transcript,
    },
    files::Fault,
};
use app_antigravity::{
    listing::Row,
    passed::{
        ErrorStep,
        diagnostics::{diagnostic_turn, evidence},
        window::choose,
    },
    steps::LatestError,
};
use app_contract::ids::{ConversationId, ProductId};
use car_control::parts::shared::reader_clock;
use car_machine::json::{self, Map, Value};
use car_watcher::{
    clock::wall,
    parts::{HomeReader, Unread, Written},
};
use std::path::Path;

pub(crate) struct History(pub String);

fn error(step: &Error, user_index: Option<u64>) -> ErrorStep<'_> {
    ErrorStep {
        step_index: step.index,
        payload: step.payload.as_deref(),
        status: &step.status,
        times: &step.times,
        user_index,
    }
}

fn line(home: &Home, row: &Row, since: f64, before: f64) -> Result<Option<Value>, Fault> {
    let id =
        ConversationId::read(ProductId::Antigravity, &row.conversation).ok_or(Fault::Malformed)?;
    let text = transcript::read(home, &id)?.ok_or(Fault::NotFound)?;
    let steps = Conversation::open(home, &id)?.steps()?;
    let latest = match &steps.latest {
        LatestError::NoError => None,
        LatestError::Found(found) => Some(error(
            steps.error.as_ref().ok_or(Fault::Malformed)?,
            found.user_index,
        )),
        LatestError::Unknown => return Err(Fault::Malformed),
    };
    let row = diagnostic_turn(
        row,
        &text.parsed,
        steps.latest_turn(),
        latest,
        since,
        wall(),
    )
    .ok_or(Fault::Malformed)?;
    if row
        .get("completed_at")
        .and_then(serde_json::Value::as_f64)
        .is_some_and(|at| at >= before)
    {
        return json::from_str(&row.to_string())
            .map(Some)
            .map_err(|_| Fault::Malformed);
    }
    Ok(None)
}

impl History {
    pub fn open(&self) -> Result<Home, Unread> {
        Home::open(Path::new(&self.0)).map_err(|_| Unread::Failed)
    }
    fn rescan(&self, thread: &str, turn: &str) -> Option<&'static str> {
        let home = self.open().ok()?;
        let id = ConversationId::read(ProductId::Antigravity, thread)?;
        let text = transcript::read(&home, &id).ok()??;
        let summary = Summaries::open(&home).ok()?.one(&id).ok()?;
        let row = summary
            .as_ref()
            .and_then(|s| s.row.as_deref())
            .filter(|r| !r.is_subagent());
        // Older steps schemas may still have an ordinary readable transcript.
        let db = Conversation::open(&home, &id).ok();
        let steps = db.as_ref().and_then(|db| db.steps().ok());
        let newest = steps.as_ref().and_then(|steps| match &steps.latest {
            LatestError::Found(found) => Some(error(steps.error.as_ref()?, found.user_index)),
            _ => None,
        });
        let around = app_antigravity::passed::Around {
            conversation: thread,
            transcript: Some(&text.parsed),
            summary: row,
            latest_turn_step: steps.as_ref().and_then(|s| s.latest_turn()),
            allow_subagent: false,
            now: wall(),
        };
        let errors = db.and_then(|db| db.errors().ok());
        Some(evidence(
            turn,
            &around,
            newest,
            errors.iter().flatten().map(|step| error(step, None)),
        ))
    }
}

impl HomeReader for History {
    fn home(&self) -> &str {
        &self.0
    }

    fn written(&self) -> Result<Written, Unread> {
        let at = self
            .open()?
            .index_written()
            .map_err(|_| Unread::Failed)?
            .ok_or(Unread::NotYet)?;
        Ok(Written {
            state_written: None,
            history_written: Some(at),
        })
    }

    fn cloud_tasks(&self) -> Option<i64> {
        None
    }

    fn passed_over(
        &self,
        since: f64,
        before: f64,
        newest: usize,
        deadline: f64,
    ) -> Result<Map, Unread> {
        let home = self.open()?;
        let (all, whole) = Summaries::open(&home)
            .and_then(|db| db.all())
            .map_err(|_| Unread::Failed)?;
        if !whole || deadline.is_nan() {
            return Err(Unread::Failed);
        }
        let rows: Vec<_> = all
            .iter()
            .filter_map(|s| s.row.as_deref())
            .filter(|r| !r.is_subagent())
            .collect();
        let (chosen, more) = choose(&rows, since, before, Some(newest)).ok_or(Unread::Failed)?;
        let mut unreadable = all.iter().filter(|s| s.row.is_none()).count();
        let seen = chosen.len().saturating_add(more).saturating_add(unreadable);
        let mut timed_out = 0usize;
        let mut passed = Vec::new();
        for i in chosen {
            if reader_clock() > deadline {
                timed_out = timed_out.saturating_add(1);
                continue;
            }
            match line(&home, rows.get(i).ok_or(Unread::Failed)?, since, before) {
                Ok(Some(row)) => passed.push(row),
                Ok(None) => (),
                Err(_) => unreadable = unreadable.saturating_add(1),
            }
        }
        Ok(Map::from_iter([
            ("passed".into(), Value::Array(passed)),
            ("seen".into(), (seen as u64).into()),
            ("more".into(), (more as u64).into()),
            (
                "unchecked".into(),
                (timed_out.saturating_add(unreadable) as u64).into(),
            ),
            ("unreadable".into(), (unreadable as u64).into()),
        ]))
    }

    fn rescan_evidence(&self, thread: &str, turn: &str) -> &'static str {
        self.rescan(thread, turn).unwrap_or("unreadable")
    }
}

// The shared check drops the primary folder along with optional extra folders.
// Keep only its time and whether the same scan finished, never a path or an id.
use std::sync::{Arc, OnceLock};

#[derive(Default)]
pub(crate) struct Observation {
    written: OnceLock<f64>,
    complete: OnceLock<bool>,
}

impl crate::Antigravity {
    /// For a single diagnostics command. A later command gets its own observation.
    pub fn observing_history(mut self) -> Self {
        self.report = Some(Arc::default());
        self
    }

    pub fn observed_history(&self) -> (Option<f64>, bool) {
        let written = self
            .report
            .as_ref()
            .and_then(|note| note.written.get())
            .copied();
        let read = self.report.as_ref().and_then(|note| note.complete.get());
        (written, written.is_some() && read == Some(&true))
    }
}

pub(crate) struct Observed(pub History, pub Arc<Observation>);

impl HomeReader for Observed {
    fn home(&self) -> &str {
        self.0.home()
    }

    fn written(&self) -> Result<Written, Unread> {
        let got = self.0.written()?;
        if let Some(at) = got.history_written {
            let _ = self.1.written.set(at);
        }
        Ok(got)
    }

    fn cloud_tasks(&self) -> Option<i64> {
        self.0.cloud_tasks()
    }

    fn passed_over(
        &self,
        since: f64,
        before: f64,
        newest: usize,
        deadline: f64,
    ) -> Result<Map, Unread> {
        let read = self.0.passed_over(since, before, newest, deadline)?;
        let complete = read
            .get("unreadable")
            .is_some_and(|v| !car_machine::pyval::truthy(v));
        let _ = self.1.complete.set(complete);
        Ok(read)
    }

    fn rescan_evidence(&self, thread: &str, turn: &str) -> &'static str {
        self.0.rescan_evidence(thread, turn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Antigravity,
        fixture::{Scratch, facts},
    };
    use car_control::host::{Host, SystemHost};
    use car_watcher::parts::AppParts;
    use std::{fs, sync::Arc};
    const ID: &str = "11111111-1111-4111-8111-111111111111";

    fn scene(tag: &str) -> (Scratch, Box<dyn HomeReader>) {
        let folder = Scratch::new(tag);
        let root = folder.0.to_str().unwrap();
        let product = Antigravity::default();
        let host: Arc<dyn Host> =
            Arc::new(SystemHost::for_app(root, Arc::new(Antigravity::default())));
        let reader = product.home_reader(&host, "", root).ok().unwrap();
        assert_eq!(reader.home(), root);
        assert!(product.source(&host, "", root).is_ok());
        assert!(!folder.0.join(product_names::RELAY_DIR).exists());
        (folder, reader)
    }

    fn db(path: &Path, sql: &str) {
        rusqlite::Connection::open(path)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn recorded(tag: &str) -> (Scratch, Box<dyn HomeReader>) {
        let (folder, reader) = scene(tag);
        let fixture = facts();
        db(
            &folder.0.join("conversation_summaries.db"),
            fixture["sql"].as_str().unwrap(),
        );
        let log = folder
            .0
            .join("brain")
            .join(ID)
            .join(".system_generated/logs");
        fs::create_dir_all(&log).unwrap();
        fs::write(
            log.join("transcript_full.jsonl"),
            fixture["lines"].as_str().unwrap(),
        )
        .unwrap();
        fs::create_dir(folder.0.join("conversations")).unwrap();
        db(
            &folder.0.join(format!("conversations/{ID}.db")),
            fixture["create"].as_str().unwrap(),
        );
        (folder, reader)
    }

    #[test]
    fn index_times() {
        let (folder, reader) = scene("index");
        assert_eq!(reader.written(), Err(Unread::NotYet));
        fs::create_dir(folder.0.join("conversations")).unwrap();
        fs::write(folder.0.join("conversations/example.db"), []).unwrap();
        assert_eq!(reader.written(), Err(Unread::Failed));
        db(
            &folder.0.join("conversation_summaries.db"),
            facts()["sql"].as_str().unwrap(),
        );
        let found = reader.written().unwrap();
        assert_eq!(found.state_written, None);
        assert!(found.history_written.unwrap() > 1_700_000_000.0);
        assert_eq!(reader.cloud_tasks(), None);
    }

    #[test]
    fn latest_and_superseded() {
        let (_folder, reader) = recorded("rescan");
        for (turn, expected) in facts()["evidence"].as_object().unwrap() {
            assert_eq!(reader.rescan_evidence(ID, turn), expected.as_str().unwrap());
        }
        assert_eq!(reader.rescan_evidence("bad", "bad"), "unreadable");
    }

    #[test]
    fn diagnostic_turns() {
        let (folder, reader) = recorded("check");
        let root = reader.home();
        let host: Arc<dyn Host> =
            Arc::new(SystemHost::for_app(root, Arc::new(Antigravity::default())));
        let source = Antigravity::default().source(&host, "", root).ok().unwrap();
        assert_eq!(
            source.project_key(ID).unwrap().as_deref(),
            facts()["project"].as_str()
        );
        let read = |limit, deadline| {
            reader
                .passed_over(1760000000., 1700000000., limit, deadline)
                .unwrap()
        };
        let expected = |key: &str| json::from_str(&facts()[key].to_string()).unwrap();
        assert_eq!(Value::Object(read(10, f64::INFINITY)), expected("done"));
        db(
            &folder.0.join(format!("conversations/{ID}.db")),
            facts()["error"].as_str().unwrap(),
        );
        assert_eq!(Value::Object(read(10, f64::INFINITY)), expected("failed"));
        assert_eq!(read(0, f64::INFINITY)["more"], Value::from(1));
        assert_eq!(read(10, -1.)["unchecked"], Value::from(1));
        db(
            &folder.0.join("conversation_summaries.db"),
            "UPDATE conversation_summaries SET nesting_depth=0, parent_conversation_id=NULL",
        );
        let found = read(10, f64::INFINITY);
        assert_eq!(found["unreadable"], Value::from(1));
        assert_eq!(found["unchecked"], Value::from(1));
        assert!(matches!(&found["passed"], Value::Array(rows) if rows.len()==1));
    }
    #[test]
    fn stop_known_only_to_the_steps_database() {
        let (folder, reader) = recorded("stopped");
        let fixture = facts();
        db(
            &folder.0.join("conversation_summaries.db"),
            fixture["update"].as_str().unwrap(),
        );
        db(
            &folder.0.join(format!("conversations/{ID}.db")),
            fixture["stopped"].as_str().unwrap(),
        );
        let check = reader
            .passed_over(1760000000., 1700000000., 10, f64::INFINITY)
            .unwrap();
        assert_eq!(
            Value::Object(check),
            json::from_str(&fixture["stop"].to_string()).unwrap()
        );
        let turn = fixture["stop"]["passed"][0]["turn_id"].as_str().unwrap();
        assert_eq!(
            reader.rescan_evidence(ID, turn),
            fixture["latest"].as_str().unwrap()
        );
    }
}
