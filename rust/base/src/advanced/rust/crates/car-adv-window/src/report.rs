//! The bridge owns jobs. A send has to repeat exactly the writes the person saw.
use crate::{
    frame::*,
    keep_on::button,
    model::*,
    options::{edit, named, row},
    page::Features,
};
use car_machine::json::{Map, Value};
use car_platform::ui::desktop::{Native, Picked};
use car_ui::{
    edit::{Editor, Field, Kind, TextField},
    layout::Style,
    theme::Token,
    tree::NodeId,
};
use car_window::{
    display::{text, yes},
    page::{Ask, Effect, Key, ResultOf, View},
};
const ID: &str = "compat_report";
#[derive(Default)]
pub struct Report {
    pub built: Option<Map>,
    pub checked: Option<Map>,
    pub last: Option<Map>,
    job: Option<(Key, String)>,
    polling: bool,
    next: f64,
    told: String,
    save: Option<String>,
}
impl Report {
    #[cfg(test)]
    pub fn report_started_for_audit(&mut self, k: &str) {
        self.job = Some((if k == "send" { "send" } else { "check" }, "audit".into()));
    }
    fn doing(&self, kind: Key) -> bool {
        self.job.as_ref().is_some_and(|(k, _)| *k == kind)
    }
}
fn readonly(v: &mut View<'_>, p: NodeId, c: &Catalog, k: Key, value: &str) {
    let mut e = Editor::new(Field::new(Kind::Log, c.w(k)));
    e.load(value);
    let h = if k == "report.file" { 220. } else { 36. };
    let id = put(v, p, Style::default().least(0., h), e);
    named(v, k, id)
}
impl Catalog {
    pub fn report_error(&self, m: &Map) -> String {
        if m.is_empty() {
            return self.w("refused.unavailable");
        }
        let s = self.w(&format!("report.refused.{}", get(m, "refusal")));
        if s.is_empty() { self.refusal(m) } else { s }
    }
    fn writes(&self, v: &mut View<'_>, p: NodeId, m: &Map, key: &str) {
        for write in maps(m, key) {
            let name = get(write, "name");
            let s = self.fill(&format!("report.w.{}", get(write, "kind")), "name", name);
            line(
                v,
                p,
                format!("• {}", if s.is_empty() { name } else { &s }),
                Token::Ink,
            )
        }
    }
    fn ending(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        caption(v, p, self.w("report.last"));
        match get(m, "status") {
            "sent" => {
                line(
                    v,
                    p,
                    self.w(if yes(m, "already") {
                        "report.already"
                    } else {
                        "report.sent"
                    }),
                    Token::Ink,
                );
                readonly(v, p, self, "report.sent", get(m, "url"));
                line(v, p, self.w("report.after"), Token::Secondary)
            }
            "partial" => {
                line(v, p, self.w("report.partial"), Token::Accent);
                self.writes(v, p, m, "written");
                line(v, p, self.report_error(m), Token::Secondary);
                line(v, p, self.w("report.again"), Token::Secondary)
            }
            "refused" => line(v, p, self.report_error(m), Token::Accent),
            _ => line(v, p, self.w("report.lost"), Token::Accent),
        }
    }
    fn web(&self, v: &mut View<'_>, p: NodeId, m: &Map) {
        let key = match get(m, "why") {
            "no_gh" => "no_gh",
            "gh_signed_out" => "gh_signed_out",
            _ => "gh_other_login",
        };
        line(
            v,
            p,
            self.fill(
                &format!("report.web.{key}"),
                "name",
                text(m, "who").unwrap_or("-"),
            ),
            Token::Accent,
        );
        caption(v, p, self.fill("report.web.intro", "name", get(m, "login")));
        for (i, (key, field)) in [
            ("report.web.1", "project_page"),
            ("report.web.2", "branch"),
            ("report.web.3", "target"),
            ("report.web.4", ""),
        ]
        .into_iter()
        .enumerate()
        {
            line(v, p, format!("{}. {}", i + 1, self.w(key)), Token::Ink);
            if !field.is_empty() {
                readonly(v, p, self, key, get(m, field))
            }
        }
    }
}
impl Features {
    fn checked(&self) -> Option<&Map> {
        self.report
            .checked
            .as_ref()
            .filter(|m| get(m, "status") == "checked")
    }
    pub fn send_ready(&self) -> bool {
        self.c.open == ID
            && self.c.row().is_some_and(|m| get(m, "state") == "armed")
            && self.report.built.is_some()
            && self.report.job.is_none()
            && self.checked().is_some()
            && self.fields.value("report.word") == "send"
    }
    pub fn report_card(&self, v: &mut View<'_>, parent: NodeId, m: &Map) {
        let c = &self.c;
        let r = &self.report;
        if c.open != ID || (!standing(m) && r.last.is_none()) {
            return;
        }
        let p = card(v, parent, c.w("report.title"));
        v.nodes.name("report.card", p);
        let armed = get(m, "state") == "armed";
        let free = r.job.is_none();
        if standing(m) {
            line(v, p, c.w("report.intro"), Token::Secondary);
            if !armed {
                line(v, p, c.w("report.watched"), Token::Accent)
            }
            let title = c.w("report.login");
            let pair = row(v, p, &title);
            edit(
                v,
                pair,
                "report.login",
                self.fields
                    .field("report.login", &title, Kind::Line, 64, ""),
                280.,
            );
            button(v, p, "report.write", &c.w("report.write"), free);
            if r.doing("build") {
                line(v, p, c.w("report.writing"), Token::Secondary)
            }
            if !r.told.is_empty() {
                line(v, p, r.told.clone(), Token::Accent)
            }
            if let Some(b) = &r.built {
                for (k, field) in [
                    ("version", "codex_version"),
                    ("records", "records"),
                    ("verdict", "verdict"),
                    ("size", "bytes"),
                ] {
                    let value = if matches!(k, "size" | "records") {
                        int(b, field).to_string()
                    } else {
                        text(b, field).unwrap_or("-").to_owned()
                    };
                    fact(v, p, c.w(&format!("report.{k}")), value)
                }
                caption(v, p, c.w("report.sha256"));
                readonly(v, p, c, "report.sha256", get(b, "sha256"));
                line(v, p, c.w("report.left_out"), Token::Secondary);
                caption(v, p, c.w("report.file"));
                readonly(v, p, c, "report.file", get(b, "text"));
                button(v, p, "report.save", &c.w("report.save"), true);
                if armed {
                    button(v, p, "report.check", &c.w("report.check"), free);
                    if r.doing("check") {
                        line(v, p, c.w("report.checking"), Token::Secondary)
                    }
                    if let Some(check) = self.checked() {
                        if yes(check, "interrupted") {
                            line(v, p, c.w("report.interrupted"), Token::Accent)
                        }
                        caption(v, p, c.w("report.gh"));
                        readonly(v, p, c, "report.gh", get(check, "gh"));
                        fact(
                            v,
                            p,
                            c.w("report.signed_in"),
                            text(check, "who").unwrap_or("-").to_string(),
                        );
                        caption(v, p, c.fill("report.writes", "name", get(check, "who")));
                        c.writes(v, p, check, "writes");
                        line(v, p, c.w("report.type"), Token::Secondary);
                        let pair = row(v, p, &c.w("report.send"));
                        edit(
                            v,
                            pair,
                            "report.word",
                            self.fields.field(
                                "report.word",
                                &c.w("report.type"),
                                Kind::Line,
                                64,
                                "",
                            ),
                            280.,
                        );
                        button(v, p, "report.send", &c.w("report.send"), true);
                        if let Some(id) = v.nodes.id("report.send") {
                            v.enable(id, self.send_ready())
                        }
                    } else if let Some(web) =
                        r.checked.as_ref().filter(|m| get(m, "status") == "web")
                    {
                        c.web(v, p, web)
                    }
                    if r.doing("send") {
                        line(v, p, c.w("report.sending"), Token::Accent)
                    }
                }
            }
        }
        if let Some(last) = &r.last {
            c.ending(v, p, last)
        }
    }
    pub fn report_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let Some(m) = self.c.row() else { return };
        if self.c.open != ID || !standing(m) {
            return;
        }
        if k == "report.write" && self.report.job.is_none() {
            self.report.told.clear();
            self.act(
                "advanced-report-build",
                fields([("login", self.fields.value("report.login").trim().into())]),
                out,
            );
            return;
        }
        let Some(b) = &self.report.built else { return };
        let sha = get(b, "sha256");
        if k == "report.save" {
            self.report.save = Some(sha.into());
            out.push(Effect::Ask(
                "report.save",
                Ask::Windows(Native::File {
                    title: self.c.w(k),
                    save_as: Some(
                        text(b, "file_name")
                            .unwrap_or(car_brand::names::COMPAT_EXPORT)
                            .into(),
                    ),
                    folder: false,
                }),
            ));
        } else if k == "report.check" && self.report.job.is_none() && get(m, "state") == "armed" {
            self.report.told.clear();
            self.act(
                "advanced-report-check",
                fields([("sha256", sha.into())]),
                out,
            );
        } else if k == "report.send"
            && self.send_ready()
            && let Some(writes @ Value::Array(_)) =
                self.checked().and_then(|m| m.get("writes")).cloned()
        {
            self.report.told.clear();
            self.act(
                "advanced-report-send",
                fields([
                    ("sha256", sha.into()),
                    ("writes", writes),
                    ("word", "send".into()),
                ]),
                out,
            );
        }
    }
    pub fn save_report(&mut self, r: ResultOf, out: &mut Vec<Effect>) {
        if let (Some(sha), ResultOf::Windows(Picked::File(path))) = (self.report.save.take(), r)
            && let Some(path) = path.to_str()
        {
            self.report.told.clear();
            self.act(
                "advanced-report-save",
                fields([("sha256", sha.into()), ("path", path.into())]),
                out,
            )
        }
    }
    pub fn report_started(&mut self, cmd: Key, m: &Map, now: f64) {
        let r = &mut self.report;
        let kind = match cmd {
            "advanced-report-build" => "build",
            "advanced-report-send" => "send",
            "advanced-report-check" => "check",
            _ => {
                r.told = if yes(m, "done") {
                    self.c.w("report.saved")
                } else {
                    self.c.report_error(m)
                };
                return;
            }
        };
        if let Some(job) = text(m, "job").filter(|_| yes(m, "done")) {
            if kind == "send" {
                self.fields.edits.remove("report.word");
            }
            self.hold.set(kind != "build");
            r.job = Some((kind, job.into()));
            r.next = now + 1.;
        } else {
            if kind == "build" || m.contains_key("refusal") {
                r.told = self.c.report_error(m)
            } else {
                r.last = Some(fields([("status", "lost".into())]))
            }
            if kind == "check" {
                r.checked = None
            }
        }
    }
    pub fn poll_report(&mut self, now: f64, out: &mut Vec<Effect>) {
        let r = &mut self.report;
        if let Some((_, job)) = &r.job
            && !r.polling
            && due(now, r.next, 1.)
        {
            r.polling = true;
            r.next = now + 1.;
            out.push(call(
                "advanced-report-job",
                fields([("job", job.clone().into())]),
                false,
            ))
        }
    }
    pub fn report_end(&mut self, m: Map, out: &mut Vec<Effect>) {
        let r = &mut self.report;
        if !std::mem::take(&mut r.polling) {
            return;
        }
        let status = get(&m, "status");
        if matches!(status, "" | "running") {
            return;
        }
        let Some((kind, _)) = r.job.take() else {
            return;
        };
        self.hold.set(false);
        if kind == "build" {
            if status == "built" {
                r.built = Some(m);
                r.checked = None
            } else {
                r.told = if status == "lost" {
                    self.c.w("report.lost")
                } else {
                    self.c.report_error(&m)
                }
            }
        } else if kind == "check" && matches!(status, "checked" | "web") {
            r.checked = Some(m)
        } else {
            r.checked = None;
            r.last = Some(m)
        }
        out.push(Effect::Rebuild)
    }
}
