//! What the six exports do: the request read, the answer handed out, start, stop, bridge, events, actions, free.

use super::*;

pub(super) fn written(value: &Value) -> Vec<u8> {
    json::to_string(value, &Options::wire())
        .expect("a reply of texts, booleans and ints is writable")
        .into_bytes()
}

pub(super) fn int(value: i64) -> Value {
    Value::Int(json::Int::parse(&value.to_string()).expect("an i64 is an int"))
}

/// `{"abi": 1, "ok": false, "error": <word>}` (with `abi` only for `car_start`).
fn refused(refusal: Refusal, abi: bool) -> Vec<u8> {
    let mut map = Map::new();
    if abi {
        map.insert(Str::new("abi"), int(ABI));
    }
    map.insert(Str::new("ok"), Value::Bool(false));
    map.insert(Str::new("error"), Value::Str(Str::new(refusal.word())));
    written(&Value::Object(map))
}

/// The request's bytes, or None where they cannot be read (a null pointer with a length, a length past `isize::MAX`).
///
/// # Safety
/// A non-null `pointer` points at `length` readable bytes for the length of the call.
unsafe fn request<'a>(pointer: *const u8, length: usize) -> Option<&'a [u8]> {
    if length == 0 {
        return Some(&[]);
    }
    if pointer.is_null() || length > isize::MAX as usize {
        return None;
    }
    // SAFETY: the caller hands `length` readable bytes at `pointer` and keeps them for the call.
    Some(unsafe { std::slice::from_raw_parts(pointer, length) })
}

/// Hands `bytes` to the host: leaked as a `Box<[u8]>`, recorded as live, its length in `*out_len`.
///
/// # Safety
/// `out_len` is non-null and writable.
unsafe fn hand_out(bytes: Vec<u8>, out_len: *mut usize) -> *mut u8 {
    let length = bytes.len();
    let buffer = Box::into_raw(bytes.into_boxed_slice()) as *mut u8;
    state().live.insert(buffer as usize, length);
    // SAFETY: the caller checked `out_len` is non-null; the host owns the place it points at.
    unsafe { out_len.write(length) };
    buffer
}

enum Answer {
    Bytes(Vec<u8>),
    Refused(Refusal),
    Nothing,
}

/// The body every reply-giving export shares: a null `out_len` does nothing; the work runs inside the panic
/// boundary; its bytes (or the panic's refusal) are handed out.
///
/// D15's accepted residual: the null check before the guard and `refused`/`hand_out` after it run outside it. Only
/// an allocation failure can panic there, and Rust aborts on that whatever catches it; a panic reaching the `extern "C"`
/// export would abort too (no unwinding into the CLR, no undefined behaviour), so the host ends with no log line. Accepted
/// for v0.6.27 (D15-PANIC-PLAN 2.1, 7.2); v0.6.28 reviews whether abort stays the answer. `tests/test_rust_panic_boundaries.py`
/// (`RESIDUAL`) holds the guard in this function.
///
/// # Safety
/// `out_len` is null or writable.
unsafe fn answer(
    name: &str,
    out_len: *mut usize,
    abi: bool,
    work: impl FnOnce() -> Answer,
) -> *mut u8 {
    if out_len.is_null() {
        return std::ptr::null_mut();
    }
    let bytes = guarded(name, || {
        tripwire(name);
        match work() {
            Answer::Bytes(bytes) => Some(bytes),
            Answer::Refused(reason) => Some(refused(reason, abi)),
            Answer::Nothing => None,
        }
    })
    .unwrap_or_else(|| Some(refused(Refusal::Panic, abi)));
    match bytes {
        // SAFETY: `out_len` is non-null (above) and the host's.
        Some(bytes) => unsafe { hand_out(bytes, out_len) },
        None => {
            // SAFETY: as above.
            unsafe { out_len.write(0) };
            std::ptr::null_mut()
        }
    }
}

/// `car_start`: `{"argv": [<text>...], "home": ..., "image": ...}` -> `{"abi": 1, "ok": ...}`. A request that is not
/// an object whose `argv` is a list of texts is `bad_request`, and so is a second start in one process; otherwise
/// the watcher is started over the edition's plug (`factory`), its project root the folder above the image's `bin`
/// (`app\bin\CodexAutoResume.exe` -> `app`, `config.PROJECT_ROOT`), and the answer is `{"abi": 1, "ok": true}`.
///
/// # Safety
/// `request` points at `request_len` readable bytes (or is null with a length of 0); `out_len` is null or writable.
pub unsafe fn start(
    factory: Factory,
    request_bytes: *const u8,
    request_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    // SAFETY: the caller's promise, handed on.
    unsafe { start_app(factory, codex_parts, request_bytes, request_len, out_len) }
}

/// The published programs' own.
pub use car_watcher::parts::codex::parts as codex_parts;

/// The parts of the app a program is for, made once where its watcher starts.
pub type Parts = fn() -> Arc<dyn car_watcher::parts::AppParts>;

/// `car_start` of a program for the app `parts` answers for.
///
/// # Safety
/// As [`start`].
pub unsafe fn start_app(
    factory: Factory,
    parts: Parts,
    request_bytes: *const u8,
    request_len: usize,
    out_len: *mut usize,
) -> *mut u8 {
    // SAFETY: the caller's promise, handed on.
    unsafe {
        answer("car_start", out_len, true, || {
            // SAFETY: the caller's promise about `request_bytes`.
            let read = request(request_bytes, request_len)
                .and_then(|bytes| json::from_slice(bytes).ok())
                .filter(start_request_holds);
            if read.is_none() {
                return Answer::Refused(Refusal::BadRequest);
            }
            let Some(request) = read else {
                return Answer::Refused(Refusal::BadRequest);
            };
            let mut held = WATCHER.lock().unwrap_or_else(PoisonError::into_inner);
            if held.is_some() {
                return Answer::Refused(Refusal::BadRequest);
            }
            let root = project_root(&request);
            match Watcher::start_app(&request, factory, &root, parts()) {
                Ok(started) => {
                    *held = Some(Arc::new(started));
                    let mut map = Map::new();
                    map.insert(Str::new("abi"), int(ABI));
                    map.insert(Str::new("ok"), Value::Bool(true));
                    Answer::Bytes(written(&Value::Object(map)))
                }
                Err(_) => Answer::Refused(Refusal::BadRequest),
            }
        })
    }
}

/// `config.PROJECT_ROOT` for the host's image: the folder above its `bin` (the image's grandparent), the running
/// program's where the request names no image, spelled as v0.6.26 spells it (`car_watcher::api::resolved`; the class
/// seat ci83 fixed in car-bin's project root).
pub(super) fn project_root(request: &Value) -> String {
    let image = match request {
        Value::Object(map) => match map.get(&Str::new("image")) {
            Some(Value::Str(text)) => text.as_str().map(std::path::PathBuf::from),
            _ => None,
        },
        _ => None,
    }
    .or_else(|| std::env::current_exe().ok())
    .unwrap_or_default();
    std::path::PathBuf::from(car_watcher::api::resolved(&image.to_string_lossy()))
        .parent()
        .and_then(std::path::Path::parent)
        .map(|root| root.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn start_request_holds(request: &Value) -> bool {
    let Value::Object(map) = request else {
        return false;
    };
    match map.get(&Str::new("argv")) {
        Some(Value::Array(words)) => words.iter().all(|word| matches!(word, Value::Str(_))),
        _ => false,
    }
}

/// `car_stop`: the in-process stop (`StopEvent.signal()`'s effect). 0 once it is asked - the watcher keeps it, so it ends
/// the watcher whenever it comes, before the watcher's stop event exists too (REVRACE F1; one ask is enough); before a
/// start there is nothing to stop, which is stopped at once. -1 when a panic was caught.
pub fn stop() -> i32 {
    guarded("car_stop", || {
        tripwire("car_stop");
        if let Some(watcher) = watcher() {
            let _ = watcher.stop();
        }
        0
    })
    .unwrap_or(-1)
}

/// `car_bridge`: one bridge request line -> its reply, the bytes `bridge serve` writes for it (car-control's `serve`
/// over the watcher's home, read on a deep stack: car-machine `stack`). Before a start: `not_started`.
///
/// # Safety
/// As [`start`].
pub unsafe fn bridge(line: *const u8, length: usize, out_len: *mut usize) -> *mut u8 {
    // SAFETY: the caller's promise, handed on.
    unsafe {
        answer("car_bridge", out_len, false, || {
            // SAFETY: the caller's promise about `line`.
            let Some(bytes) = request(line, length) else {
                return Answer::Refused(Refusal::BadRequest);
            };
            let Some(watcher) = watcher() else {
                return Answer::Refused(Refusal::NotStarted);
            };
            let bytes = bytes.to_vec();
            let reply = car_machine::stack::run_deep(move || watcher.bridge(&bytes));
            // No home to answer from: nothing is started that could answer (an empty reply has no buffer to free).
            if reply.is_empty() {
                return Answer::Refused(Refusal::NotStarted);
            }
            Answer::Bytes(reply)
        })
    }
}

/// `car_next_event`: the next event, or NULL (and `*out_len = 0`) when none came within `timeout_ms`.
///
/// # Safety
/// `out_len` is null or writable.
pub unsafe fn next_event(timeout_ms: u32, out_len: *mut usize) -> *mut u8 {
    // SAFETY: the caller's promise, handed on.
    unsafe {
        answer("car_next_event", out_len, false, || {
            if let Some(watcher) = watcher() {
                if let Some(event) = state().events.pop_front() {
                    return Answer::Bytes(written(&event.to_json()));
                }
                return watcher
                    .next_event(Duration::from_millis(u64::from(timeout_ms)))
                    .map_or(Answer::Nothing, |event| Answer::Bytes(written(&event)));
            }
            let deadline = Instant::now() + Duration::from_millis(u64::from(timeout_ms));
            let mut held = state();
            loop {
                if let Some(event) = held.events.pop_front() {
                    return Answer::Bytes(written(&event.to_json()));
                }
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Answer::Nothing;
                }
                held = QUEUED
                    .wait_timeout(held, left)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        })
    }
}

// Keep this match exhaustive. Adding a host action requires a watcher decision too.
fn act_of(kind: ActionKind, fields: &Map) -> car_watcher::api::Act<'_> {
    use car_watcher::api::Act;
    match kind {
        ActionKind::TrayStarted => Act::TrayStarted(fields),
        ActionKind::Closed => Act::Closed,
        ActionKind::CardsAttached => Act::CardsAttached,
        ActionKind::CardsDetached => Act::CardsDetached,
        ActionKind::Toggle => Act::Toggle(fields),
        ActionKind::Stop => Act::Stop,
        ActionKind::OpenDashboard => Act::OpenDashboard(fields),
        ActionKind::OpenChat => Act::OpenChat(fields),
        ActionKind::NoticeAction => Act::NoticeAction(fields),
        ActionKind::NoticeComplete => Act::NoticeComplete(fields),
        ActionKind::Popup => Act::Popup(fields),
        ActionKind::DisarmPower => Act::DisarmPower(fields),
        ActionKind::MarkSeen => Act::MarkSeen,
        ActionKind::FailureSeen => Act::FailureSeen(fields),
        ActionKind::Log => Act::Log(fields),
        ActionKind::Numbers => Act::Numbers(fields),
    }
}

/// Whether what an action would switch is said as true or false: a text such as "false", a number or nothing at all is
/// no answer to on or off, and is refused rather than read as one (H11).
fn switch_is_on_or_off(action: &Action) -> bool {
    let said = |at: usize| match &action.fields[1] {
        Value::Array(args) => matches!(args.get(at), Some(Value::Bool(_))),
        _ => false,
    };
    match (action.kind, &action.fields[..]) {
        (ActionKind::Toggle, [paused]) => matches!(paused, Value::Bool(_)),
        (ActionKind::Popup, [Value::Str(call), _]) => match call.as_str() {
            Some("set_enabled") => said(0),
            Some("set_interruption_recovery" | "set_project_rule") => said(2),
            _ => true,
        },
        _ => true,
    }
}

/// `car_post_action`: one action of the closed table -> its answer. `bad_request` and `unknown_action` as
/// [`Action::parse`] says; before a start every known action is `not_started`; after it, the watcher's answer
/// (`Watcher::act`, its fields by the table's names, a field left out null).
///
/// # Safety
/// As [`start`].
pub unsafe fn post_action(request_bytes: *const u8, length: usize, out_len: *mut usize) -> *mut u8 {
    // SAFETY: the caller's promise, handed on.
    unsafe {
        answer("car_post_action", out_len, false, || {
            // SAFETY: the caller's promise about `request_bytes`.
            let Some(read) =
                request(request_bytes, length).and_then(|bytes| json::from_slice(bytes).ok())
            else {
                return Answer::Refused(Refusal::BadRequest);
            };
            match Action::parse(&read) {
                Err(refusal) => Answer::Refused(refusal),
                Ok(action) => match watcher() {
                    None => Answer::Refused(Refusal::NotStarted),
                    Some(_) if !switch_is_on_or_off(&action) => {
                        Answer::Refused(Refusal::BadRequest)
                    }
                    Some(watcher) => {
                        let mut fields = Map::new();
                        for (name, value) in action.kind.fields().iter().zip(action.fields) {
                            fields.insert(Str::new(name), value);
                        }
                        Answer::Bytes(written(&watcher.act(act_of(action.kind, &fields))))
                    }
                },
            }
        })
    }
}

/// `car_free`: takes back a reply the core handed out, with the length it was handed out with. A null pointer, one
/// the core never made, one already freed or a wrong length frees nothing.
///
/// # Safety
/// None beyond the call itself: the pointer is only compared with the replies the core recorded.
pub unsafe fn free(buffer: *mut u8, length: usize) {
    let _ = guarded("car_free", || {
        tripwire("car_free");
        if buffer.is_null() {
            return;
        }
        let mut held = state();
        if held.live.get(&(buffer as usize)) != Some(&length) {
            return;
        }
        held.live.remove(&(buffer as usize));
        drop(held);
        let slice = std::ptr::slice_from_raw_parts_mut(buffer, length);
        // SAFETY: `buffer` and `length` are exactly a `Box<[u8]>` hand_out leaked, and it is taken back once (it left
        // the live table above, under the lock).
        drop(unsafe { Box::from_raw(slice) });
    });
}

/// What a panic carried, as text.
fn said(payload: &car_machine::caught::Payload) -> String {
    if let Some(text) = payload.downcast_ref::<&str>() {
        (*text).to_owned()
    } else if let Some(text) = payload.downcast_ref::<String>() {
        text.clone()
    } else {
        String::new()
    }
}

/// `body()`, a panic caught, counted and recorded under the export's name.
pub(super) fn guarded<T>(name: &str, body: impl FnOnce() -> T) -> Option<T> {
    match car_machine::caught::catch(body) {
        Ok(value) => Some(value),
        Err(payload) => {
            PANICS.fetch_add(1, Ordering::Relaxed);
            let detail = said(&payload);
            let _ = car_machine::caught::catch(|| {
                if let Some(watcher) = watcher() {
                    watcher.record_failure(name, "panic", &detail);
                }
            });
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switch_is_read_only_from_true_or_false() {
        let read = |request: &str| {
            let action = Action::parse(&json::from_str(request).unwrap()).unwrap();
            switch_is_on_or_off(&action)
        };
        for (before, after) in [
            (r#"{"action": "toggle", "paused": "#, "}"),
            (
                r#"{"action": "popup", "call": "set_enabled", "args": ["#,
                "]}",
            ),
            (
                r#"{"action": "popup", "call": "set_interruption_recovery", "args": ["a", "t", "#,
                "]}",
            ),
            (
                r#"{"action": "popup", "call": "set_project_rule", "args": ["a", "t", "#,
                "]}",
            ),
        ] {
            for (value, stands) in [
                ("true", true),
                ("false", true),
                (r#""false""#, false),
                (r#""true""#, false),
                ("0", false),
                ("1", false),
                ("null", false),
                ("[]", false),
            ] {
                let request = format!("{before}{value}{after}");
                assert_eq!(read(&request), stands, "{request}");
            }
        }
        for request in [
            r#"{"action": "toggle"}"#,
            r#"{"action": "popup", "call": "set_enabled"}"#,
            r#"{"action": "popup", "call": "set_enabled", "args": []}"#,
        ] {
            assert!(!read(request), "{request}");
        }
        for request in [
            r#"{"action": "popup", "call": "list_pending"}"#,
            r#"{"action": "stop"}"#,
            r#"{"action": "log"}"#,
        ] {
            assert!(read(request), "{request}");
        }
    }

    #[test]
    fn every_host_action_matches_its_wire_name() {
        use car_watcher::api::Act;
        let fields = Map::from_iter([("shown".into(), Value::Bool(true))]);
        assert_eq!(ActionKind::ALL.len(), 16);
        for kind in ActionKind::ALL {
            let expected = match kind.name() {
                "tray_started" => Act::TrayStarted(&fields),
                "closed" => Act::Closed,
                "cards_attached" => Act::CardsAttached,
                "cards_detached" => Act::CardsDetached,
                "toggle" => Act::Toggle(&fields),
                "stop" => Act::Stop,
                "open_dashboard" => Act::OpenDashboard(&fields),
                "open_chat" => Act::OpenChat(&fields),
                "notice_action" => Act::NoticeAction(&fields),
                "notice_complete" => Act::NoticeComplete(&fields),
                "popup" => Act::Popup(&fields),
                "disarm_power" => Act::DisarmPower(&fields),
                "mark_seen" => Act::MarkSeen,
                "failure_seen" => Act::FailureSeen(&fields),
                "log" => Act::Log(&fields),
                "numbers" => Act::Numbers(&fields),
                other => panic!("unexpected action {other}"),
            };
            assert_eq!(act_of(kind, &fields), expected);
        }
    }
}

#[test]
fn the_failure_time_reaches_the_watcher() {
    let request = car_machine::compat::loads(r#"{"action":"failure_seen","through":42}"#).unwrap();
    assert_eq!(
        Action::parse(&request).unwrap().fields,
        vec![Value::from(42)]
    );
}
