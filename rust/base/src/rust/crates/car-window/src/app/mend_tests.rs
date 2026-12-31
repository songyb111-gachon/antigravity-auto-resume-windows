use super::*;

#[test]
fn mend_reopen_waits_for_editors_and_respects_a_move() {
    for moved in [false, true] {
        with_settings_scene(|surface, s, d| {
            let key = "setting.interface_language";
            assert!(s.shell.nodes.id(key).is_none());
            surface.initial_focus(s, Some(key));
            surface.contents(s, d);
            if moved {
                let save = s.shell.footer.unwrap()[1];
                s.router
                    .focus(&mut s.shell, &s.clock, save, car_ui::controls::By::Keyboard);
            }
            ready(surface, s, d);
            let expected = if moved {
                s.shell.footer.unwrap()[1]
            } else {
                s.shell.nodes.id(key).unwrap()
            };
            assert_eq!(s.router.focus, Some(expected));
        })
    }
}
#[test]
fn mend_power_reply_keeps_language_focus() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let key = "setting.interface_language";
        surface.initial_focus(s, Some(key));
        let old = s.shell.nodes.id(key).unwrap();
        assert_eq!(s.router.focus, Some(old));
        d.complete(
            crate::data::Read::Power,
            crate::data::tests::golden("power-action"),
            0,
        );
        surface.contents(s, d);
        let next = s.shell.nodes.id(key).unwrap();
        assert_eq!(s.router.focus, Some(next));
        assert!(s.shell.tree.holds(next));
    })
}
#[test]
fn mend_hidden_damage_is_one_full_redraw() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        s.shell.tree.take_dirty();
        for _ in 0..1000 {
            s.shell.tree.mark(s.shell.light);
            assert!(s.damage(false));
        }
        let damage = s.shell.tree.take_dirty();
        s.shell.tree.change_all(car_ui::tree::Change::Look);
        assert_eq!(damage, s.shell.tree.take_dirty());
    })
}

#[test]
fn mend_empty_lists_skip_disabled_buttons_in_both_directions() {
    use crate::actions::tests::{data, matrix, mount};
    use car_platform::ui::window::{Event, Held, Key};
    use car_surface::wire::Part;
    use car_ui::controls::By;
    matrix(false, |layout, _, _| {
        for page in ["pending", "history"] {
            let mut d = data(page);
            let snapshot = d.snapshot.as_mut().unwrap();
            snapshot.pending = Part::Got(vec![]);
            snapshot.history = Part::Got(vec![]);
            let mut shell = mount(layout, &d, &mut Default::default());
            let mut router = super::super::Router::default();
            let list = shell.nodes.id("records").unwrap();
            router.focus(&mut shell, layout.clock, list, By::Keyboard);
            for shift in [false, true] {
                router.route(
                    &mut shell,
                    layout.clock,
                    Event::Key(Key {
                        down: true,
                        code: 9,
                        again: false,
                        held: Held {
                            shift,
                            ..Default::default()
                        },
                    }),
                    page,
                );
                if !shift {
                    let id = router.focus.unwrap();
                    assert!(
                        !shell.nodes.buttons.contains(&id),
                        "{page} {:?}",
                        shell.nodes.key(id)
                    );
                } else {
                    assert_eq!(router.focus, Some(list))
                }
            }
        }
    })
}
