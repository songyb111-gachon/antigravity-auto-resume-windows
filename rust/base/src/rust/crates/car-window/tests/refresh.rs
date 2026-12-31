//! One process-wide allocation counter and one offscreen Overview.
#[path = "../../car-harness/src/bench/alloc.rs"]
mod alloc;

use car_machine::json;
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};
use car_surface::wire::Reply;
use car_ui::{
    clock::{Clock, Motion},
    layout::Flow,
    theme::{Appearance, Design, Theme},
    tree::Room,
};
use car_window::{
    data::{Data, Read},
    header::Layout,
    hero::Hero,
    page::{self, Book, View},
    plug::NoPlug,
};

#[global_allocator]
static COUNTING: alloc::Counting = alloc::Counting;

fn answer() -> Reply {
    Reply::read(json::from_str(r#"{"ok":true,"status":{"version":"1.2.3","enabled":true,"watcher_running":true,"watcher":{"engine_state":"unknown","last_tick_at":1799999999}},"pending":[],"week":{},"history":[]}"#).unwrap()).unwrap()
}

fn requests(d: &mut Data) -> usize {
    d.drain()
        .into_iter()
        .filter(|(r, _)| *r == Read::Dashboard)
        .count()
}

#[test]
fn a_late_refresh_is_not_duplicated_and_an_unchanged_reply_stays_within_budget() {
    let mut data = Data::new();
    data.now = 1800000000.;
    data.show("overview", 0);
    assert_eq!(requests(&mut data), 1);
    for tick in 1..=6 {
        data.tick(tick * 1000, 0, false);
        assert!(data.loading(Read::Dashboard));
        assert_eq!(requests(&mut data), 0, "tick {tick}");
    }
    data.complete(Read::Dashboard, Ok(answer()), 6001);
    assert!(!data.loading(Read::Dashboard));
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let measure = page::measure(&setter, room);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let mut book = Book::default();
    let layout = Layout {
        locale: "en",
        room,
        measure,
        theme: &theme,
        clock: &clock,
        commands: ["Minimise", "Maximise", "Close"].map(String::from),
        dirty: false,
        note: false,
    };
    let mut shell = layout.mount(
        &data,
        &Hero::read("en", &data, data.now),
        &NoPlug,
        &mut book,
    );
    let mut tick = 6;
    for (next, age) in [(10, "11s ago"), (15, "16s ago"), (20, "21s ago")] {
        while tick < next {
            tick += 1;
            data.tick(tick * 1000, 0, false);
            assert_eq!(requests(&mut data), usize::from(tick == next));
        }
        data.now = 1800000000. + tick as f64;
        alloc::start();
        let reply = answer();
        let parsed = alloc::stop();
        assert!((1..60_000).contains(&parsed.bytes), "{parsed:?}");
        alloc::start();
        data.complete(Read::Dashboard, Ok(reply), tick * 1000);
        book.update(&mut View {
            tree: &mut shell.tree,
            host: shell.page,
            nodes: &mut shell.nodes,
            data: &data,
            locale: "en",
            theme: &theme,
            clock: &clock,
            room,
            measure,
            plug: &NoPlug,
        });
        if shell.tree.is_stale(room) {
            shell.tree.arrange_slots(room, measure, &shell.slots);
        }
        let applied = alloc::stop();
        assert!((1..220_000).contains(&applied.bytes), "{applied:?}");
        let mut found = 0;
        shell.tree.walk(|n| {
            if n.widget.is_some_and(|w| w.name() == age) {
                found += 1;
            }
        });
        assert_eq!(found, 1, "{age}");
    }
}
