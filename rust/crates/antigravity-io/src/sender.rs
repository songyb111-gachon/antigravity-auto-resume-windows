//! The relay's request as something prepared, and its answer as a receipt. Nothing is written here: the request is a file
//! that is not there yet, and [`crate::relay::watcher::Watcher`] is the one that knows how to drop it, wait and take it back.
use crate::reader::Desktop;
use crate::reader::words::{PRODUCT, told};
use crate::{home, nonce};
use app_antigravity::relay::document::{REQUEST_FORMAT, Request};
use app_antigravity::relay::name::{HomeKind, document_file};
use app_antigravity::relay::{Meaning, Outcome};
use app_contract::error::{Answer, FaultKind, Read, ReadFault, Reason};
use app_contract::ids::{Form, ProductId, Time};
use app_contract::spec::{IdentitySpec, Lifetime};
use app_contract::traits::{
    Act, Cause, Encoding, Piece, PrepareRequest, Prepared, Publish, Receipt, Sender, Text,
    WireReply,
};
use serde_json::{Value, json};

/// How a request is named. The product's table says the same, and a test holds the two against each other by its use.
const NAMES: IdentitySpec = IdentitySpec {
    product: ProductId::Antigravity,
    roots: &[Form::Hex(64)],
    account: None,
    receipt: Some(Form::Hex(32)),
};

/// What an end of a request means to the one who sent it. What may hide a send is unknown, never a refusal.
pub fn receipt(end: Outcome) -> Answer<Receipt> {
    match end.meaning() {
        Meaning::Accepted => Answer::Known(Receipt::Accepted(None)),
        Meaning::NotStarted => Answer::Known(Receipt::Refused {
            reason: Reason::new(match end {
                Outcome::Refused(why) => why.as_str(),
                _ => "expired",
            }),
            lasting: matches!(end, Outcome::Refused(why) if why.incurable()),
        }),
        Meaning::Unclear => Answer::of(None, "relay_result_unknown"),
    }
}

impl Desktop<'_> {
    /// Prepare an explicit choice for this recovery only. The engine still consumes
    /// Selected::recheck under the lock. The relay independently checks its claim.
    pub fn prepare_model(
        &self,
        request: &PrepareRequest<'_>,
        selected: &app_contract::model::Selected,
    ) -> Read<Prepared> {
        let choice = selected.choice();
        let no = ReadFault::new(FaultKind::Undetermined, "model_unbound");
        let app_contract::model::Target::Named { id, pool, .. } = &choice.target else {
            return Err(no);
        };
        // Only the chosen model goes on a command line. Of the one that is left, its quota has to be known.
        let from = app_antigravity::errors::pool_for_model(Some(&choice.original));
        let to = app_antigravity::models::prefix(id);
        if !matches!(request.cause, Cause::Stop(stop) if stop.anchor() == choice.stop)
            || !selected.requires(&["5h", "weekly"])
            || choice.conversation != request.check.conversation
            || choice.stop != request.check.stop
            || !request
                .check
                .account
                .as_ref()
                .holds(|owner| *owner == &choice.account)
            || !request.check.pool.as_ref().holds(|p| *p == &choice.from)
            || from.as_str() != choice.from.as_str()
            || to.as_str() != pool.as_str()
            || app_antigravity::models::other(from) != Some(to)
        {
            return Err(no);
        }
        self.prepare_for(request, Some(id))
    }

    fn prepare_for(&self, request: &PrepareRequest<'_>, model: Option<&str>) -> Read<Prepared> {
        let not = |why| ReadFault::new(FaultKind::Undetermined, why);
        self.here(request.check.conversation.scope())?;
        let Some(app_antigravity::relay::document::RelayStatus::On(beat)) = self.relay_status()
        else {
            return Err(not("no_relay"));
        };
        let relay = beat.identity;
        if model.is_some() && !beat.takes_model {
            return Err(not("relay_no_model"));
        }
        let Lifetime::Expires(life) = request.route.lifetime else {
            return Err(not("request_without_an_end"));
        };
        let id = nonce().ok_or(not("no_random_number"))?;
        let file = document_file(&id).ok_or(not("no_name"))?;
        let key = home::key(HomeKind::Relay, self.home().root()).map_err(told)?;
        let now = request.now.seconds();
        let ends = now + life.as_secs_f64();
        let mut row = json!({"format": REQUEST_FORMAT, "request_id": id,
            "conversation_id": request.check.conversation.id().as_str(), "text": "",
            "relay_identity": [relay.pid, relay.started_at], "target_home_key": key,
            "created_at": now, "expires_at": ends});
        if let Cause::Own(record) = request.cause {
            row["record_claim"] =
                json!({"record_id": record.as_str(), "claimed_at": request.reserved_at.seconds()});
        }
        if let Some(id) = model {
            row["model"] = json!(id);
        }
        let row = row.to_string();
        let (before, after) = row.split_once(r#""text":"""#).ok_or(not("no_text"))?;
        let act = Act::Publish(Publish {
            claim: crate::relay::watcher::claim(&id),
            file: format!("{}\\{file}", beat.drop_folder),
            answer_at: format!("results\\{file}"),
            body: Text {
                pieces: vec![
                    Piece::Fixed(format!(r#"{before}"text":""#)),
                    Piece::Words,
                    Piece::Fixed(format!("\"{after}")),
                ],
                encoding: Encoding::JsonString,
            },
        });
        let named = NAMES.receipt(&id);
        Prepared::new(request, act, named, Time::new(ends)).map_err(|_| not("not_prepared"))
    }
}

impl Sender for Desktop<'_> {
    /// The relay does the sending, and it looks for itself under the store's lock, right before its child starts: that the
    /// conversation still stands at the very stop of the claim, with no trace of this send. Python's relay of every version
    /// (`run_relay.py`, `source.failure_matches`) and this one (`antigravity-plugin` `Reservations`) refuse otherwise.
    fn conditional(&self, _: &Prepared) -> bool {
        true
    }

    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        self.prepare_for(request, None)
    }

    /// Nothing was opened for it: the request is only a file, and that is not written yet.
    fn drop_prepared(&self, _: Prepared) {}

    /// The answer is held against the request it is for, which the part reads again from what was prepared. The words are
    /// not in it; any with a marker make it one the part accepts.
    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let read = || {
            let Act::Publish(publish) = prepared.act() else {
                return None;
            };
            let words = format!("x {}0123456789abcdef]", PRODUCT.marker_prefix());
            let raw: String = publish
                .body
                .pieces
                .iter()
                .map(|piece| match piece {
                    Piece::Fixed(text) => text.as_str(),
                    Piece::Words => words.as_str(),
                    Piece::Marker | Piece::Client => "",
                })
                .collect();
            let row: Value = serde_json::from_str(&raw).ok()?;
            let id = prepared.request()?.as_str();
            let made = Request::read(Some(raw.as_bytes()), id, row["created_at"].as_f64()?).ok()?;
            let folder = publish.file.split_once('\\')?.0;
            let durable = folder == app_antigravity::relay::document::ROUTED;
            // The hands that read the file keep a late one back by a clock nobody can set (`aar-product` `Pending`).
            let answered: Value = serde_json::from_slice(reply.bytes).ok()?;
            let soon = answered["finished_at"].as_f64()? - row["created_at"].as_f64()?
                < app_antigravity::relay::watcher::LEGACY_BELIEVED;
            made.read_answer(reply.bytes)
                .map(|end| app_antigravity::relay::watcher::confirmed(end, durable, soon))
        };
        Answer::of(read(), "no_answer_to_this").and_then(receipt)
    }
}
