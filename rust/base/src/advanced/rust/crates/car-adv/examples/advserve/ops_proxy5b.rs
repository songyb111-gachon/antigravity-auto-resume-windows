//! advserve's calls of seat proxy5b (proxy completion part 5, the REST): call `p5b`, `method` the function's dotted
//! name, `args` its arguments, `session` the runtime or state it takes, `asker` the test's side of the call.
//!
//! **The asked Secrets backend** ([`Asked`]): car-adv's `Secrets::new(registry, backend)` over a `credman::Backend`
//! whose every target (`CodexAutoResume/advanced/<capability>/<name>`) is mapped back to (capability, name) and asked
//! of the Secrets object the test handed (its `read`, `write`, `delete`) - never a Credential Manager entry. What the
//! test's object raised is raised again by its class where the reference lets it out.
//!
//! `card.*` - control/courier.py's five commands (car_adv_control::control::courier); the pairing code, the courier's start
//! and run asked of the test (its `start=`/`run=`, else its patch of `courier.launch`, else nothing is started).
//! `keep.*` - courier/keep.py's rules (car_adv_courier::courier::keep) over the asked Secrets or the session's state.

use std::sync::Arc;

use car_adv_platform::credentials::{Secrets, TARGET_PREFIX};
use car_machine::json::Value;
use car_platform::credman::{Backend, CredError};

use crate::wire::{self, field, text, word};
use crate::{Fault, Kind, float, list, session};

fn arg(args: &[Value], at: usize) -> Value {
    args.get(at).cloned().unwrap_or(Value::Null)
}

/// One question to the test's side of the call.
fn ask(asker: &Value, name: &str, fields: Vec<(&str, Value)>) -> Result<Value, String> {
    let mut all = vec![("session", asker.clone()), ("name", text(name))];
    all.extend(fields);
    wire::ask("p5b", all).map_err(|raised| raised.class)
}

/// The test's Secrets object, as a Credential Manager: each target asked back as (capability, name).
pub struct Asked {
    asker: Value,
    /// The class the test's object raised last (the reference lets it out of `keep.read` as it came).
    raised: std::sync::Mutex<Option<String>>,
}

impl Asked {
    pub fn new(asker: &Value) -> Arc<Asked> {
        Arc::new(Asked {
            asker: asker.clone(),
            raised: std::sync::Mutex::new(None),
        })
    }

    fn split(target: &str) -> Result<(&str, &str), CredError> {
        target
            .strip_prefix(TARGET_PREFIX)
            .and_then(|rest| rest.split_once('/'))
            .ok_or(CredError("not a target of this edition"))
    }

    fn asked(
        &self,
        name: &str,
        target: &str,
        more: Vec<(&str, Value)>,
    ) -> Result<Value, CredError> {
        let (capability, key) = Asked::split(target)?;
        let mut fields = vec![("capability", text(capability)), ("key", text(key))];
        fields.extend(more);
        ask(&self.asker, name, fields).map_err(|class| {
            *self
                .raised
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(class);
            CredError("the test's secrets raised")
        })
    }

    /// The class the test's object raised, as the reference lets it out (else the SecretError car-adv said).
    pub fn fault(&self) -> Fault {
        let class = self
            .raised
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| "SecretError".to_owned());
        Fault::class(&class)
    }
}

impl Backend for Asked {
    fn read(&self, target: &str) -> Result<Option<String>, CredError> {
        Ok(match &self.asked("secret.read", target, vec![])? {
            Value::Str(found) => found.as_str().map(str::to_owned),
            _ => None,
        })
    }

    fn write(&self, target: &str, secret: &str) -> Result<(), CredError> {
        self.asked("secret.write", target, vec![("secret", text(secret))])
            .map(|_| ())
    }

    fn delete(&self, target: &str) -> Result<bool, CredError> {
        self.asked("secret.delete", target, vec![])
            .map(|found| car_machine::pyval::truthy(&found))
    }
}

fn shipped() -> Result<car_adv_policy::registry::Registry, Fault> {
    car_adv_policy::registry::shipped(false).map_err(|_| Fault::class("RegistryError"))
}

/// The runtime or state a request's session holds.
fn with_state<R>(
    line: &Value,
    work: impl FnOnce(&car_adv_store::state::AdvancedState) -> Result<R, Fault>,
) -> Result<R, Fault> {
    let session = session(line)?;
    match &session.kind {
        Kind::State(state) => work(state),
        Kind::Runtime(shared) => shared.clone().enter(|runtime| work(&runtime.state)),
    }
}

pub(crate) fn runtime_of(line: &Value) -> Result<Arc<car_adv::runtime::Shared>, Fault> {
    match &session(line)?.kind {
        Kind::Runtime(shared) => Ok(shared.clone()),
        Kind::State(_) => Err(Fault::class("TypeError")),
    }
}

/// The card's seams, asked of the test: the pairing code, the courier's start and its run.
fn card_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_control::control::courier as card;
    let asker = field(line, "asker").clone();
    let shared = runtime_of(line)?;
    let code = || match &ask(&asker, "code", vec![]) {
        Ok(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
        _ => String::new(),
    };
    let start = |extra: &[&str]| {
        let extra = Value::Array(extra.iter().map(|each| text(each)).collect());
        ask(&asker, "start", vec![("extra", extra)])
            .is_ok_and(|found| car_machine::pyval::truthy(&found))
    };
    let run = |extra: &[&str], timeout: i64| {
        let extra = Value::Array(extra.iter().map(|each| text(each)).collect());
        ask(
            &asker,
            "run",
            vec![("extra", extra), ("timeout", Value::from(timeout))],
        )
        .ok()
        .and_then(|found| match &found {
            Value::Int(code) => code.as_i64(),
            _ => None,
        })
        .and_then(|code| i32::try_from(code).ok())
    };
    let seams = card::Seams {
        code: &code,
        start: &start,
        run: &run,
    };
    let backend = Asked::new(&asker);
    Ok(shared.enter(|runtime| {
        let secrets = Secrets::new(&runtime.registry, backend.clone());
        match method {
            "card.view" => card::view(runtime, &secrets),
            "card.save" => card::save(runtime, &arg(args, 0), &secrets, &seams),
            "card.forget" => card::forget(runtime, &arg(args, 0), &secrets),
            "card.test" => card::test(runtime, &arg(args, 0), &secrets, &seams),
            _ => card::feed_refresh(runtime, &seams),
        }
    }))
}

fn keep_call(method: &str, line: &Value, args: &[Value]) -> Result<Value, Fault> {
    use car_adv_courier::courier::keep;
    let asker = field(line, "asker").clone();
    let backend = Asked::new(&asker);
    let registry = shipped()?;
    let secrets = Secrets::new(&registry, backend.clone());
    let maybe = |found: Option<String>| found.map_or(Value::Null, Value::from);
    match method {
        "keep.read" => keep::read(&secrets, word(&arg(args, 0)).unwrap_or_default())
            .map(maybe)
            .map_err(|_| backend.fault()),
        "keep.saved" => Ok(Value::Bool(
            word(&arg(args, 0)).is_some_and(|channel| keep::saved(&secrets, channel)),
        )),
        "keep.chat_name" => keep::chat_name(&secrets)
            .map(maybe)
            .map_err(|_| backend.fault()),
        "keep.keep_chat_name" => Ok(Value::Bool(keep::keep_chat_name(&secrets, &arg(args, 0)))),
        "keep.chat_label" => Ok(maybe(keep::chat_label(&arg(args, 0)))),
        // `hashlib.sha256(str(code).encode("ascii"))`: the forwarder says `str(code)`
        "keep.digest" => match word(&arg(args, 0)) {
            Some(code) if code.is_ascii() => Ok(Value::from(keep::digest(code))),
            _ => Err(Fault::class("UnicodeEncodeError")),
        },
        "keep.begin_pairing" => {
            let now = float(&arg(args, 1));
            with_state(line, |state| {
                keep::begin_pairing(state, &arg(args, 0), now)
                    .map(|()| Value::Null)
                    .map_err(Fault::from)
            })
        }
        "keep.pairing" => with_state(line, |state| {
            keep::pairing(state)
                .map(|row| row.map_or(Value::Null, Value::Object))
                .map_err(Fault::from)
        }),
        other => Err(Fault::new("AttributeError", other)),
    }
}

pub fn call(line: &Value) -> Result<Value, Fault> {
    let method = word(field(line, "method")).unwrap_or_default().to_owned();
    let args = list(field(line, "args"));
    match method.as_str() {
        "card.view" | "card.save" | "card.forget" | "card.test" | "card.feed_refresh" => {
            card_call(&method, line, &args)
        }
        each if each.starts_with("keep.") => keep_call(each, line, &args),
        each if each.starts_with("channels.")
            || each.starts_with("outbox.")
            || each.starts_with("courier.") =>
        {
            crate::ops_proxy5b2::call(each, line, &args)
        }
        other => Err(Fault::new("AttributeError", other)),
    }
}
