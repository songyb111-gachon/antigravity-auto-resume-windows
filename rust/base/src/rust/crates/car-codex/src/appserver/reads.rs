//! Only the three reads. Keep the initialized helper between calls, never a backend borrow.
use super::*;
use crate::{documented, pairing};

pub const READ_METHODS: [&str; 3] = [
    "thread/turns/list",
    "thread/items/list",
    "thread/queue/list",
];

// The ordinary protocol keeps its character limit and recovery rules. Here a
// page is a single, strictly framed UTF-8 object. Drop the allocation on every
// return, including errors, before waiting for the next line.
const READ_BYTES: usize = 8 * 1024 * 1024;
fn pages<R: Read>(source: R) -> BufReader<R> {
    BufReader::with_capacity(8192, source)
}
fn frame(input: &mut impl BufRead) -> std::io::Result<Map> {
    let mut line = Vec::new();
    input
        .take(READ_BYTES as u64 + 1)
        .read_until(b'\n', &mut line)?;
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    if line.len() > READ_BYTES
        || !line.ends_with(b"\n")
        || line.strip_suffix(b"\r\n").unwrap_or(&line).contains(&b'\r')
    {
        return Err(invalid());
    }
    loads(std::str::from_utf8(&line).map_err(|_| invalid())?)
        .ok()
        .and_then(|v| v.into_object().ok())
        .ok_or_else(invalid)
}

pub(super) fn spawn(
    stdout: Closable,
    input: Arc<Input>,
    answers: SyncSender<Map>,
) -> Result<Reader> {
    let (finished, done) = sync_channel(1);
    let thread = car_machine::stack::try_spawn_deep("read-pages", move || {
        let _ = car_machine::caught::catch(|| {
            let mut stream = pages(stdout);
            while let Ok(value) = frame(&mut stream) {
                if value.contains_key("id") && value.contains_key("method") {
                    let refusal = object(vec![
                        ("id", value["id"].clone()),
                        (
                            "error",
                            object(vec![
                                ("code", Value::from(-32601)),
                                ("message", Value::lit("Client requests unsupported")),
                            ]),
                        ),
                    ]);
                    if input.write_line(&refusal, None).is_err() {
                        break;
                    }
                } else if value.contains_key("id")
                    && (!input.asked_for(&value) || answers.try_send(value).is_err())
                {
                    break;
                }
            }
        });
        let _ = finished.send(());
    })
    .map_err(|_| Error::unavailable())?;
    Ok(Reader { done, thread })
}

pub(super) struct Own {
    identity: Option<(Value, Value)>,
    pub(super) deadline: Instant,
}

impl Own {
    pub(super) fn mark(&mut self, system: &dyn crate::system::System, pid: u32) -> Result<()> {
        self.identity = pairing::own_server(system, &Value::from(i64::from(pid)))?;
        self.identity
            .as_ref()
            .map(|_| ())
            .ok_or_else(Error::unavailable)
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        if let Some(mark) = &self.identity {
            pairing::own_server_gone(mark);
        }
    }
}

pub(crate) struct ReadHelper {
    // Declaration order matters. Reap the child before releasing its identity.
    helper: Helper,
    _own: Own,
    pub(crate) broken: bool,
    probe: Option<documented::LiveProbe>,
}

impl ReadHelper {
    pub(crate) fn open(
        backend: &mut Backend,
        deadline: Instant,
        probe: Option<documented::LiveProbe>,
    ) -> Result<Self> {
        if Instant::now() >= deadline || (probe.is_none() && !documented::on()) {
            return Err(Error::unavailable());
        }
        let mut own = Own {
            identity: None,
            deadline,
        };
        let session = Protocol::open_inner(backend, Some(&mut own))?;
        Ok(Self {
            helper: Helper::take(session),
            _own: own,
            broken: false,
            probe,
        })
    }

    pub(crate) fn call(&mut self, method: &str, params: Value, until: Instant) -> Result<Value> {
        self.broken = true;
        if Instant::now() >= until || (self.probe.is_none() && !documented::on()) {
            return Err(Error::unavailable());
        }
        let helper = &mut self.helper;
        let deadline = until.min(Instant::now() + Duration::from_secs_f64(CALL_SECONDS));
        helper.sequence = helper
            .sequence
            .checked_add(1)
            .ok_or_else(Error::unavailable)?;
        send(&helper.input, helper.sequence, method, params, deadline)?;
        let reply = answer(
            helper.answers.as_ref().ok_or_else(Error::unavailable)?,
            helper.sequence,
            deadline,
        );
        self.broken = matches!(&reply,Err(e) if !matches!(e,Error::Adapter(REFUSED)));
        reply
    }
}

fn send(
    input: &Input,
    sequence: i64,
    method: &str,
    params: Value,
    deadline: Instant,
) -> Result<()> {
    if !READ_METHODS.contains(&method) {
        return Err(Error::Adapter("protocol_method_not_allowed"));
    }
    let message = object(vec![
        ("id", Value::from(sequence)),
        ("method", Value::from(method)),
        ("params", params),
    ]);
    input.asks(sequence);
    input.write_line(&message, Some(deadline))
}

fn answer(answers: &Receiver<Map>, sequence: i64, deadline: Instant) -> Result<Value> {
    let id = Value::from(sequence);
    let reply = answers
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| Error::unavailable())?;
    if Instant::now() >= deadline || reply.get("id") != Some(&id) || reply.contains_key(OVERSIZE) {
        return Err(Error::unavailable());
    }
    if reply.contains_key("error") || !reply.contains_key("result") {
        return Err(Error::Adapter(REFUSED));
    }
    match wire::RpcAnswer(reply).result() {
        Ok(value) if matches!(&value,Value::Object(result) if !result.contains_key(OVERSIZE)) => {
            Ok(value)
        }
        _ => Err(Error::Adapter(REFUSED)),
    }
}

#[cfg(test)]
#[path = "../../tests/nu12/wire.rs"]
mod tests;
