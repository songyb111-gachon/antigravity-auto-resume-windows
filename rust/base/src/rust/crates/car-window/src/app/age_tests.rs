use super::*;
use crate::{data::Read, drawn::Drawn};
use car_machine::json;
use car_surface::wire::Reply;

#[test]
fn last_check_matches_a_new_page_in_both_directions() {
    for page in ["overview", "diagnostics"] {
        for locale in ["en", "ar"] {
            with_settings_scene(|surface, s, d| {
                let drawing = Drawing::new().unwrap();
                surface.locale = locale;
                surface.room.flow = Flow::of(locale);
                surface.setter = Typesetter::new(
                    &drawing,
                    locale,
                    if locale == "ar" {
                        Reading::RightToLeft
                    } else {
                        Reading::LeftToRight
                    },
                );
                d.show(page, 0);
                let mut first = true;
                for (age, en, ar) in [
                    (0, "just now", "الآن"),
                    (59, "59s ago", "منذ \u{202b}\u{202a}59\u{202c} ث\u{202c}"),
                    (60, "1m ago", "منذ \u{202b}\u{202a}1\u{202c} د\u{202c}"),
                    (3600, "1h ago", "منذ \u{202b}\u{202a}1\u{202c} س\u{202c}"),
                    (86400, "1d ago", "منذ \u{202b}\u{202a}1\u{202c} ي\u{202c}"),
                    (1800000000, "never", "أبدًا"),
                    (
                        1800000001,
                        "No check yet\nTry again later",
                        "لا يوجد فحص\nحاول لاحقًا",
                    ),
                    (1, "just now", "الآن"),
                ] {
                    if age == 1800000001 {
                        d.complete(Read::Strings, crate::data::tests::golden("strings"), 0);
                        let words = d.words.as_mut().unwrap();
                        words.language = locale.into();
                        words.strings.clear();
                        words.strings.insert(
                            "time.never".into(),
                            if locale == "en" { en } else { ar }.into(),
                        );
                    }
                    let status = format!(
                        r#"{{"ok":true,"status":{{"version":"1.2.3","enabled":true,"watcher_running":true,"watcher":{{"engine_state":"unknown","last_tick_at":{}}}}},"pending":[],"week":{{}},"history":[]}}"#,
                        1800000000 - age
                    );
                    let reply = Reply::read(json::from_str(&status).unwrap()).unwrap();
                    d.complete(Read::Dashboard, Ok(reply), 0);
                    let hero = Hero::read(locale, d, d.now);
                    if first {
                        surface.rebuild(s, d, hero.clone());
                        first = false;
                    } else {
                        s.update(hero.clone());
                    }
                    let mut picture = |fresh| {
                        if fresh {
                            surface.rebuild(s, d, hero.clone());
                        }
                        surface.contents(s, d);
                        let tree = &mut s.shell.tree;
                        let pixels =
                            Drawn::of(tree, &surface.skin, &surface.setter, &s.clock, surface.room);
                        let mut rows = vec![];
                        tree.walk(|n| {
                            if let Some(w) = n.widget {
                                rows.push((w.name().to_owned(), tree.pixels(n.id)));
                            }
                        });
                        (rows, pixels)
                    };
                    let (rows, image) = picture(false);
                    let expected = if locale == "ar" { ar } else { en };
                    assert!(
                        rows.iter().any(|(text, _)| text == expected),
                        "{page} {expected}"
                    );
                    let (new_rows, new_image) = picture(true);
                    assert_eq!(rows, new_rows, "{page} {expected}");
                    assert!(image.changed(&new_image).is_empty(), "{page} {expected}");
                }
            })
        }
    }
}
