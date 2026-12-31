//! What came after a stop: our own message, whose turn it began, how that turn ended, and what others wrote.
//!
//! One question to the app is one [`History`]. A list with a hole in it answers "yes" where the thing was seen and is
//! an error where it was not.

use crate::join::{Join, UNREAD};
use crate::rows::{outcome, row};
use car_machine::app::error::{Answer, Coverage, Found};
use car_machine::app::evidence::{
    Anchor, Copies, FirstMessage, History, Joined, LaterTurn, Message, Origin, Position, TurnEnd,
    TurnOutcome,
};
use car_machine::app::ids::{ClientId, EventId, Marker, Sequence, TurnId};
use car_machine::app::traits::{HistoryRequest, Proof};
use car_machine::json::{Map, Value};
use car_machine::pyval::Py;

/// What the engine asks one turn about, whichever of its two names it was given.
struct Turn {
    /// The name the turn's messages stand under. `None`: the failure is known, and nobody said which turn it ended.
    began: Option<TurnId>,
}

fn known<T>(answer: Answer<T>) -> Py<T> {
    match answer {
        Answer::Known(value) => Ok(value),
        Answer::Unknown(_) => Err(UNREAD),
    }
}

fn has(message: &Message, proof: &Proof) -> bool {
    match proof {
        Proof::Marker(marker) => message.markers.contains(marker),
        Proof::Client(client) => message.client_id.as_ref() == Some(client),
        Proof::Turn => false,
    }
}

fn index(position: &Answer<Position>) -> Option<i64> {
    match position {
        Answer::Known(position) => Some(position.index.get()),
        Answer::Unknown(_) => None,
    }
}

fn turn_word(turn: &Answer<TurnId>) -> Value {
    match turn {
        Answer::Known(turn) => Value::from(turn.as_str()),
        Answer::Unknown(_) => Value::Null,
    }
}

impl Join {
    /// Our proof in the product's own spelling. Text that is not one is an error: it would be found nowhere.
    pub(crate) fn proof(&self, text: &str) -> Py<Proof> {
        let product = self.spec.product.id;
        Marker::read(product, text)
            .map(Proof::Marker)
            .or_else(|| ClientId::read(product, text).map(Proof::Client))
            .ok_or(UNREAD)
    }

    fn history(
        &self,
        thread: &str,
        after: &Anchor,
        outcome_of: Option<TurnId>,
        proof: Option<Proof>,
    ) -> Py<History> {
        let request = HistoryRequest {
            conversation: self.conversation(thread)?,
            after: after.clone(),
            outcome_of,
            proof,
        };
        let found: History = self.read(|reader| reader.history(&request))?;
        // Nothing before the stop is an answer about what came after it.
        let before = |position: &Answer<Position>| {
            index(position).is_some_and(|index| index <= after.index.get())
        };
        let early = found.messages.items.iter().any(|one| before(&one.position))
            || matches!(&found.later, Answer::Known(later)
                if later.items.iter().any(|turn| before(&turn.position)));
        if early || found.conversation != request.conversation {
            return Err(UNREAD);
        }
        Ok(found)
    }

    /// The stop a proof belongs to. The engine tells every record before it asks about one.
    fn anchor_of(&self, thread: &str, proof: &str) -> Py<Anchor> {
        let memory = self.memory.borrow();
        let stop = memory.proved(thread, proof).ok_or(UNREAD)?;
        Ok(stop.anchor.clone())
    }

    fn anchor(&self, thread: &str, place: &Value, event: Option<&str>) -> Py<Anchor> {
        let index = match place {
            Value::Int(place) => place.as_i64().and_then(Sequence::new).ok_or(UNREAD)?,
            _ => return Err(UNREAD),
        };
        let event = match event {
            Some(event) => EventId::read(self.spec.product.id, event).ok_or(UNREAD)?,
            None => {
                let newest = self.stop(thread)?.anchor;
                if newest.index != index {
                    return Err(UNREAD);
                }
                newest.event
            }
        };
        Ok(Anchor { event, index })
    }

    fn turn(&self, thread: &str, turn: &str) -> Py<Turn> {
        let memory = self.memory.borrow();
        if let Some(stop) = memory.event(thread, turn) {
            let began = match &stop.initiated_by {
                Answer::Known(turn) => Some(turn.clone()),
                Answer::Unknown(_) => None,
            };
            return Ok(Turn { began });
        }
        let began = TurnId::read(self.spec.product.id, turn).ok_or(UNREAD)?;
        Ok(Turn { began: Some(began) })
    }

    /// The name of the turn that this stop ended, where it is known that it is another than the stop's own.
    pub(crate) fn began(&self, thread: &str, event: &str) -> Py<Option<String>> {
        let turn = self.turn(thread, event)?.began.ok_or(UNREAD)?;
        Ok((turn.as_str() != event).then(|| turn.as_str().to_owned()))
    }

    // A raw hit still blocks a send, but only the route's origin can bind a
    // turn. Even that origin could be a copy while the original is queued.
    fn verify_arrival(&self, thread: &str, history: &History, proof: &Proof) -> Py<()> {
        let mut seen = false;
        for message in history.messages.items.iter().filter(|one| has(one, proof)) {
            if !message
                .origin
                .holds(|origin| *origin == self.route.arrives_as)
            {
                return Err(UNREAD);
            }
            if let Proof::Marker(marker) = proof
                && message.markers.iter().filter(|one| *one == marker).count() != 1
            {
                return Err(UNREAD);
            }
            seen = true;
        }
        if seen && self.own_waiting(thread, proof)? != 0 {
            return Err(UNREAD);
        }
        Ok(())
    }

    /// `marker_rows(thread, proof)`: every message of the history that carries our proof.
    pub(crate) fn delivered(&self, thread: &str, proof: &str) -> Py<Vec<Map>> {
        let (wanted, after) = (self.proof(proof)?, self.anchor_of(thread, proof)?);
        let found = self.history(thread, &after, None, Some(wanted.clone()))?;
        self.verify_arrival(thread, &found, &wanted)?;
        let ours: Vec<&Message> = found
            .messages
            .items
            .iter()
            .filter(|message| has(message, &wanted))
            .collect();
        // One seen beside a hole could be one of two. Two are two, whatever else there is.
        if ours.len() < 2 && found.messages.coverage != Coverage::Whole {
            return Err(UNREAD);
        }
        if let Answer::Known(copies) = self.copies(thread, &wanted) {
            let agrees = match copies {
                Copies::None => ours.is_empty(),
                Copies::One => ours.len() == 1,
                Copies::Multiple => ours.len() > 1,
            };
            if !agrees {
                return Err(UNREAD);
            }
        }
        Ok(ours
            .into_iter()
            .map(|message| arrived(message, &found.later))
            .collect())
    }

    fn copies(&self, thread: &str, proof: &Proof) -> Answer<Copies> {
        let counts = self
            .conversation(thread)
            .and_then(|conversation| self.read(|reader| reader.proof_counts(&conversation, proof)));
        counts.map_or(Answer::of(None, "counts_unread"), |counts| counts.copies)
    }

    /// `later_turns(thread, ordinal, turn, proof)`: every turn after a stop, and whose each one is.
    pub(crate) fn turns_after(
        &self,
        thread: &str,
        place: &Value,
        event: Option<&str>,
        proof: &str,
    ) -> Py<Vec<Map>> {
        let after = self.anchor(thread, place, event)?;
        let found = self.history(thread, &after, None, Some(self.proof(proof)?))?;
        let later = whole(known(found.later)?)?;
        Ok(later.iter().map(later_row).collect())
    }

    /// `progress(thread, ordinal, turn)`: whether anything at all came after a stop.
    pub(crate) fn moved_since(&self, thread: &str, place: &Value, event: Option<&str>) -> Py<Map> {
        let after = self.anchor(thread, place, event)?;
        let found = self.history(thread, &after, None, None)?;
        let later = known(found.later)?;
        let completed = later.items.iter().map(|turn| turn.outcome);
        let completed =
            Answer::every(completed.map(|end| end.map(|end| end != TurnOutcome::Completed)));
        let completed = match completed {
            Answer::Known(none) => !none,
            Answer::Unknown(_) if later.items.is_empty() => false,
            Answer::Unknown(_) => return Err(UNREAD),
        };
        let any = known(later.any(|_| true))?;
        let mut unsure = false;
        let replied = known(found.messages.any(|message| {
            unsure |= message.origin.why_unknown().is_some();
            message.origin.holds(|origin| *origin == Origin::Assistant)
        }))?;
        if unsure && !replied {
            return Err(UNREAD);
        }
        Ok(row(vec![
            ("later_turn", Value::Bool(any)),
            ("later_completed", Value::Bool(completed)),
            ("assistant_reply", Value::Bool(replied)),
        ]))
    }

    /// `turn_markers(thread, turn, proofs)`: which of our proofs stand in the messages of this turn.
    pub(crate) fn proofs_in(&self, thread: &str, turn: &str, proofs: &[String]) -> Py<Vec<String>> {
        let turn = self.turn(thread, turn)?;
        let mut present = Vec::new();
        for text in proofs {
            let (proof, after) = (self.proof(text)?, self.anchor_of(thread, text)?);
            let found = self.history(thread, &after, None, Some(proof.clone()))?;
            self.verify_arrival(thread, &found, &proof)?;
            let ours = |message: &&Message| has(message, &proof);
            let mut here = false;
            for message in found.messages.items.iter().filter(ours) {
                here |= known(message.turn.clone())? == *turn.began.as_ref().ok_or(UNREAD)?;
            }
            if !here && found.messages.coverage != Coverage::Whole {
                return Err(UNREAD);
            }
            if here {
                present.push(text.clone());
            }
        }
        Ok(present)
    }

    /// `turn_progress(thread, turn)`: whether the turn that stopped did anything. `None` puts the stop off.
    pub(crate) fn progress_of(&self, thread: &str, turn: &str) -> Py<Option<bool>> {
        let (after, told) = {
            let memory = self.memory.borrow();
            let Some(stop) = memory.event(thread, turn) else {
                return Ok(None);
            };
            if let Answer::Known(progress) = stop.progress {
                return Ok(Some(progress));
            }
            let Answer::Known(began) = &stop.initiated_by else {
                return Ok(None);
            };
            // Its turn began at or before the stop, so the place to look from is an older stop's.
            let Some(before) = memory.before(thread, stop) else {
                return Ok(None);
            };
            (before.anchor.clone(), began.clone())
        };
        let found = self.history(thread, &after, Some(told), None);
        Ok(match found.map(|found| found.outcome) {
            Ok(Answer::Known(end)) => match end.progress {
                Answer::Known(progress) => Some(progress),
                Answer::Unknown(_) => None,
            },
            _ => None,
        })
    }

    /// `turn_observation(thread, turn, proof)`: how one turn went. What is missing of it makes it unread, never quiet.
    pub(crate) fn observed(&self, thread: &str, turn: &str, proof: &str) -> Py<Map> {
        let turn = self.turn(thread, turn)?.began.ok_or(UNREAD)?;
        let (wanted, after) = (self.proof(proof)?, self.anchor_of(thread, proof)?);
        let request = Some(turn.clone());
        let found = self.history(thread, &after, request, Some(wanted.clone()))?;
        self.verify_arrival(thread, &found, &wanted)?;
        let joined = joined(&found, &turn, &wanted);
        let end = known(found.outcome)?;
        let later = known(found.later)?;
        // A turn that did not come after the stop is not its continuation.
        let place = index(&end.position).filter(|place| *place > after.index.get());
        let place = place.ok_or(UNREAD)?;
        let over = later.any(|one| index(&one.position).is_some_and(|index| index > place));
        let ours = ours_in(&found.messages, &turn, &wanted)?;
        observation(&end, (known(joined)?, ours), known(over)?, place)
    }

    /// `marker_presence(thread, proof)`: whether our proof stands anywhere already.
    pub(crate) fn presence(&self, thread: &str, proof: &str) -> Py<Map> {
        let (wanted, after) = (self.proof(proof)?, self.anchor_of(thread, proof)?);
        let conversation = self.conversation(thread)?;
        let counts = self.read(|reader| reader.proof_counts(&conversation, &wanted));
        let raw = counts
            .ok()
            .map(|counts| (counts.raw_history, counts.raw_pending));
        let history = match raw {
            Some((Answer::Known(count), _)) => count,
            _ => {
                let found = self.history(thread, &after, None, Some(wanted.clone()))?;
                let ours = found.messages.items.iter().filter(|one| has(one, &wanted));
                let count = u64::try_from(ours.count()).map_err(|_| UNREAD)?;
                if count == 0 && found.messages.coverage != Coverage::Whole {
                    return Err(UNREAD);
                }
                count
            }
        };
        let waiting = match raw {
            Some((_, Answer::Known(count))) => count,
            _ => self.own_waiting(thread, &wanted)?,
        };
        Ok(row(vec![
            ("history", Value::from(history)),
            ("queue", Value::from(waiting)),
        ]))
    }
}

fn whole<T>(found: Found<T>) -> Py<Vec<T>> {
    match found.coverage {
        Coverage::Whole => Ok(found.items),
        Coverage::Partial(_) => Err(UNREAD),
    }
}

/// Our message as the watch reads it. Until its turn and its place are known the app has not finished writing it down.
fn arrived(message: &Message, later: &Answer<Found<LaterTurn>>) -> Map {
    let (turn, place) = (turn_word(&message.turn), index(&message.position));
    let starts = message.starts_turn;
    let settled = turn != Value::Null && place.is_some() && starts.why_unknown().is_none();
    let ends = match later {
        Answer::Known(later) => later.items.as_slice(),
        Answer::Unknown(_) => &[],
    };
    let same = |one: &&LaterTurn| {
        one.turn
            .as_ref()
            .zip(message.turn.as_ref())
            .holds(|(a, b)| a == b)
    };
    let status = ends.iter().find(same).map(|one| one.outcome);
    let status = match status {
        Some(Answer::Known(end)) => Value::from(outcome(end)),
        _ => Value::Null,
    };
    let client = message.client_id.as_ref().map(|client| client.as_str());
    row(vec![
        ("turn_id", if settled { turn } else { Value::Null }),
        ("ordinal", place.map_or(Value::Null, Value::from)),
        ("status", status),
        ("client_id", client.map_or(Value::Null, Value::from)),
        ("starts_turn", Value::Bool(starts.holds(|yes| *yes))),
        ("first_unset", Value::Bool(!settled)),
    ])
}

fn later_row(turn: &LaterTurn) -> Map {
    let (kind, reason) = match turn.first {
        Answer::Known(FirstMessage::MatchesProof) => ("ours", None),
        Answer::Known(FirstMessage::Other) => ("foreign", Some("later_turn_exists")),
        // A turn that ended without a message of anybody's was still not ours. One that runs may yet show it.
        Answer::Known(FirstMessage::Absent)
            if turn.outcome.holds(|end| *end != TurnOutcome::Running) =>
        {
            ("foreign", Some("turn_without_user_item"))
        }
        Answer::Known(FirstMessage::Absent) => ("undetermined", None),
        Answer::Unknown(_) => ("undetermined", None),
    };
    let status = match turn.outcome {
        Answer::Known(end) => Value::from(outcome(end)),
        Answer::Unknown(_) => Value::Null,
    };
    row(vec![
        ("turn_id", turn_word(&turn.turn)),
        (
            "ordinal",
            index(&turn.position).map_or(Value::Null, Value::from),
        ),
        ("status", status),
        ("kind", Value::from(kind)),
        ("reason", reason.map_or(Value::Null, Value::from)),
    ])
}

/// Whether somebody else wrote into our turn. Where the part does not say, the messages of the turn do: all of them, each
/// with its turn and its writer. Then nobody knows whether the work had begun, so it is the person's.
fn joined(found: &History, turn: &TurnId, proof: &Proof) -> Answer<Joined> {
    if let Answer::Known(end) = &found.outcome
        && let Answer::Known(joined) = end.joined
    {
        return Answer::Known(joined);
    }
    if found.messages.coverage != Coverage::Whole {
        return Answer::of(None, "messages_not_whole");
    }
    let mut joined = Joined::Nobody;
    let mut ours = false;
    for message in &found.messages.items {
        match &message.turn {
            Answer::Unknown(why) => return Answer::Unknown(*why),
            Answer::Known(other) if other != turn => continue,
            Answer::Known(_) => {}
        }
        if has(message, proof) {
            ours = true;
            continue;
        }
        match message.origin {
            Answer::Unknown(why) => return Answer::Unknown(why),
            Answer::Known(Origin::User | Origin::OtherPlugin | Origin::OwnRelay) => {
                joined = Joined::BeforeWork;
            }
            Answer::Known(Origin::Native | Origin::Assistant | Origin::Tool) => {}
        }
    }
    if ours {
        Answer::Known(joined)
    } else {
        Answer::of(None, "our_message_not_seen")
    }
}

/// How many messages of this turn are ours. None at all is said only where every message was seen.
fn ours_in(messages: &Found<Message>, turn: &TurnId, proof: &Proof) -> Py<i64> {
    let mut ours = 0_i64;
    for message in messages.items.iter().filter(|one| has(one, proof)) {
        if known(message.turn.as_ref())? == turn {
            ours = ours.saturating_add(1);
        }
    }
    if ours == 0 && messages.coverage != Coverage::Whole {
        return Err(UNREAD);
    }
    Ok(ours)
}

fn observation(end: &TurnEnd, (joined, ours): (Joined, i64), over: bool, place: i64) -> Py<Map> {
    let running = end.outcome == TurnOutcome::Running;
    // A running turn may still do something. One that ended without word of what it did is unread.
    let progress = match end.progress {
        Answer::Known(progress) => Value::Bool(progress),
        Answer::Unknown(_) if running => Value::Null,
        Answer::Unknown(_) => return Err(UNREAD),
    };
    let ended = match end.ended_at {
        Answer::Known(at) => Value::Float(at.seconds()),
        Answer::Unknown(_) => Value::Null,
    };
    let compacted = match end.only_compacted {
        Answer::Known(only) => Value::Bool(only),
        Answer::Unknown(_) => Value::Null,
    };
    Ok(row(vec![
        ("found", Value::Bool(true)),
        ("ordinal", Value::from(place)),
        ("status", Value::from(outcome(end.outcome))),
        ("completed_at", ended),
        ("progress", progress),
        (
            "foreign_user_messages",
            Value::from(i64::from(joined != Joined::Nobody)),
        ),
        ("branded_user_messages", Value::from(ours)),
        (
            "progress_before_foreign",
            Value::Bool(joined == Joined::AfterWork),
        ),
        ("later_terminal", Value::Bool(over)),
        ("later_started", Value::Bool(over)),
        ("compaction_only", compacted),
    ]))
}
