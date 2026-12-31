//! NU11's helper: `open_helper`, `Helper`, `PendingAdd` and `AddAnswer`, the one add written and answered.

use super::*;

impl<'a> Protocol<'a> {
    /// NU11: the helper opened for core's second send route (before the launch guard) and handed over whole, so the
    /// backend is not borrowed while the add is written and its answer waited for.
    pub fn open_helper(backend: &mut Backend) -> Result<Helper> {
        Ok(Helper::take(Protocol::open(backend)?))
    }
}

impl Helper {
    pub(super) fn take(mut session: Protocol<'_>) -> Self {
        Helper {
            process: session.process.take(),
            input: Arc::clone(&session.input),
            answers: session.answers.take(),
            reader: session.reader.take(),
            closed: Arc::clone(&session.closed),
            sequence: session.sequence,
        }
    }
}

// ------------------------------------------------------------------------------------------------ the second route
/// NU11: core's helper, opened and initialized (codexHome and platformOs checked), held by the send alone - no
/// backend borrowed. Dropped, it is closed as `__exit__` closes it.
pub struct Helper {
    process: Option<Child>,
    pub(super) input: Arc<Input>,
    pub(super) answers: Option<Receiver<Map>>,
    reader: Option<Reader>,
    closed: Arc<AtomicBool>,
    pub(super) sequence: i64,
}

/// What Codex answered the add, as read: its result, its error, nothing in [`CALL_SECONDS`], or the helper's end.
#[derive(Clone, Debug, PartialEq)]
pub enum AddAnswer {
    Result(Value),
    Error(Value),
    Timeout,
    Ended,
}

/// A write of the add that failed: it may have reached Codex in part or whole, so it counts as unknown, never as unsent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unwritten;

/// The add written, its answer still to be read (outside the launch guard and the backend's lock).
pub struct PendingAdd {
    helper: Helper,
    id: Value,
}

impl Helper {
    /// The ONE request line of A2's second way, written inside the launch guard: `{"id": n, "method":
    /// "thread/queue/add", "params": {"threadId": <id>, "input": [{"type": "text", "text": <words>}],
    /// "clientUserMessageId": <client>}}`. Err where the write failed: it may have been taken (never sent again).
    pub fn queue_add(
        mut self,
        thread_id: &str,
        text: &str,
        client_id: &str,
    ) -> std::result::Result<PendingAdd, Unwritten> {
        self.sequence += 1;
        let id = Value::from(self.sequence);
        let input = Value::Array(vec![object(vec![
            ("type", Value::lit("text")),
            ("text", Value::from(text)),
        ])]);
        let params = object(vec![
            ("threadId", Value::from(thread_id)),
            ("input", input),
            ("clientUserMessageId", Value::from(client_id)),
        ]);
        let mut request = Map::new();
        request.insert(Str::lit("id"), id.clone());
        request.insert(Str::lit("method"), Value::from(ROUTE_METHODS[0]));
        request.insert(Str::lit("params"), params);
        let until = Instant::now() + Duration::from_secs_f64(CALL_SECONDS);
        self.input.asks(self.sequence);
        let request = Value::Object(request);
        if self.input.write_line(&request, Some(until)).is_err() {
            return Err(Unwritten);
        }
        Ok(PendingAdd { helper: self, id })
    }
}

impl PendingAdd {
    /// The add's answer, waited for up to [`CALL_SECONDS`]; the helper closed after.
    pub fn answer(mut self) -> AddAnswer {
        let found = self.read();
        self.helper.close();
        found
    }

    fn read(&mut self) -> AddAnswer {
        let Some(answers) = &self.helper.answers else {
            return AddAnswer::Ended;
        };
        let deadline = Instant::now() + Duration::from_secs_f64(CALL_SECONDS);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return AddAnswer::Timeout;
            }
            let response = match answers.recv_timeout(left) {
                Ok(response) => response,
                Err(RecvTimeoutError::Timeout) => return AddAnswer::Timeout,
                Err(RecvTimeoutError::Disconnected) => return AddAnswer::Ended,
            };
            let answer = wire::RpcAnswer(response);
            if !answer.matches(&self.id) {
                continue;
            }
            return match answer.result() {
                Err(error) => AddAnswer::Error(error),
                Ok(result) => AddAnswer::Result(result),
            };
        }
    }
}

impl Helper {
    pub(crate) fn next_id(&self) -> Option<i64> {
        self.sequence.checked_add(1)
    }

    fn close(&mut self) {
        shut(
            &mut self.process,
            &self.input,
            &mut self.reader,
            &self.closed,
            &mut self.answers,
        );
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.close();
    }
}
