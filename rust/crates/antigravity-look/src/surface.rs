use crate::devices::plain;
use antigravity_io::data::{
    Home, git,
    steps::Conversation,
    summaries::{Summaries, Summary},
    transcript,
};
use antigravity_io::{files::Fault, relay::status_in};
use app_antigravity::{
    chat,
    errors::Category,
    listing,
    passed::{self, window},
    task,
    turns::Turns,
};
use app_antigravity::{
    cli::{Loaded, gate, store},
    errors::{self, Pool},
    readiness::desktop_loaded,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub(super) const SINCE: f64 = 946684800.0;
type Counts = BTreeMap<&'static str, u64>;
#[derive(Default)]
struct Report {
    counts: Counts,
    groups: BTreeMap<&'static str, Counts>,

    stops: Vec<(Pool, bool)>,

    nearest: Option<u64>,
}
impl Report {
    fn add(&mut self, key: &'static str, n: u64) {
        let v = self.counts.entry(key).or_default();
        *v = v.saturating_add(n);
    }
    fn bump(&mut self, key: &'static str, word: &'static str) {
        let v = self.groups.entry(key).or_default().entry(word).or_default();
        *v = v.saturating_add(1);
    }
    fn flag(&mut self, key: &'static str, yes: bool) {
        self.bump(key, if yes { "yes" } else { "no" });
    }
    fn finish(mut self, usage: &super::usage::Usage, now: f64, whole: bool, cli: bool) -> Value {
        for (pool, temp) in std::mem::take(&mut self.stops) {
            let (reading, conflicting) = usage.reading(pool, cli || temp);
            if conflicting {
                self.add("disagree", 1);
            }
            match (reading.available, reading.reset_at) {
                (Some(false), Some(t)) if t > now => {
                    self.add("waiting", 1);
                    let seconds = (t - now).ceil() as u64;
                    self.nearest = Some(self.nearest.map_or(seconds, |n| n.min(seconds)));
                }
                (Some(true), _) => self.add("ready", 1),
                _ => self.add("reset_unknown", 1),
            }
        }
        json!({"whole":whole,"counts":self.counts,"by":self.groups,"nearest_seconds":self.nearest})
    }
}

fn history(root: &Path, id: &str) -> [std::path::PathBuf; 2] {
    [
        root.join(format!("conversations/{id}.db")),
        root.join(format!(
            "brain/{id}/.system_generated/logs/transcript_full.jsonl"
        )),
    ]
}

pub fn read(
    usage: &super::usage::Usage,
    root: &Path,
    desktop: Option<&Path>,
    cli: Option<&Path>,
    product: Option<&Path>,
    now: f64,
) -> Value {
    let mut r = Report::default();
    for key in [
        "listed",
        "shown",
        "subagents",
        "hidden",
        "unreadable",
        "running",
        "queued",
        "background",
        "transcripts",
        "ready",
        "waiting",
        "reset_unknown",
        "disagree",
    ] {
        r.add(key, 0)
    }
    let rows = || {
        if !plain(&root.join("conversation_summaries.db")) {
            return Err(Fault::Forbidden);
        }
        let home = Home::inspection(root)?;
        let (rows, whole) = Summaries::open(&home)?.all()?;
        Ok((home, rows, whole))
    };
    let (home, rows, whole) = match rows() {
        Ok(v) => v,
        Err(Fault::Busy) => return json!({"whole":false,"fault":"held_by_another"}),
        Err(_) => return json!({"whole":false,"fault":"list_unreadable"}),
    };
    for s in rows {
        if desktop.is_some()
            && s.row
                .as_deref()
                .is_some_and(|row| !listing::is_shown_for_cli(row, true))
        {
            continue;
        }
        r.add("listed", 1);
        if let Err(reason) = inspect(&mut r, &home, s, desktop, cli, product, now) {
            r.add("unreadable", 1);
            r.bump("fault", reason);
            r.bump("open", reason);
        }
    }
    let activity = if r
        .groups
        .get("fault")
        .is_some_and(|g| g.contains_key("unsafe_history"))
    {
        None
    } else {
        crate::activity::activity(&home, desktop.is_some(), cli.is_some(), product, now)
    };
    let mut result = r.finish(usage, now, whole, desktop.is_some());
    if let Some(map) = result.as_object_mut() {
        map.insert("activity".into(), json!(activity));
    }
    result
}

fn inspect(
    r: &mut Report,
    home: &Home,
    s: Summary,
    desktop: Option<&Path>,
    cli: Option<&Path>,
    product: Option<&Path>,
    now: f64,
) -> Result<(), &'static str> {
    let idle = s.is_idle();
    let continues = antigravity_io::reader::app_continues(&s);
    let row = s.row.ok_or("bad_row")?;
    let id = s.id.as_str();
    if row.is_subagent() {
        r.add("subagents", 1)
    }
    if row.summary.kept_out_of_sight == Some(true) {
        r.add("hidden", 1)
    }
    let [db, text] = history(home.root(), id);
    if !plain(&db) || !plain(&text) {
        return Err("unsafe_history");
    }
    if chat::visible(&row) && (desktop.is_none() || (db.is_file() && text.is_file())) {
        r.add("shown", 1)
    }
    match continues {
        app_contract::error::Answer::Known(v) => r.flag("app_continues", v),
        _ => r.bump("app_continues", "unknown"),
    }
    if row.summary.summary_unreadable {
        return Err("summary_unreadable");
    }
    let running = listing::is_running(&row, now, SINCE);
    r.add("running", u64::from(running));
    r.add(
        "background",
        row.summary.background_task_count.unwrap_or_default(),
    );
    let folder = task::workspace_path(Some(&row));
    r.flag("folder", folder.is_some());
    let head = folder
        .as_deref()
        .filter(|ws| {
            let path = Path::new(ws);
            path.starts_with(home.root())
                && plain(&path.join(".git/HEAD"))
                && path.join(".git").is_dir()
        })
        .map(git::workspace_head_digest);
    r.bump(
        "head",
        match head.as_deref() {
            Some(task::HEAD_NONE) => "no",
            Some(task::HEAD_UNREADABLE) | None => "unknown",
            Some(_) => "yes",
        },
    );
    let db = Conversation::open(home, &s.id).map_err(|e| {
        if e == Fault::Busy {
            "held_by_another"
        } else {
            "database"
        }
    })?;
    let before = db.version().map_err(|_| "database")?;
    let steps = db.steps().map_err(|_| "database")?;
    let queued = db
        .queued_steps(SINCE, row.modified_at())
        .map_err(|_| "queue")?;
    r.add("queued", queued.into());

    let errors = db.errors().map_err(|_| "errors")?;
    let text = transcript::read(home, &s.id)
        .map_err(|_| "transcript")?
        .ok_or("no_transcript")?;
    r.add("transcripts", 1);
    if db.version().ok() != Some(before) || !transcript::is_unchanged(home, &s.id, Some(&text)) {
        return Err("changed_while_read");
    }
    let parsed = text.parsed;
    r.flag("tokens", parsed.token_total.is_some());
    if !parsed.complete {
        return Err("transcript_incomplete");
    }
    let newest = steps.latest_turn();
    let around = passed::Around {
        conversation: id,
        transcript: Some(&parsed),
        summary: Some(&row),
        latest_turn_step: newest,
        allow_subagent: false,
        now,
    };
    let collision =
        desktop.is_some_and(|p| !plain(p) || antigravity_cli::history_present(p, &s.id));
    let elsewhere = cli.is_some_and(|p| {
        if !plain(p) {
            return true;
        }
        let there = antigravity_cli::history_present(p, &s.id);
        let other = if there && history(p, id).iter().all(|p| plain(p)) {
            Home::inspection(p)
                .ok()
                .and_then(|h| transcript::read(&h, &s.id).ok().flatten())
        } else {
            None
        };
        store::owner(
            true,
            there,
            store::went_on_in_desktop(Some(&parsed), other.as_ref().map(|t| &t.parsed)),
        ) != store::Owner::Desktop
    });
    let mut inspected = window::Inspected {
        conversation: id.to_owned(),
        errors: vec![],
        last_turn: None,
    };
    let mut latest = None;
    let users: Vec<_> = steps
        .all
        .iter()
        .filter(|step| step.step_type == 14)
        .map(|step| step.index)
        .collect();
    for e in &errors {
        let user = users
            .get(..users.partition_point(|index| *index < e.index))
            .and_then(|prior| prior.last())
            .copied();
        let step = passed::ErrorStep {
            step_index: e.index,
            status: &e.status,
            payload: e.payload.as_deref(),
            times: &e.times,
            user_index: user,
        };
        if latest.is_none() {
            latest = Some(step)
        }
        let judged = passed::judge(&step, &around).ok_or("judgment")?;
        if !judged.later && !row.is_subagent() && !row.killed.unwrap_or(true) {
            if judged.category == Some(Category::Unknown) {
                r.flag("unknown_tag", judged.unknown_code.is_some())
            }
            if let Ok(record) = &judged.verdict
                && !collision
                && !elsewhere
                && (desktop.is_none()
                    || confirmed(e, record, steps.newest.as_ref().and_then(|x| x.index)))
            {
                let c = &record.classified;
                let pool = c.blocked_pool.as_str();
                r.bump("kind", c.category.map_or("unknown", Category::as_str));
                r.bump("pool", pool);
                r.stops
                    .push((c.blocked_pool, c.category != Some(Category::UsageLimit)));
                r.flag(
                    "progress",
                    task::failed_turn_progress(&parsed, e.index, user).is_some(),
                );
            }
        }
        inspected.errors.push(judged);
    }
    let w = window::Window {
        since: SINCE,
        before: SINCE,
        every_status: false,
        known: &Default::default(),
    };
    for line in window::passed_over(&[Some(inspected)], &w).lines {
        if let Some(why) = line.why {
            r.bump("passed", why.skip.as_str())
        }
    }
    let open = if desktop.is_some() {
        match gate::hold(&gate::Facts {
            conversation: id,
            live_run: false,
            same_engine: None,
            desktop_history: Some(collision),
            listed: Some(true),
            holder: store::Holder::Unknown,
            idle: Some(idle),
            credits_safe: false,
            target: None,
        }) {
            Some(gate::Hold::Engine) => "engine_unknown",
            Some(hold) => loaded(hold.loaded()),
            None => "yes",
        }
    } else if let Some(root) = product.filter(|p| plain(&p.join("relay/heartbeat.json"))) {
        let dir = root.join("relay");
        let beat = status_in(&dir, || now);
        loaded(desktop_loaded(
            &beat,
            beat.identity(),
            Some(idle),
            status_in(&dir, || now).identity(),
            Some(elsewhere),
        ))
    } else {
        "no_relay_folder"
    };
    r.bump("open", open);
    let turn = Turns::read(row, parsed, latest.as_ref(), newest, now).and_then(|t| t.latest());
    use app_antigravity::turns::End;
    r.bump(
        "turns",
        match turn.map(|t| t.status) {
            Some(End::Running) => "running",
            Some(End::Completed) => "completed",
            Some(End::Failed) => "failed",
            Some(End::Interrupted) => "interrupted",
            _ => "unknown",
        },
    );
    Ok(())
}

fn loaded(answer: Loaded) -> &'static str {
    match answer {
        Loaded::Loaded => "yes",
        Loaded::NotLoaded | Loaded::Elsewhere => "no",
        Loaded::Unknown => "loaded_state_unknown",
    }
}

fn confirmed(
    e: &antigravity_io::data::steps::ErrorStep,
    record: &passed::Record,
    newest: Option<u64>,
) -> bool {
    let again = errors::classify_error(
        Some(&errors::ErrorRow {
            payload: e.payload.as_deref(),
            step_index: &json!(e.index),
            step_status: &e.status,
            summary_cut_off: false,
            summary_refusal: None,
        }),
        None,
        true,
    );
    let Some(category) = record.classified.category else {
        return false;
    };
    let stop = store::Stop {
        step_index: record.step_index,
        category,
        blocked_pool: record.classified.blocked_pool,
        reset_at: record.classified.reset_at,
    };
    store::confirm_stop(&stop, newest, Some(e.index), &again).is_some()
}
