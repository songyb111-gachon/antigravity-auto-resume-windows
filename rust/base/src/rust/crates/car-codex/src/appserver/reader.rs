//! The server's lines read: `TextReader`, `next_message`, `Closable` and the reader thread.

use super::*;

// ------------------------------------------------------------------------------------------------ reading lines
/// A text-mode pipe as Python reads one: UTF-8 with replacement, `\r\n` and `\r` read as `\n`.
pub struct TextReader<R: Read> {
    inner: BufReader<R>,
    pending: Option<char>,
}

impl<R: Read> TextReader<R> {
    pub fn new(inner: R) -> TextReader<R> {
        TextReader {
            inner: BufReader::new(inner),
            pending: None,
        }
    }

    fn peek_byte(&mut self) -> std::io::Result<Option<u8>> {
        Ok(self.inner.fill_buf()?.first().copied())
    }

    /// One character, decoded with replacement (a maximal invalid subpart is one U+FFFD).
    fn decoded(&mut self) -> std::io::Result<Option<char>> {
        let Some(lead) = self.peek_byte()? else {
            return Ok(None);
        };
        self.inner.consume(1);
        let (need, low, high): (usize, u8, u8) = match lead {
            0x00..=0x7F => return Ok(Some(char::from(lead))),
            0xC2..=0xDF => (1, 0x80, 0xBF),
            0xE0 => (2, 0xA0, 0xBF),
            0xE1..=0xEC | 0xEE..=0xEF => (2, 0x80, 0xBF),
            0xED => (2, 0x80, 0x9F),
            0xF0 => (3, 0x90, 0xBF),
            0xF1..=0xF3 => (3, 0x80, 0xBF),
            0xF4 => (3, 0x80, 0x8F),
            _ => return Ok(Some('\u{FFFD}')),
        };
        let mut value = u32::from(lead) & (0x7F >> (need + 1));
        for index in 0..need {
            let (lo, hi) = if index == 0 {
                (low, high)
            } else {
                (0x80, 0xBF)
            };
            match self.peek_byte()? {
                Some(byte) if (lo..=hi).contains(&byte) => {
                    self.inner.consume(1);
                    value = (value << 6) | (u32::from(byte) & 0x3F);
                }
                _ => return Ok(Some('\u{FFFD}')),
            }
        }
        Ok(Some(char::from_u32(value).unwrap_or('\u{FFFD}')))
    }

    /// One character with universal newlines.
    fn next_char(&mut self) -> std::io::Result<Option<char>> {
        let found = match self.pending.take() {
            Some(c) => Some(c),
            None => self.decoded()?,
        };
        if found == Some('\r') {
            match self.decoded()? {
                Some('\n') | None => {}
                Some(other) => self.pending = Some(other),
            }
            return Ok(Some('\n'));
        }
        Ok(found)
    }

    /// `readline(limit)`: up to `limit` characters, ending at a newline it keeps.
    pub fn readline(&mut self, limit: usize) -> std::io::Result<Vec<char>> {
        let mut line = Vec::new();
        while line.len() < limit {
            match self.next_char()? {
                Some(c) => {
                    line.push(c);
                    if c == '\n' {
                        break;
                    }
                }
                None => break,
            }
        }
        Ok(line)
    }
}

/// What `next_message` reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The stream ended.
    End,
    /// A line that is no message this client reads.
    Skipped,
    /// A message: a JSON object.
    Value(Map),
    /// A line nested past what the reader takes: the reference's RecursionError, which ends its reader thread.
    TooDeep,
}

pub(super) fn text_of(chars: &[char]) -> String {
    chars.iter().collect()
}

/// `next_message(stream)`: the next message on a Codex server's stdout. `log` hears the line the reference's logger
/// is told for a line it drops.
pub fn next_message<R: Read>(
    stream: &mut TextReader<R>,
    log: &mut dyn FnMut(&str),
) -> std::io::Result<Message> {
    let line = stream.readline(LINE_LIMIT + 1)?;
    if line.is_empty() {
        return Ok(Message::End);
    }
    if line.last() == Some(&'\n') || line.len() <= LINE_LIMIT {
        return Ok(match loads(&text_of(&line)) {
            Ok(value) => value.into_object().map_or(Message::Skipped, Message::Value),
            Err(LoadsError::Value | LoadsError::IntTooLong) => Message::Skipped,
            Err(LoadsError::Recursion) => Message::TooDeep,
        });
    }
    let head: Vec<char> = line[..KEPT].to_vec();
    let mut tail: Vec<char> = line[line.len() - KEPT..].to_vec();
    let mut size = line.len();
    loop {
        let piece = stream.readline(LINE_LIMIT)?;
        if piece.is_empty() {
            break;
        }
        size += piece.len();
        if piece.len() >= KEPT {
            tail = piece[piece.len() - KEPT..].to_vec();
        } else {
            tail.extend_from_slice(&piece);
            let extra = tail.len().saturating_sub(KEPT);
            tail.drain(..extra);
        }
        if piece.last() == Some(&'\n') {
            break;
        }
    }
    Ok(oversize(&head, &tail, size, log))
}

// If cancellation itself fails, even a permanently stuck reader keeps its
// slot. Repeated helper starts must never accumulate unbounded threads.
static READING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) struct Closable {
    inner: std::process::ChildStdout,
    closed: Arc<AtomicBool>,
}

impl Closable {
    pub(super) fn new(inner: std::process::ChildStdout, closed: Arc<AtomicBool>) -> Result<Self> {
        READING
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < 128).then_some(n + 1)
            })
            .map_err(|_| Error::unavailable())?;
        Ok(Self { inner, closed })
    }
}

impl Drop for Closable {
    fn drop(&mut self) {
        READING.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Read for Closable {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("I/O operation on closed file"));
        }
        self.inner.read(buffer)
    }
}

pub(super) struct Reader {
    pub(super) done: Receiver<()>,
    pub(super) thread: std::thread::JoinHandle<()>,
}

impl Reader {
    pub(super) fn finish(self, closed: &AtomicBool) {
        let grace = Duration::from_secs_f64(JOIN_SECONDS);
        let mut result = self.done.recv_timeout(grace);
        closed.store(true, Ordering::SeqCst);
        // A read may start between checking closed and the first cancellation.
        // Retry only during teardown. Never join a worker still inside read.
        let until = Instant::now() + grace;
        while matches!(result, Err(RecvTimeoutError::Timeout)) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            car_platform::win::cancel_synchronous_io(&self.thread);
            result = self.done.recv_timeout(left.min(Duration::from_millis(50)));
        }
        let _ = self.join();
    }

    pub(super) fn join(self) -> std::thread::Result<()> {
        self.thread.join()
    }
}

/// The reader's thread (a deep stack: car-machine `stack`). Anything `_read` does not catch ends it, as it ended the
/// reference's thread (D15): quietly, its sender dropped, so the caller meets the closed stream (F6) and the session's
/// close joins it clean.
pub(super) fn spawn_reader(
    stdout: impl Read + Send + 'static,
    input: Arc<Input>,
    answers: SyncSender<Map>,
) -> Reader {
    let (finished, done) = sync_channel(1);
    let thread = car_machine::stack::spawn_deep(move || {
        let _ = car_machine::caught::catch(|| reader(stdout, &input, &answers));
        // Also reached after a caught panic. Unwinding the closure disconnects the channel.
        let _ = finished.send(());
    });
    Reader { done, thread }
}

fn reader(stdout: impl Read, input: &Input, answers: &SyncSender<Map>) {
    let mut stream = TextReader::new(stdout);
    let mut log = |line: &str| said(line);
    loop {
        let message = match next_message(&mut stream, &mut log) {
            Ok(message) => message,
            Err(_) => return,
        };
        let value = match message {
            Message::End | Message::TooDeep => return,
            Message::Skipped => continue,
            Message::Value(value) => value,
        };
        if value.contains_key("id") && value.contains_key("method") {
            let refusal = object(vec![
                ("id", value["id"].clone()),
                (
                    "error",
                    object(vec![
                        ("code", Value::from(-32601)),
                        ("message", Value::from("Client requests unsupported")),
                    ]),
                ),
            ]);
            if input.write_line(&refusal, None).is_err() {
                return;
            }
        } else if value.contains_key("id")
            && (value.contains_key("result") || value.contains_key("error"))
            // An answer read before its request was made is no answer to it.
            && input.asked_for(&value)
        {
            match answers.try_send(value) {
                Ok(()) => {}
                Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => return,
            }
        }
    }
}
