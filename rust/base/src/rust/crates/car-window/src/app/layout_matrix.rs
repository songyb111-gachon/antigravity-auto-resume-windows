//! The first layout at each scale, and the save card revisited after a resize.
use super::*;
use car_platform::ui::frame::Bounds;

fn matrix(mut run: impl FnMut(&Layout<'_>, &Skin)) {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    assert_eq!(l10n::LOCALES.len(), 22);
    for &locale in l10n::LOCALES {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        for scale in [1f32, 1.25, 1.5, 1.75, 2.] {
            let room = Room {
                width: (1000. * scale).round_ties_even() as i32,
                height: (618. * scale).round_ties_even() as i32,
                scale,
                flow,
            };
            let layout = Layout {
                locale,
                room,
                measure: crate::page::measure(&setter, room),
                theme: skin.theme(),
                clock: &clock,
                commands: ["Minimize", "Maximize", "Close"].map(String::from),
                dirty: true,
                note: true,
            };
            run(&layout, &skin);
        }
    }
}

#[test]
fn every_page_and_footer_at_five_scales_and_each_catalog() {
    matrix(|layout, skin| {
        for (page, section) in PAGES_AND_SECTIONS {
            let mut shell = built(layout, page, section);
            let context = (layout.locale, layout.room.scale, page, section);
            let light = shell.tree.pixels(shell.light);
            assert!(
                light.w > 0
                    && light.h > 0
                    && light.x >= shell.hero.x
                    && light.right() <= shell.hero.right(),
                "{context:?}"
            );
            if page == "overview" {
                assert!(
                    !shell.tree.page(shell.page).unwrap().extents().overflows(),
                    "{context:?}"
                );
            }
            if page == "settings" {
                let [restore, save] = shell.footer.unwrap();
                let card = shell.tree.pixels(shell.tree.holder(save).unwrap());
                for id in [restore, save] {
                    let rect = shell.tree.pixels(id);
                    assert!(
                        rect.x >= card.x
                            && rect.right() <= card.right()
                            && rect.y >= card.y
                            && rect.bottom() <= card.bottom(),
                        "{context:?}"
                    );
                }
                assert!(
                    card.y >= shell.tree.pixels(shell.page).bottom(),
                    "{context:?}"
                );
            } else {
                assert!(shell.footer.is_none());
            }
            unfold(&mut shell, layout.measure);
            let issues = shell.audit(skin, layout.measure);
            assert!(issues.is_empty(), "{context:?} {issues:?}");
        }
    });
}

#[test]
fn reopen_note_is_measured_for_the_width_that_will_be_painted() {
    matrix(|layout, skin| {
        let mut previous = None;
        for width in [1000., 800., 1200., 1000.] {
            let mut room = layout.room;
            room.width = (width * room.scale).round_ties_even() as i32;
            let l = Layout {
                room,
                commands: layout.commands.clone(),
                ..*layout
            };
            let mut shell = built(&l, "settings", "general");
            let id = shell.footer.unwrap()[0];
            let card = shell.tree.pixels(shell.tree.holder(id).unwrap());
            if width == 1000. {
                assert_eq!(*previous.get_or_insert(card), card);
            }
            unfold(&mut shell, l.measure);
            let issues = shell.audit(skin, l.measure);
            assert!(
                issues.is_empty(),
                "{} {} {width} {issues:?}",
                layout.locale,
                room.scale
            );
        }
    });
}

#[test]
fn every_mounted_rectangle_changes_sides_with_the_reading_direction() {
    assert_eq!(
        Flow::of(l10n::normalize("iw-IL").unwrap()),
        Flow::RightToLeft
    );
    matrix(|layout, _| {
        let rtl = matches!(layout.locale, "ar" | "fa" | "he");
        assert_eq!(layout.room.flow == Flow::RightToLeft, rtl);
        if !rtl {
            return;
        }
        let positions = |page: &str, section: &str, flow, dirty| {
            let room = Room {
                flow,
                ..layout.room
            };
            let l = Layout {
                room,
                dirty,
                note: dirty,
                commands: layout.commands.clone(),
                ..*layout
            };
            let shell = built(&l, page, section);
            let mut positions = Vec::new();
            shell
                .tree
                .walk(|n| positions.push((n.depth, shell.tree.pixels(n.id))));
            positions
        };
        let mut count = 0;
        for (page, section) in PAGES_AND_SECTIONS {
            for dirty in [false, true] {
                let left = positions(page, section, Flow::LeftToRight, dirty);
                let right = positions(page, section, Flow::RightToLeft, dirty);
                assert_eq!(left.len(), right.len());
                for ((depth, a), (other, b)) in left.into_iter().zip(right) {
                    assert_eq!(depth, other);
                    if a.w == 0 && b.w == 0 {
                        continue;
                    }
                    assert_eq!(
                        (a.y, a.w, a.h),
                        (b.y, b.w, b.h),
                        "{page} {section} {a:?} {b:?}"
                    );
                    assert!(
                        (a.x + b.right() - layout.room.width).abs() <= 1,
                        "{} {} {page} {section} {a:?} {b:?}",
                        layout.locale,
                        layout.room.scale
                    );
                    count += 1;
                }
            }
        }
        assert!(count > 1000, "only {count} comparisons");
    });
}

#[test]
fn a_change_of_design_keeps_the_whole_dashboard_in_place() {
    matrix(|layout, _| {
        if layout.locale != "en" {
            return;
        }
        let geometry = |theme: &Theme| {
            let l = Layout {
                theme,
                commands: layout.commands.clone(),
                ..*layout
            };
            let mut all = Vec::new();
            for (page, section) in PAGES_AND_SECTIONS {
                let shell = built(&l, page, section);
                shell
                    .tree
                    .walk(|n| all.push((page, section, n.depth, shell.tree.pixels(n.id))));
            }
            all
        };
        let soft = geometry(layout.theme);
        assert!(soft.len() > 500);
        for design in [Design::Classic, Design::Plain] {
            let other = geometry(&Theme::new(Appearance::Light, design, None));
            assert_eq!(soft.len(), other.len());
            for (a, b) in soft.iter().zip(other) {
                assert_eq!(*a, b, "{design:?}");
            }
        }
    });
}

#[test]
fn an_unnamed_save_is_reported_once_and_a_named_save_is_quiet() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let measure = crate::page::measure(&setter, room);
    let layout = Layout {
        locale: "en",
        room,
        measure,
        theme: skin.theme(),
        clock: &clock,
        commands: ["Minimize", "Maximize", "Close"].map(String::from),
        dirty: true,
        note: false,
    };
    let mut shell = built(&layout, "settings", "general");
    let save = shell.footer.unwrap()[1];
    for (name, want) in [("Save", 0), ("", 1), ("Save", 0)] {
        shell
            .tree
            .change::<Spoken<Button>>(save, |b| b.0.set_text(name));
        let lines = shell.audit(&skin, measure);
        assert_eq!(
            lines
                .iter()
                .filter(|s| s.contains("has no name a screen reader can say"))
                .count(),
            want,
            "{lines:?}"
        );
    }
}
