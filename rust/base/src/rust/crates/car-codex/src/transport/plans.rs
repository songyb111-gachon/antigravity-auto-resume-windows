//! Keep the CLI syntax in send_argv and the choice of route (including
//! the managed daemon) in send_preflight. This only describes an act.
use super::*;
use car_machine::app::error::{FaultKind, Read as PlanResult, ReadFault};
use car_machine::app::traits::{Act, Encoding, Piece, Place, Start, Text, Variable, Write};

pub(crate) struct Plan {
    pub act: Act,
    pub helper: Option<Helper>,
    pub rpc: Option<i64>,
}

fn failed() -> ReadFault {
    ReadFault::new(FaultKind::Unavailable, "queue_preflight_failed")
}
pub(crate) fn preflight_fault(reply: &Map) -> ReadFault {
    let code = match reply.get("error_code") {
        Some(Value::Str(s)) => s.as_str(),
        _ => None,
    };
    match code {
        Some("engine_incompatible") => {
            ReadFault::new(FaultKind::Unavailable, "engine_incompatible")
        }
        Some("queue_spawn_failed") => ReadFault::new(FaultKind::Unavailable, "queue_spawn_failed"),
        _ => failed(),
    }
}

const WORDS: &str = "CAR_APPROVED_WORDS";

pub(crate) fn cli_plan(argv: Vec<String>, home: &str) -> PlanResult<Plan> {
    let mut args = argv.into_iter();
    let program = args.next().ok_or_else(failed)?;
    let arguments = args
        .map(|word| match word.strip_suffix(WORDS) {
            Some(prefix) => vec![Piece::Fixed(prefix.to_owned()), Piece::Words],
            None => vec![Piece::Fixed(word)],
        })
        .collect();
    let variable = |name: &str, value: &str| Variable {
        name: name.to_owned(),
        value: value.to_owned(),
    };
    Ok(Plan {
        act: Act::Start(Start {
            program,
            arguments,
            environment: vec![variable("OTEL_SDK_DISABLED", "true")],
            folder: home.to_owned(),
            home: Some(variable("CODEX_HOME", home)),
        }),
        helper: None,
        rpc: None,
    })
}

pub(crate) fn rpc_plan(rpc: i64, id: &str, delete: Option<&str>, client: &str) -> PlanResult<Plan> {
    let method = if delete.is_some() {
        crate::appserver::PROTOCOL_METHODS.last()
    } else {
        crate::appserver::ROUTE_METHODS.first()
    }
    .ok_or_else(failed)?;
    let mut pieces = vec![Piece::Fixed(format!(
        r#"{{"id":{rpc},"method":"{method}","params":{{"threadId":"{id}","#
    ))];
    if let Some(item) = delete {
        pieces.push(Piece::Fixed(format!(
            r#""queuedSubmissionId":"{item}"}}}}"#
        )));
    } else {
        pieces.push(Piece::Fixed(
            r#""input":[{"type":"text","text":""#.to_owned(),
        ));
        pieces.push(Piece::Words);
        pieces.push(Piece::Fixed(format!(
            r#""}}],"clientUserMessageId":"{client}"}}}}"#
        )));
    }
    Ok(Plan {
        act: Act::Write(Write {
            to: Place::Helper(0),
            body: Text {
                pieces,
                encoding: Encoding::JsonString,
            },
        }),
        helper: None,
        rpc: Some(rpc),
    })
}

impl Backend {
    pub(crate) fn queue_plan(&mut self, id: &str, route: Route) -> PlanResult<Plan> {
        let ready = self
            .send_preflight(id, &Value::from(WORDS))
            .map_err(|reply| preflight_fault(&reply))?;
        match (ready, route) {
            (Prepared::Cli { argv, .. }, Route::Cli) => cli_plan(argv, &self.codex_home),
            (Prepared::AppServer { helper, .. }, Route::AppServer) => {
                let mut plan = rpc_plan(
                    helper.next_id().ok_or_else(failed)?,
                    id,
                    None,
                    &car_platform::ipc_pipe::uuid4(),
                )?;
                plan.helper = Some(helper);
                Ok(plan)
            }
            _ => Err(failed()),
        }
    }

    pub(crate) fn delete_plan(&mut self, id: &str, item: &str) -> PlanResult<Plan> {
        canonical_uuid(id).map_err(|_| failed())?;
        canonical_uuid(item).map_err(|_| failed())?;
        let helper = Protocol::open_helper(self).map_err(|_| failed())?;
        let mut plan = rpc_plan(helper.next_id().ok_or_else(failed)?, id, Some(item), "")?;
        plan.helper = Some(helper);
        Ok(plan)
    }
}

/// What `codex queue`'s exit code and output prove about one message.
pub(crate) fn cli_receipt(thread_id: &str, code: i64, stdout: &str) -> Map {
    let receipt = strip(stdout);
    let queue_id = receipt
        .strip_prefix("Queued message ")
        .and_then(|rest| rest.strip_suffix(&format!(" for thread {thread_id}.")))
        .filter(|id| {
            id.chars().count() == 36
                && id
                    .chars()
                    .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c) || c == '-')
        });
    if code == 0
        && let Some(queue_id) = queue_id
    {
        if canonical_uuid(queue_id).is_err() {
            return unknown("queue_result_unknown");
        }
        return answer(vec![
            ("outcome", Value::from("accepted")),
            ("queue_id", Value::from(queue_id)),
        ]);
    }
    let unconfirmed = |detail: &str, exit: Option<i64>| {
        let mut pairs = vec![
            ("outcome", Value::from("unknown")),
            ("error_code", Value::from("queue_response_unconfirmed")),
            ("receipt_detail", Value::from(detail)),
        ];
        if let Some(exit) = exit {
            pairs.push(("exit_code", Value::from(exit)));
        }
        answer(pairs)
    };
    if code != 0 {
        return unconfirmed("nonzero_exit", (0..=255).contains(&code).then_some(code));
    }
    if receipt.is_empty() {
        return unconfirmed("empty_stdout", None);
    }
    unconfirmed("unrecognized_stdout", None)
}
