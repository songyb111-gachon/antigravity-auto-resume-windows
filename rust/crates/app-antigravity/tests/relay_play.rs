//! The watcher against the relay: every order of steps and every crash point, over files kept in memory.
//!
//! The steps are the real ones (`relay::watcher`, `relay::worker`, `relay::crash`). None of their values can be
//! copied, so each state is reached again from the start by its list of moves. What may go wrong beside a crash: a
//! second copy of a request in the drop, a second request for one reservation, a relay replaced by another, a marker
//! that cannot be made, a file that cannot be read, time running out, consent taken back, the clock put back, an
//! hour's clean-up.
mod relay_world;
use app_antigravity::relay::Meaning;
use relay_world::{Act, Move, Relays, Watcher, World};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
};

fn replay(path: &[Move], kind: Relays) -> World {
    let mut world = World::new();
    for one in path {
        world.step(*one, kind);
    }
    world
}
/// Whether a move is a mishap rather than a step of the two ends' ordinary work.
fn mishap(one: Move) -> bool {
    !matches!(
        one,
        Move::Publish(_)
            | Move::Look(_)
            | Move::Remove(_)
            | Move::Close(_)
            | Move::Recover(_)
            | Move::Release
            | Move::Relay(_, Act::Take(_) | Act::Go | Act::Exit(_))
    )
}
/// Visit every state that ordinary steps in any order and at most `mishaps` mishaps reach, and count what was seen.
/// States reached with fewer mishaps are visited first, so a known state has nothing new to show.
fn play(kind: Relays, mishaps: usize) -> (usize, BTreeMap<&'static str, usize>) {
    let mut known = HashSet::new();
    let mut ends = BTreeMap::new();
    let mut queue: VecDeque<(usize, Vec<Move>)> = VecDeque::from([(0, Vec::new())]);
    // The state to go on from without building it again: one step past the last one.
    let mut held = None;
    while let Some((used, path, mut world)) = held.take().or_else(|| {
        let (used, path) = queue.pop_front()?;
        let world = replay(&path, kind);
        Some((used, path, world))
    }) {
        world.check(&path);
        let mut key = DefaultHasher::new();
        world.key().hash(&mut key);
        if !known.insert(key.finish()) {
            continue;
        }
        let sent = world.children[0] + world.children[1];
        let ended = |m| {
            world
                .watchers
                .iter()
                .any(|w| matches!(w, Watcher::Ended(e) if *e == m))
        };
        for (what, seen) in [
            ("sent", sent == 1),
            ("sent and accepted", ended(Meaning::Accepted)),
            ("sent and unclear", sent == 1 && ended(Meaning::Unclear)),
            (
                "sent on the second try",
                world.released && world.children[1] == 1,
            ),
            ("sent with a copy about", world.copied && sent == 1),
            (
                "sent with a second request about",
                world.second && sent == 1,
            ),
        ] {
            *ends.entry(what).or_default() += usize::from(seen);
        }
        let mut moves = world.moves();
        moves.sort_by_key(|one| mishap(*one));
        let ordinary = moves.partition_point(|one| !mishap(*one));
        for (at, one) in moves.into_iter().enumerate().rev() {
            let mut longer = path.clone();
            longer.push(one);
            if at >= ordinary {
                if used < mishaps {
                    queue.push_back((used + 1, longer));
                }
            } else if at > 0 {
                queue.push_front((used, longer));
            } else {
                world.step(one, kind);
                held = Some((used, longer, world));
                break;
            }
        }
    }
    (known.len(), ends)
}

fn play_and_tell(kind: Relays, mishaps: usize) {
    let (states, ends) = play(kind, mishaps);
    println!("{kind:?}, up to {mishaps} mishaps: {states} states, {ends:?}");
    assert!(
        ends.values().all(|n| *n > 0),
        "something was never reached: {ends:?}"
    );
}

#[test]
fn no_order_of_steps_sends_twice_or_hides_a_send() {
    play_and_tell(Relays::Replacement, 1);
    play_and_tell(Relays::Twins, 1);
}

/// Every pair of mishaps at every two points. Some minutes in a debug build:
/// `cargo test -p app-antigravity --test relay_play -- --ignored --nocapture`.
#[test]
#[ignore = "takes minutes; run it after a change to the relay"]
fn no_pair_of_mishaps_does_either() {
    play_and_tell(Relays::Replacement, 2);
    play_and_tell(Relays::Twins, 2);
}
