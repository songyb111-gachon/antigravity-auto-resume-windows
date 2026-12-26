"""A person's message from the edition's plug, sent marker-free through its channel (v0.6.19, the in-app chat).

A record of the plug's (P2, engine/plugrecords.py) goes through core's own backend, its words ending in its marker,
and a channel the plug names for one waits instead. One kind is let through a channel: a person's own MESSAGE for
which the plug names a channel (P5) and answers CLIENT_ID at P15 - the in-app chat's, whose words must reach the
conversation exactly as typed. Its words then go with no marker, under the client id core derives from the record's
id (ids.continuation_client_id), and every look that proves, follows, takes back or settles it is made for that id
(`_record_proof`), as core's own marker-free continuation is (engine/delivery.py). A CONTINUATION or a wrap-up - the
product's own words - never goes so: A4's marker stays on product text. Every gate, the claim, the pre-send look and
the launch guard are the same.

The plug is asked once for a record, where core takes it up - at the one dispatch, after the one question of P5, or
handed in flight - and the answer goes with the record as its `client_id`, which only the id core derives for that
record can be: a Pause then watches and takes back what is in flight with the plug asked nothing (K5). A message sent
with no marker and later handed by a plug that no longer answers CLIENT_ID is looked for by its marker, never found,
and unproven a day on - never sent again (A6).
"""
from __future__ import annotations

from ..continuation import carried
from ..domain import ids
from ..domain.plug import Alternative, RecordMove
from ..domain.plughands import RecordPurpose
from .plugrecords import NOTED_LIMIT

# v0.6.26 (review K3): how long after a watcher's start a record of the plug's gone from Codex's queue, which this watcher
# never saw there, waits for its marker in Codex's history before it is unproven.
RESTART_GRACE = 3600


class RecordChannelMixin:
    def _marker_free(self, record, sender) -> bool:
        """Whether `record` - a person's MESSAGE for which the plug named a channel (`sender`, P5, asked once by the
        one dispatch) and asks at P15 to carry with no marker - goes through that channel under the derived client id.
        Handed in flight, with no `sender` (None), P15 alone is asked: what it answers is how it was sent. P15 is never
        asked where core's backend sends, so a plug with no channel is asked nothing more than before. A look that
        raises is no: the marker, as ever."""
        if record.get("purpose", RecordPurpose.MESSAGE) != RecordPurpose.MESSAGE or sender is self.backend:
            return False
        try:
            return self.plug.delivery(dict(record)) is Alternative.CLIENT_ID
        except Exception:
            return False

    def _relay_takes_it(self) -> bool:
        """Whether the backend's running relay takes a record of the plug's at all. Asked before the claim: one started
        before an update refuses every such message until the app is restarted, and nothing is spent on it."""
        takes = getattr(self.backend, "takes_records", None)
        return takes is None or takes() is True

    def _bound_record(self, record, now):
        """The desktop adapter binds its own records to the exact idle conversation and model."""
        bind = getattr(self.source, "message_claim_binding", None)
        if bind is None:
            return record
        if record["purpose"] == RecordPurpose.WRAP_UP:
            return None
        pool, at = self._told_lifted(record)
        facts = bind(record["thread_id"], record["marker"], self._record_words(record), self.home_key, now,
                     **({} if at is None else {"lifted": at}))
        if facts is None or (at is not None and facts["blocked_pool"] != pool):
            return None
        return dict(record, conversation_pool=facts["blocked_pool"], **facts)  # a message has one pool: its own

    def _record_delivered(self, record):
        """The desktop's marked user step must agree with the steps database and be unique."""
        thread, proof = record["thread_id"], self._record_proof(record)
        delivered = getattr(self.source, "delivery_rows", None)
        if delivered is not None:
            return len(delivered(thread, proof, -1)) == 1
        return bool(self.source.marker_rows(thread, proof))

    def _record_carried(self, record, sender=None) -> dict:
        """`record` as core carries it from here: with the client id core derives from its id where it goes
        marker-free (`_marker_free`, the plug asked once), else with none."""
        client = ids.continuation_client_id(record["record_id"]) if self._marker_free(record, sender) else None
        return dict(record, client_id=client)

    def _record_queued(self, record) -> dict:
        """`record` handed in flight, with the queue item Codex said it took at its send where the plug kept none (the
        chat keeps no queue id): remembered from that send in this process (`_flying`), so a message Codex has not
        taken can be taken back out of its queue. After a restart nothing is remembered, and one Codex never takes is
        unproven a day on - never sent again (A6).

        v0.6.26 (B1): and when it was last seen in Codex's queue (`seen_at`), by its id or, with none known, by its
        proof, which its day counts from. Review K3: one Codex took into its queue by an id this process never saw
        there may have sat there until this watcher's start, and nothing of what an earlier watcher saw survives it -
        so, gone from the queue at this watcher's look, it is given RESTART_GRACE from that start for its marker to
        reach the history, never a whole day again: a day from each start never ended it on a PC whose watcher starts
        every day, and it held its conversation's later records for good. One this watcher found still queued counts
        its day from when it was last seen there, as before."""
        known = self._flying().get(record["record_id"])
        known = known if isinstance(known, dict) else {}
        if record.get("queue_id") is None and known.get("queue_id") is not None:
            record = dict(record, queue_id=known["queue_id"])
        if record.get("sent_at") is not None and (record.get("queue_id") is not None or known.get("seen_at")):
            seen = known.get("seen_at") or (self._watching_since + RESTART_GRACE
                                            - self.options["unknown_reconcile_window_seconds"])
            record = dict(record, seen_at=max(record["sent_at"], seen))
        return record

    @staticmethod
    def _record_client(record):
        """The client id `record` goes under with no marker: the one core derives from its id, and nothing else."""
        client = record.get("client_id")
        if (client is not None and record.get("purpose", RecordPurpose.MESSAGE) == RecordPurpose.MESSAGE
                and client == ids.continuation_client_id(record["record_id"])):
            return client
        return None

    def _record_proof(self, record):
        """What proves `record` is ours: its derived client id when it goes marker-free, else its marker."""
        return self._record_client(record) or record["marker"]

    def _record_words(self, record):
        """What the one send carries: the words alone marker-free, else the words, a blank line and the marker."""
        if self._record_client(record) is not None:
            return record["words"]
        return carried(record["words"], record["marker"])

    def _record_carrying(self, record) -> dict:
        """What the one send is handed beside the words: the derived client id marker-free, else nothing."""
        client = self._record_client(record)
        if "relay_binding" in record:
            pool, at = self._told_lifted(record)
            self._went_early({"blocked_pool": pool}, None if at is None else "early", record["claim_at"])
            return {"record_claim": {"record_id": record["record_id"], "claimed_at": record["claim_at"]}}
        return {"client_id": client} if client is not None else {}

    def _take_back(self, record) -> bool:
        """A record still in Codex's queue a person cancelled - or any while recovery is paused or its conversation off
        (the owner's answer of 2026-10-09), but at a Pause none marked `pause_keeps` (v0.6.23, the chat's) - taken
        back out of the queue, as core takes back its own (H4, H6): told WITHDRAWN once Codex says it deleted it and its
        marker is nowhere in the history; told WITHDRAW_REFUSED where Codex would not, and left there - never sent a
        second time. True where it was asked for back. (Out of engine/plugrecords.py at its size, v0.6.26.)"""
        thread = record["thread_id"]
        settings = self.store.settings()
        paused = bool(not settings["enabled"] or self.managed.disable_auto_resume) and not record.get("pause_keeps")
        if not (record["withdraw"] or paused or not self.store.thread_enabled(thread)):
            return False
        refused = self.__dict__.setdefault("_back_refused", set())
        if record["record_id"] in refused:
            return False                     # asked once and refused: watched as it is, never asked every tick
        deleted = self.backend.delete_queue(thread, record["queue_id"])
        if deleted is True and not self.source.marker_rows(thread, self._record_proof(record)):
            self._record_told(record, RecordMove.WITHDRAWN, "consent", "paused" if paused else "user_cancelled")
            self.log(thread, "plug_record_withdrawn", None)
        else:
            if len(refused) >= NOTED_LIMIT:
                refused.clear()
            refused.add(record["record_id"])
            self._record_told(record, RecordMove.WITHDRAW_REFUSED, "consent", "withdraw_unconfirmed")
            self.log(thread, "plug_record_withdraw_refused", None)
        return True
