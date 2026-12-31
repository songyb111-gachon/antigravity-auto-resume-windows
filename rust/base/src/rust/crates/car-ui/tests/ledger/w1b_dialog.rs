//! W1b, the ring a dialog opens with.

use car_platform::ui::{
    Drawing,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    controls::{By, button::Weight},
    dialog::{Answer, Dialog, Prompt},
    layout::{Flow, Measuring},
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme, Token},
    tree::Paint,
};

use super::w1b::has_colour;

#[test]
fn dialog_starts_with_focus_ring_hidden_until_keyboard_navigation() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let skin = Skin::new(&drawing, theme);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.0,
    };
    let mut dlg = Dialog::build(
        Prompt {
            title: "Clear history?",
            close: "Close",
            body: "Removes recorded recovery attempts.",
            answer: Answer::Question {
                accept: "Clear",
                cancel: "Cancel",
                weight: Weight::Danger,
                start_on_cancel: true,
            },
        },
        &setter,
        m,
        Flow::LeftToRight,
        &skin,
    )
    .unwrap();

    // Initial activation focuses the button without showing a focus ring (By::Pointer -> Focus::Quiet).
    let clock = Clock::new(Motion::Nothing);
    let focused = dlg.focus.expect("dialog starts with a focused button");
    let cancel = dlg.cancel.unwrap();
    let accept = dlg.accept.unwrap();
    assert_eq!(focused, cancel);
    dlg.activation(&clock, true);

    let paint_dialog = |d: &mut Dialog| -> Vec<u8> {
        let mut bmp = Bitmap::new(
            &drawing,
            d.room.width as u32,
            d.room.height as u32,
            1.0,
            Ground::Opaque,
        )
        .unwrap();
        let whole = d.tree.rect(d.tree.root());
        bmp.draw(|painter| {
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: &clock,
                flow: Flow::LeftToRight,
                text: TextSize::default(),
                ground: skin.colour(Token::Canvas),
            };
            d.tree.paint(&with, whole);
        })
        .unwrap();
        bmp.pixels().unwrap()
    };

    let focus_colour = skin.colour(Token::Focus);
    let initial_px = paint_dialog(&mut dlg);
    assert!(
        !has_colour(&initial_px, focus_colour),
        "dialog must start with focus rings hidden after activation"
    );

    // Moving focus with the keyboard reveals the focus ring.
    dlg.focus(&clock, accept, By::Keyboard);
    let tabbed_px = paint_dialog(&mut dlg);
    assert!(
        has_colour(&tabbed_px, focus_colour),
        "keyboard focus must reveal the focus ring"
    );
}
