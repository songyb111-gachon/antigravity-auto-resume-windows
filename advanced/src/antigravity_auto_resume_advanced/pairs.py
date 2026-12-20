# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Moments shared by the offered desktop capabilities and their composition rules."""

# These are decision moments, not merely hooks that happen to run in the same tick.
MOMENTS = {
    "other_sessions": frozenset({"failure", "waiting", "send", "quota_read", "power", "notice", "idle"}),
    "crash_restart": frozenset({"watcher_ended"}),
    "start_with_codex": frozenset({"watcher_start", "watcher_ended"}),
    "idle_update_check": frozenset({"idle"}),
    "push_notices": frozenset({"notice"}),
    "python_choice": frozenset({"watcher_start"}),
    "usage_meter": frozenset({"near_limit", "quota_read"}),
    "usage_pause": frozenset({"near_limit", "quota_read", "waiting", "send"}),
    "early_reset": frozenset({"waiting", "send", "quota_read"}),
    "send_now": frozenset({"waiting", "send", "quota_read"}),
    "capacity_retry": frozenset({"failure", "waiting", "send", "quota_read"}),
    # A person's message waits behind its conversation's recovery, and a due one holds a chosen task's power action.
    "prompt_queue": frozenset({"waiting", "send", "quota_read"}),
    "reset_message": frozenset({"waiting", "send", "quota_read"}),
    "wake_for_reset": frozenset({"waiting", "power"}),
    # A chosen task stands by its conversation: waiting, sent and ended. Its countdown is told, and starts once nothing runs.
    "power_after_tasks": frozenset({"waiting", "send", "power", "notice", "idle"}),
}

# (capability pair): (result, test class demonstrating the result).
PAIRS = {
    frozenset({"other_sessions", "usage_meter"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "usage_pause"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "early_reset"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "send_now"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "capacity_retry"}): ("SPLIT", "CliDetectionTests"),
    frozenset({"other_sessions", "prompt_queue"}): ("SPLIT", "CliDetectionTests"),
    frozenset({"other_sessions", "reset_message"}): ("SPLIT", "CliDetectionTests"),
    frozenset({"other_sessions", "wake_for_reset"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "power_after_tasks"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "push_notices"}): ("COMPOSE", "CliDetectionTests"),
    frozenset({"other_sessions", "idle_update_check"}): ("COMPOSE", "CliDetectionTests"),
    # One reading of `agy` serves both. A limit lifted early opens its pool for the other recoveries too (engine/livequota.py),
    # and neither a Send now nor a retry ever passes a reset still ahead by itself.
    frozenset({"usage_meter", "early_reset"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"early_reset", "send_now"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"early_reset", "capacity_retry"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"usage_meter", "send_now"}): ("COMPOSE", "DesktopSendNowTests"),
    frozenset({"usage_meter", "capacity_retry"}): ("COMPOSE", "DesktopCapacityTests"),
    frozenset({"send_now", "capacity_retry"}): ("COMPOSE", "DesktopCapacityTests"),
    # The pause holds what this product sends by itself into the pool near its limit. A person's Send now goes; a retry at
    # capacity waits and spends no try; a limit seen lifted early lets go at that reading.
    frozenset({"usage_meter", "usage_pause"}): ("COMPOSE", "PauseAloneTests"),
    frozenset({"usage_pause", "early_reset"}): ("COMPOSE", "PauseWithSendingTests"),
    frozenset({"usage_pause", "send_now"}): ("COMPOSE", "PauseWithSendingTests"),
    frozenset({"usage_pause", "capacity_retry"}): ("COMPOSE", "PauseWithSendingTests"),
    frozenset({"usage_pause", "wake_for_reset"}): ("COMPOSE", "PauseWithThePcTests"),
    frozenset({"usage_pause", "power_after_tasks"}): ("COMPOSE", "PauseWithThePcTests"),
    # A queued message is the person's own: the recovery of its conversation goes first, however it is brought forward, and
    # the message after that turn. What holds or speeds this product's recoveries moves no message.
    frozenset({"prompt_queue", "usage_meter"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "usage_pause"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "early_reset"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "send_now"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "capacity_retry"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "wake_for_reset"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"prompt_queue", "power_after_tasks"}): ("COMPOSE", "QueueWithTheOthersTests"),
    frozenset({"reset_message", "usage_meter"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "usage_pause"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "early_reset"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "send_now"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "capacity_retry"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "prompt_queue"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "wake_for_reset"}): ("COMPOSE", "ResetWithTheOthersTests"),
    frozenset({"reset_message", "power_after_tasks"}): ("COMPOSE", "ResetWithTheOthersTests"),
    # The wake is for a reset's own time: no early look and no short retry sets one, and whatever sends takes it back.
    frozenset({"wake_for_reset", "early_reset"}): ("COMPOSE", "WakeWithSendingTests"),
    frozenset({"wake_for_reset", "send_now"}): ("COMPOSE", "WakeWithSendingTests"),
    frozenset({"wake_for_reset", "capacity_retry"}): ("COMPOSE", "WakeWithSendingTests"),
    # A task whose conversation waits or was just continued is running, whichever of them continues it.
    frozenset({"power_after_tasks", "early_reset"}): ("COMPOSE", "PowerWithSendingTests"),
    frozenset({"power_after_tasks", "send_now"}): ("COMPOSE", "PowerWithSendingTests"),
    frozenset({"power_after_tasks", "capacity_retry"}): ("COMPOSE", "PowerWithSendingTests"),
    frozenset({"wake_for_reset", "power_after_tasks"}): ("COMPOSE", "PcPairsTests"),
    frozenset({"power_after_tasks", "push_notices"}): ("COMPOSE", "PcPairsTests"),
    frozenset({"power_after_tasks", "idle_update_check"}): ("COMPOSE", "PcPairsTests"),
    # Antigravity starts the watcher, and the supervisor starts it again after a crash: one watcher either way.
    frozenset({"start_with_codex", "crash_restart"}): ("COMPOSE", "PcPairsTests"),
    frozenset({"start_with_codex", "python_choice"}): ("COMPOSE", "PcPairsTests"),
}

PAIR_CARD_KEYS = {
    frozenset({"send_now", "capacity_retry"}): "page.pair.send_now_capacity",
    frozenset({"send_now", "usage_pause"}): "page.pair.send_now_pause",
    **{frozenset({"other_sessions", capability}): "page.pair.cli_" + capability
       for capability in ("usage_meter", "usage_pause", "early_reset", "send_now", "capacity_retry",
                          "prompt_queue", "reset_message", "wake_for_reset", "power_after_tasks",
                          "push_notices", "idle_update_check")},
}


def active_notes(capability, states):
    if states.get(capability) != "armed":
        return []
    return [key for pair, key in PAIR_CARD_KEYS.items()
            if capability in pair and all(states.get(other) == "armed" for other in pair)]


# The order of the quota-limit alternatives. Each tries its own pool/account route;
# the standard schedule is the fallback. Send now is considered when its reset is already due.
LIMIT_ORDER = ("early_reset", "pool_switch", "account_auto_switch", "reset_credit")


def schedule_order(definitions):
    order = {capability: index for index, capability in enumerate(LIMIT_ORDER)}
    return tuple(sorted(definitions, key=lambda definition: order.get(definition.id, len(order))))
