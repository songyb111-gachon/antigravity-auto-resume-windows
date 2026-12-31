//! Queued-message delivery setting parsed from `<home>/.gemini/config/config.json`.
use app_antigravity::settings::{MAX_CONFIG_BYTES, QueuedDelivery, queued_delivery};

#[test]
fn queued_delivery_absent_and_both_values() {
    assert_eq!(queued_delivery(b"{}"), QueuedDelivery::WhenIdle);
    assert_eq!(
        queued_delivery(br#"{"userSettings":{}}"#),
        QueuedDelivery::WhenIdle
    );
    assert_eq!(
        queued_delivery(
            br#"{"theme":"dark","userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE"}}"#
        ),
        QueuedDelivery::WhenIdle
    );
    assert_eq!(
        queued_delivery(
            br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}"#
        ),
        QueuedDelivery::NextInvocation
    );
    // Escaped key names still match on the path, and unrelated nested keys are ignored.
    assert_eq!(
        queued_delivery(
            br#"{"user\u0053ettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"},"other":{"userSettings":{"queuedMessageDeliveryStrategy":"bad"},"arr":[1,-2.5e+3,true,false,null,"hi \uD83D\uDE80"]}}"#
        ),
        QueuedDelivery::NextInvocation
    );
    assert_eq!(
        queued_delivery(
            br#"{"other":{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}}"#
        ),
        QueuedDelivery::WhenIdle
    );
    assert_eq!(
        queued_delivery(
            br#"{"userSettings":{"nested":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}}"#
        ),
        QueuedDelivery::WhenIdle
    );
}

#[test]
fn queued_delivery_rejects_third_value_duplicate_key_and_non_object() {
    // Third value or wrong type for the strategy.
    for raw in [
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_IMMEDIATE"}}"#.as_slice(),
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":""}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":null}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":1}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":true}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":[]}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":{}}}"#,
    ] {
        assert_eq!(queued_delivery(raw), QueuedDelivery::Unknown);
    }

    // Duplicate keys at root, inside userSettings, via JSON escape, or nested.
    for raw in [
        br#"{"userSettings":{},"userSettings":{}}"#.as_slice(),
        br#"{"user\u0053ettings":{},"userSettings":{}}"#,
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE","queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"}}"#,
        br#"{"a":1,"a":2,"userSettings":{}}"#,
        br#"{"other":{"k":1,"k":2},"userSettings":{}}"#,
    ] {
        assert_eq!(queued_delivery(raw), QueuedDelivery::Unknown);
    }

    // Root or userSettings is not an object.
    for raw in [
        b"[]".as_slice(),
        b"null",
        b"true",
        b"123",
        br#""text""#,
        br#"{"userSettings":null}"#,
        br#"{"userSettings":[]}"#,
        br#"{"userSettings":"when_idle"}"#,
        br#"{"userSettings":1}"#,
        br#"{"userSettings":true}"#,
    ] {
        assert_eq!(queued_delivery(raw), QueuedDelivery::Unknown);
    }

    // Damaged, non-RFC-8259, oversized or deeply nested inputs.
    for raw in [
        b"".as_slice(),
        b"{",
        br#"{"userSettings":{}} extra"#,
        br#"{"userSettings":{},}"#,
        br#"{"a":NaN}"#,
        br#"{"a":Infinity}"#,
        br#"{"a":01}"#,
        br#"{"a":"\uD800"}"#,
        b"{\"a\":\"\n\"}",
        b"\xff",
        br#"{"userSettings":{"queuedMessageDeliveryStrategy":"MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION"},"bad":[1,}"#,
    ] {
        assert_eq!(queued_delivery(raw), QueuedDelivery::Unknown);
    }

    let mut oversized = vec![b' '; MAX_CONFIG_BYTES - 1];
    oversized.extend_from_slice(b"{}");
    assert_eq!(queued_delivery(&oversized), QueuedDelivery::Unknown);

    let deep = format!("{}{}", "{\"a\":".repeat(130), "}".repeat(130));
    assert_eq!(queued_delivery(deep.as_bytes()), QueuedDelivery::Unknown);
}
