# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Moments shared by the offered desktop capabilities and their composition rules."""

# These are decision moments, not merely hooks that happen to run in the same tick.
MOMENTS = {
    # What another program or the paired chat asks for is core's own control call, as the Dashboard makes it: a cancel, a
    # held recovery let go on. The readers (the status server, the shared folder) decide nothing.
    "local_api": frozenset({"resident"}),
    "local_api_actions": frozenset({"resident", "waiting"}),
    "local_api_lan": frozenset({"resident"}),
    "telegram_remote": frozenset({"resident", "waiting", "bot"}),
    "telegram_continue": frozenset({"waiting"}),
    "fleet_view": frozenset({"shared_folder"}),
    "compat_report": frozenset({"report"}),
    "other_sessions": frozenset({"failure", "waiting", "send", "quota_read", "power", "notice", "idle", "token_homes"}),
    "crash_restart": frozenset({"watcher_ended"}),
    "start_with_codex": frozenset({"watcher_start", "watcher_ended"}),
    "idle_update_check": frozenset({"idle"}),
    "push_notices": frozenset({"notice", "bot"}),
    "python_choice": frozenset({"watcher_start"}),
    "usage_analytics": frozenset({"quota_sample", "token_homes"}),
    "usage_meter": frozenset({"near_limit", "quota_read", "quota_sample"}),
    "usage_pause": frozenset({"near_limit", "quota_read", "waiting", "send", "quota_sample"}),
    "early_reset": frozenset({"waiting", "send", "quota_read", "quota_sample"}),
    "pool_switch": frozenset({"waiting", "send", "quota_read", "notice"}),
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
    frozenset({"usage_analytics", "usage_meter"}): ("COMPOSE", "AnalyticsMeterTests"),
    frozenset({"usage_analytics", "usage_pause"}): ("COMPOSE", "AnalyticsPauseTests"),
    frozenset({"usage_analytics", "early_reset"}): ("COMPOSE", "AnalyticsEarlyTests"),
    frozenset({"usage_analytics", "other_sessions"}): ("COMPOSE", "AnalyticsHomesTests"),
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
    # A cancel or a release asked for from outside this PC is core's control call: every one of these sees the recovery it
    # would see cancelled or let go on in the Dashboard, and nothing is sent before its time.
    **{frozenset({remote, capability}): ("COMPOSE", "PcPairsTests")
       for remote in ("local_api_actions", "telegram_remote", "telegram_continue")
       for capability in ("other_sessions", "usage_pause", "early_reset", "send_now", "capacity_retry", "prompt_queue",
                          "reset_message", "wake_for_reset", "power_after_tasks")},
    frozenset({"local_api_actions", "telegram_remote"}): ("COMPOSE", "PcPairsTests"),
    frozenset({"local_api_actions", "telegram_continue"}): ("COMPOSE", "PcPairsTests"),
    frozenset({"telegram_remote", "telegram_continue"}): ("COMPOSE", "ContinueTests"),
    # One bot for the notices and the commands: while a pairing runs, no command is read.
    frozenset({"push_notices", "telegram_remote"}): ("COMPOSE", "PairingTests"),
    # One process serves both the status server and the bot, started once.
    frozenset({"local_api", "telegram_remote"}): ("COMPOSE", "BothResidentsTests"),
    frozenset({"local_api_lan", "telegram_remote"}): ("COMPOSE", "OfferedRemoteTests"),
    frozenset({"local_api", "local_api_actions"}): ("COMPOSE", "OfferedRemoteTests"),
    frozenset({"local_api", "local_api_lan"}): ("COMPOSE", "OfferedRemoteTests"),
    frozenset({"local_api_actions", "local_api_lan"}): ("COMPOSE", "OfferedRemoteTests"),
    # Continue with another model when a limit is reached (pool_switch): every shared-moment pair.
    frozenset({"pool_switch", "usage_meter"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "usage_pause"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "early_reset"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "send_now"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "capacity_retry"}): ("SPLIT", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "prompt_queue"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "reset_message"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "wake_for_reset"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "power_after_tasks"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "other_sessions"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "push_notices"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "local_api_actions"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "telegram_remote"}): ("COMPOSE", "PoolSwitchPairsTests"),
    frozenset({"pool_switch", "telegram_continue"}): ("COMPOSE", "PoolSwitchPairsTests"),
}

PAIR_CARD_KEYS = {
    frozenset({"send_now", "capacity_retry"}): "page.pair.send_now_capacity",
    frozenset({"send_now", "usage_pause"}): "page.pair.send_now_pause",
    frozenset({"pool_switch", "usage_pause"}): "page.pair.pool_switch_pause",
    **{frozenset({"other_sessions", capability}): "page.pair.cli_" + capability
       for capability in ("capacity_retry", "prompt_queue", "reset_message", "power_after_tasks", "usage_analytics")},
}


def active_notes(capability, states):
    if states.get(capability) != "armed":
        return []
    return [key for pair, key in PAIR_CARD_KEYS.items()
            if capability in pair and all(states.get(other) == "armed" for other in pair)]


# The order of the quota-limit alternatives. Each tries its own pool/account route;
# the standard schedule is the fallback. Steps 2 to 4 may be reordered by the user;
# steps not offered in this edition are skipped.
LIMIT_ORDER = ("early_reset", "pool_switch", "account_auto_switch", "reset_credit")
LIMIT_PERMUTATIONS = (
    ("pool_switch", "account_auto_switch", "reset_credit"),
    ("pool_switch", "reset_credit", "account_auto_switch"),
    ("account_auto_switch", "pool_switch", "reset_credit"),
    ("account_auto_switch", "reset_credit", "pool_switch"),
    ("reset_credit", "pool_switch", "account_auto_switch"),
    ("reset_credit", "account_auto_switch", "pool_switch"),
)
DEFAULT_LIMIT_STEP_ORDER = 1


def limit_order_code(steps) -> int | None:
    """Return 1..6 for a permutation of steps 2 to 4, or None."""
    try:
        seq = tuple(steps)
    except TypeError:
        return None
    return LIMIT_PERMUTATIONS.index(seq) + 1 if seq in LIMIT_PERMUTATIONS else None


def limit_order(offered=None, stored=None) -> tuple:
    """Return the effective limit order from LIMIT_ORDER with the user's stored order of steps 2 to 4."""
    middle = LIMIT_PERMUTATIONS[0]
    if type(stored) is int and 1 <= stored <= len(LIMIT_PERMUTATIONS):
        middle = LIMIT_PERMUTATIONS[stored - 1]
    elif isinstance(stored, (list, tuple)) and tuple(stored) in LIMIT_PERMUTATIONS:
        middle = tuple(stored)
    full = (LIMIT_ORDER[0],) + middle
    if offered is None:
        return full
    available = set(offered)
    return tuple(step for step in full if step in available)


def order_is_a_choice(offered) -> bool:
    """Whether two or more of the steps a person may reorder are offered."""
    return len(set(LIMIT_PERMUTATIONS[0]) & set(offered)) > 1


def schedule_order(definitions, stored=None):
    order = {capability: index for index, capability in enumerate(limit_order(stored=stored))}
    return tuple(sorted(definitions, key=lambda definition: order.get(definition.id, len(order))))
