//! Route selection, preparation and receipt interpretation only. A helper
//! lives in one slot until explicitly discarded or this view goes away.
use super::*;
use crate::{
    appserver::{self, AddAnswer, Helper},
    transport,
};
pub(super) use transport::plans::Plan;

#[derive(Default)]
pub(super) struct Slot {
    next: u64,
    pub(super) open: Option<(Conversation, Act, i64, Option<Helper>)>,
}

impl Slot {
    fn assign(&mut self, c: &Conversation, plan: &mut Plan) -> Read<()> {
        if self.open.is_some() {
            return Err(missing());
        }
        if let Act::Write(write) = &mut plan.act {
            let rpc = plan.rpc.ok_or_else(wrong)?;
            self.next = self.next.checked_add(1).ok_or_else(missing)?;
            write.to = Place::Helper(self.next);
            self.open = Some((c.clone(), plan.act.clone(), rpc, plan.helper.take()));
        }
        Ok(())
    }
}

impl Codex<'_> {
    pub(super) fn withdrawal(&self, item: &PendingItem) -> Read<Withdrawal> {
        let c = &item.conversation;
        let mut slot = self.slot.try_borrow_mut().map_err(|_| missing())?;
        if slot.open.is_some() {
            return Err(missing());
        }
        let mut plan = self
            .endpoint()?
            .deletion(c.id().as_str(), item.id.as_str())?;
        slot.assign(c, &mut plan)?;
        if let Act::Write(write) = plan.act
            && let Ok(made) = Withdrawal::new(item, Undo::Ask(write))
        {
            return Ok(made);
        }
        slot.open = None;
        Err(wrong())
    }

    /// Release this delete helper after the attempt or on cancellation.
    pub fn drop_withdrawal(&self, withdrawal: Withdrawal) {
        if let Undo::Ask(write) = withdrawal.undo() {
            self.release(withdrawal.conversation(), &Act::Write(write.clone()));
        }
    }

    fn release(&self, c: &Conversation, act: &Act) {
        if let Ok(mut slot) = self.slot.try_borrow_mut()
            && slot
                .open
                .as_ref()
                .is_some_and(|(target, body, _, _)| target == c && body == act)
        {
            slot.open = None;
        }
    }

    fn decode(&self, prepared: &Prepared, wire: &WireReply<'_>) -> Option<Map> {
        let c = prepared.conversation();
        self.require(c.scope()).ok()?;
        if wire.bytes.len() > appserver::LINE_LIMIT || wire.bytes.is_empty() {
            return None;
        }
        if prepared.route() == &CLI.id && matches!(prepared.act(), Act::Start(_)) {
            return Some(transport::plans::cli_receipt(
                c.id().as_str(),
                i64::from(wire.exit?),
                &transport::decode(wire.bytes),
            ));
        }
        if prepared.route() != &ADD.id || wire.exit.is_some() {
            return None;
        }
        let slot = self.slot.try_borrow().ok()?;
        let (target, body, rpc, _) = slot.open.as_ref()?;
        if target != c || body != prepared.act() {
            return None;
        }
        let mut reply = values_reply(wire.bytes)?.into_object().ok()?;
        if int(&reply, "id") != Some(*rpc) {
            return None;
        }
        let answer = match (reply.shift_remove("error"), reply.shift_remove("result")) {
            (Some(error), None) => AddAnswer::Error(error),
            (None, Some(result)) => AddAnswer::Result(result),
            _ => return None,
        };
        Some(transport::add_receipt(answer))
    }
}

fn values_reply(bytes: &[u8]) -> Option<Value> {
    crate::values::json_text(std::str::from_utf8(bytes).ok()?)
}

impl Sender for Codex<'_> {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        let c = &request.check.conversation;
        self.require(c.scope())?;
        let route = request.route;
        let spec = SPEC
            .routes
            .iter()
            .find(|r| r.id == route.id)
            .ok_or_else(wrong)?;
        if spec.surface != route.surface
            || route.action != spec.action
            || route.owner != spec.owner
            || !matches!(request.proof,Proof::Marker(m) if m.product()==PRODUCT)
            || !matches!(request.cause,Cause::Stop(stop) if stop.conversation()==c && stop.anchor()==request.check.stop)
        {
            return Err(wrong());
        }
        // Only the kit may supply a measurement the product does not have.
        if let Some(reason) = route
            .unmeasured()
            .or_else(|| if cfg!(test) { None } else { spec.unmeasured() })
        {
            return Err(ReadFault {
                kind: FaultKind::Undetermined,
                reason,
            });
        }
        let selected = if spec.id == CLI.id {
            Route::Cli
        } else {
            Route::AppServer
        };
        let mut slot = self.slot.try_borrow_mut().map_err(|_| missing())?;
        if slot.open.is_some() {
            return Err(missing());
        }
        let mut plan = self.endpoint()?.plan(c.id().as_str(), selected)?;
        slot.assign(c, &mut plan)?;
        Prepared::new(request, plan.act, None, None).map_err(|_| {
            slot.open = None;
            wrong()
        })
    }

    fn drop_prepared(&self, prepared: Prepared) {
        self.release(prepared.conversation(), prepared.act());
    }

    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let Some(row) = self.decode(prepared, reply) else {
            return Answer::of(None, "queue_result_unknown");
        };
        match word(&row, "outcome") {
            Some("accepted") => Answer::of(
                word(&row, "queue_id")
                    .and_then(|s| SPEC.identities.receipt(s))
                    .map(|id| Receipt::Accepted(Some(id))),
                "queue_response_unconfirmed",
            ),
            Some("not_started") => Answer::Known(Receipt::Refused {
                reason: Reason::new(car_machine::vocab_beta::QUEUE_ADD_REFUSED),
                lasting: false,
            }),
            _ => Answer::of(None, "queue_response_unconfirmed"),
        }
    }
}
