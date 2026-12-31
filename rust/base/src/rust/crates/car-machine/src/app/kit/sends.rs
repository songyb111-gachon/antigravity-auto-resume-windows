//! What the kit asks a sender. Nothing is sent: a part only says what would be done and reads replies the test gives it.

use super::{Report, World, ask, failures, routes};
use crate::app::error::Answer;
use crate::app::evidence::Check;
use crate::app::ids::Marker;
use crate::app::spec::RouteSpec;
use crate::app::traits::{
    Cause, PrepareRequest, Prepared, Proof, Reader, Receipt, Sender, WireReply,
};

/// Every route of the edition can be prepared for a clear stop, with the marker or, without words, the turn as proof. Every
/// reply the test knows is read as what it is, and an empty one proves nothing. What was opened to prepare does not close the
/// conversation to its own route.
pub(super) fn replies_are_read(world: &World<'_>, reader: &dyn Reader, report: &mut Report) {
    let Some(sender) = world.application.sender else {
        return;
    };
    let product = world.spec.product.id;
    let marker = format!("[{}:0123456789abcdef]", product.slug());
    let marker = Marker::read(product, &marker).map(Proof::Marker);
    let found = reader.scan(&world.scope, world.since);
    let items = found.map_or(Vec::new(), |found| found.items);
    let clear = world.stopped.first().and_then(|request| {
        let checks = ask(world, reader, std::slice::from_ref(request));
        let check = checks.into_iter().next()?.ok()?;
        let mut stops = failures(&items).map(|failure| &failure.occurrence);
        Some((
            check,
            stops.find(|stop| *stop.conversation() == request.conversation)?,
        ))
    });
    let (Some((check, stop)), Some(marker)) = (clear, marker) else {
        return report.expect(false, || "there is no clear stop to prepare for".to_owned());
    };
    let mut tried = 0usize;
    for route in routes(world).filter(|route| route.surface == world.scope.surface) {
        tried += 1;
        if let Some(why) = route.unmeasured() {
            report.expect(false, || format!("{}: {why}", route.id));
            continue;
        }
        let request = PrepareRequest {
            check: &check,
            cause: Cause::Stop(stop),
            route,
            proof: if route.words { &marker } else { &Proof::Turn },
            reserved_at: world.now,
            not_before: world.now,
            now: world.now,
        };
        match sender.prepare(&request) {
            Err(fault) => {
                report.expect(false, || format!("{} is not prepared: {fault:?}", route.id))
            }
            Ok(prepared) => {
                let right =
                    prepared.route() == &route.id && prepared.conversation() == stop.conversation();
                report.expect(right, || format!("{}: another send is prepared", route.id));
                read(world, sender, route, &prepared, report);
                let asked = world.stopped.first().map_or(&[][..], std::slice::from_ref);
                let again = ask(world, reader, asked).into_iter().next();
                let open = |one: &Check| one.open_to(route.owner).holds(|yes| *yes);
                let still = again.is_some_and(|one| one.is_ok_and(|one| open(&one)));
                report.expect(still || !open(&check), || {
                    format!("{}: preparing it closed the conversation to it", route.id)
                });
                sender.drop_prepared(prepared);
            }
        }
    }
    let any = routes(world).next().is_some();
    report.expect(tried > 0 || !any, || {
        "the world is of a surface no route is for".to_owned()
    });
}

fn read(
    world: &World<'_>,
    sender: &dyn Sender,
    spec: &RouteSpec,
    prepared: &Prepared,
    report: &mut Report,
) {
    let route = &spec.id;
    let empty = WireReply {
        bytes: b"",
        exit: None,
    };
    let nothing = sender.receipt(prepared, &empty).why_unknown().is_some();
    report.expect(nothing, || {
        format!("{route}: an empty reply says something")
    });
    let (mut taken, mut unproven) = (false, false);
    for known in world.replies.iter().filter(|known| known.route == *route) {
        taken |= match known.receipt {
            Some(Receipt::Began(_)) => true,
            Some(Receipt::Accepted(_)) => spec.words,
            _ => false,
        };
        unproven |= known.receipt.is_none() && !known.reply.bytes.is_empty();
        let right = match (sender.receipt(prepared, &known.reply), &known.receipt) {
            (Answer::Known(said), Some(wanted)) => said == *wanted,
            (Answer::Unknown(_), None) => true,
            _ => false,
        };
        report.expect(right, || {
            format!("{route}: a reply is not read as {:?}", known.receipt)
        });
    }
    report.expect(taken && unproven, || {
        format!("{route}: the world has no reply that was taken and none that proves nothing")
    });
}
