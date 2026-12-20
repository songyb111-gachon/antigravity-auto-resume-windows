# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""Moments shared by the offered desktop capabilities and their composition rules."""

# These are decision moments, not merely hooks that happen to run in the same tick.
MOMENTS = {
    "crash_restart": frozenset({"watcher_ended"}),
    "idle_update_check": frozenset({"idle"}),
    "push_notices": frozenset({"notice"}),
    "python_choice": frozenset({"watcher_start"}),
    "usage_meter": frozenset({"near_limit", "quota_read"}),
    "early_reset": frozenset({"waiting", "send", "quota_read"}),
    "send_now": frozenset({"waiting", "send", "quota_read"}),
    "capacity_retry": frozenset({"failure", "waiting", "send", "quota_read"}),
}

# (capability pair): (result, test class demonstrating the result).
PAIRS = {
    # One reading of `agy` serves both. A limit lifted early opens its pool for the other recoveries too (engine/livequota.py),
    # and neither a Send now nor a retry ever passes a reset still ahead by itself.
    frozenset({"usage_meter", "early_reset"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"early_reset", "send_now"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"early_reset", "capacity_retry"}): ("COMPOSE", "EarlyWithSendingTests"),
    frozenset({"usage_meter", "send_now"}): ("COMPOSE", "DesktopSendNowTests"),
    frozenset({"usage_meter", "capacity_retry"}): ("COMPOSE", "DesktopCapacityTests"),
    frozenset({"send_now", "capacity_retry"}): ("COMPOSE", "DesktopCapacityTests"),
}

PAIR_CARD_KEYS = {
    frozenset({"send_now", "capacity_retry"}): "page.pair.send_now_capacity",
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
