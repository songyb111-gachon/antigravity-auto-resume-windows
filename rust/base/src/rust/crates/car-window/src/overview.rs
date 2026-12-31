//! DashboardPages.BuildOverview and DashboardActions.TogglePause.
use crate::{
    bridge::Call,
    data::Data,
    display::{object, yes},
    page::{Effect, Message, Page, ResultOf, View, Work},
    prompts,
};
use car_surface::wire::Reply;
use car_ui::dialog::Outcome;

#[path = "overview/cards.rs"]
mod cards;
#[cfg(test)]
#[path = "overview/gaps.rs"]
mod gaps;
#[path = "overview/model.rs"]
mod model;
#[cfg(test)]
#[path = "overview/tests.rs"]
mod tests;

use cards::Parts;
use model::Model;

pub fn create() -> Box<dyn Page> {
    Box::<Overview>::default()
}
#[derive(Default)]
struct Overview {
    locale: String,
    parts: Option<Parts>,
    last: Option<(u64, Option<bool>, bool, bool)>,
    countdown: bool,
}
fn enabled(on: bool) -> Effect {
    let mut call = Call::read("enabled");
    call.argument = format!("{{\"enabled\":{on}}}");
    Effect::Call("enabled", call, Work::Action)
}
impl Page for Overview {
    fn build(&mut self, v: &mut View<'_>) {
        self.locale = v.locale.into();
        self.last = None;
        self.parts = Some(Parts::build(v));
    }
    fn update(&mut self, v: &mut View<'_>) {
        let d = v.data;
        let state = (
            d.snapshot_revision,
            d.enabled,
            d.busy.waiting(),
            d.busy.starting,
        );
        if self.last != Some(state) {
            self.last = Some(state);
            let model = Model::read(v.locale, d);
            self.parts.as_mut().unwrap().write(v, model)
        } else if self.countdown {
            self.parts.as_ref().unwrap().tick(v);
        }
        self.countdown = false;
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        let s = |key| d.word(&self.locale, key);
        match m {
            Message::Tick => self.countdown = true,
            Message::Press("nav.pending") => out.push(Effect::Show("pending")),
            Message::Press("nav.history") => out.push(Effect::Show("history")),
            Message::Press("overview.toggle") if !d.busy.waiting() => match d.enabled {
                Some(true) => out.push(enabled(false)),
                Some(false) => out.push(prompts::say(
                    &self.locale,
                    "resume",
                    s("confirm.resume"),
                    Some(&s("action.resume")),
                )),
                None => out.push(Effect::Call("check", Call::read("status"), Work::Action)),
            },
            Message::Answered("resume", ResultOf::Dialog(Outcome::Accept, _)) => {
                out.push(enabled(true))
            }
            Message::Reply("check", a) => {
                if let Ok(Reply::Ok(m)) = a
                    && let Some(status) = object(&m, "status")
                {
                    let on = yes(status, "enabled");
                    out.push(Effect::Enabled(on));
                    if on {
                        out.push(enabled(false))
                    }
                } else {
                    out.push(prompts::say(
                        &self.locale,
                        "unknown",
                        s("status.unavailable"),
                        None,
                    ))
                }
            }
            Message::Reply("enabled", a) => {
                if let Ok(Reply::Ok(m)) = &a
                    && let Some(car_machine::json::Value::Bool(on)) =
                        object(m, "result").and_then(|r| r.get("enabled"))
                {
                    out.push(Effect::Enabled(*on));
                }
                prompts::report(&self.locale, &a, out);
                out.push(Effect::AfterChange)
            }
            _ => prompts::watcher(&self.locale, &m, d, out),
        }
    }
}
