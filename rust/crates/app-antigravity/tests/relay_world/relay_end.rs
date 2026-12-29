//! The relay's steps in the played world: the real ones of `relay::worker`, with what each finds on disk.
use super::*;

impl World {
    pub(super) fn relay(&mut self, r: usize, act: Act, kind: Relays) {
        let place = self.place(r, kind);
        let fault = act == Act::Fault;
        let state = std::mem::replace(&mut self.relays[r], Relay::Idle);
        self.relays[r] = match (state, act) {
            (Relay::Idle, Act::Take(n)) => {
                let raw = self.pending[n].take().expect("a file");
                self.parts[n].push(raw);
                let taken =
                    Taken::new(&format!("{}.json", IDS[n]), true).expect("a request's name");
                Relay::Taken(n, taken)
            }
            (Relay::Taken(n, taken), _) => taken
                .mark(self.mark(n, fault))
                .map_or(Relay::Idle, |marked| Relay::Marked(n, marked)),
            (Relay::Marked(n, marked), _) => {
                // Cleaned up after an hour, or held by something: it cannot be read.
                let raw = self.parts[n].pop().filter(|_| !fault);
                match marked.read(raw.as_ref().map(String::as_bytes), self.now) {
                    (reply, Ok(request)) => Relay::Read(n, reply, request),
                    (reply, Err(outcome)) => Relay::Answering(n, reply, outcome),
                }
            }
            (Relay::Read(n, reply, request), _) => {
                match Ready::new(request, self.now, &place, true) {
                    Ok(ready) => Relay::Ready(n, reply, ready),
                    Err(outcome) => Relay::Answering(n, reply, outcome),
                }
            }
            (Relay::Ready(n, reply, ready), _) => {
                let rows = [ClaimRow {
                    interruption_id: KEY,
                    marker: MARK,
                    home_key: RECORD_HOME,
                    submitting: self.submitting,
                    legacy: false,
                    submitted_at: Some(self.claimed_at),
                }];
                let evidence = Evidence::Recovery {
                    rows: &rows,
                    record_home_key: RECORD_HOME,
                    permitted: Some(self.submitting),
                    unchanged: Some(true),
                    // The transcript may show nothing of a child yet, so it is no help here.
                    same_stop: Some(true),
                };
                match ready.permit(&evidence) {
                    Ok(permitted) => {
                        self.lock = Some(r);
                        Relay::Permitted(n, reply, permitted)
                    }
                    Err(outcome) => Relay::Answering(n, reply, outcome),
                }
            }
            (Relay::Permitted(n, reply, permitted), _) => {
                let name = permitted.marker_file().to_owned();
                let made = match (self.attempts.contains(&name), fault) {
                    (true, false) => Created::Exists,
                    (true, true) => Created::Unknown,
                    (false, true) => Created::Failed,
                    (false, false) => {
                        self.attempts.insert(name);
                        Created::Made
                    }
                };
                match permitted.attempt(made) {
                    Ok(attempted) => Relay::Attempted(n, reply, attempted),
                    Err(outcome) => Relay::Answering(n, reply, outcome),
                }
            }
            (Relay::Attempted(n, reply, attempted), _) => {
                let host = Host {
                    stopping: false,
                    app_alive: Some(true),
                    plugin_enabled: Some(true),
                };
                match attempted.last_check(self.now, &place, host) {
                    Ok(launch) => Relay::Launch(n, reply, launch),
                    Err(outcome) => Relay::Answering(n, reply, outcome),
                }
            }
            (Relay::Launch(n, reply, launch), act) => {
                assert_eq!(launch.arguments()[2], UUID);
                let end = match act {
                    Act::Exit(ChildCode::Good) => ChildEnd::Exited(0),
                    Act::Exit(ChildCode::Bad) => ChildEnd::Exited(1),
                    Act::Exit(ChildCode::Late) => ChildEnd::TimedOut,
                    Act::Exit(ChildCode::Lost) => ChildEnd::Lost,
                    _ => ChildEnd::NeverStarted,
                };
                self.children[n] += u8::from(end != ChildEnd::NeverStarted);
                Relay::Answering(n, reply, launch.ended(end, true))
            }
            (Relay::Answering(n, reply, outcome), _) => {
                self.results[n] = Some(reply.document(outcome, self.now).to_string());
                Relay::Idle
            }
            (state, act) => panic!("{act:?} in {state:?}"),
        };
        // The store's lock is held from the permission to the child's start, and by nobody else.
        let holds = matches!(
            self.relays[r],
            Relay::Permitted(..) | Relay::Attempted(..) | Relay::Launch(..)
        );
        if self.lock == Some(r) && !holds {
            self.lock = None;
        }
    }
}
