//! The watcher and the relay of either version beside each other, as during an upgrade: every order of steps, with
//! Windows' own rule for a file that is renamed while another process deletes it (measured: both can succeed). What may
//! go wrong: a second copy, a relay that dies, the clock put back, an hour with its clean-up. By an independent reviewer.
//!
//! `run_relay.py` reads and removes the taken file and makes the marker afterwards; the crate's relay makes it first.
//! Deleting a file is two steps: open it for deletion, then delete what was opened, wherever it is by then. A reader
//! that does not share deletion (Python's `open`) waits meanwhile; Rust's `File::open` shares it and reads on.
use app_antigravity::relay::{
    Meaning, Outcome,
    watcher::{confirmed, withdraw},
    worker::Created,
};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Watch {
    /// relay.py: the removal alone proves a withdrawal.
    Published,
    /// `watcher::withdraw`.
    Crate,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Published,
    Crate { shares_deletion: bool },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    Nowhere,
    Drop,
    Part,
    Gone,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum W {
    Waiting,
    Opened(usize),
    Tried(bool),
    Ended(Meaning),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum R {
    Idle,
    Taken(usize),
    /// Published: read, not marked. Crate: marked, not read.
    Half(usize),
    Ready,
    Attempted,
    Answer(Meaning),
    Dead,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct S {
    files: [Place; 2],
    marked: bool,
    attempted: bool,
    children: u8,
    /// What the newest answer proves, even after a long sleep.
    answer: Option<Meaning>,
    late: bool,
    /// The watcher waits 50 s and a request lives for 30, so at the end of its wait the request is dead - unless the
    /// clock was put back meanwhile: the wait is counted by another clock.
    dead: bool,
    put_back: bool,
    copies: bool,
    w: W,
    r: [R; 2],
    mishaps: u8,
}
fn next(s: S, watch: Watch, side: [Side; 2]) -> Vec<(&'static str, S)> {
    let mut all = Vec::new();
    let mut go = |name, f: &dyn Fn(&mut S)| {
        let mut n = s;
        f(&mut n);
        all.push((name, n));
    };
    // This search permits either relay to take the same file. A published
    // participant therefore means the legacy drop, even if Rust gets there first.
    let durable = !side.contains(&Side::Published);
    match s.w {
        W::Waiting => {
            if let Some(meaning) = s.answer {
                let meaning = if watch == Watch::Crate && meaning == Meaning::NotStarted {
                    confirmed(Outcome::Expired, durable, !s.late).meaning()
                } else {
                    meaning
                };
                go("watcher reads the answer", &|n| n.w = W::Ended(meaning));
            }
            match s.files.iter().position(|f| *f == Place::Drop) {
                Some(f) => go("watcher opens the request for deletion", &|n| {
                    n.w = W::Opened(f);
                    n.dead = !n.put_back;
                }),
                None => go("watcher finds no request", &|n| {
                    n.w = W::Tried(false);
                    n.dead = !n.put_back;
                }),
            }
        }
        W::Opened(f) => go("watcher deletes what it opened", &|n| {
            n.files[f] = Place::Gone;
            n.w = W::Tried(true);
        }),
        W::Tried(removed) => go("watcher ends its wait", &|n| {
            let made = if n.marked {
                Created::Exists
            } else {
                Created::Made
            };
            let marked_at = if n.late { 5000.0 } else { 1050.0 };
            let end = match watch {
                Watch::Published if removed => Outcome::Withdrawn,
                Watch::Published => Outcome::Unanswered,
                Watch::Crate => {
                    confirmed(withdraw(removed, made, 1000.0, marked_at), durable, false)
                }
            };
            n.marked |= watch != Watch::Published;
            assert!(matches!(end, Outcome::Withdrawn | Outcome::Unanswered));
            n.w = W::Ended(end.meaning());
        }),
        W::Ended(_) => {}
    }
    for i in 0..2 {
        let mut set = |name, r: R, f: &dyn Fn(&mut S)| {
            go(name, &|n| {
                f(n);
                n.r[i] = r;
            })
        };
        let refused = R::Answer(Meaning::NotStarted);
        match (s.r[i], side[i]) {
            (R::Idle, _) => {
                for f in 0..2 {
                    if s.files[f] == Place::Drop {
                        set("relay takes it", R::Taken(f), &|n| n.files[f] = Place::Part);
                    }
                }
            }
            (R::Taken(f), Side::Published) => {
                if s.files[f] == Place::Gone {
                    set("relay finds it gone", R::Idle, &|_| ());
                } else if s.w != W::Opened(f) {
                    set("relay reads and removes it", R::Half(f), &|n| {
                        n.files[f] = Place::Gone
                    });
                }
            }
            (R::Half(_), Side::Published) | (R::Taken(_), Side::Crate { .. }) => {
                let on = match (s.marked, s.r[i], side[i]) {
                    (true, ..) => R::Idle,
                    (_, R::Taken(f), _) => R::Half(f),
                    _ => R::Ready,
                };
                set("relay makes the marker", on, &|n| n.marked = true);
            }
            (R::Half(f), Side::Crate { shares_deletion }) => {
                if s.files[f] == Place::Gone {
                    set("relay finds it gone", R::Idle, &|_| ());
                } else if shares_deletion || s.w != W::Opened(f) {
                    set("relay reads and removes it", R::Ready, &|n| {
                        n.files[f] = Place::Gone
                    });
                }
            }
            (R::Ready, _) => {
                set("relay refuses", refused, &|_| ());
                if !s.late && !s.dead {
                    let on = if s.attempted {
                        R::Answer(Meaning::Unclear)
                    } else {
                        R::Attempted
                    };
                    set("relay marks the attempt", on, &|n| n.attempted = true);
                }
            }
            (R::Attempted, _) => {
                set("relay refuses", refused, &|_| ());
                if !s.late && !s.dead {
                    set(
                        "relay starts the child",
                        R::Answer(Meaning::Accepted),
                        &|n| n.children += 1,
                    );
                }
            }
            (R::Answer(meaning), _) => set("relay answers", R::Idle, &|n| n.answer = Some(meaning)),
            (R::Dead, _) => {}
        }
        if s.mishaps > 0 && !matches!(s.r[i], R::Idle | R::Dead) {
            set("relay dies", R::Dead, &|n| n.mishaps -= 1);
        }
    }
    if s.mishaps > 0 {
        if s.copies && s.files[1] == Place::Nowhere && s.files[0] != Place::Drop {
            go("a second copy appears", &|n| {
                n.files[1] = Place::Drop;
                n.mishaps -= 1;
            });
        }
        if !s.put_back && s.w == W::Waiting {
            go("the clock is put back", &|n| {
                n.put_back = true;
                n.mishaps -= 1;
            });
        }
        if !s.late {
            go("an hour passes, with its clean-up", &|n| {
                n.late = true;
                if side.contains(&Side::Published) {
                    n.marked = false;
                    n.attempted = false;
                }
                n.files = n
                    .files
                    .map(|f| if f == Place::Part { Place::Gone } else { f });
                n.mishaps -= 1;
            });
        }
    }
    all
}
/// The shortest way to a request that is sent twice, or sent and called not sent; how many states there are; and how
/// many of them end unclear although nothing was sent and nothing can be any more.
fn play(
    watch: Watch,
    side: [Side; 2],
    mishaps: u8,
    copies: bool,
) -> (Option<Vec<&'static str>>, usize, usize) {
    let start = S {
        files: [Place::Drop, Place::Nowhere],
        marked: false,
        attempted: false,
        children: 0,
        answer: None,
        late: false,
        dead: false,
        put_back: false,
        copies,
        w: W::Waiting,
        r: [R::Idle; 2],
        mishaps,
    };
    let mut from: BTreeMap<S, Option<(S, &'static str)>> = BTreeMap::from([(start, None)]);
    let mut queue = VecDeque::from([start]);
    let mut stranded = 0;
    while let Some(s) = queue.pop_front() {
        if s.children > 1 || s.children == 1 && s.w == W::Ended(Meaning::NotStarted) {
            let (mut path, mut at) = (Vec::new(), s);
            while let Some((before, name)) = from[&at] {
                path.push(name);
                at = before;
            }
            path.reverse();
            return (Some(path), from.len(), stranded);
        }
        let moves = next(s, watch, side);
        stranded +=
            usize::from(moves.is_empty() && s.children == 0 && s.w == W::Ended(Meaning::Unclear));
        for (name, n) in moves {
            from.entry(n).or_insert_with(|| {
                queue.push_back(n);
                Some((s, name))
            });
        }
    }
    (None, from.len(), stranded)
}
const OLD: Side = Side::Published;
const NEW: Side = Side::Crate {
    shares_deletion: false,
};
const SHARING: Side = Side::Crate {
    shares_deletion: true,
};

#[test]
fn the_new_watcher_is_right_beside_every_relay() {
    for side in [
        [OLD, OLD],
        [OLD, NEW],
        [NEW, NEW],
        [OLD, SHARING],
        [SHARING, SHARING],
    ] {
        for mishaps in 0..=3 {
            let (found, states, stranded) = play(Watch::Crate, side, mishaps, true);
            println!(
                "{side:?}, {mishaps} mishaps: {states} states, {stranded} unclear without a send, {found:?}"
            );
            assert_eq!(found, None);
        }
    }
}
/// What the published watcher does. Without a second copy it is right beside the published relay
/// and beside a new one that does not share deletion.
#[test]
fn the_published_watcher_goes_wrong_only_with_a_copy() {
    for side in [[OLD, OLD], [NEW, NEW]] {
        for mishaps in 0..=3 {
            assert_eq!(play(Watch::Published, side, mishaps, false).0, None);
        }
        let found = play(Watch::Published, side, 1, true).0;
        println!("published watcher, {side:?}: {found:?}");
        assert!(found.is_some());
    }
}
/// Why `worker::Marked::read` asks for a file that is not shared for deletion: with Rust's own `File::open` a watcher
/// that still runs in Python calls a request withdrawn that is sent, once the clock is put back during its wait.
#[test]
fn a_relay_that_shares_deletion_is_not_safe_beside_the_published_watcher() {
    assert_eq!(play(Watch::Published, [SHARING, SHARING], 0, false).0, None);
    let found = play(Watch::Published, [SHARING, SHARING], 1, false).0;
    assert!(found.is_some_and(|path| path.contains(&"the clock is put back")));
    assert_eq!(play(Watch::Published, [NEW, NEW], 1, false).0, None);
}
