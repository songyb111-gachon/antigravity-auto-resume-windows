//! DashboardMaintenance. Questions and replies consume their tickets. An update runs in the setup window, which the shell
//! shows over this one, and which asks once more with the verified download's notes.
use crate::{
    bootstrap::{self, Request},
    bridge::{Answer, Call, Mode},
    compat::{Compatibility, Supplements},
    display::{Words, object, text},
    page::{Ask, Effect, Ended, Key, Message, ResultOf, Setup, Work},
    prompts,
};
use car_machine::json::{self, Map, Options, Value};
use car_platform::ui::desktop::{Native, Picked};
use car_surface::wire::Reply;
use car_ui::dialog::Outcome;
use std::sync::mpsc::{Receiver, TryRecvError};

mod answer;
mod dialogs;
#[cfg(test)]
mod gaps;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod update_tests;
mod worker;
use answer::{Repair, Update};
pub(crate) use dialogs::refused;
use dialogs::{question, tell};
use worker::{Event, Job};

fn suggested(w: &Words<'_>) -> String {
    let now = w.data.now;
    let stamp = w.when(now).replace(['-', ':'], "").replace(' ', "-");
    let second = ((now + w.data.still_shift.unwrap_or_default()).floor() as i64).rem_euclid(60);
    format!(
        car_brand::product_text!(diagnostic_name),
        stamp = stamp,
        second = second
    )
}
fn export(path: &std::path::Path, w: &Words<'_>, out: &mut Vec<Effect>) {
    if path.is_file() {
        tell(w, w.s("diag.export_exists"), out);
        return;
    }
    let Some(target) = path
        .to_str()
        .and_then(|p| json::to_string(&Value::from(p), &Options::wire()).ok())
    else {
        tell(w, w.s("action.failed"), out);
        return;
    };
    out.push(Effect::Call(
        "export",
        Call {
            argument: format!(r#"{{"path":{target}}}"#),
            ..Call::read("diagnostics")
        },
        Work::Action,
    ))
}
fn stop(w: &Words<'_>, a: Answer, out: &mut Vec<Effect>) {
    if let Ok(Reply::Ok(m)) = a {
        let key = match object(&m, "result").and_then(|m| text(m, "state")) {
            Some("stopped") => "diag.stop_stopped",
            Some("still-finishing") => "diag.stop_finishing",
            Some("not-running") => "diag.stop_not_running",
            _ => "diag.stop_unknown",
        };
        tell(w, w.s(key), out)
    } else {
        prompts::report(w.locale, &a, out)
    }
    out.push(Effect::AfterChange)
}
type Identity = (Value, Value);
fn identity(m: &Map) -> Option<Identity> {
    let watcher = object(m, "watcher")?;
    let value = |k: &str| {
        watcher
            .get(k)
            .filter(|v| !matches!(v, Value::Null))
            .cloned()
    };
    Some((value("pid")?, value("started_at")?))
}
struct Installing {
    before: Option<Identity>,
    version: String,
    run: std::sync::Arc<crate::page::LastRun<Update>>,
}
impl Installing {
    fn handover(&self, answer: &Answer) -> Key {
        let now = match answer {
            Ok(Reply::Ok(m)) => object(m, "result")
                .or_else(|| object(m, "status"))
                .and_then(identity),
            _ => None,
        };
        if now.is_none() {
            "diag.update_watcher_unknown"
        } else if now == self.before {
            "diag.update_watcher_same"
        } else {
            "diag.update_watcher_restarted"
        }
    }
}
#[derive(Default)]
pub(crate) struct Maintenance {
    pub fact: Option<String>,
    pub checking: bool,
    pub changed: bool,
    asking: Option<Key>,
    worker: Option<Receiver<Event>>,
    launch: Option<worker::Launch>,
    /// Opens the installation's Dashboard on a page; a test's own.
    dashboard: Option<fn(Option<&str>) -> bool>,
    repairing: bool,
    live: Option<Update>,
    offer: Option<Update>,
    installing: Option<Installing>,
    /// The setup window is up, or about to be.
    shown: bool,
}
impl Maintenance {
    pub fn installing(&self) -> bool {
        self.shown
    }
    pub fn working(&self) -> bool {
        self.worker.is_some() || self.live.is_some() || self.shown
    }
    pub fn busy(&self) -> bool {
        self.working() || self.installing.is_some()
    }
    pub fn blocks(&self) -> bool {
        self.busy() || self.asking.is_some()
    }
    fn ask(&mut self, key: Key, body: String, w: &Words<'_>, out: &mut Vec<Effect>) {
        self.asking = Some(key);
        out.push(question(w, key, body))
    }
    fn fact(&mut self, value: String) {
        self.fact = Some(value);
        self.changed = true;
    }
    fn begin(&mut self, job: Job, w: &Words<'_>) {
        self.repairing = job == Job::Repair;
        self.checking = job == Job::Check;
        if self.checking {
            self.fact(w.s("diag.update_asking"))
        }
        self.worker = Some(match self.launch {
            Some(fake) => fake(job),
            None => worker::launch(job, w.data.completed.clone()),
        })
    }
    pub fn receive(
        &mut self,
        m: Message,
        w: &Words<'_>,
        compat: &mut Compatibility,
        reads: &mut Supplements,
        out: &mut Vec<Effect>,
    ) {
        match m {
            Message::Press("action.open_logs") => {
                if let Err(e) = worker::logs() {
                    tell(w, format!("{}\r\n\r\n{e}", w.s("action.failed")), out)
                }
            }
            Message::Press(_) if self.blocks() || w.data.busy.waiting() => {}
            Message::Press("action.export") => {
                self.asking = Some("export");
                out.push(Effect::Ask(
                    "export",
                    Ask::Windows(Native::File {
                        title: String::new(),
                        save_as: Some(suggested(w)),
                        folder: false,
                    }),
                ))
            }
            Message::Press("action.stop_watcher") if !w.data.busy.starting => {
                self.ask("stop", w.s("confirm.stop_watcher"), w, out)
            }
            Message::Press("action.repair") if !refused(w, out) => {
                self.ask("repair", w.s("confirm.repair"), w, out)
            }
            Message::Press("action.check_updates") if w.data.busy.update() => {
                self.begin(Job::Check, w)
            }
            Message::Answered("install", answer) => {
                self.shown = false;
                self.ended(answer, w, compat, reads, out)
            }
            Message::Answered(tag, result) if self.asking == Some(tag) => {
                self.asking = None;
                self.answered(tag, result, w, out)
            }
            Message::Reply("stop", a) => stop(w, a, out),
            Message::Reply("export", a) => {
                if matches!(a, Ok(Reply::Ok(_))) {
                    tell(w, w.s("diag.export_done"), out)
                } else {
                    prompts::report(w.locale, &a, out)
                }
            }
            Message::Reply("live", a) => {
                let view = match &a {
                    Ok(Reply::Ok(m)) => object(m, "compatibility"),
                    _ => None,
                };
                if let Some(result) = self.live.take() {
                    self.finish(result, view, w, compat, reads, out)
                }
            }
            Message::Reply("installed", a) => {
                if let Some(job) = self.installing.take() {
                    tell(
                        w,
                        [
                            w.field("diag.update_done", "version", job.version.as_str()),
                            w.s(job.handover(&a)),
                            w.s("diag.update_reopen"),
                        ]
                        .join("\r\n\r\n"),
                        out,
                    );
                    out.push(Effect::AfterChange)
                }
            }
            Message::Tick | Message::Shown => self.poll(w, compat, reads, out),
            _ => {}
        }
    }
    fn answered(&mut self, key: Key, result: ResultOf, w: &Words<'_>, out: &mut Vec<Effect>) {
        let yes = matches!(result, ResultOf::Dialog(Outcome::Accept, _));
        match key {
            "export" => {
                if let ResultOf::Windows(Picked::File(path)) = result {
                    export(&path, w, out)
                }
            }
            "stop" if yes => out.push(Effect::Call(
                "stop",
                Call::read("stop-watcher"),
                Work::Action,
            )),
            "repair" if yes && !refused(w, out) => self.begin(Job::Repair, w),
            "update" | "preview" => {
                let Some(offer) = self.offer.take() else {
                    return;
                };
                let preview = key == "preview";
                if !yes {
                    if !preview {
                        tell(w, offer.words(w), out)
                    }
                    return;
                }
                if !w.data.busy.update() || refused(w, out) {
                    return;
                }
                let version = if preview {
                    let Some(v) = offer.preview else { return };
                    v
                } else {
                    offer.latest
                };
                let request = Request::update(&version, preview, bootstrap::page(w.data));
                self.install(version, request, w, out)
            }
            _ => {}
        }
    }
    /// InstallUpdate, up to the window: who is watching now, the card, and the run that window's worker takes.
    fn install(&mut self, version: String, request: Request, w: &Words<'_>, out: &mut Vec<Effect>) {
        let Some(root) = bootstrap::home() else {
            return;
        };
        let run = crate::page::LastRun::new();
        self.installing = Some(Installing {
            before: w.data.dashboard_status().and_then(|s| identity(s.as_map())),
            version: version.clone(),
            run: run.clone(),
        });
        self.shown = true;
        self.fact(w.s("diag.update_installing"));
        let locale = w.locale.to_string();
        let to = version.clone();
        let here = root.clone();
        out.push(Effect::Setup(
            "install",
            Setup::new(&root, &version, None, move |window| {
                let result = worker::update(&here, &request, &to, &locale, window);
                let code = result.ending();
                run.complete(result);
                code
            }),
        ))
    }
    /// InstallUpdate, once the window has closed.
    fn ended(
        &mut self,
        answer: ResultOf,
        w: &Words<'_>,
        compat: &mut Compatibility,
        reads: &mut Supplements,
        out: &mut Vec<Effect>,
    ) {
        let Some(job) = &self.installing else { return };
        let ResultOf::Setup(Ended {
            dashboard,
            taken,
            code,
            ..
        }) = answer
        else {
            // Held back or not shown, so nothing was started: the release is still there to install.
            let version = job.version.clone();
            self.installing = None;
            self.fact(w.field("diag.update_available", "version", &version));
            return tell(w, answer.not_opened(w.locale), out);
        };
        // A worker that never started cannot have sent a result. A real
        // result still takes precedence, including a failed bootstrap launch.
        let result = match job.run.take() {
            Some(result) => result,
            None if code == Some(car_installer::NOT_STARTED) => {
                self.installing = None;
                return self.fact(w.s("installer.done.not_started"));
            }
            None => Update::other("running", String::new()),
        };
        // Closed for another installation, which this window answers now.
        if !taken
            && result.outcome == "later"
            && !result.latest.is_empty()
            && result.latest != job.version
        {
            self.installing = None;
            return self.finish(
                Update {
                    outcome: "available",
                    ..result
                },
                None,
                w,
                compat,
                reads,
                out,
            );
        }
        if taken || matches!(result.outcome, "later" | "handover-unfinished") {
            self.installing = None;
            return self.fact(result.fact(w));
        }
        let page = bootstrap::page(w.data);
        if result.outcome == "handover"
            || result.outcome == "installed" && dashboard && self.opened(page.as_deref())
        {
            let version = job.version.clone();
            self.installing = None;
            self.fact(w.field("diag.update_installed", "version", &version));
            return out.push(Effect::Close);
        }
        self.checked(result, w, compat, reads, out)
    }
    fn opened(&self, page: Option<&str>) -> bool {
        match self.dashboard {
            Some(fake) => fake(page),
            None => {
                bootstrap::home().is_some_and(|root| car_installer::dashboard::open(&root, page))
            }
        }
    }
    fn poll(
        &mut self,
        w: &Words<'_>,
        compat: &mut Compatibility,
        reads: &mut Supplements,
        out: &mut Vec<Effect>,
    ) {
        while let Some(rx) = &self.worker {
            let event = match rx.try_recv() {
                Ok(e) => e,
                Err(TryRecvError::Empty) => break,
                Err(_) if self.repairing => Event::Repaired(Repair::new("diag.repair_failed")),
                Err(_) => Event::Checked(Update::other("failed", String::new())),
            };
            match event {
                Event::Repaired(result) => {
                    self.worker = None;
                    self.repairing = false;
                    tell(w, result.words(w), out);
                    out.push(Effect::AfterChange)
                }
                Event::Checked(result) => {
                    self.worker = None;
                    self.checked(result, w, compat, reads, out)
                }
            }
        }
    }
    /// The bootstrap's answer. One that refreshed the compatibility data is read back live before anything is said.
    fn checked(
        &mut self,
        result: Update,
        w: &Words<'_>,
        compat: &mut Compatibility,
        reads: &mut Supplements,
        out: &mut Vec<Effect>,
    ) {
        if car_brand::names::lacks("compatibility")
            || !result
                .compat
                .as_deref()
                .is_some_and(|s| s.starts_with("refreshed "))
        {
            return self.finish(result, None, w, compat, reads, out);
        }
        self.live = Some(result);
        out.push(Effect::Call(
            "live",
            Call {
                argument: r#"{"live":true}"#.into(),
                mode: Mode::Once,
                ..Call::read("compatibility")
            },
            Work::Read,
        ))
    }
    fn finish(
        &mut self,
        result: Update,
        live: Option<&Map>,
        w: &Words<'_>,
        compat: &mut Compatibility,
        reads: &mut Supplements,
        out: &mut Vec<Effect>,
    ) {
        self.checking = false;
        if !car_brand::names::lacks("compatibility")
            && let Some(line) = &result.compat
        {
            compat.after_check(w, line, live);
            reads.reread(w.data, out)
        }
        self.fact(result.fact(w));
        if let Some(job) = &self.installing {
            if result.outcome == "installed" {
                self.fact(w.field("diag.update_installed", "version", &job.version));
                out.push(Effect::Call("installed", Call::read("status"), Work::Read))
            } else {
                // The setup window has said what happened, with its log.
                self.installing = None
            }
        } else if result.outcome == "available" {
            let body = w
                .field("confirm.update", "latest", &result.latest)
                .replace("{current}", &w.embed(&result.current));
            self.offer = Some(result);
            self.ask("update", body, w, out);
        } else if matches!(result.outcome, "current" | "newer-local")
            && let Some(v) = &result.preview
        {
            let body = w.field("confirm.prerelease", "version", v);
            self.offer = Some(result);
            self.ask("preview", body, w, out)
        } else {
            tell(w, result.words(w), out)
        }
    }
}
