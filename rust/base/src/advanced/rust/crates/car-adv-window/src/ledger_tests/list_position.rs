use super::*;
use crate::frame::LIST;
use car_platform::ui::{
    Point,
    window::{Event, Key as WindowKey, Pointer, Press},
};
use car_ui::list::providers::{Part, Providers};

fn rows(v: &View<'_>) -> Vec<(usize, Point, i32, i32)> {
    let mut providers = Providers::default();
    let (nodes, _) = providers.read(v.tree, v.clock, "", None, v.room.flow);
    nodes
        .iter()
        .filter_map(|n| {
            let (owner, Part::Row(key)) = providers.target(n.key)? else {
                return None;
            };
            let r = n.shown;
            if owner != v.nodes.id(LIST)?.key() || r.h == 0 {
                return None;
            }
            Some((
                key.parse().unwrap(),
                Point::new((r.x + 5) as f32, (r.y + r.h / 2) as f32),
                r.h,
                n.at.h,
            ))
        })
        .collect()
}

fn mounted(f: &mut Features, run: impl FnOnce(&mut Features, &mut View<'_>)) {
    view(&Data::default(), &Advanced::default(), |v| {
        f.build(v);
        v.tree.arrange(v.room, v.measure);
        crate::frame::fit(v.tree, v.nodes, v.room, v.measure);
        let last = *rows(v).last().unwrap();
        v.room.height += last.3 / 2 - last.2;
        v.tree.arrange(v.room, v.measure);
        f.update(v);
        v.nodes.focused = v.nodes.id(LIST);
        run(f, v)
    });
}

fn list() -> Features {
    let mut f = Features::default();
    f.c = catalog();
    let items = (0..50)
        .map(|i| format!(r#"{{"id":"{i}","state":"off"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    f.c.adopt(map(&format!(r#"{{"done":true,"capabilities":[{items}]}}"#)));
    f
}

fn click(half: bool) {
    let mut f = list();
    let mut out = vec![];
    let mut picked = 0;
    mounted(&mut f, |f, v| {
        let id = v.nodes.id(LIST).unwrap();
        let pos = crate::frame::at(v, id);
        v.tree.change::<car_ui::list::List>(id, |l| {
            assert!(l.wheel(pos, -120, car_ui::scroll::Wheel::Lines(3), false));
            Some(car_ui::tree::Change::Look)
        });
        let before = rows(v);
        assert_eq!(before[0].0, 3);
        let (i, at, h, full) = if half {
            *before.last().unwrap()
        } else {
            before[3]
        };
        assert_eq!(h, if half { full / 2 } else { full });
        picked = i;
        let press = Press::Left;
        for event in [
            Pointer::Down {
                at,
                press,
                twice: false,
                held: Default::default(),
            },
            Pointer::Up { at, press },
        ] {
            assert!(f.list_input(&Event::Pointer(event), None, v, &mut out));
            assert_eq!(rows(v), before);
        }
        assert_eq!(f.c.open, i.to_string());
        assert!(out.iter().any(|e| matches!(e, Effect::Rebuild)));
    });
    mounted(&mut f, |f, v| {
        assert_eq!(f.c.open, picked.to_string());
        assert_eq!(rows(v)[0].0, 3);
    });
}

#[test]
fn visible_click() {
    click(false)
}

#[test]
fn half_visible_click() {
    click(true)
}

#[test]
fn arrows_only_scroll_at_the_edges() {
    let mut f = list();
    let mut out = vec![];
    let mut full = 0;
    mounted(&mut f, |_, v| full = rows(v).len() - 1);
    for i in (1..=full).chain((0..full).rev()) {
        mounted(&mut f, |f, v| {
            let code = if i > f.c.open.parse::<usize>().unwrap() {
                40
            } else {
                38
            };
            let event = Event::Key(WindowKey {
                code,
                down: true,
                again: false,
                held: Default::default(),
            });
            assert!(f.list_input(&event, None, v, &mut out));
            assert_eq!(f.c.open, i.to_string());
            assert_eq!(rows(v)[0].0, usize::from(i == full || code == 38 && i > 0));
        });
        mounted(&mut f, |_, v| {
            assert!(rows(v).iter().any(|&(n, _, h, full)| n == i && h == full));
        });
    }
}
