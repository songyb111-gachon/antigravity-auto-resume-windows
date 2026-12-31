use super::*;
use car_ui::{
    dialog::{Answer, Dialog, Prompt},
    edit::{Editor, Field, Kind, TextField},
    layout::Style,
    scroll::Wheel,
    theme::{Role, TextSize},
};
#[test]
fn first_hour_wheel_moves_inner_editor_before_parent() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, measure::preferences().theme);
    let room = Room {
        width: 800,
        height: 520,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let m = crate::page::measure(&setter, room);
    let mut d = Dialog::build(
        Prompt {
            title: "Example",
            close: "Close",
            body: "Example",
            answer: Answer::Question {
                accept: "Yes",
                cancel: "No",
                weight: car_ui::controls::button::Weight::Primary,
                start_on_cancel: false,
            },
        },
        &setter,
        m,
        room.flow,
        &skin,
    )
    .unwrap();
    let mut edit = Editor::new(Field::new(Kind::Multi, "edit"));
    edit.load(&"x\n".repeat(100));
    let id = d
        .tree
        .add(
            d.card,
            Style::default().least(0., 100.),
            Some(Box::new(edit)),
        )
        .unwrap();
    d.arrange(&setter, m, d.room, "Example").unwrap();
    let rect = d.tree.rect(id);
    let at = ui::Point::new(rect.x + 4., rect.y + 4.);
    assert_eq!(d.tree.at(at), Some(id));
    d.tree
        .get::<Editor>(id)
        .unwrap()
        .arrange(&setter, Role::Body.style(TextSize::default()), rect)
        .unwrap();
    d.tree.change::<Editor>(id, |e| {
        e.wheel(999., Wheel::Page);
        None
    });
    wheel(
        &mut d,
        &Clock::new(Motion::Nothing),
        at,
        -1.,
        Wheel::Lines(1),
    );
    d.tree.change::<Editor>(id, |e| {
        assert!(e.wheel(1., Wheel::Lines(1)));
        None
    });
}
