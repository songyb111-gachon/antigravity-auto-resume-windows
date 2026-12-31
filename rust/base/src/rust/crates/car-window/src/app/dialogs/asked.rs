//! What a screen reader asks of a part of a dialog, where its page has no answer of its own: done as a key or the pointer
//! would have done it, and the page reads its fields again as after one.
use super::*;
use crate::page::DialogAction;
use car_ui::{
    access::{Act, Focus, Ready},
    controls::number::Number,
    dialog::Dialog,
    edit::Editor,
};
use ui::window::Key as Stroke;

pub(super) enum Done {
    /// Nothing of the dialog's own: the window's to answer.
    No,
    Yes,
    /// These keys, on the part that was asked, for its page to answer.
    Keys(Vec<Stroke>),
}
fn stroke(code: u16, down: bool) -> Stroke {
    Stroke {
        code,
        down,
        again: false,
        held: Default::default(),
    }
}
const SPACE: u16 = 32;
const ESCAPE: u16 = 27;
const F4: u16 = 115;

pub(super) fn act(d: &mut Dialog, clock: &Clock, r: &DialogAction) -> Done {
    let id = r.id;
    if r.act == Act::Focus && r.part.is_none() {
        return Done::No;
    }
    let Some(widget) = d.tree.widget(id) else {
        return Done::No;
    };
    if d.tree.get::<car_ui::list::List>(id).is_some() {
        return Done::No;
    }
    if let Some(combo) = widget.combo() {
        let part = r.part.clone().and_then(crate::page::choice);
        let open = combo.borrow().is_open();
        // The page opens and closes its own list, so that it knows whose the next keys are.
        let keys = match (&r.act, part) {
            (Act::Open, None) if !open => Some(F4),
            (Act::Close, None) if open => Some(ESCAPE),
            _ => None,
        };
        if let Some(code) = keys {
            d.focus(clock, id, By::Keyboard);
            return Done::Keys(vec![stroke(code, true)]);
        }
        combo.borrow_mut().perform(clock, r.act.clone(), part);
        d.tree.mark(id);
        return Done::Yes;
    }
    if d.tree.get::<Editor>(id).is_some() {
        d.tree.change::<Editor>(id, |e| {
            let _ = e.perform(r.act.clone());
            Some(Change::Look)
        });
        return Done::Yes;
    }
    if d.tree.get::<Number>(id).is_some() {
        if let Some(to) = Number::asked(&r.act) {
            d.tree.change::<Number>(id, |n| n.set(to));
        }
        return Done::Yes;
    }
    let said = widget.said();
    let presses = matches!(r.act, Act::Press | Act::Toggle | Act::Choose)
        && r.part.is_none()
        && (said.focus == Focus::Can || said.chosen.is_some())
        && said.ready == Ready::Yes
        && ![d.accept, d.cancel, d.choice, d.maximise, Some(d.close)].contains(&Some(id));
    if !presses {
        return Done::No;
    }
    if d.stops().contains(&id) {
        d.focus(clock, id, By::Keyboard);
    } else {
        // Of a few of which one is chosen, Tab comes to that one alone; the others are reached all the same.
        d.focus = Some(id);
    }
    Done::Keys(vec![stroke(SPACE, true), stroke(SPACE, false)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_ui::{
        controls::{
            button::{Button, Weight},
            number::Bounds,
        },
        dialog::{Answer as Buttons, Prompt, Sizing},
        edit::{Field, Kind as Edit, TextField},
        layout::Style,
        tree::Widget,
    };

    #[test]
    fn a_reader_writes_sets_and_presses_what_a_dialog_holds() {
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let theme = crate::app::measure::preferences().theme;
        let skin = Skin::new(&drawing, theme);
        let room = Room {
            width: 800,
            height: 600,
            scale: 1.,
            flow: Flow::LeftToRight,
        };
        let mut d = Dialog::build(
            Prompt {
                title: "Example",
                close: "Close",
                body: "",
                answer: Buttons::Page {
                    width: 400.,
                    height: 300.,
                    sizing: Sizing::Fixed,
                    maximise: None,
                },
            },
            &setter,
            measure(&setter, room),
            room.flow,
            &skin,
        )
        .unwrap();
        let mut add = |w: Box<dyn Widget>| d.tree.add(d.body, Style::default(), Some(w)).unwrap();
        let words = add(Box::new(Editor::new(Field::new(Edit::Line, "Words"))));
        let bounds = Bounds {
            least: 0,
            most: 99,
            step: 1,
        };
        let number = add(Box::new(Number::new("Number", 1, bounds)));
        let own = add(Box::new(Spoken(Button::new("Find", Weight::Plain))));
        let accept = add(Box::new(Spoken(Button::new("Save", Weight::Primary))));
        d.accept = Some(accept);
        let clock = Clock::new(Motion::Nothing);
        let ask = |d: &mut Dialog, id, act| {
            super::act(
                d,
                &clock,
                &DialogAction {
                    id,
                    act,
                    part: None,
                },
            )
        };
        assert!(matches!(
            ask(&mut d, words, Act::Write("typed".into())),
            Done::Yes
        ));
        assert_eq!(d.tree.get::<Editor>(words).unwrap().value(), "typed");
        assert!(matches!(ask(&mut d, number, Act::Set(7.)), Done::Yes));
        assert_eq!(d.tree.get::<Number>(number).unwrap().now(), 7);
        // What another program is offered on a number is its words (ValuePattern).
        assert!(matches!(
            d.tree.get::<Number>(number).unwrap().said().value,
            car_ui::access::Value::Text(..)
        ));
        let write = Act::Write("12".into());
        assert!(matches!(ask(&mut d, number, write), Done::Yes));
        assert_eq!(d.tree.get::<Number>(number).unwrap().now(), 12);
        let Done::Keys(keys) = ask(&mut d, own, Act::Press) else {
            panic!("a button of the page's own")
        };
        assert_eq!(
            keys.iter().map(|k| (k.code, k.down)).collect::<Vec<_>>(),
            [(SPACE, true), (SPACE, false)]
        );
        assert_eq!(d.focus, Some(own));
        assert!(matches!(ask(&mut d, accept, Act::Press), Done::No));
        assert!(matches!(ask(&mut d, own, Act::Focus), Done::No));
    }
}
