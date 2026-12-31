//! SettingsPage.cs FollowEdits: Save has the page's accent only while there is something to save.
use super::*;
use crate::page::{Page, View};
use car_ui::{
    chrome::Spoken,
    controls::button::{Button, Weight},
};
use std::cell::Cell;

thread_local! {
    static EDITED: Cell<bool> = const { Cell::new(false) };
}
struct Edited;
impl Page for Edited {
    fn build(&mut self, _: &mut View<'_>) {}
    fn dirty(&self) -> bool {
        EDITED.get()
    }
}

#[test]
fn save_is_made_at_rest_and_follows_the_unsaved_edits() {
    with_settings_scene(|surface, s, d| {
        surface.book.page(crate::pages::PageSpec {
            name: "edited",
            tab: "",
            create: || Box::new(Edited),
        });
        let theme = surface.skin.theme().clone();
        let look = |s: &super::super::Scene, which: usize| {
            let id = s.shell.footer.unwrap()[which];
            let button = s.shell.tree.get::<Spoken<Button>>(id).unwrap();
            button.0.paints(&theme)
        };
        let of = |weight| Button::new("", weight).paints(&theme);
        assert_ne!(of(Weight::Plain), of(Weight::Primary));
        assert_eq!(look(s, 1), of(Weight::Plain), "made at rest");
        for edited in [true, false, true] {
            EDITED.set(edited);
            surface.contents(s, d);
            let weight = if edited {
                Weight::Primary
            } else {
                Weight::Plain
            };
            assert_eq!(look(s, 1), of(weight), "{edited}");
            assert_eq!(look(s, 0), of(Weight::Plain), "Restore never has it");
        }
        // Built anew in the middle of an edit, it is what it was.
        let hero = s.hero.clone();
        surface.rebuild(s, d, hero);
        assert_eq!(look(s, 1), of(Weight::Primary));
    })
}

#[test]
fn a_window_built_anew_keeps_the_caret_in_its_number() {
    use car_ui::controls::number::Number;
    with_settings_scene(|surface, s, d| {
        d.section = "advanced".into();
        ready(surface, s, d);
        let place = |s: &mut super::super::Scene, to: Option<usize>| {
            let mut found = vec![];
            for &(key, id) in &s.shell.nodes.named {
                s.shell.tree.change::<Number>(id, |n| {
                    if let Some(to) = to {
                        n.editor().select(to, to)
                    }
                    found.push((key, n.editor().selection().caret));
                    None
                });
            }
            found
        };
        let before = place(s, Some(1));
        assert!(!before.is_empty() && before.iter().all(|&(_, at)| at == 1));
        let hero = s.hero.clone();
        surface.rebuild(s, d, hero);
        assert_eq!(place(s, None), before);
    })
}

#[test]
fn first_hour_notice_focus_after_maximize() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let stay = "setting.notices_stay";
        let keys = |s: &super::super::Scene| {
            s.shell
                .nodes
                .named
                .iter()
                .filter(|(k, _)| *k == stay)
                .map(|(_, id)| *id)
                .collect::<Vec<_>>()
        };
        let last = *keys(s).last().unwrap();
        assert!(keys(s).len() > 1);
        s.router
            .focus(&mut s.shell, &s.clock, last, car_ui::controls::By::Keyboard);
        assert_eq!(s.router.focus, Some(last));
        surface.room.width += 300;
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        assert_eq!(s.router.focus, keys(s).last().copied());
    })
}

#[test]
fn second_pass_notice_focus_is_restored_only_once() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let stay = "setting.notices_stay";
        let last = s
            .shell
            .nodes
            .named
            .iter()
            .rev()
            .find(|(k, _)| *k == stay)
            .unwrap()
            .1;
        s.router
            .focus(&mut s.shell, &s.clock, last, car_ui::controls::By::Keyboard);
        surface.rebuild(s, d, s.hero.clone());
        surface.contents(s, d);
        let first = s.shell.nodes.id(stay).unwrap();
        assert_ne!(s.router.focus, Some(first));
        s.shell.nodes.aim(first);
        surface.book.focus = Some(stay);
        surface.contents(s, d);
        assert_eq!(s.router.focus, Some(first));
    })
}
