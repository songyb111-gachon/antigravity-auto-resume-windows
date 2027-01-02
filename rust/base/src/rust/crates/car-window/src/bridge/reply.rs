//! A reply belongs to one request. A missing reply says nothing about the outcome.
use super::*;

pub(super) fn document(bytes: &[u8]) -> Option<Value> {
    json::from_slice_bounded(bytes, 64).ok()
}

pub fn envelope(line: &str, id: u32) -> Answer {
    let env = document(line.as_bytes())
        .and_then(Envelope::from_value)
        .ok_or(Error::Unreadable)?;
    if env.id != Some(id.into()) {
        return Err(Error::Unreadable);
    }
    Ok(env.reply)
}

pub(super) fn after_send(error: Error, sent: bool) -> Error {
    if sent
        && matches!(error, Error::Lost | Error::Timeout | Error::Unreadable)
        && Some(car_brand::product_text!(no_answer_word, "")).is_some_and(|key| !key.is_empty())
    {
        Error::NoAnswer
    } else {
        error
    }
}
