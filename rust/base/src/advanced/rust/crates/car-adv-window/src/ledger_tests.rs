//! What the tests of the advanced C# window held that had no test here yet (ledger LED7), card by card: each on the page as
//! it is laid out, with no window.
mod accounts;
mod answers;
mod cards;
mod fleet;
mod list_position;
pub(crate) mod window;

use crate::{
    Advanced,
    model::*,
    page::Features,
    tests::{english, map},
};
use car_machine::json::Value;
use car_surface::wire::Reply;
use car_ui::{
    controls::{Ability, Control, button::Button},
    dialog::Outcome,
    edit::{Editor, TextField},
    tree::{Label, Widget},
};
use car_window::{
    data::Data,
    page::{Effect, Key, Message, Page, ResultOf, View},
};

use crate::work_tests::{build_dialog, view};

fn catalog() -> Catalog {
    Catalog {
        words: english(),
        locale: "en".into(),
        ..Default::default()
    }
}
/// The page with one feature of the list open, as `state` stands, and what its card was answered.
fn feature(id: &str, state: &str, cards: &[(Key, &str)]) -> Features {
    let mut f = Features::default();
    f.c = catalog();
    f.c.adopt(map(&format!(
        r#"{{"done":true,"generation":8,"capabilities":[{{"id":"{id}","state":"{state}","stored":"{state}"}}]}}"#
    )));
    for (cmd, raw) in cards {
        f.c.cards.insert(cmd, map(raw));
    }
    f
}
fn send(p: &mut dyn Page, d: &Data, m: Message) -> Vec<Effect> {
    let mut out = vec![];
    p.receive(m, d, &mut out);
    out
}
fn press(f: &mut Features, k: Key) -> Vec<Effect> {
    send(f, &Data::default(), Message::Press(k))
}
fn reply(k: Key, raw: &str) -> Message {
    Message::Reply(k, Ok(Reply::Ok(fields([("result", map(raw).into())]))))
}
fn calls(out: Vec<Effect>) -> Vec<(String, String)> {
    out.into_iter()
        .filter_map(|e| match e {
            Effect::Call(_, c, _) => Some((c.command, c.argument)),
            _ => None,
        })
        .collect()
}
/// What the one question among `out` says.
fn asked(out: Vec<Effect>) -> String {
    let mut asks = out.into_iter().filter(|e| matches!(e, Effect::Ask(..)));
    let d = build_dialog(asks.next().expect("a question"));
    assert!(asks.next().is_none());
    let label = d.tree.get::<Label>(d.body).map(|l| l.name().to_owned());
    label.unwrap_or_else(|| d.tree.get::<Editor>(d.body).unwrap().value().to_owned())
}
/// The press asks `question` first, and what is sent after a yes; after a no, nothing is.
fn agreed(f: &mut Features, k: Key, question: &str) -> (String, String) {
    let answer = |f: &mut Features, outcome| {
        let m = Message::Answered("advanced.confirm", ResultOf::Dialog(outcome, None));
        calls(send(f, &Data::default(), m))
    };
    let out = press(f, k);
    assert_eq!(
        asked(out).replace("\r\n", "\n"),
        question.replace("\r\n", "\n")
    );
    assert!(answer(f, Outcome::Cancel).is_empty());
    press(f, k);
    let mut sent = answer(f, Outcome::Accept);
    assert_eq!(sent.len(), 1, "{sent:?}");
    sent.pop().unwrap()
}
fn call_of(cmd: &str, args: &str) -> (String, String) {
    (cmd.into(), args.into())
}

/// A page as it stands: what it says, in the order it is read, and its buttons.
#[derive(Debug, Default)]
struct Look {
    said: Vec<String>,
    buttons: Vec<(Key, String, Ability)>,
}
impl Look {
    fn of(v: &View<'_>) -> Self {
        let mut look = Self::default();
        v.tree.walk(|n| {
            if let Some(name) = n.widget.map(Widget::name).filter(|s| !s.is_empty()) {
                look.said.push(name.into());
            }
            if let Some(b) = v.tree.get::<car_ui::chrome::Spoken<Button>>(n.id)
                && let Some(key) = v.nodes.key(n.id)
            {
                let ability = b.0.touch().ability();
                look.buttons.push((key, b.0.name().into(), ability));
            }
        });
        look
    }
    fn says(&self, s: &str) -> bool {
        assert!(!s.is_empty());
        self.said.iter().any(|said| said == s)
    }
    fn button(&self, k: Key) -> Option<Ability> {
        self.buttons.iter().find(|b| b.0 == k).map(|b| b.2)
    }
}
fn laid(p: &mut dyn Page, v: &mut View<'_>) {
    p.build(v);
    v.tree.arrange(v.room, v.measure);
    p.update(v);
    v.tree.arrange(v.room, v.measure);
}
fn look(f: &mut Features, d: &Data) -> Look {
    let mut look = Look::default();
    view(d, &Advanced::default(), |v| {
        laid(f, v);
        look = Look::of(v);
    });
    look
}
fn data(raw: &str) -> Data {
    let mut d = Data::default();
    let v = car_machine::json::from_str(raw).unwrap();
    d.snapshot = Some(car_surface::wire::Dashboard::read(v).unwrap());
    d
}
/// The status of a snapshot with what the edition says in it.
fn status(advanced: &str) -> Data {
    data(&format!(
        r#"{{"ok":true,"status":{{"advanced":{advanced}}},"pending":[],"history":[],"week":{{}}}}"#
    ))
}
