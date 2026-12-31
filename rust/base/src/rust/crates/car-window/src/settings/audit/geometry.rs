//! Numbers from BuildColumns, FitSections and SoftDialog.Gather, in device pixels.
use super::*;
use crate::header::Shell;
use car_platform::ui::Pixels;
use car_ui::dialog::Dialog;

fn start(room: Room, p: Pixels) -> i32 {
    match room.flow {
        Flow::LeftToRight => p.x,
        Flow::RightToLeft => room.width - p.x - p.w,
    }
}

fn ends(name: &str) -> (Key, Key) {
    match name {
        "general" => ("field.interface_language", "power.title"),
        "recovery" => ("group.recovery", "group.recovery"),
        "continuation" => ("group.continuation", "preview.title"),
        "appearance" => ("group.appearance", "group.appearance"),
        "advanced" => ("group.limits", "homes.title"),
        _ => panic!("{name}"),
    }
}

pub(super) fn section(s: &mut Shell, name: &str, clock: &Clock) {
    let room = s.room;
    let px = |n: f32| (n * room.scale).round_ties_even() as i32;
    let key = |k| s.nodes.id(k).unwrap();
    let (first, last) = ends(name);
    let body = s.nodes.scroll.unwrap();
    let t = &mut s.tree;
    let top = t.pixels(*s.tabs.first().unwrap());
    let foot = t.pixels(t.holder(s.footer.unwrap()[0]).unwrap());
    let page = t.pixels(body);
    assert_eq!(page.y, top.y + top.h);
    assert_eq!(page.y + page.h, foot.y - px(10.));
    assert_eq!(start(room, page), px(14.) + px(244.));
    assert_eq!(page.w, room.width - start(room, page));
    let tabs = NAV.map(|k| t.pixels(key(k)));
    for (i, p) in tabs.into_iter().enumerate() {
        assert_eq!(start(room, p), px(14.));
        assert_eq!(p.y, page.y + px(2.) + i as i32 * (px(40.) + px(2.)));
        assert_eq!((p.w, p.h), (px(230.), px(40.)));
    }
    let card = t.pixels(key(first));
    assert_eq!(start(room, card), start(room, page) + px(16.));
    assert_eq!(card.y, page.y + px(10.) - px(4.));
    assert_eq!(card.w, page.w - px(16.) - px(17.) - px(18.));
    let e = t.page(body).unwrap().extents();
    assert_eq!(e.viewport, page.h);
    assert_eq!(e.overflows(), t.track(body).is_some());
    if let Some(track) = t.track(body) {
        let bar = Pixels::new(px(track.x), px(track.y), px(track.w), px(track.h));
        assert_eq!(start(room, bar) + bar.w, room.width - px(3.));
        assert_eq!(
            (bar.y, bar.w, bar.h),
            (page.y + px(3.), px(12.), page.h - 2 * px(3.))
        );
    }
    t.scroll(body, |p| p.jump(i32::MAX));
    t.settle(clock);
    let end = t.pixels(key(last));
    assert_eq!((end.x, end.w), (card.x, card.w));
    let space = page.y + page.h - end.y - end.h;
    if e.overflows() {
        assert_eq!(space, px(17.), "{name} {room:?}");
    } else {
        assert!(space >= px(17.));
    }
    assert_eq!(tabs, NAV.map(|k| t.pixels(key(k))));
    t.scroll(body, |p| p.jump(0));
    t.settle(clock);
    assert_eq!(t.pixels(key(first)), card);
}

pub(super) fn dialog(d: &Dialog, name: &str) {
    let width = match name {
        "homes.alias" => 420.,
        "own" => 440.,
        _ => return,
    };
    let r = d.room;
    let px = |n: f32| (n * r.scale).round_ties_even() as i32;
    let t = &d.tree;
    let strip = t.pixels(d.strip);
    let card = t.pixels(d.card);
    let body = t.pixels(d.body);
    let accept = t.pixels(d.accept.unwrap());
    let cancel = t.pixels(d.cancel.unwrap());
    assert_eq!(r.width, px(width) + px(24.));
    assert_eq!(card.y, strip.h + px(16.));
    assert_eq!(r.height, card.y + card.h + px(17.));
    assert_eq!(body.w, r.width - 2 * (px(16.) + px(12.)));
    assert_eq!(body.y, card.y + px(12.));
    assert_eq!(start(r, accept) + accept.w, r.width - px(16.) - px(12.));
    assert_eq!(accept.y, body.y + body.h + px(12.));
    if name == "homes.alias" && accept.y == cancel.y {
        assert_eq!(r.height, strip.h + px(170.) + px(29.) - px(16.) + px(12.));
    }
    if name == "own" {
        let bottom = (accept.y + accept.h).max(cancel.y + cancel.h);
        assert_eq!(bottom + px(12.), card.y + card.h);
    }
}

#[test]
fn the_reference_window_at_150_percent() {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);
    let mut d = data(0);
    let setter = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    setter.set_scale(1.5);
    let a = Audit {
        locale: "ko",
        setter: &setter,
        skin: &skin,
        clock: &clock,
        room: Room {
            width: 1500,
            height: 927,
            scale: 1.5,
            flow: Flow::LeftToRight,
        },
    };
    let hero = Hero::read("ko", &d, d.now);
    for name in SECTIONS {
        d.section = name.into();
        let mut shell = a.layout(false).build(&d, &hero, &NoPlug);
        section(&mut shell, name, &clock);
        let t = &shell.tree;
        let rect = |k| t.pixels(shell.nodes.id(k).unwrap());
        assert_eq!(rect("settings.scroll"), Pixels::new(387, 200, 1113, 613));
        assert_eq!(NAV.map(|k| rect(k).y + 30), [233, 296, 359, 422, 485]);
        let card = rect(ends(name).0);
        assert_eq!((card.x, card.y, card.w), (411, 209, 1036));
        if name == "continuation" {
            let id = shell.nodes.id("setting.continuation_language").unwrap();
            let field = t.pixels(id);
            assert_eq!(field, Pixels::new(970, 287, 450, 52));
            let row = t.holder(t.holder(id).unwrap()).unwrap();
            let mut label = None;
            t.walk(|s| {
                if t.holder(s.id) == Some(row) && t.get::<Label>(s.id).is_some() {
                    label = Some(t.pixels(s.id));
                }
            });
            let label = label.unwrap();
            assert_eq!(label.y, field.y + (52 + 3 - label.h) / 2);
            assert_eq!(label.y, 302);
        }
    }
    a.dialogs(&d);
}
