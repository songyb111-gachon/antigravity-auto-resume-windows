//! Pages join the window as a whole. Exercise both orders of the first reply and the first press.
use super::super::{Action, Scene, Surface};
use super::{ready, with_settings_scene};
use crate::{
    data::{Data, Read, tests::golden},
    drawn::Drawn,
    hero::Hero,
};
use car_platform::ui::window::{Event, Held, Pointer, Press};
use car_ui::{access::Chosen, chrome::Spoken, controls::tab::Tab, tree::Widget};

fn selected(s: &Scene, page: &str) {
    assert!(s.shell.names.contains(&page));
    for (&name, &id) in s.shell.names.iter().zip(&s.shell.tabs) {
        let tab = s.shell.tree.get::<Spoken<Tab>>(id).unwrap();
        assert_eq!(tab.0.is_chosen(), name == page);
        assert_eq!(
            tab.said().chosen,
            Some(if name == page {
                Chosen::Yes
            } else {
                Chosen::No
            })
        );
    }
}

fn switch(surface: &mut Surface<'_>, s: &mut Scene, d: &mut Data, page: &'static str) {
    let i = s.shell.names.iter().position(|&name| name == page).unwrap();
    let at = s.shell.tree.rect(s.shell.tabs[i]).centre();
    let press = Press::Left;
    assert_eq!(
        s.input(
            Event::Pointer(Pointer::Down {
                at,
                press,
                twice: false,
                held: Held::default()
            }),
            &d.page
        ),
        None
    );
    assert_eq!(
        s.input(Event::Pointer(Pointer::Up { at, press }), &d.page),
        Some(Action::Page(page))
    );
    let old = s.shell.page;
    d.show(page, 1);
    surface.rebuild(s, d, Hero::read("en", d, d.now));
    surface.contents(s, d);
    assert!(!s.shell.tree.holds(old));
    selected(s, page);
}

fn fields(s: &Scene) -> Vec<String> {
    s.shell
        .nodes
        .named
        .iter()
        .map(|&(key, id)| {
            let tree = &s.shell.tree;
            let mut item = format!("{key} {:?}", tree.pixels(id));
            tree.walk(|node| {
                if node.id == id
                    && let Some(w) = node.widget
                {
                    item.push_str(&format!(" {:?}", w.said().value));
                }
            });
            item
        })
        .collect()
}

#[test]
fn settings_opens_whole_on_either_side_of_the_reply_and_never_takes_back_a_later_press() {
    let mut direct = vec![];
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        direct = fields(s);
        assert!(direct.len() > 20, "{direct:?}");
        assert!(s.shell.footer.is_some());
    });
    for early in [false, true] {
        with_settings_scene(|surface, s, d| {
            switch(surface, s, d, "overview");
            if early {
                switch(surface, s, d, "settings");
            }
            ready(surface, s, d);
            if !early {
                switch(surface, s, d, "settings");
            }
            assert!(s.shell.footer.is_some());
            assert_eq!(fields(s), direct);
        });
    }
    with_settings_scene(|surface, s, d| {
        switch(surface, s, d, "overview");
        switch(surface, s, d, "settings");
        switch(surface, s, d, "history");
        ready(surface, s, d);
        selected(s, "history");
        assert!(s.shell.footer.is_none());
    });
}

#[test]
fn page_switch_keeps_text_and_presents_the_completed_page_after_hiding() {
    use car_platform::ui::text::{Setting, Style, Weight};
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let line = Setting::line(Style {
            size: 14.,
            weight: Weight::Regular,
        });
        let sample = surface.setter.paragraph("Settings", &line).unwrap();
        s.shell.tree.take_dirty();
        for page in ["overview", "settings"] {
            switch(surface, s, d, page);
            assert!(std::rc::Rc::ptr_eq(
                &sample,
                &surface.setter.paragraph("Settings", &line).unwrap()
            ));
            assert!(s.damage(false));
            assert!(s.damage(true));
            use super::super::{Pace, pace};
            assert_eq!(pace(false, true, &s.clock), Pace::Still);
            assert_eq!(pace(true, true, &s.clock), Pace::Frame);
            let areas = s.shell.tree.take_dirty();
            assert!(!s.damage(true));
            s.shell.tree.change_all(car_ui::tree::Change::Look);
            assert_eq!(areas, s.shell.tree.take_dirty());
            Drawn::of(
                &mut s.shell.tree,
                &surface.skin,
                &surface.setter,
                &s.clock,
                surface.room,
            );
        }
    });
}

#[test]
fn dropdowns_keep_one_field_height_after_font_and_scale_changes() {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        let drawing = Drawing::new().unwrap();
        for (locale, scale) in [("ko", 1.5), ("en", 1.)] {
            surface.setter = Typesetter::new(&drawing, locale, Reading::LeftToRight);
            surface.locale = locale;
            surface.room.scale = scale;
            surface.room.width = (1000. * scale) as i32;
            surface.room.height = (618. * scale) as i32;
            surface.rebuild(s, d, Hero::read(locale, d, d.now));
            surface.contents(s, d);
            let height = car_brand::checkbox::LAYOUT.at("field_height").f() as f32;
            let mut count = 0;
            s.shell.tree.walk(|n| {
                if n.widget.is_some_and(|w| w.combo().is_some()) {
                    count += 1;
                    assert_eq!(
                        s.shell.tree.pixels(n.id).h,
                        (height * scale).round_ties_even() as i32
                    );
                }
            });
            assert!(count > 0);
        }
    });
}

#[test]
fn the_first_visit_has_the_room_and_the_pixels_of_a_return_visit() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.complete(Read::Dashboard, golden("dashboard"), 0);
        d.complete(Read::Statistics, golden("statistics"), 0);
        switch(surface, s, d, "overview");
        for page in [
            "diagnostics",
            "history",
            "pending",
            "settings",
            "statistics",
        ] {
            let mut visit = || {
                switch(surface, s, d, page);
                let at = s.shell.tree.pixels(s.shell.page);
                assert!(at.w > 600 && at.h > 200, "{page} {at:?}");
                let image = Drawn::of(
                    &mut s.shell.tree,
                    &surface.skin,
                    &surface.setter,
                    &s.clock,
                    surface.room,
                );
                switch(surface, s, d, "overview");
                image
            };
            let first = visit();
            assert!(first.changed(&visit()).is_empty(), "{page}");
        }
    });
}

#[test]
fn a_refresh_off_page_only_fills_the_list_when_shown_with_the_new_names_in_order() {
    use car_machine::json;
    use car_surface::wire::Reply;
    use car_ui::list::List;
    let rows = |count, name: &str| {
        (0..count).map(|i|format!(
        r#"{{"interruption_id":"r{i}","name":"{name} {i}","detected_at":{},"state":"waiting_backoff","code":"scheduled"}}"#,1800000000-i
    )).collect::<Vec<_>>().join(",")
    };
    let snapshot = |name: &str| {
        let text = format!(
            r#"{{"ok":true,"status":{{"version":"test"}},"pending":[{}],"history":[{}],"week":{{}}}}"#,
            rows(60, name),
            rows(200, name)
        );
        Ok(Reply::read(json::from_str(&text).unwrap()).unwrap())
    };
    with_settings_scene(|surface, s, d| {
        switch(surface, s, d, "overview");
        for (tick, name) in [(2, "Original"), (3, "Renamed")] {
            d.complete(Read::Dashboard, snapshot(name), tick);
            surface.contents(s, d);
            s.shell
                .tree
                .walk(|node| assert!(s.shell.tree.get::<List>(node.id).is_none()));
            for (page, count) in [("history", 200), ("pending", 60)] {
                switch(surface, s, d, page);
                let tree = &s.shell.tree;
                let mut seen = 0;
                tree.walk(|node| {
                    if let Some(list) = tree.get::<List>(node.id) {
                        seen += 1;
                        assert_eq!(list.rows().len(), count, "{page}");
                        assert_eq!(list.selected().unwrap().key, "r0");
                        for (i, row) in list.rows().iter().enumerate() {
                            assert_eq!(row.key, format!("r{i}"), "{page}");
                            assert!(
                                row.cells.iter().any(|c| c.contains(&format!("{name} {i}"))),
                                "{page} {:?}",
                                row.cells
                            );
                        }
                    }
                });
                assert_eq!(seen, 1);
                switch(surface, s, d, "overview");
            }
        }
    });
}

fn rings(s: &Scene) -> Vec<usize> {
    use car_ui::controls::Control;
    s.shell
        .tabs
        .iter()
        .enumerate()
        .filter_map(|(index, &id)| {
            let tab = s.shell.tree.get::<Spoken<Tab>>(id).unwrap();
            tab.0.touch().shows_ring(&s.clock).then_some(index)
        })
        .collect()
}

fn key(code: u16) -> Event {
    Event::Key(car_platform::ui::window::Key {
        code,
        down: true,
        again: false,
        held: Held::default(),
    })
}

#[test]
fn keyboard_focus_elsewhere_never_lights_a_new_window() {
    use car_ui::controls::By;
    with_settings_scene(|surface, s, d| {
        s.focus_page("settings", By::Keyboard);
        assert_eq!(rings(s).len(), 1);
        s.open_focus(&Default::default(), d);
        assert!(rings(s).is_empty());
        s.focus_page("settings", By::Keyboard);
        // Recreate the shell as on open, without a saved page or explicit focus target.
        s.shell = surface.build(d, &s.clock, &s.hero);
        s.router = Default::default();
        s.open_focus(&Default::default(), d);
        assert!(rings(s).is_empty());
    });
}

#[test]
fn the_keyboard_ring_survives_the_arrow_switch_and_mouse_focus_stays_quiet() {
    use super::super::floating::outside_scene;
    use car_platform::ui::frame::Bounds;
    with_settings_scene(|surface, s, d| {
        switch(surface, s, d, "overview");
        switch(surface, s, d, "pending");
        assert_eq!(s.router.focus, Some(s.shell.tabs[1]));
        assert!(rings(s).is_empty());
        for code in [16, 9] {
            outside_scene(s, &key(code));
            s.input(key(code), &d.page);
            if code == 16 {
                assert!(rings(s).is_empty());
            }
        }
        assert_eq!(rings(s), [2]);
        let at = s.shell.tree.rect(s.shell.page).centre();
        outside_scene(
            s,
            &Event::Pointer(Pointer::Down {
                at,
                press: Press::Right,
                twice: false,
                held: Held::default(),
            }),
        );
        assert!(rings(s).is_empty());
        outside_scene(s, &key(37));
        assert_eq!(s.input(key(37), &d.page), Some(Action::Page("pending")));
        assert_eq!(rings(s), [1]);
        outside_scene(s, &key(39));
        assert_eq!(s.input(key(39), &d.page), Some(Action::Page("history")));
        d.show("history", 2);
        surface.rebuild(s, d, Hero::read("en", d, d.now));
        surface.contents(s, d);
        selected(s, "history");
        assert_eq!(rings(s), [2], "the new page lost its keyboard ring");
        let picture = |s: &mut Scene| {
            Drawn::of(
                &mut s.shell.tree,
                &surface.skin,
                &surface.setter,
                &s.clock,
                surface.room,
            )
        };
        let at = s.shell.tree.pixels(s.shell.tabs[2]);
        let shown = picture(s);
        outside_scene(
            s,
            &Event::Menu(Some(s.shell.tree.rect(s.shell.page).centre())),
        );
        assert!(rings(s).is_empty());
        let quiet = picture(s);
        let changed = shown.changed(&quiet);
        assert!(changed.len() > 20);
        assert!(changed.iter().all(|&(x, y)| x >= at.x - 4
            && x < at.right() + 4
            && y >= at.y - 4
            && y < at.bottom() + 4));
        s.focus_page("history", car_ui::controls::By::Pointer);
        assert!(quiet.changed(&picture(s)).is_empty());
    });
}

#[test]
fn first_diagnostics_press_and_complete_reply_cover_every_changed_pixel() {
    with_settings_scene(|surface, s, d| {
        ready(surface, s, d);
        d.complete(Read::Dashboard, golden("dashboard"), 0);
        switch(surface, s, d, "overview");
        let picture = |surface: &Surface<'_>, s: &mut Scene| {
            Drawn::of(
                &mut s.shell.tree,
                &surface.skin,
                &surface.setter,
                &s.clock,
                surface.room,
            )
        };
        assert!(s.shell.nodes.id("compat.title").is_none());
        let mut prior = picture(surface, s);
        s.shell.tree.take_dirty();
        for reply in [false, true] {
            if reply {
                let report = crate::actions::tests::map(
                    r#"{"status":"ok","overall":"COMPATIBLE","engine":{"version":"codex-cli 0.155.0"},"checked_at":100}"#,
                );
                d.results.insert(Read::Compatibility, report);
                surface.contents(s, d);
                let mut written = false;
                s.shell.tree.walk(|n| {
                    written |= n.widget.is_some_and(|w| w.name().contains("0.155.0"));
                });
                assert!(written);
            } else {
                switch(surface, s, d, "diagnostics");
                assert!(s.shell.nodes.id("compat.title").is_some());
            }
            let page = s.shell.tree.pixels(s.shell.page);
            s.shell.tree.settle(&s.clock);
            let damage = s.shell.tree.take_dirty();
            let first = picture(surface, s);
            let changed = prior.changed(&first);
            let on_page = changed
                .iter()
                .filter(|&&(x, y)| {
                    x >= page.x && x < page.x + page.w && y >= page.y && y < page.y + page.h
                })
                .count();
            assert!(
                on_page > if reply { 20 } else { 1000 },
                "{on_page} pixels, reply={reply}"
            );
            for (x, y) in changed {
                assert!(
                    damage.iter().any(|r| {
                        x >= r.x.floor() as i32
                            && x < (r.x + r.w).ceil() as i32
                            && y >= r.y.floor() as i32
                            && y < (r.y + r.h).ceil() as i32
                    }),
                    "missed {x} {y}, reply={reply}"
                );
            }
            assert!(!s.shell.tree.is_stale(surface.room));
            assert!(!s.shell.tree.dirty());
            assert!(first.changed(&picture(surface, s)).is_empty());
            prior = first;
        }
    });
}
