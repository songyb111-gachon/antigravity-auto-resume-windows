//! Install another version: the list and the question before it, and what is said after. The install itself runs in the
//! setup window, which the shell shows over this one. An answer can advance only the particular phase that asked for it.
mod parse;
mod render;
pub(crate) use render::recorded;
mod runner;
#[cfg(test)]
pub(crate) mod tests;
mod words;

use crate::{
    bootstrap::{End, Output, Request, page},
    data::Data,
    display::{Words, yes},
    hero::word,
    page::{Effect, Ended, ResultOf, Setup},
    prompts,
    tools::{Pane, form::*, table::Table},
};
use car_platform::ui::{Drawn, text::Typesetter, window::Cursor};
use car_ui::{
    controls::button::Weight,
    dialog::{self, Choice, Dialog, Prompt},
    layout::{Edges, Measuring, Style},
    list::List,
    paint::Skin,
    theme::Token,
    tree::{Change, Room},
};
use parse::{Catalog, Failure, Outcome, Pick, Release};
use runner::{Installed, Runner};
use std::sync::mpsc::{self, Receiver, TryRecvError};
pub(crate) use words::After;

// The shell owns the Dashboard's lifetime. It consumes a successful
// handover once, after delivering the modal answer, on its own UI thread.
thread_local! {
    static CLOSE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};
}
pub fn take_close() -> bool {
    CLOSE.take()
}

pub(crate) fn open(locale: &str, d: &Data, out: &mut Vec<Effect>) -> Option<Versions> {
    if !d.busy.update() {
        return None;
    }
    let w = Words { locale, data: d };
    let why = if let Some(family) = &d.stuck {
        w.field(
            "diag.inside_app",
            "app",
            car_platform::kernel::app_name(Some(family)),
        )
    } else if let Some(runner) = Installed::here() {
        return Some(Versions::new(locale, Box::new(runner)));
    } else {
        w.s("diag.update_incomplete")
    };
    out.push(prompts::say(locale, "report", why, None));
    None
}

struct Picker {
    frame: Frame,
    table: Table,
    said: Id,
    notes: Id,
    install: Id,
}
impl Picker {
    fn wait(&self, t: &mut Turn<'_>, on: bool) {
        let c = &t.input.clock;
        let tree = &mut t.dialog.tree;
        let rect = tree.rect(self.table.id);
        tree.change::<List>(self.table.id, |l| {
            if on {
                l.wait.owner(c, true);
                l.wait.window = Some(rect);
                l.wait.begin(c);
            } else {
                l.wait.end(c)
            }
            Some(Change::Look)
        });
        t.cursor = Some(if on { Cursor::Wait } else { Cursor::Arrow });
    }
    fn fill(&self, t: &mut Turn<'_>, w: &Words<'_>, answer: Output) -> Option<Catalog> {
        self.wait(t, false);
        let code = match answer.end {
            End::Done(n) => n,
            _ => -1,
        };
        let (catalog, said, notes) = match parse::listing(&answer.printed, code) {
            Ok(cat) => {
                let notes = format!(
                    "{}\r\n{}",
                    w.field("pick.floor", "version", &cat.floor),
                    w.field("pick.advanced_since", "version", &cat.since)
                );
                let rows = cat
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| r.row(w, i))
                    .collect();
                self.frame.setter.set_scale(t.dialog.room.scale);
                let m = crate::page::measure(&self.frame.setter, t.dialog.room);
                self.table
                    .replace(t.dialog, &t.input.clock, m, rows, false, false);
                (Some(cat), String::new(), notes)
            }
            Err(Failure::Unavailable) => (
                None,
                words::unavailable(w, &answer.printed, true),
                String::new(),
            ),
            Err(Failure::Unreadable) => (None, w.s("pick.list_failed"), String::new()),
        };
        set(&mut t.dialog.tree, self.said, &said);
        set(&mut t.dialog.tree, self.notes, &notes);
        self.frame.layout(t.dialog);
        catalog
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Listing,
    Confirm,
    Installing,
    Converted,
    Closed,
}
pub(crate) struct Versions {
    locale: String,
    runner: Box<dyn Runner>,
    phase: Phase,
    /// The list, once it was asked for.
    rx: Option<Receiver<Output>>,
    asked: bool,
    /// The confirmed pick, until the shell takes it.
    request: Option<Request>,
    run: Option<Receiver<(Pick, Output)>>,
    picker: Option<Picker>,
    catalog: Option<Catalog>,
    chosen: Option<usize>,
    preselect: Option<usize>,
    accounts: bool,
    observe: bool,
    before: Option<(String, String)>,
    result: Option<(Pick, Output)>,
    ended: Option<Ended>,
    after: Option<After>,
}
impl Versions {
    fn new(locale: &str, runner: Box<dyn Runner>) -> Self {
        Self {
            locale: locale.into(),
            runner,
            phase: Phase::Listing,
            rx: None,
            asked: false,
            request: None,
            run: None,
            picker: None,
            catalog: None,
            chosen: None,
            preselect: None,
            accounts: false,
            observe: false,
            before: None,
            result: None,
            ended: None,
            after: None,
        }
    }
    fn listing(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        let s = |k| word(&self.locale, k);
        let (mut d, frame) = Frame::new(
            setter,
            m,
            room,
            skin,
            (&s("pick.title"), Some("Maximize")),
            &self.locale,
            (740., 460.),
        )?;
        let table = Table::add(
            &mut d,
            m,
            &self.locale,
            "pick.title",
            &[
                ("pick.col_version", 120),
                ("pick.col_kind", 130),
                ("pick.col_edition", 110),
                ("pick.col_note", 300),
            ],
            false,
        );
        d.tree.change::<List>(table.id, |l| {
            l.within = true;
            None
        });
        d.tree.set_style(
            d.card,
            column()
                .pad(Edges {
                    bottom: 0.,
                    ..Edges::all(8.)
                })
                .grow(1),
        );
        d.tree.set_style(frame.footer, column());
        let said = label(
            &mut d.tree,
            frame.footer,
            &s("pick.asking"),
            Token::Secondary,
        );
        let notes = label(&mut d.tree, frame.footer, "", Token::Secondary);
        let buttons = d
            .tree
            .add(
                frame.footer,
                row().pad(Edges {
                    top: 8.,
                    bottom: 12.,
                    ..Edges::default()
                }),
                None,
            )
            .unwrap();
        d.tree.add(buttons, Style::default().grow(1), None);
        d.cancel = Some(button(
            &mut d.tree,
            buttons,
            &s("action.close"),
            Weight::Plain,
        ));
        let install = button(&mut d.tree, buttons, &s("pick.install"), Weight::Primary);
        d.accept = Some(install);
        enable(
            &mut d.tree,
            install,
            &car_ui::clock::Clock::new(car_ui::clock::Motion::Nothing),
            false,
        );
        frame.ready(&mut d, table.id);
        self.picker = Some(Picker {
            frame,
            table,
            said,
            notes,
            install,
        });
        Ok(d)
    }
    fn selected(&self) -> Option<&Release> {
        self.catalog
            .as_ref()?
            .rows
            .get(self.chosen?)
            .filter(|r| r.offered())
    }
    fn confirm(
        &self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        let data = Data::default();
        let w = Words {
            locale: &self.locale,
            data: &data,
        };
        let offer = self.selected().unwrap();
        let body = offer.confirm(
            &w,
            self.catalog.as_ref().unwrap(),
            self.accounts,
            self.observe,
        );
        let delete = w.s("installer.options.delete_saved_accounts");
        Dialog::with_choice(
            Prompt {
                title: car_brand::names::NAME,
                close: &w.s("action.close"),
                body: &body,
                answer: dialog::Answer::Question {
                    accept: &w.s("action.install"),
                    cancel: &w.s("action.not_now"),
                    weight: Weight::Plain,
                    start_on_cancel: true,
                },
            },
            offer.deletion(self.accounts).then_some(Choice {
                label: &delete,
                checked: false,
                when_checked: &body,
            }),
            setter,
            m,
            room.flow,
            skin,
        )
    }
    fn receive(&mut self) -> Option<Output> {
        match self.rx.as_ref()?.try_recv() {
            Ok(output) => Some(output),
            Err(TryRecvError::Disconnected) => Some(Output::default()),
            Err(TryRecvError::Empty) => None,
        }
    }
    fn choose(&mut self, t: &mut Turn<'_>, output: Option<Output>) {
        let p = self.picker.as_mut().unwrap();
        let w = Words {
            locale: &self.locale,
            data: t.data,
        };
        if let Some(a) = output {
            self.catalog = p.fill(t, &w, a);
        }
        if let Some(i) = self.preselect.take()
            && self.catalog.as_ref().is_some_and(|cat| i < cat.rows.len())
        {
            let at = crate::tools::table::place(t.dialog, p.table.id, &t.input.clock);
            t.dialog.tree.change::<List>(p.table.id, |l| {
                l.perform(
                    at,
                    Some(&car_ui::list::providers::Part::Row(i.to_string())),
                    car_ui::access::Act::Choose,
                );
                Some(Change::Look)
            });
        }
        p.table.input(t);
        if let Some(catalog) = &self.catalog {
            let choice = p
                .table
                .get(t.dialog)
                .selected()
                .and_then(|r| r.key.parse::<usize>().ok());
            if self.chosen != choice {
                self.chosen = choice;
                let r = choice.and_then(|i| catalog.rows.get(i));
                enable(
                    &mut t.dialog.tree,
                    p.install,
                    &t.input.clock,
                    r.is_some_and(Release::offered),
                );
                set(
                    &mut t.dialog.tree,
                    p.said,
                    &r.map(|r| r.meaning(&w)).unwrap_or_default(),
                );
                p.frame.layout(t.dialog);
            }
        }
    }
    fn report(&mut self, ended: Ended, d: &Data, out: &mut Vec<Effect>) {
        let (pick, answer) = self.result.take().unwrap();
        match pick.outcome {
            Outcome::Installed => {
                if ended.dashboard && self.runner.open_dashboard(page(d).as_deref()) {
                    CLOSE.set(true);
                    return;
                }
                self.after = Some(After {
                    before: self.before.take(),
                    version: self.selected().unwrap().package.version.clone(),
                    converted: pick.converted,
                });
            }
            Outcome::Unfinished(_) => out.push(Effect::AfterChange),
            Outcome::Handover => CLOSE.set(true),
            _ => {
                let w = Words {
                    locale: &self.locale,
                    data: d,
                };
                let why = words::failure(&w, &pick, &answer.printed, &answer.errors, &ended.log);
                out.push(prompts::say(&self.locale, "report", why, None));
                out.push(Effect::AfterChange);
            }
        }
    }
    /// The setup window has closed.
    fn installed(&mut self, answer: ResultOf, d: &Data, out: &mut Vec<Effect>) {
        let ResultOf::Setup(ended) = answer else {
            // It was held back, or could not be shown, so nothing was started.
            let why = answer.not_opened(&self.locale);
            out.push(prompts::say(&self.locale, "report", why, None));
            return;
        };
        if ended.taken {
            return;
        }
        self.result = self.run.take().and_then(|run| run.try_recv().ok());
        match &self.result {
            Some((pick, _))
                if pick.outcome == Outcome::Installed
                    && pick.converted.is_some()
                    && ended.dashboard
                    && self.runner.has_dashboard() =>
            {
                self.ended = Some(ended);
                self.phase = Phase::Converted;
            }
            Some(_) => self.report(ended, d, out),
            None if ended.code == Some(car_installer::NOT_STARTED) => {
                out.push(prompts::say(
                    &self.locale,
                    "report",
                    word(&self.locale, "installer.done.not_started"),
                    None,
                ));
            }
            None => {
                out.push(prompts::say(
                    &self.locale,
                    "report",
                    word(&self.locale, "diag.update_running"),
                    None,
                ));
                out.push(Effect::AfterChange);
            }
        }
    }
}
/// What the bootstrap's run came to, held to the release that was confirmed.
fn judge(output: &Output, expected: &parse::Package) -> Pick {
    let ended = |outcome, code| Pick {
        outcome,
        code,
        converted: None,
    };
    match output.end {
        End::Done(code) => parse::pick(&output.printed, code, expected),
        End::Running => ended(Outcome::Running, car_installer::STILL_RUNNING),
        End::Incomplete => ended(Outcome::Incomplete, car_installer::NOT_STARTED),
        End::Failed => ended(Outcome::Failed, car_installer::NOT_STARTED),
    }
}

impl Pane for Versions {
    fn installation(&self) -> crate::page::Installation {
        use crate::page::Installation::*;
        match self.phase {
            Phase::Installing => Running,
            _ => Idle,
        }
    }
    fn build(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        match self.phase {
            Phase::Listing => self.listing(setter, m, room, skin),
            Phase::Confirm => self.confirm(setter, m, room, skin),
            Phase::Converted => {
                let data = Data::default();
                let w = Words {
                    locale: &self.locale,
                    data: &data,
                };
                let counts = self.result.as_ref().unwrap().0.converted.unwrap();
                Dialog::build(
                    Prompt {
                        title: car_brand::names::NAME,
                        close: &w.s("action.close"),
                        body: &words::conversion(&w, counts, true),
                        answer: dialog::Answer::Notice,
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )
            }
            // The setup window is the shell's to build.
            Phase::Installing | Phase::Closed => unreachable!(),
        }
    }
    fn turn(&mut self, t: &mut Turn<'_>) {
        if self.phase != Phase::Listing {
            return;
        }
        if !std::mem::replace(&mut self.asked, true) {
            if let Some(p) = &self.picker {
                p.wait(t, true)
            }
            self.rx = Some(self.runner.listing());
        }
        let output = self.receive();
        if output.is_some() {
            self.rx = None
        }
        self.choose(t, output)
    }
    fn setup(&mut self) -> Option<Setup> {
        let request = self.request.take()?;
        let package = self.selected()?.package.clone();
        let install = self.runner.install(request);
        let (tx, rx) = mpsc::channel();
        self.run = Some(rx);
        Some(Setup::new(
            &self.runner.root(),
            &package.version.clone(),
            car_installer::Edition::named(&package.edition),
            move |window| {
                let output = install(window);
                let pick = judge(&output, &package);
                let code = pick.code;
                let _ = tx.send((pick, output));
                code
            },
        ))
    }
    fn finish(&mut self, answer: ResultOf, d: &Data, out: &mut Vec<Effect>) {
        self.rx = None;
        self.picker = None;
        let phase = std::mem::replace(&mut self.phase, Phase::Closed);
        if phase == Phase::Installing {
            return self.installed(answer, d, out);
        }
        let ResultOf::Dialog(action, checked) = answer else {
            return;
        };
        let accepted = action == dialog::Outcome::Accept;
        match phase {
            Phase::Listing if accepted && self.selected().is_some() => {
                self.accounts = self
                    .selected()
                    .is_some_and(|r| r.has("edition") && r.package.edition == "standard")
                    && self.runner.accounts();
                self.observe = d
                    .dashboard_status()
                    .is_some_and(|s| yes(s.as_map(), "observe_only"));
                self.phase = Phase::Confirm;
            }
            Phase::Confirm if accepted && d.busy.update() && d.stuck.is_none() => {
                let Some(flags) = self
                    .selected()
                    .and_then(|r| r.flags(self.accounts && checked == Some(true)))
                else {
                    return;
                };
                self.before = d
                    .dashboard_status()
                    .and_then(|s| words::watcher(s.as_map()));
                self.request = Some(Request {
                    expected: None,
                    flags,
                    page: page(d),
                });
                self.phase = Phase::Installing;
            }
            Phase::Converted => {
                let ended = self.ended.take().unwrap_or_default();
                self.report(ended, d, out)
            }
            _ => {}
        }
    }
    fn after(&mut self) -> Option<After> {
        self.after.take()
    }
    fn reopen(&self) -> bool {
        self.phase != Phase::Closed
    }
}
