//! Settings-style translation for fields owned by the edition.
use car_platform::ui::{
    clipboard::System,
    window::{Event, Pointer, Press},
};
use car_ui::{
    clock::Clock,
    controls::{self, Input, Key as ButtonKey, number::Number},
    edit::{Clicks, Editor, Reply as EditReply},
    tree::{Change, NodeId as Id, Room, Tree},
};
use std::time::Duration;
pub fn translate(e: &Event) -> Option<Input> {
    Some(match *e {
        Event::Pointer(Pointer::Down {
            at,
            press: Press::Left,
            ..
        }) => Input::Down(at),
        Event::Pointer(Pointer::Moved(at)) => Input::Move(at),
        Event::Pointer(Pointer::Up {
            at,
            press: Press::Left,
        }) => Input::Up(at),
        Event::Pointer(Pointer::Left) => Input::Leave,
        Event::Focus(false) | Event::Uncaptured => Input::Lost,
        Event::Key(k) => {
            let k2 = match k.code {
                13 => ButtonKey::Enter,
                32 => ButtonKey::Space,
                27 => ButtonKey::Escape,
                35 => ButtonKey::End,
                36 => ButtonKey::Home,
                37 => ButtonKey::Left,
                38 => ButtonKey::Up,
                39 => ButtonKey::Right,
                40 => ButtonKey::Down,
                _ => return None,
            };
            if k.down {
                Input::KeyDown(k2)
            } else {
                Input::KeyUp(k2)
            }
        }
        _ => return None,
    })
}
pub fn editor(
    tree: &mut Tree,
    id: Id,
    clock: &Clock,
    room: Room,
    e: &Event,
    input: Option<Input>,
    owner: isize,
) -> bool {
    let clicks = Clicks {
        wheel: car_ui::scroll::Wheel::Lines(3),
        interval: Duration::from_millis(500),
        width: 4.,
        height: 4.,
    };
    let mut taken = false;
    let mut route = |edit: &mut Editor| {
        taken = matches!(
            edit.route(e, clock, &clicks, &mut System(owner)),
            // Menu keys are followed by WM_CONTEXTMENU. Only a real
            // edit should schedule an hourly-limit write here.
            Ok(EditReply::Taken)
        );
        taken.then_some(Change::Look)
    };
    if tree.get::<Editor>(id).is_some() {
        tree.change::<Editor>(id, route);
        return taken;
    }
    if tree.get::<Number>(id).is_none() {
        return false;
    }
    if let Some(i) = input {
        let reply = controls::tell::<Number>(tree, id, clock, room.flow, i);
        if let Some(set) = reply.event {
            tree.change::<Number>(id, |n| n.set(set.0));
            return true;
        }
        if reply.taken || matches!(i, Input::KeyDown(ButtonKey::Down | ButtonKey::Up)) {
            return true;
        }
    }
    if matches!(e, Event::Pointer(Pointer::Wheel { .. })) {
        return false;
    }
    tree.change::<Number>(id, |n| route(n.editor()));
    taken
}
