//! The engine's `Backend`: which app serves a conversation, whether it can take a message now, what is left, the one send
//! and the taking back.

use crate::join::{Join, UNREAD};
use car_engine::seam::{LaunchGuard, UsageImage};
use car_machine::app::error::Answer;
use car_machine::app::evidence::{Check, Instance, Ownership, View};
use car_machine::json::{Str, Value};
use car_machine::pyval::Py;
use std::rc::Rc;

/// The acting half. Its sends run on the tick thread: a borrowed part is not for another one.
pub struct AppBackend(pub Rc<Join>);

/// The one process of an installation, as a value two looks can be compared by.
fn identity(instance: &Instance) -> Answer<Value> {
    instance.process.as_ref().map(|process| match process {
        None => Value::Null,
        Some(stamp) => Value::Array(vec![
            Value::from(stamp.pid()),
            Value::Float(stamp.started_at().seconds()),
            stamp
                .ticks()
                .map_or(Value::Null, |ticks| Value::from(ticks.to_string())),
        ]),
    })
}

impl Join {
    /// Who serves this conversation. The engine holds where this is null, and takes two answers that differ for another app.
    fn serving(&self, seen: &Check) -> Py<Value> {
        let named = match self.instance(Some(seen)) {
            Ok(Some(instance)) => identity(&instance),
            Ok(None) => Answer::Known(Value::Null),
            Err(_) => Answer::of(None, "instance_unread"),
        };
        match (named, seen.owner) {
            // A route for a conversation nobody holds needs no app that is running.
            (Answer::Known(Value::Null), Answer::Known(_))
                if self.route.owner == Ownership::Closed =>
            {
                Ok(Value::from("no_app_needed"))
            }
            (Answer::Known(value), _) => Ok(value),
            // The app names no process and the look still says who holds the conversation. What was prepared is bound to
            // that by the product's own part.
            (Answer::Unknown(_), Answer::Known(_)) => Ok(Value::from("process_not_named")),
            (Answer::Unknown(_), Answer::Unknown(_)) => Err(UNREAD),
        }
    }

    /// Whether the conversation can take a message by our route now, in the engine's words. "unknown" waits.
    fn takes_now(&self, seen: &Check) -> &'static str {
        let Answer::Known(owner) = seen.owner else {
            return "unknown";
        };
        let quiet = seen.running.holds(|running| !*running)
            && seen.app_continues.holds(|continues| !*continues)
            && seen.view == View::Newest;
        match owner {
            Ownership::Gone => "unknown",
            _ if owner == self.route.owner && quiet => "loaded",
            _ if owner == self.route.owner => "unknown",
            Ownership::Closed => "notLoaded",
            Ownership::Exact | Ownership::Elsewhere => "elsewhere",
        }
    }
}

impl car_engine::Backend for AppBackend {
    fn app_identity(&self) -> Py<Value> {
        match self.0.instance(None)? {
            None => Ok(Value::Null),
            Some(instance) => match identity(&instance) {
                Answer::Known(value) => Ok(value),
                Answer::Unknown(_) => Err(UNREAD),
            },
        }
    }

    fn app_for_thread(&self, thread_id: &str) -> Py<Value> {
        let (_, seen) = self.0.look(thread_id)?;
        self.0.serving(&seen)
    }

    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value> {
        let (_, seen) = self.0.look(thread_id)?;
        let serves = self.0.serving(&seen)?;
        let same = serves != Value::Null && car_machine::pyval::eq(&serves, app_identity);
        Ok(Value::from(if same {
            self.0.takes_now(&seen)
        } else {
            "unknown"
        }))
    }

    fn usage_about(&self, thread_id: &str) {
        self.0.subject.replace(Some(thread_id.to_owned()));
    }

    fn usage_image(&self) -> Option<UsageImage> {
        self.0.image()
    }

    fn as_argument(&self) -> bool {
        self.0.route.as_argument
    }

    fn pending_poll(&self, limits: &Value) -> Option<f64> {
        let Value::Object(limits) = limits else {
            return None;
        };
        let delay = self.0.rules.refresh_delay?;
        (!delay.is_zero() && crate::rows::text(limits, "reason") == Some("refresh_pending"))
            .then_some(delay.as_secs_f64())
    }

    fn usage(&self) -> Py<Value> {
        let thread = self.0.subject.borrow().clone().ok_or(UNREAD)?;
        let (stop, seen) = self.0.look(&thread)?;
        self.0.usage(&thread, &stop, &seen)
    }

    /// A route that is shut by its table, or whose evidence was not seen here, spends no claim.
    fn queue_ready(&self) -> bool {
        self.0.shut().is_none() && self.0.proven(None)
    }

    fn send(&self, thread_id: &str, prompt: &Str, launch_guard: &dyn LaunchGuard) -> Py<Value> {
        let answer = self.0.launch(thread_id, prompt, launch_guard);
        Ok(Value::Object(answer.into_row()))
    }

    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value> {
        self.0.take_out(thread_id, queue_id).map(Value::Bool)
    }
}
