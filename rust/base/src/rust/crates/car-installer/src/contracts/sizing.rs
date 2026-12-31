use super::*;
use crate::{native::typesetter, sheet::Measures, view::Layout};
use car_platform::ui::{
    Drawing, Pixels,
    frame::{Bounds, Grip, Hit, hit},
    window::Kind,
};
use car_ui::{
    chrome,
    layout::{Flow as Direction, Measuring},
    theme::{Appearance, Design, Role, TextSize, Theme},
};

#[test]
fn fixed_setup_measures_the_tallest_sheet_and_reserves_the_buttons() {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for &locale in car_words::l10n::OFFERED {
        let flow = Direction::of(locale);
        let setter = typesetter(&drawing, locale, flow);
        for scale in [1.0f32, 1.25, 1.5, 1.75, 2., 2.25] {
            let m = Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            };
            let px = |n: i32| (n as f32 * scale).round_ties_even() as i32;
            let pad = px(16);
            let width = px(600);
            let metrics = Measures {
                m,
                flow,
                width: width - 4 * pad,
            };
            let base = Facts {
                version: "0.6.29".into(),
                ..Default::default()
            };
            let repair = Flow::setup(
                Facts {
                    installed: Some(Edition::Standard),
                    from: base.version.clone(),
                    ..base.clone()
                },
                &[],
            );
            for f in [
                Flow::setup(base.clone(), &[]),
                repair,
                Flow::setup(base.clone(), &["-Uninstall"]),
                Flow::update(base.clone(), true),
                Flow::update(base.clone(), false),
                Flow::handover(base.clone(), "install").unwrap(),
            ] {
                let mut w = Window::new(f, Words::new(locale));
                for &page in w.flow.pages() {
                    w.page = page;
                    if page == Page::Finish {
                        w.code = Some(0)
                    }
                    let mut layout = Layout {
                        measure: m,
                        flow,
                        theme: &theme,
                        work_height: 1,
                        commands: Default::default(),
                    };
                    let small = layout.build(&w);
                    let head = (metrics.line(Role::Display) + metrics.line(Role::Body) + px(2))
                        .max(px(28))
                        + px(32);
                    let button = px(car_brand::checkbox::LAYOUT.at("button_height").f() as i32);
                    let tallest = w
                        .flow
                        .pages()
                        .iter()
                        .map(|&p| metrics.sheet(&w, p).least())
                        .max()
                        .unwrap();
                    let need = 4 * pad + head + px(32) + tallest + button;
                    assert_eq!(small.room.height, need);
                    if page == Page::Maintain {
                        // Arrange measures Maintain itself. Progress has a different list for removal.
                        let repair = metrics.sheet(&w, page).least();
                        w.flow.choose(true);
                        assert_eq!(metrics.sheet(&w, page).least(), repair);
                        assert!(layout.build(&w).node(Action::Shortcut).is_none());
                        w.flow.choose(false);
                    }
                    for cap in [1, 680, 728, 5000] {
                        layout.work_height = cap;
                        let v = layout.build(&w);
                        let size = (width, need.max(width.min(cap)));
                        assert_eq!((v.room.width, v.room.height), size);
                        let mut headers = 0;
                        v.tree.walk(|n| {
                            if v.tree.pixels(n.id) == Pixels::new(pad, pad, width - 2 * pad, head) {
                                headers += 1;
                            }
                        });
                        assert_eq!(headers, 1, "{locale} {scale} {page:?}");
                        let body = v.tree.pixels(v.body);
                        assert_eq!(
                            (body.x, body.y, body.w),
                            (pad, head + 2 * pad, width - 2 * pad)
                        );
                        assert_eq!(body.bottom(), size.1 - 2 * pad - button);
                        let plan = v.plan(&theme, Pixels::new(10, 20, 1800, 1500));
                        assert!(matches!(plan.kind, Kind::Installer { owner: None }));
                        assert_eq!((plan.at.w, plan.at.h), size);
                        assert_eq!(plan.framed.unwrap().corner, chrome::framed(&theme).corner);
                        let probe = |r: Pixels| {
                            hit(
                                (r.x + r.w / 2, r.y + r.h / 2),
                                size,
                                Grip::Fixed,
                                &v.caption,
                            )
                        };
                        assert_eq!(probe(body), Hit::Client);
                        assert_eq!(probe(v.tree.pixels(v.light)), Hit::Caption);
                        assert_eq!(hit((1, 1), size, Grip::Fixed, &v.caption), Hit::Caption);
                        assert!(!v.caption.maximise.unwrap().on);
                        for id in v.commands {
                            assert_eq!(probe(v.tree.pixels(id)), Hit::Client)
                        }
                        for (a, _) in w.buttons() {
                            let rect = v.tree.pixels(v.node(a).unwrap());
                            assert_eq!(rect.y, body.bottom() + pad);
                            assert!(rect.x >= pad && rect.right() <= width - pad);
                            assert_eq!(probe(rect), Hit::Client);
                        }
                    }
                }
            }
        }
    }
}
