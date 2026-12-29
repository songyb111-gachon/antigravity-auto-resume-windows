//! The update rule and attempt names must agree across releases.
use app_antigravity::relay::document::Identity;
use app_antigravity::relay::name::attempt_file;
use app_antigravity::relay::worker::may_take;

#[test]
fn a_running_replacement_keeps_the_drop() {
    let old = Identity {
        pid: 4,
        started_at: 1.0,
    };
    for new in [
        Identity { pid: 5, ..old },
        Identity {
            started_at: 2.0,
            ..old
        },
    ] {
        assert!(!may_take(old, None));
        assert!(!may_take(old, Some(new)));
        assert!(may_take(new, Some(new)));
    }
}

#[test]
fn names_of_python_attempts_near_decimal_ties() {
    // Generated with run_relay.Relay._attempt_path's %r expression.
    for (n, name) in [
        (1, "255f34376f385fdf0ae130b2348aa0c9"),
        (3, "c5187fdc63970e9ccab387183298a35d"),
        (5, "d0f946d2eb819b2cd1bba8f5f45648bd"),
        (7, "2a2ac7245f787b56cfda9b80fc6ec4fe"),
        (9, "8cf0998a95d2d862c4ce56f0be057d9b"),
        (11, "48ac0124ca8b9f08f03ce0516184447b"),
        (13, "6d8d8127a96861249627ff2a15710775"),
        (15, "2f7aa879b6ebbe8ef71fbceba8b769a2"),
        (17, "eb7324101e2340b3558e56ff0eb46817"),
        (19, "6d25a04c0b0121f5aad57fae7804da52"),
        (21, "17cbff7fb775a970c6a5f3537342ac26"),
        (23, "929d4dd613f7d728c815a6af613e6ec1"),
    ] {
        let when = 1_767_225_000.0 + f64::from(n) / 256.0;
        assert_eq!(attempt_file(&"ab".repeat(32), when).as_deref(), Some(name));
    }
}
