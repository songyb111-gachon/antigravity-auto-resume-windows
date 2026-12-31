//! The capability URIs a notice's buttons carry, read as `activate` reads them: car-surface's `notice_uris.parse_*` and
//! `codex_link.parse_chat_uri` (the one port of them, over its `urlsplit` and `parse_qs`). S5.2 read them here with a
//! copy of its own while car-surface was another seat's; Integration 8 hands every reading to car-surface's.

use car_machine::json::Value;
use car_surface::{codex_link, notice_uris};

/// What a URI asks for, in the order `cmd_activate` asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    Chat(String),
    Open(String),
    PowerStop,
    Cancel { id: String, open_codex: bool },
    Malformed,
}

/// `parse_cancel_uri(uri)`.
pub fn parse_cancel_uri(uri: &str) -> Option<String> {
    notice_uris::parse_cancel_uri(&Value::from(uri))
}

/// `cancel_asks_open_codex(uri)`.
pub fn cancel_asks_open_codex(uri: &str) -> bool {
    notice_uris::cancel_asks_open_codex(&Value::from(uri))
}

/// `parse_open_uri(uri)`.
pub fn parse_open_uri(uri: &str) -> Option<String> {
    notice_uris::parse_open_uri(&Value::from(uri))
}

/// `parse_power_stop_uri(uri)`.
pub fn parse_power_stop_uri(uri: &str) -> Option<String> {
    notice_uris::parse_power_stop_uri(&Value::from(uri))
}

/// `codex_link.parse_chat_uri(uri)`.
pub fn parse_chat_uri(uri: &str) -> Option<String> {
    codex_link::parse_chat_uri(&Value::from(uri))
}

/// `cmd_activate`'s reading, in its order.
pub fn parse(uri: &str) -> Activation {
    if let Some(thread) = parse_chat_uri(uri) {
        return Activation::Chat(thread);
    }
    if let Some(page) = parse_open_uri(uri) {
        return Activation::Open(page);
    }
    if parse_power_stop_uri(uri).is_some() {
        return Activation::PowerStop;
    }
    match parse_cancel_uri(uri) {
        Some(id) => Activation::Cancel {
            open_codex: cancel_asks_open_codex(uri),
            id,
        },
        None => Activation::Malformed,
    }
}

use car_surface::seam::{CardControl, Raised};

/// Windows starts a separate, windowless process. Keep the store's busy grace,
/// with an attempt limit too in case the clock does not advance.
pub(crate) fn retry<T, E>(
    host: &dyn car_control::host::Host,
    mut attempt: impl FnMut() -> Result<T, E>,
    busy: impl Fn(&E) -> bool,
) -> Result<T, E> {
    let deadline = host.monotonic() + crate::cli::CANCEL_RETRY_SECONDS;
    for _ in 0..20 {
        match attempt() {
            Err(e) if busy(&e) && host.monotonic() < deadline => host.sleep(0.5),
            result => return result,
        }
    }
    attempt()
}

pub(crate) struct StopButton<'a>(pub &'a crate::cli::App);
impl CardControl for StopButton<'_> {
    fn cancel_interruption(&self, id: &str, actor: &str) -> Result<Value, Raised> {
        car_watcher::surface::CardButtons(&self.0.control).cancel_interruption(id, actor)
    }
    fn stop_power_countdown(&self, nonce: &str, actor: &str) -> Result<Value, Raised> {
        let buttons = car_watcher::surface::CardButtons(&self.0.control);
        retry(
            self.0.host(),
            || buttons.stop_power_countdown(nonce, actor),
            |e| e.code == Value::from("state_busy"),
        )
    }
}

pub(crate) fn failure(
    speech: &car_surface::speech::Speech,
    uri: &str,
) -> Option<car_machine::json::Map> {
    // Rebuild from the validated identity, never echo unrelated query fields.
    let (title, target) = match parse(uri) {
        Activation::Cancel { id, .. } => (
            speech.message("toast_button_cancel").ok()?,
            notice_uris::cancel_uri(&id.into()),
        ),
        Activation::PowerStop => (
            speech.text("power.title", &[]).ok()?,
            notice_uris::power_stop_uri(&parse_power_stop_uri(uri)?.into()),
        ),
        _ => return None,
    };
    Some(car_surface::notify::content(
        title,
        speech.text("action.failed", &[]).ok()?,
        Some(speech.text("action.retry_now", &[]).ok()?),
        Some(target),
        vec![],
        vec![],
        None,
    ))
}

#[test]
fn failure_buttons_retry_the_same_action() {
    let speech = car_surface::speech::Speech::new("en", &car_platform::localclock::Crt);
    for uri in [
        notice_uris::cancel_uri(&Value::from("a".repeat(64))),
        notice_uris::power_stop_uri(&Value::from("0123456789abcdef")),
    ] {
        let content = failure(&speech, &uri).unwrap();
        assert_eq!(content["body"], Value::from("That could not be done."));
        assert_eq!(
            car_surface::notifier::toast_actions(&content).unwrap(),
            [(Value::from("Retry now"), Value::from(uri))]
        );
    }
}
