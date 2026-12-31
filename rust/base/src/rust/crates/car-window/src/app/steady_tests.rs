//! DashboardData.Steady: the countdown writes a line every second, and the page is laid out only where it needs other room.
use super::*;
use crate::{data::Read, page::Message};
use car_machine::json;
use car_surface::wire::Reply;
use car_ui::tree::Label;

#[test]
fn lifecycle_sizing_rearranges_the_existing_page_and_its_footer() {
    with_settings_scene(|surface, s, _| {
        let r = s.shell.room;
        let page = s.shell.page;
        let save = s.shell.footer.unwrap()[1];
        let close = s.shell.captions[2];
        let bounds =
            |s: &super::super::Scene| [page, save, close].map(|id| s.shell.tree.pixels(id));
        let [p, b, c] = bounds(s);
        for (dx, dy) in [(100, 20), (-50, -30), (0, 0)] {
            s.sizing(&surface.setter, (r.width + dx, r.height + dy));
            let [page, save, close] = bounds(s);
            assert_eq!((page.w, page.h), (p.w + dx, p.h + dy));
            assert_eq!((save.x, save.y), (b.x + dx, b.y + dy));
            assert_eq!(close.x, c.x + dx);
        }
    })
}

/// The Overview with one recovery due in `left` seconds.
fn counting(
    left: f64,
    run: impl FnOnce(&mut super::super::Surface<'_>, &mut super::super::Scene, &mut Data),
) {
    with_settings_scene(|surface, s, d| {
        let status = format!(
            r#"{{"ok":true,"status":{{"version":"0.6.29","enabled":true,"watcher_running":true,"pending":1,"watcher":{{"engine_state":"unknown","last_tick_at":1799999994}}}},"pending":[{{"code":"scheduled","eligible_at":{}}}],"week":{{}},"history":[]}}"#,
            1800000000. + left
        );
        d.show("overview", 0);
        let answer = Reply::read(json::from_str(&status).unwrap()).unwrap();
        d.complete(Read::Dashboard, Ok(answer), 0);
        let hero = Hero::read("en", d, d.now);
        surface.rebuild(s, d, hero);
        surface.contents(s, d);
        run(surface, s, d)
    })
}

#[test]
fn refreshed_header_tip_tracks_both_edges_of_clipping() {
    use car_ui::tree::Widget;
    super::with_settings_scene(|surface, s, d| {
        let id = s.shell.labels[1];
        for detail in [
            "ok".into(),
            "Grund ".repeat(100),
            "Ursache ".repeat(100),
            "ok".into(),
        ] {
            s.update(super::Hero {
                detail: detail.clone(),
                ..s.hero.clone()
            });
            surface.contents(s, d);
            assert_eq!(
                s.shell.nodes.tips.get(&id).map(|t| t.name()),
                (detail.len() > 2).then_some(detail.as_str())
            );
        }
    });
}

/// One second of the window's own loop: what it said, and how often it was laid out for it.
fn second(
    surface: &mut super::super::Surface<'_>,
    s: &mut super::super::Scene,
    d: &mut Data,
) -> (String, usize) {
    let before = s.shell.tree.laid();
    s.shell.tree.take_dirty();
    d.now += 1.;
    surface.book.send(Message::Tick, d);
    surface.book.flush(d, 0);
    let hero = Hero::read("en", d, d.now);
    s.update(hero);
    surface.contents(s, d);
    let mut said = vec![];
    s.shell.tree.walk(|n| {
        said.extend(
            n.widget
                .map(|w| w.name().to_owned())
                .filter(|t| t.starts_with("Next")),
        )
    });
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(s.shell.tree.dirty(), "the new second is drawn");
    (said.remove(0), s.shell.tree.laid() - before)
}

#[test]
fn a_minute_of_countdown_lays_out_only_the_seconds_that_need_other_room() {
    // 5:59 to 5:00, and across the minute.
    counting(360., |surface, s, d| {
        let setter = &Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
        let measure = crate::page::measure(setter, surface.room);
        let wide = |text: &str| {
            use car_ui::{
                layout::Measuring,
                theme::{Role, Token},
                tree::Widget,
            };
            let m: Measuring<'_> = measure;
            m.up(Label::new(text, Role::Body, Token::Accent).widths(&m).ideal)
        };
        let (mut last, mut total, mut told) = (None, 0, std::collections::BTreeSet::new());
        for _ in 0..60 {
            let (text, laid) = second(surface, s, d);
            let width = wide(&text);
            let grew = last.is_some_and(|was| was != width);
            if last.is_some() {
                assert_eq!(laid, usize::from(grew), "{text}");
                total += laid;
            }
            last = Some(width);
            assert!(told.insert(text));
        }
        assert_eq!(told.len(), 60);
        assert!(total <= 12, "{total} layouts in a minute");
    })
}

#[test]
fn the_second_whose_text_needs_other_room_is_laid_out() {
    counting(3601., |surface, s, d| {
        let (hour, _) = second(surface, s, d);
        let (minutes, laid) = second(surface, s, d);
        assert_ne!(hour.len(), minutes.len(), "{hour} {minutes}");
        assert_eq!(laid, 1);
        // And one that stays as it is lays out nothing at all.
        let before = s.shell.tree.laid();
        surface.contents(s, d);
        assert_eq!(s.shell.tree.laid(), before);
    })
}

/// A dialog on a denser screen measures with the same setter, between two passes of the window.
#[test]
fn a_dialog_on_another_screen_leaves_the_windows_letters_their_size() {
    counting(3601., |surface, s, d| {
        surface.contents(s, d);
        let line = |surface: &super::super::Surface<'_>| {
            let style = car_ui::theme::Role::Body.style(Default::default());
            surface.setter.font_height(style)
        };
        let before = line(surface);
        surface.setter.set_scale(2.);
        surface.contents(s, d);
        assert_eq!((surface.setter.scale(), line(surface)), (1., before));
    })
}

/// A frame that is due waits for the one before it, and nothing but that: what it draws is what there is by then.
#[test]
fn a_frame_that_waits_for_its_place_is_the_next_thing_done() {
    use super::super::{Pace, pace};
    let clock = Clock::new(Motion::All);
    assert_eq!(pace(true, true, &clock), Pace::Frame);
    assert_eq!(pace(false, true, &clock), Pace::Still, "nobody sees it");
    assert_eq!(pace(true, false, &clock), Pace::Still, "nothing moves");
}
