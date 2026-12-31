//! MTOK's readers and the line helpers the history probes share: a rollout line's JSON, token events, tokens_used.

use super::*;

// ------------------------------------------------------------------------------------------------ MTOK
/// `json.loads(line.decode("utf-8"))`: None where the reference's `except (ValueError, UnicodeError)` passes it over;
/// the recursion limit is the reference's RecursionError, which it does not catch there.
pub(super) fn line_json(line: &[u8]) -> Res<Option<Value>> {
    let Ok(decoded) = std::str::from_utf8(line) else {
        return Ok(None);
    };
    match car_machine::compat::loads(decoded) {
        Ok(found) => Ok(Some(found)),
        Err(car_machine::compat::LoadsError::Recursion) => {
            Err(Raised::Other("RecursionError".into()))
        }
        Err(_) => Ok(None),
    }
}

pub(super) fn contains(line: &[u8], needle: &[u8]) -> bool {
    line.windows(needle.len()).any(|window| window == needle)
}

fn is_int(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::Int(_)))
}

/// What `_token_events` reads: (counts with totals, every one keyed, never decreased, the last total).
pub(super) type TokenRead = (i64, bool, bool, Option<Value>);

/// `_token_events(path)`: (counts with totals, every one keyed, the totals never decreased, the last total).
pub(super) fn token_events(path: &str) -> Res<TokenRead> {
    let opened = car_machine::pyfile::open(path).map_err(|_| Raised::Other("OSError".into()))?;
    let mut data = Vec::new();
    opened
        .take(TOKEN_SCAN_BYTES)
        .read_to_end(&mut data)
        .map_err(|_| Raised::Other("OSError".into()))?;
    let (mut count, mut keyed, mut monotone, mut last): (i64, bool, bool, Option<Value>) =
        (0, true, true, None);
    for line in data.split(|byte| *byte == b'\n') {
        if !contains(line, b"\"token_count\"") {
            continue;
        }
        let Some(event) = line_json(line)? else {
            continue;
        };
        let payload = get(&event, "payload");
        let info = match payload {
            Some(payload) if is_dict(payload) && is_str_eq(get(payload, "type"), "token_count") => {
                get(payload, "info")
            }
            _ => None,
        };
        let Some(totals) = info
            .and_then(|info| get(info, "total_token_usage"))
            .filter(|totals| is_dict(totals))
        else {
            continue;
        };
        count += 1;
        keyed = keyed && TOKEN_KEYS.iter().all(|name| is_int(get(totals, name)));
        if let Some(total) = get(totals, "total_tokens").filter(|total| is_int(Some(total))) {
            let grew = match &last {
                None => true,
                Some(last) => matches!(
                    (Num::of(total), Num::of(last)),
                    (Some(a), Some(b)) if matches!(pyval::compare(a, b), Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal))
                ),
            };
            monotone = monotone && grew;
            last = Some(total.clone());
        }
    }
    Ok((count, keyed && count > 0, monotone, last))
}

/// `_tokens_used(home, thread)`: (the column is there to read, the conversation's value or None).
pub(super) fn tokens_used(ctx: &Context<'_>, home: &str) -> Res<(bool, Option<Value>)> {
    let os = ctx.os();
    let connection = match turns::connect(
        os.as_ref(),
        home,
        "state",
        &[("threads", &["id", "tokens_used"])],
    ) {
        Ok(connection) => connection,
        Err(turns::Failure::Unavailable(_)) => return Ok((false, None)),
        Err(turns::Failure::Raised(class)) => return Err(Raised::Other(class.into())),
    };
    let row = car_codex::sql::first(
        &connection,
        TOKENS_USED,
        &[car_codex::sql::Param::Text(&ctx.probe_thread)],
    )
    .ok()
    .flatten();
    Ok((
        true,
        row.and_then(|row| match row.at(0) {
            car_codex::sql::Cell::Int(value) => Some(Value::from(*value)),
            _ => None,
        }),
    ))
}
