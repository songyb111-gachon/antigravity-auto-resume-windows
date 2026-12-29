//! The files, the two relays and the watchers of `relay_play.rs`, kept in memory, and every move they can make.
mod relay_end;
use app_antigravity::relay::{
    Meaning, Outcome,
    crash::{Aftermath, Traces, aftermath},
    document::{Identity, Reply, Request},
    watcher::{Draft, DraftFacts, withdraw},
    worker::{
        Attempted, ChildEnd, ClaimRow, Created, Evidence, Host, Launch, Marked, Permitted, Place,
        Ready, Taken,
    },
};
use std::collections::BTreeSet;

pub const IDS: [&str; 2] = [
    "00000000000000000000000000000000",
    "11111111111111111111111111111111",
];
pub const UUID: &str = "12345678-1234-4234-8234-123456789abc";
pub const KEY: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
pub const HOME: &str = "a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1";
pub const RECORD_HOME: &str = "d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4d4";
pub const MARK: &str = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Move {
    /// The watcher writes request `n`; it may end right there.
    Publish(usize),
    /// It looks for the answer.
    Look(usize),
    /// Its wait has ended: it removes the request, and makes the marker of its ID afterwards.
    Remove(usize),
    Close(usize),
    /// It ends without a word, and a later run reads what is left.
    WatcherCrash(usize),
    Recover(usize),
    /// The core lets the recovery be tried again, with a new reservation.
    Release,
    Relay(usize, Act),
    RelayCrash(usize),
    /// A second copy of the first request appears in the drop.
    Copy,
    /// The second request is written for the reservation the first one still has.
    Second,
    /// The heartbeat becomes the other relay's.
    Replace,
    Expire,
    TakeConsentBack,
    /// The clock is put right, back by less than the life of a request.
    ClockBack,
    HourPasses,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Act {
    Take(usize),
    Go,
    /// The step's file fault, or its other end.
    Fault,
    Exit(ChildCode),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChildCode {
    Good,
    Bad,
    Late,
    Lost,
}

#[derive(Debug)]
pub enum Watcher {
    Idle,
    Waiting(Request),
    Removed(Request, bool),
    Crashed(Request),
    /// Told the core: what this request came to.
    Ended(Meaning),
}
#[derive(Debug)]
pub enum Relay {
    Idle,
    Taken(usize, Taken),
    Marked(usize, Marked),
    Read(usize, Reply, Request),
    Ready(usize, Reply, Ready),
    Permitted(usize, Reply, Permitted),
    Attempted(usize, Reply, Attempted),
    Launch(usize, Reply, Launch),
    Answering(usize, Reply, Outcome),
    Dead,
}
#[derive(Debug)]
pub struct World {
    pub now: f64,
    /// The reservation in the store: when it was claimed, and whether a send may still go for it.
    pub claimed_at: f64,
    pub submitting: bool,
    pub released: bool,
    pub pending: [Option<String>; 2],
    pub written: [Option<String>; 2],
    pub parts: [Vec<String>; 2],
    pub marked: [bool; 2],
    pub attempts: BTreeSet<String>,
    pub results: [Option<String>; 2],
    pub watchers: [Watcher; 2],
    pub relays: [Relay; 2],
    pub lock: Option<usize>,
    pub beat: usize,
    pub children: [u8; 2],
    pub copied: bool,
    pub second: bool,
    pub hour: bool,
    pub put_back: bool,
}
/// How the two relays are told apart. `Twins` is worse than anything that can run: two that both think the
/// heartbeat is theirs, so that only the markers keep them apart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Relays {
    Twins,
    Replacement,
}

impl World {
    pub fn new() -> Self {
        Self {
            now: 1000.0,
            claimed_at: 990.0,
            submitting: true,
            released: false,
            pending: [None, None],
            written: [None, None],
            parts: [Vec::new(), Vec::new()],
            marked: [false; 2],
            attempts: BTreeSet::new(),
            results: [None, None],
            watchers: [Watcher::Idle, Watcher::Idle],
            relays: [Relay::Idle, Relay::Idle],
            lock: None,
            beat: 0,
            children: [0; 2],
            copied: false,
            second: false,
            hour: false,
            put_back: false,
        }
    }
    fn identity(relay: usize, kind: Relays) -> Identity {
        Identity {
            pid: if kind == Relays::Twins {
                1
            } else {
                relay as u64 + 1
            },
            started_at: 900.0,
        }
    }
    fn place(&self, relay: usize, kind: Relays) -> Place<'static> {
        let beat = Some(Self::identity(self.beat, kind));
        Place {
            own: Self::identity(relay, kind),
            beat_before: beat,
            beat_after: beat,
            home_key: Some(HOME),
            idle: Some(true),
        }
    }
    fn publish(&mut self, n: usize, kind: Relays) {
        let text = format!("Go on. {MARK}");
        let request = Draft::new(DraftFacts {
            id: IDS[n],
            conversation: UUID,
            text: &text,
            relay: Some(Self::identity(self.beat, kind)),
            home_key: Some(HOME),
            record_claim: None,
        })
        .expect("a draft")
        .publish(Some(self.submitting), self.now, 50.0)
        .expect("consent");
        let raw = request.document().to_string();
        self.pending[n] = Some(raw.clone());
        self.written[n] = Some(raw);
        self.watchers[n] = Watcher::Waiting(request);
    }
    /// Make the marker of request `n`'s ID.
    fn mark(&mut self, n: usize, fault: bool) -> Created {
        match (self.marked[n], fault) {
            (true, _) => Created::Exists,
            (false, true) => Created::Failed,
            (false, false) => {
                self.marked[n] = true;
                Created::Made
            }
        }
    }

    /// Every move open now.
    pub fn moves(&self) -> Vec<Move> {
        let mut all = Vec::new();
        for n in 0..2 {
            match &self.watchers[n] {
                Watcher::Idle if self.lock.is_none() && self.submitting => {
                    if n == 0 || self.released {
                        all.push(Move::Publish(n));
                    } else if !self.hour && self.written[0].is_some() && self.now < 1030.0 {
                        all.push(Move::Second);
                    }
                }
                Watcher::Waiting(_) => {
                    all.extend([Move::Look(n), Move::Remove(n), Move::WatcherCrash(n)]);
                }
                Watcher::Removed(..) => all.extend([Move::Close(n), Move::WatcherCrash(n)]),
                Watcher::Crashed(_) => all.push(Move::Recover(n)),
                Watcher::Idle | Watcher::Ended(_) => {}
            }
        }
        let over = |w: &Watcher| matches!(w, Watcher::Ended(Meaning::NotStarted));
        if over(&self.watchers[0]) && !self.second && !self.released && self.lock.is_none() {
            all.push(Move::Release);
        }
        for (r, relay) in self.relays.iter().enumerate() {
            let go = |act| Move::Relay(r, act);
            match relay {
                Relay::Idle => {
                    for (n, file) in self.pending.iter().enumerate() {
                        if file.is_some() {
                            all.push(go(Act::Take(n)));
                        }
                    }
                }
                Relay::Dead => {}
                Relay::Ready(..) if self.lock.is_some() => {}
                Relay::Launch(..) => {
                    let ends = [
                        ChildCode::Good,
                        ChildCode::Bad,
                        ChildCode::Late,
                        ChildCode::Lost,
                    ];
                    all.extend(ends.map(|end| go(Act::Exit(end))));
                    all.push(go(Act::Fault));
                }
                Relay::Taken(..) | Relay::Marked(..) | Relay::Permitted(..) => {
                    all.extend([go(Act::Go), go(Act::Fault)]);
                }
                _ => all.push(go(Act::Go)),
            }
            if !matches!(relay, Relay::Idle | Relay::Dead) {
                all.push(Move::RelayCrash(r));
            }
        }
        if !self.copied && self.written[0].is_some() && self.pending[0].is_none() {
            all.push(Move::Copy);
        }
        if self.beat == 0 {
            all.push(Move::Replace);
        }
        if self.now < 1030.0 {
            all.push(Move::Expire);
        }
        if !self.put_back && self.written[0].is_some() {
            all.push(Move::ClockBack);
        }
        if self.submitting && !self.released && self.lock.is_none() {
            all.push(Move::TakeConsentBack);
        }
        if !self.hour && self.lock.is_none() && self.written[0].is_some() {
            all.push(Move::HourPasses);
        }
        all
    }

    pub fn step(&mut self, one: Move, kind: Relays) {
        match one {
            Move::Publish(n) => self.publish(n, kind),
            Move::Second => {
                self.second = true;
                self.publish(1, kind);
            }
            Move::Copy => {
                self.copied = true;
                self.pending[0] = self.written[0].clone();
            }
            Move::Replace => self.beat = 1,
            Move::Expire => self.now = 1030.0,
            Move::TakeConsentBack => self.submitting = false,
            Move::ClockBack => {
                self.put_back = true;
                self.now -= 20.0;
            }
            Move::HourPasses => {
                self.hour = true;
                self.now = 5000.0;
                self.parts = [Vec::new(), Vec::new()];
                if app_antigravity::relay::name::FileKind::Marker.may_remove(4000.0) {
                    self.marked = [false; 2];
                    self.attempts.clear();
                }
            }
            Move::Release => {
                self.released = true;
                self.claimed_at = self.now;
                self.submitting = true;
            }
            Move::RelayCrash(r) => {
                self.relays[r] = Relay::Dead;
                if self.lock == Some(r) {
                    self.lock = None;
                }
            }
            Move::Relay(r, act) => self.relay(r, act, kind),
            Move::Look(n)
            | Move::Remove(n)
            | Move::Close(n)
            | Move::WatcherCrash(n)
            | Move::Recover(n) => {
                self.watcher(n, one);
            }
        }
    }
    fn watcher(&mut self, n: usize, one: Move) {
        let state = std::mem::replace(&mut self.watchers[n], Watcher::Idle);
        self.watchers[n] = match (state, one) {
            (Watcher::Waiting(request), Move::Look(_)) => {
                let found = self.results[n]
                    .as_ref()
                    .and_then(|raw| request.read_answer(raw.as_bytes()));
                match found {
                    Some(outcome) => Watcher::Ended(outcome.meaning()),
                    None => Watcher::Waiting(request),
                }
            }
            (Watcher::Waiting(request), Move::Remove(_)) => {
                Watcher::Removed(request, self.pending[n].take().is_some())
            }
            (Watcher::Removed(request, removed), Move::Close(_)) => {
                let made = self.mark(n, false);
                Watcher::Ended(withdraw(removed, made, request.created_at(), self.now).meaning())
            }
            (Watcher::Waiting(request) | Watcher::Removed(request, _), Move::WatcherCrash(_)) => {
                Watcher::Crashed(request)
            }
            (Watcher::Crashed(request), Move::Recover(_)) => {
                let traces = Traces {
                    pending: Some(self.pending[n].is_some()),
                    taken: Some(!self.parts[n].is_empty()),
                    marked: Some(self.marked[n]),
                    attempted: Some(!self.attempts.is_empty()),
                    answer: self.results[n]
                        .as_ref()
                        .and_then(|raw| request.read_answer(raw.as_bytes())),
                    only_request: !self.second,
                };
                match aftermath(&traces) {
                    Aftermath::StillInDrop => {
                        Watcher::Removed(request, self.pending[n].take().is_some())
                    }
                    Aftermath::Accepted => Watcher::Ended(Meaning::Accepted),
                    Aftermath::NotStarted(_) => Watcher::Ended(Meaning::NotStarted),
                    Aftermath::Unclear => Watcher::Ended(Meaning::Unclear),
                }
            }
            (state, one) => panic!("{one:?} in {state:?}"),
        };
    }
    /// The state without what no later step can read: the text of files whose text is fixed, and results nobody waits for.
    pub fn key(&self) -> String {
        let read = |n: usize| match self.watchers[n] {
            Watcher::Ended(_) => None,
            _ => self.results[n].as_deref(),
        };
        format!(
            "{:?}",
            (
                (
                    self.now,
                    self.claimed_at,
                    self.submitting,
                    self.released,
                    self.lock,
                    self.beat
                ),
                [0, 1].map(|n| (
                    self.pending[n].is_some(),
                    self.parts[n].len(),
                    self.marked[n],
                    read(n)
                )),
                (
                    &self.attempts,
                    &self.watchers,
                    &self.relays,
                    self.children,
                    self.copied,
                    self.second,
                    self.hour,
                    self.put_back
                ),
            )
        )
    }

    /// What must hold in every state.
    pub fn check(&self, path: &[Move]) {
        let sent = self.children[0] + self.children[1];
        assert!(sent <= 1, "one recovery was sent {sent} times: {path:?}");
        for (watcher, children) in self.watchers.iter().zip(self.children) {
            match watcher {
                Watcher::Ended(Meaning::NotStarted) => {
                    assert_eq!(children, 0, "called not sent: {path:?}")
                }
                Watcher::Ended(Meaning::Accepted) => {
                    assert_eq!(children, 1, "called accepted: {path:?}")
                }
                _ => {}
            }
        }
    }
}
