//! An app with two pools, two windows each: Antigravity's shape.

use crate::rig::{Rig, join};
use crate::world::*;
use car_appjoin::{AppBackend, AppSource, Backend, Source, UsageImage};

const HOUR: f64 = 3_600.0;

fn who(world: &World) -> Vec<String> {
    let acts = world.acts.borrow();
    let name = |act: &(f64, String)| act.1.split(' ').next().unwrap().to_owned();
    acts.iter().map(name).collect()
}

/// Two conversations stopped, one of each pool. The first pool resets at `RESET`, the other ten hours later.
fn two(told: bool) -> (std::rc::Rc<World>, String, String, Rig) {
    let world = World::new(&TWO);
    let early = world.stopped(1, "one");
    let late = world.stopped(2, "two");
    let until = RESET + 10.0 * HOUR;
    world.with(&late, |talk| talk.turns[0].reset = Some(until));
    for (name, pool) in world.pools.borrow_mut().iter_mut() {
        pool.told = told;
        if *name == "two" {
            pool.reset = until;
        }
    }
    let rig = Rig::new(&world);
    (world, early, late, rig)
}

#[test]
fn the_room_of_one_pool_never_opens_the_other() {
    for told in [true, false] {
        let (world, early, late, mut rig) = two(told);
        rig.run(RESET - 10.0, 300.0);
        assert_eq!(world.sent(), 0, "told {told}");
        rig.run(RESET + 9.0 * HOUR, 300.0);
        assert_eq!(
            who(&world),
            std::slice::from_ref(&early),
            "told {told}: {:?}",
            rig.log.borrow()
        );
        rig.run(RESET + 11.0 * HOUR, 120.0);
        assert_eq!(
            who(&world),
            [early, late],
            "told {told}: {:?}",
            rig.log.borrow()
        );
    }
}

#[test]
fn a_pool_nobody_knows_opens_nothing() {
    let (world, _, _, mut rig) = two(false);
    world.blank.borrow_mut().insert("pool");
    rig.run(RESET + 12.0 * HOUR, 300.0);
    assert_eq!(world.sent(), 0);
}

#[test]
fn a_stop_without_a_written_reset_waits_for_a_reading() {
    let (world, early, _, mut rig) = two(false);
    world.with(&early, |talk| talk.turns[0].reset = None);
    rig.run(RESET + 9.0 * HOUR, 300.0);
    assert_eq!(world.sent(), 0, "nothing says that the limit is over");
    world.pools.borrow_mut().get_mut("one").unwrap().told = true;
    rig.run(RESET + 9.5 * HOUR, 60.0);
    assert_eq!(who(&world), [early], "{:?}", rig.log.borrow());
}

/// The engine keeps a reading for half a minute, as long as the image stays the same.
#[test]
fn a_reading_of_one_conversation_is_never_taken_for_another() {
    let (world, early, late, _rig) = two(true);
    world.clock.set(RESET + 10.0);
    let join = join(&world);
    let (source, backend) = (AppSource(join.clone()), AppBackend(join));
    let scanned = source.latest_failures(STOP - 100.0, &[], false, false);
    assert_eq!(scanned.map(|rows| rows.len()), Ok(2));
    let read = |thread: &str| {
        backend.usage_about(thread);
        backend.usage().unwrap();
        match backend.usage_image() {
            Some(UsageImage::File(image)) => image,
            _ => panic!("a reading has an image"),
        }
    };
    let first = read(&early);
    assert_eq!(first, read(&early), "one conversation, one image");
    backend.usage_about(&late);
    assert!(
        backend.usage_image().is_none(),
        "the reading is not this one's"
    );
    assert_ne!(first, read(&late));
}
