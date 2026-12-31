//! WindowAudit.LayoutAuditAt, AuditPower and AuditOwnValues, without an HWND.
use super::tests::{case, data, reply};
use super::*;
use crate::{header::Layout, hero::Hero, page::measure, plug::NoPlug};
use car_platform::ui::{
    Colour, Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    audit::{self, Checks},
    clock::Motion,
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, Theme},
    tree::{Room, Tree},
};
use car_words::l10n;

mod geometry;
mod wrapping;

struct Audit<'a> {
    locale: &'a str,
    setter: &'a Typesetter,
    skin: &'a Skin,
    clock: &'a Clock,
    room: Room,
}
impl Audit<'_> {
    fn layout(&self, note: bool) -> Layout<'_> {
        Layout {
            room: self.room,
            locale: self.locale,
            clock: self.clock,
            theme: self.skin.theme(),
            measure: measure(self.setter, self.room),
            commands: ["min", "max", "close"].map(String::from),
            dirty: note,
            note,
        }
    }
    fn check(&self, where_: &str, lines: Vec<String>) {
        assert!(
            lines.is_empty(),
            "{} {} {where_} {:?}: {lines:?}",
            self.locale,
            self.room.scale,
            self.skin.theme().design()
        );
    }
    fn note(&self, s: &crate::header::Shell) {
        let restore = s.footer.unwrap()[0];
        let holder = s.tree.holder(restore).unwrap();
        let rect = s.tree.rect(holder);
        let button = s.tree.rect(restore);
        let mut found = false;
        let m = measure(self.setter, self.room);
        s.tree.walk(|seen| {
            if s.tree.holder(seen.id) == Some(holder)
                && let Some(note) = s.tree.get::<Label>(seen.id)
            {
                found = true;
                let r = seen.rect;
                let apart = r.end_x() <= button.x || button.end_x() <= r.x;
                assert!(apart && r.w > 0. && r.y >= rect.y && r.end_y() <= rect.end_y() + 0.001);
                assert!(
                    note.height(&m, r.w) <= r.h + 0.001,
                    "{} {} note",
                    self.locale,
                    self.room.scale
                )
            }
        });
        assert!(found)
    }
    fn sections(&self, d: &mut Data) {
        let hero = Hero::read(self.locale, d, d.now);
        let m = measure(self.setter, self.room);
        for name in SECTIONS {
            d.section = name.into();
            let mut shell = self.layout(name == "advanced").build(d, &hero, &NoPlug);
            geometry::section(&mut shell, name, self.clock);
            // W1 walks all children of a scroll page, including those below the
            // viewport. Check the pinned footer first, then unfold the page for
            // the linear focus-order check so every row precedes the footer.
            let scroll = shell.nodes.scroll.unwrap();
            let clip = shell.tree.pixels(scroll);
            let footer = shell.tree.holder(shell.footer.unwrap()[0]).unwrap();
            let top = shell.tree.pixels(footer).y;
            assert!(clip.h > 0 && clip.y + clip.h <= top);
            let e = shell.tree.page(scroll).unwrap().extents();
            if e.overflows() {
                let extra = e.extent - e.viewport;
                for (id, p) in &mut shell.slots {
                    if *id == shell.page {
                        p.h += extra
                    } else if p.y >= top {
                        p.y += extra
                    }
                }
                shell.room.height += extra;
                shell.tree.arrange_slots(shell.room, m, &shell.slots);
            }
            self.check(name, shell.audit(self.skin, m));
            if name == "advanced" {
                self.note(&shell);
                // Layout is a pure function of the final room. Exercise both
                // widths with the real footer and the pending-edit note.
                let mut layout = self.layout(true);
                layout.room.width = (784. * self.room.scale).round_ties_even() as i32;
                self.note(&layout.build(d, &hero, &NoPlug))
            }
            let n = &shell.nodes;
            assert_eq!(
                n.id("setting.custom_message").is_some(),
                name == "continuation"
            );
            assert_eq!(n.id("homes.add").is_some(), name == "advanced");
            assert_eq!(n.id(power::SWITCH).is_some(), name == "general");
            for id in &n.stops {
                assert!(n.key(*id).is_some(), "{name} {id:?} {:?}", n.named);
                shell.tree.walk(|s| {
                    if s.id == *id {
                        let a = s.widget.unwrap().said();
                        assert!(!a.name.is_empty() && !a.name.contains('\u{2060}'));
                    }
                });
            }
            if name == "continuation" {
                for (edit, clear) in [(GLOBAL, "clear.global"), (LOCAL, "clear.reason")] {
                    let ed = shell.tree.pixels(n.id(edit).unwrap());
                    let b = shell.tree.pixels(n.id(clear).unwrap());
                    let delta = if self.room.flow == Flow::RightToLeft {
                        ed.x - b.x
                    } else {
                        ed.x + ed.w - b.x - b.w
                    };
                    assert!(delta.abs() <= 1 && b.y >= ed.y + ed.h);
                }
            }
        }
    }
    fn dialog(&self, request: Effect) {
        let Effect::Ask(tag, Ask::Dialog(make)) = request else {
            panic!()
        };
        let m = measure(self.setter, self.room);
        let d = make(self.setter, m, self.room, self.skin).unwrap();
        geometry::dialog(&d, tag);
        if matches!(tag, "restore" | "power.confirm") {
            assert_eq!(d.default, d.cancel)
        }
        let mut checks = Checks::new(self.room.scale, self.room.flow);
        checks.dialog(&d, self.setter, m.text);
        checks.tree(tag, &d.tree, self.skin, m, self.room.flow);
        self.check(tag, checks.lines);
    }
    fn dialogs(&self, d: &Data) {
        let w = Words {
            locale: self.locale,
            data: d,
        };
        let mut s = Settings {
            locale: self.locale.into(),
            ..Settings::default()
        };
        s.sync(d);
        self.dialog(dialogs::alias(&w, "ExampleUser".into()));
        let mut out = vec![];
        s.restore(d, &mut out);
        self.dialog(out.pop().unwrap());
        s.power.pick(0, "shut_down");
        s.power.press(&w, &mut out);
        self.dialog(out.pop().unwrap());
        let mut kinds = std::collections::HashSet::new();
        for (name, f) in s.model.fields() {
            let Some(c) = object(f, "custom") else {
                continue;
            };
            let sort = (
                text(c, "kind"),
                items(c, "units").len(),
                text(c, "amount").or_else(|| text(c, "label")),
            );
            if !kinds.insert(sort) {
                continue;
            }
            let mut own = own::Own::new(&s.model, &w, "own", name).unwrap();
            own.input = own::InputValue::read(c, list(f, "choices").last().unwrap());
            self.dialog(dialogs::own(&w, &own));
            own.refused = true;
            self.dialog(dialogs::own(&w, &own));
        }
        assert!(kinds.len() >= 6);
    }
    fn power(&self, d: &Data) {
        let w = Words {
            locale: self.locale,
            data: d,
        };
        let m = measure(self.setter, self.room);
        let widest = |keys: &[&str], prefix: &str| {
            keys.iter()
                .map(|k| k.to_string())
                .max_by_key(|k| {
                    Label::new(
                        w.field(
                            &format!("{prefix}{k}"),
                            "time",
                            w.clock_time(1800000000. - 172800.),
                        ),
                        Role::Body,
                        Token::Ink,
                    )
                    .widths(&m)
                    .ideal
                    .ceil() as i32
                })
                .unwrap()
        };
        let wait = widest(
            &[
                "no_batch",
                "recovery_open",
                "delivery_unknown",
                "turn_running",
                "queued_input",
                "codex_unknown",
                "history_behind",
                "other_people",
                "person_active",
                "idle_unknown",
                "paused",
                "watcher",
                "tasks_running",
                "tasks_unknown",
            ],
            "power.wait.",
        );
        let last = widest(
            &[
                "done.shut_down",
                "failed",
                "skipped",
                "not_met",
                "stale",
                "lapsed",
                "unavailable",
            ],
            "power.last.",
        );
        let last = last.split('.').next().unwrap();
        let mut count = 0;
        for action in ["sleep", "hibernate", "shut_down"] {
            for phase in ["grace", "waiting", "tasks", "managed"] {
                let managed = phase == "managed";
                if managed && action != "shut_down" {
                    continue;
                }
                let tasks = phase == "tasks";
                let why = if tasks { "tasks_running" } else { &wait };
                let phase = if tasks { "waiting" } else { phase };
                let mut options = case_options(managed);
                let view = body([
                    (
                        "armed",
                        body([
                            ("action", action.into()),
                            ("after", "handed_over_too".into()),
                            ("repeat", "always".into()),
                            ("tasks", tasks.into()),
                            ("grace_seconds", 1800.into()),
                        ]),
                    ),
                    (
                        "shown",
                        body([
                            ("phase", phase.into()),
                            ("waiting_for", why.into()),
                            ("grace_until", 1800001800.into()),
                        ]),
                    ),
                    (
                        "last",
                        body([
                            ("result", last.into()),
                            ("action", "shut_down".into()),
                            ("at", (1800000000 - 172800).into()),
                        ]),
                    ),
                ]);
                let mut view = view.into_object().unwrap();
                if managed {
                    view.shift_remove("armed");
                    view.shift_remove("shown");
                }
                options.insert("view".into(), view.into());
                let mut power = power::Power::default();
                power.options(&options);
                for width in [1000., 784.] {
                    let room = Room {
                        width: ((width - 33. - 244. - 14. - car_ui::scroll::GUTTER) * m.scale)
                            .round() as i32,
                        ..self.room
                    };
                    let mut tree = Tree::new(column(0.), None);
                    let root = tree.root();
                    let mut nodes = crate::page::Nodes::default();
                    let mut v = View {
                        tree: &mut tree,
                        host: root,
                        nodes: &mut nodes,
                        data: d,
                        locale: self.locale,
                        theme: self.skin.theme(),
                        clock: self.clock,
                        room,
                        measure: m,
                        plug: &NoPlug,
                    };
                    power.build(&mut Rows::default(), &mut v, root);
                    let height = tree.tall(room.width, m);
                    tree.arrange(Room { height, ..room }, m);
                    self.check(action, audit::audit(phase, &tree, self.skin, m, room.flow));
                    count += 1
                }
            }
        }
        assert_eq!(count, 20);
    }
}
fn case_options(managed: bool) -> Map {
    let entries = ["sleep", "hibernate", "shut_down"]
        .into_iter()
        .zip(["no_sleep_state", "hibernate_off", ""])
        .map(|(a, why)| {
            body([
                ("value", a.into()),
                ("available", (!managed && why.is_empty()).into()),
                ("reason", if managed { "no_privilege" } else { why }.into()),
            ])
        })
        .collect();
    body([
        ("managed", managed.into()),
        ("actions", Value::Array(entries)),
    ])
    .into_object()
    .unwrap()
}
fn populated() -> Data {
    let mut d = data(0);
    let m = d.settings.as_mut().unwrap();
    m.insert("continuation_style".into(), "custom".into());
    m.insert("custom_message_mode".into(), "per_reason".into());
    m.insert("custom_message".into(), "One\nTwo 😀".into());
    m.insert("max_chain_continuations".into(), 10.into());
    d.complete(Read::Preview(0), case("preview-continuation", 2), 0);
    d.complete(Read::Homes, case("home-suggestion", 1), 0);
    d.complete(Read::Status,reply(r#"{"ok":true,"status":{"watcher_running":true,"startup_enabled":true,"codex_homes":{"unmeasured":true,"homes":[{"key":"","state":"watched","path":"C:/ExampleUser/Default"},{"key":"a","alias":"ExampleUser","path":"C:/ExampleUser/Second","state":"retiring"}]}}}"#),0);
    d
}
fn matrix(mut run: impl FnMut(&Audit<'_>, &mut Data)) {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let mut d = populated();
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    });
    let mut total = 0;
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
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark, contrast] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for dpi in [1f32, 1.25, 1.5, 1.75, 2.] {
                    for text in [1., 1.5] {
                        let scale = dpi * text;
                        let room = Room {
                            width: (1000. * scale).round_ties_even() as i32,
                            height: (618. * scale).round_ties_even() as i32,
                            scale,
                            flow,
                        };
                        setter.set_scale(scale);
                        run(
                            &Audit {
                                locale,
                                setter: &setter,
                                clock: &clock,
                                skin: &skin,
                                room,
                            },
                            &mut d,
                        );
                        total += 1;
                    }
                }
            }
        }
    }
    assert_eq!(total, l10n::LOCALES.len() * 90)
}
#[test]
fn all_sections_every_catalog_design_light_scale_and_text() {
    matrix(|a, d| a.sections(d))
}
#[test]
fn dialogs_every_catalog_design_light_scale_and_text() {
    matrix(|a, d| a.dialogs(d))
}
#[test]
fn twenty_power_states_every_catalog_design_light_scale_and_text() {
    matrix(|a, d| a.power(d))
}

#[test]
fn ledger_settings_boolean_faces() {
    use car_ui::controls::{check::Check, switch::Switch};
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Dark, Design::Soft, None));
    let mut data = populated();
    for locale in ["en", "ar"] {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::LeftToRight {
                Reading::LeftToRight
            } else {
                Reading::RightToLeft
            },
        );
        let clock = Clock::new(Motion::Nothing);
        let a = Audit {
            locale,
            setter: &setter,
            skin: &skin,
            clock: &clock,
            room: Room {
                width: 1000,
                height: 618,
                scale: 1.,
                flow,
            },
        };
        let hero = Hero::read(locale, &data, data.now);
        let mut seen = std::collections::HashSet::new();
        for name in SECTIONS {
            data.section = name.into();
            let shell = a.layout(false).build(&data, &hero, &NoPlug);
            for &(key, id) in &shell.nodes.named {
                let check = shell.tree.get::<Spoken<Check>>(id).is_some();
                let switch = shell.tree.get::<Spoken<Switch>>(id).is_some();
                if !(check || switch) {
                    continue;
                }
                let boxed = key == STAY
                    || key.starts_with("setting.notify_")
                    || key.starts_with("setting.recover_");
                assert_eq!((check, switch), (boxed, !boxed), "{locale} {key}");
                seen.insert(key);
            }
        }
        for key in [
            STAY,
            "setting.__startup",
            "setting.notify_result",
            "setting.recover_timeout",
            "setting.show_tray",
            "setting.notifications",
            "homes.suggest.switch",
        ] {
            assert!(seen.contains(key), "{locale} {key} {seen:?}");
        }
    }
}
