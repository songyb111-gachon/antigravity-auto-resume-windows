use super::*;

#[test]
fn every_card_mirrors_in_the_languages_read_from_the_right() {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::ALL[0], None),
    );
    let mut locales = 0;
    for &locale in l10n::LOCALES {
        if Flow::of(locale) != Flow::RightToLeft {
            continue;
        }
        locales += 1;
        let setter = Typesetter::new(&drawing, locale, Reading::RightToLeft);
        let w = words(locale);
        for scale in [1., 2.] {
            setter.set_scale(scale);
            let width = (960. * scale) as i32;
            let mut compared = 0;
            for id in w
                .keys()
                .filter_map(|k| k.as_str()?.strip_prefix("name."))
                .chain([WEB, ""])
            {
                let place = |flow| {
                    let room = Room {
                        width,
                        height: (484. * scale) as i32,
                        flow,
                        scale,
                    };
                    let (tree, _) = arranged(&mut state(&w, id), locale, room, &skin, &setter);
                    let mut bounds = Vec::new();
                    tree.walk(|n| bounds.push(tree.pixels(n.id)));
                    bounds
                };
                let left = place(Flow::LeftToRight);
                let right = place(Flow::RightToLeft);
                assert_eq!(left.len(), right.len());
                for (a, b) in left.iter().zip(right) {
                    assert_eq!(
                        (width - a.x - a.w, a.y, a.w, a.h),
                        (b.x, b.y, b.w, b.h),
                        "{locale} {id} {scale} {a:?} {b:?}"
                    );
                    compared += 1;
                }
            }
            assert!(compared > 1000, "{locale} {scale} {compared}");
        }
    }
    assert!(locales > 0);
}

#[test]
fn examples_fit_the_desktop_but_exceed_a_tiny_work_area() {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::ALL[0], None),
    );
    let mut data = Data::default();
    data.now = 1800000000.;
    for locale in ["en", "de", "ja", "ko", "ar", "fa", "cs", "hu", "th"] {
        let flow = Flow::of(locale);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        let mut c = Catalog {
            words: words(locale),
            locale: locale.into(),
            ..Default::default()
        };
        let ids: Vec<_> = c
            .words
            .keys()
            .filter_map(|k| k.as_str()?.strip_prefix("name."))
            .map(String::from)
            .collect();
        for (scale, width, height, fits) in [
            (1.75, 1024, 728, true),
            (2., 1024, 728, true),
            (1., 1920, 1040, true),
            (2., 400, 300, false),
        ] {
            setter.set_scale(scale);
            let room = Room {
                width,
                height,
                scale,
                flow,
            };
            let m = measure(&setter, room);
            let mut seen = 0;
            for id in &ids {
                c.open.clone_from(id);
                let Some(Effect::Ask(_, Ask::Dialog(make))) =
                    crate::examples::Examples::default().ask(&c, &data)
                else {
                    continue;
                };
                let dialog = make(&setter, m, room, &skin).unwrap();
                let size = dialog.room;
                assert_eq!(
                    size.width <= width && size.height <= height,
                    fits,
                    "{locale} {id} {scale} {}x{} in {width}x{height}",
                    size.width,
                    size.height
                );
                seen += 1;
            }
            assert_eq!(seen, 50);
        }
    }
}
