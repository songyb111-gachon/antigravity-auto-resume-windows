//! The Dashboard's actions repeated offscreen, keeping nothing: tests/repeatcheck/repeatwindow.py for this window. The
//! real window as a picture job drives it - on no screen, no process and nothing of an installation - goes through every
//! page and section, its lists, menus, dialogs, bursts and refreshes that fail or say something new, in an order of its
//! own each round. After it is warm a round leaves nothing behind: no GDI or USER object, no handle, no thread, and no
//! memory that climbs. Alone in its own process, because the numbers are the process's.
#![forbid(unsafe_code)]
#![allow(dead_code)] // the job's own ways in and out
#[path = "../examples/dashboard_job/canned.rs"]
mod canned;
include!("../examples/dashboard_job/driver.rs");

mod repeated {
    use super::*;
    use car_platform::{ownnumbers, win};
    use car_ui::{
        clock::Motion,
        paint::Skin,
        render_job::{Json, Misses},
        theme::{Appearance, Day, Design, TextSize, Theme, Token},
        tree::Paint,
    };
    use car_window::{
        bridge::Error,
        data::Read,
        day::{Burst, start},
    };

    fn replies() -> Json {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut all = canned::replies(&root.join("../../../../tests/golden/bridge"));
        let more = r#"[{"command":"timeline","reply":{"ok":true,"result":{"events":[{"code":"detected","at":1799990000}],"receipts":[]}}},
            {"command":"retry-now","reply":{"ok":true,"result":{"usage_check":"asked"}}}]"#;
        let more: Json = more.parse().unwrap();
        let list = all.as_array_mut().unwrap();
        list.extend(more.as_array().unwrap().iter().cloned());
        all
    }

    const PENDING: &str = r#""page":"pending","selected":{"pending":0}"#;
    fn states() -> Vec<String> {
        let mut all: Vec<_> = PAGES
            .iter()
            .map(|page| format!(r#""page":"{page}","hover":"page.{page}""#))
            .collect();
        for section in car_window::reopen::SECTIONS {
            all.push(format!(r#""page":"settings","section":"{section}""#));
            all.push(format!(
                r#""page":"settings","section":"{section}","scroll":{{"notches":9}}"#
            ));
        }
        for more in [
            r#""menu":{"at":"task.0","appear_ms":40},"hover":"menu.0""#,
            r#""menu":{"at":"task.0"}"#,
            r#""dialog":{"kind":"timeline"}"#,
            r#""dialog":{"kind":"timeline","appear_ms":60},"hover":"dialog.close""#,
            r#""answered":"retry-now""#,
            r#""explain":{"notches":3}"#,
            r#""busy":true"#,
        ] {
            all.push(format!("{PENDING},{more}"));
        }
        all.extend(
            [
                r#""page":"settings","section":"general","droplist":{"field":"interface_language","hover":"ko","appear_ms":60}"#,
                r#""page":"overview","sweep":900"#,
                r#""page":"overview","pressed":"overview.toggle""#,
                r#""page":"diagnostics","dialog":{"kind":"logs","waiting":true,"query":"example"}"#,
                r#""page":"diagnostics","dialog":{"kind":"detection-check","waiting":true}"#,
                r#""page":"overview","fail":true"#,
                r#""page":"history","fail":true"#,
                r#""page":"overview","burst":true"#,
            ]
            .map(String::from),
        );
        all
    }

    /// What this process holds: GDI objects, USER objects, handles, threads, `things`, and its bytes on every heap.
    fn held(things: u64) -> [u64; 6] {
        [
            ownnumbers::gdi_objects().unwrap(),
            ownnumbers::user_objects().unwrap(),
            u64::from(win::handle_count().unwrap()),
            ownnumbers::threads().unwrap(),
            things,
            ownnumbers::heap().unwrap().0,
        ]
    }

    struct Open {
        window: Dashboard,
        stage: Stage,
        look: Look,
        skin: Skin,
        setter: Typesetter,
        drawing: Drawing,
        clock: Clock,
        ms: u64,
    }
    impl Open {
        fn new(look: Look, answers: &Answers) -> Self {
            let mut window = Dashboard {
                epoch: Some(1_800_000_000.),
                ..Default::default()
            };
            let stage = window.open(&look, answers).unwrap();
            let drawing = Drawing::for_job().unwrap();
            let reading = if look.flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            };
            Self {
                skin: Skin::new(&drawing, look.theme.clone()),
                setter: Typesetter::new(&drawing, &look.locale, reading),
                drawing,
                window,
                stage,
                look,
                clock: Clock::new(Motion::All),
                ms: 0,
            }
        }
        fn show(&mut self, state: &str, answers: &Answers) {
            let raw: Json = format!("{{{state}}}").parse().unwrap();
            self.ms += 90;
            self.clock.tick(Duration::from_millis(self.ms));
            let form = self.window.form.as_mut().unwrap();
            if raw["fail"] == true {
                form.data.complete(Read::Dashboard, Err(Error::Lost), 0);
                form.data.f5();
            }
            let mut notes = vec![];
            let (stage, look) = (&mut self.stage, &self.look);
            let window = &mut self.window;
            window
                .put(stage, look, Frame(&raw), &self.clock, answers, &mut notes)
                .unwrap();
            assert!(notes.is_empty(), "{state}: {notes:?}");
            if raw["burst"] == true
                && let Some((_, id)) = stage.named.iter().find(|(name, _)| name == "version")
            {
                start(Burst::Confetti, &self.clock, stage.tree.rect(*id));
            }
            self.draw()
        }
        fn draw(&mut self) {
            use car_platform::ui::painter::{Bitmap, Ground};
            let (w, h) = self.stage.size;
            let mut bitmap =
                Bitmap::new(&self.drawing, w, h, self.look.scale, Ground::Opaque).unwrap();
            let tree = &mut self.stage.tree;
            tree.settle(&self.clock);
            tree.take_dirty();
            let whole = tree.rect(tree.root());
            bitmap
                .draw(|painter| {
                    let ground = self.skin.colour(Token::Canvas);
                    painter.clear(ground);
                    let with = Paint {
                        painter,
                        skin: &self.skin,
                        setter: &self.setter,
                        clock: &self.clock,
                        flow: self.look.flow,
                        text: TextSize::default(),
                        ground,
                    };
                    tree.paint(&with, whole);
                    let (_, pill) = self.stage.named.iter().find(|n| n.0 == "version").unwrap();
                    car_window::day::paint(&with, Default::default(), Some(tree.rect(*pill)));
                })
                .unwrap();
        }
    }
    fn look(locale: &str, appearance: Appearance, day: Option<Day>) -> Look {
        Look {
            theme: Theme::new(appearance, Design::Soft, day),
            scale: 1.,
            locale: locale.into(),
            flow: Flow::of(locale),
        }
    }

    #[test]
    fn every_page_list_menu_dialog_and_refresh_in_any_order_keeps_nothing() {
        let misses = Misses::default();
        let answers = Answers::read(&replies(), &misses);
        let mut open = Open::new(look("en", Appearance::Light, None), &answers);
        let mut states = states();
        let mut seed = 20261226u64;
        let mut round = |leak: &mut Vec<Vec<u8>>| {
            for i in (1..states.len()).rev() {
                // An order of its own each round, the same every run.
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                states.swap(i, (seed >> 33) as usize % (i + 1));
            }
            for state in &states {
                open.show(state, &answers)
            }
            // A window in another language, theme and day opens, is drawn and goes.
            let mut other = Open::new(look("ar", Appearance::Dark, Some(Day::Christmas)), &answers);
            other.show(r#""page":"overview""#, &answers);
            if std::env::var_os("CAR_WINDOW_PLANT").is_some() {
                leak.push(vec![1; 256 << 10])
            }
            // What is kept to be drawn again is bounded, and let go of as for a hidden window; the rest is the window's own.
            open.show(r#""page":"overview""#, &answers);
            open.skin.forget();
            open.setter.forget();
            let form = open.window.form.as_ref().unwrap();
            form.setter.forget();
            let mut things = form.shell.nodes.named.len() + form.shell.nodes.tips.len();
            open.stage.tree.walk(|_| things += 1);
            held(things as u64)
        };
        let mut leak = vec![];
        for _ in 0..4 {
            round(&mut leak);
        }
        let numbers: Vec<_> = (0..18).map(|_| round(&mut leak)).collect();
        // Direct2D's and Windows' own caches come and go by a megabyte or so: what is kept climbs, round after round.
        let of = |kind: usize, rounds: std::ops::Range<usize>| {
            let mut all: Vec<_> = numbers[rounds].iter().map(|n| n[kind]).collect();
            all.sort_unstable();
            all[all.len() / 2]
        };
        for (kind, name, spare) in [
            (0, "GDI objects", 0),
            (1, "USER objects", 0),
            (2, "handles", 2),
            (3, "threads", 4),
            (4, "things in the tree", 0),
            (5, "bytes", 3 << 19),
        ] {
            let (first, last) = (of(kind, 0..6), of(kind, 12..18));
            assert!(last <= first + spare, "{name}: {first} {last} {numbers:?}");
        }
        assert!(misses.all().iter().all(|m| !m.contains("dashboard")));
    }
}
