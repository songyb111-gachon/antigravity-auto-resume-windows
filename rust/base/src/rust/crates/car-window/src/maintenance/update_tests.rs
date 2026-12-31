//! Frozen bootstrap replies, with line, exit code and independent side channels.
use super::Update;
use crate::{data::Data, display::Words};

#[test]
fn the_last_answer_must_agree_with_the_exit_code() {
    for (printed, code, expected, compat, preview, releases) in [
        ("update: current 0.6.0", 0, "current", None, None, None),
        (
            "update: available 0.5.7 0.6.0",
            10,
            "available",
            None,
            None,
            None,
        ),
        (
            "update: newer-local 0.7.0 0.6.0",
            11,
            "newer-local",
            None,
            None,
            None,
        ),
        ("update: unavailable", 12, "unavailable", None, None, None),
        (
            "update: available 0.5.7 0.6.0",
            0,
            "installed",
            None,
            None,
            None,
        ),
        ("update: current 0.6.0", 12, "failed", None, None, None),
        (
            "update: available 0.5.7 0.6.0",
            11,
            "failed",
            None,
            None,
            None,
        ),
        ("update: unavailable", 0, "failed", None, None, None),
        ("", 0, "failed", None, None, None),
        ("something went wrong", 1, "failed", None, None, None),
        ("update: fine 0.6.0", 0, "failed", None, None, None),
        (
            "  Asking github.com\nupdate: current 0.6.0\n  [ok] done",
            0,
            "current",
            None,
            None,
            None,
        ),
        (
            "update: unavailable\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            None,
        ),
        (
            "compatibility: refreshed 12\nupdate: current 0.6.0",
            0,
            "current",
            Some("refreshed 12"),
            None,
            None,
        ),
        (
            "compatibility: refused from_the_future\nupdate: available 0.5.7 0.6.0",
            10,
            "available",
            Some("refused from_the_future"),
            None,
            None,
        ),
        (
            "compatibility: unavailable\nupdate: current 0.6.0",
            0,
            "current",
            Some("unavailable"),
            None,
            None,
        ),
        (
            "prerelease: v0.6.1-beta\nupdate: current 0.6.0",
            0,
            "current",
            None,
            Some("0.6.1-beta"),
            None,
        ),
        (
            "prerelease: v0.7.1-alpha.2\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "newer-local",
            None,
            Some("0.7.1-alpha.2"),
            None,
        ),
        (
            "prerelease: v0.6.1-beta",
            0,
            "failed",
            None,
            Some("0.6.1-beta"),
            None,
        ),
        (
            "releases: rate-limited 1760000000\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "newer-local",
            None,
            None,
            Some("rate-limited 1760000000"),
        ),
        (
            "releases: rate-limited unknown\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            Some("rate-limited unknown"),
        ),
        (
            "releases: unread\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            Some("unread"),
        ),
        (
            "releases: rate-limited soon\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            None,
        ),
        (
            "releases: rate-limited 176000000000000\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            None,
        ),
        (
            "releases: unread\nreleases: rate-limited 1760000000\nupdate: current 0.6.0",
            0,
            "current",
            None,
            None,
            Some("rate-limited 1760000000"),
        ),
    ] {
        let answer = Update::parse(code, printed, "");
        assert_eq!(answer.outcome, expected, "{printed}");
        assert_eq!(answer.compat.as_deref(), compat, "{printed}");
        assert_eq!(answer.preview.as_deref(), preview, "{printed}");
        assert_eq!(answer.releases.as_deref(), releases, "{printed}");
    }
    let available = Update::parse(10, "update: available 0.5.7 0.6.0", "");
    assert_eq!(available.current, "0.5.7");
    assert_eq!(available.latest, "0.6.0");
    assert_eq!(
        Update::parse(0, "update: current 0.6.0", "").current,
        "0.6.0"
    );
    assert!(
        Update::parse(12, "update: unavailable", "")
            .current
            .is_empty()
    );
}

#[test]
fn only_an_exact_preview_tag_can_be_offered() {
    for (printed, version) in [
        ("prerelease: v0.6.12-alpha", Some("0.6.12-alpha")),
        ("  prerelease: v0.6.12-beta.2  ", Some("0.6.12-beta.2")),
        ("prerelease: 0.6.12-alpha", None),
        ("prerelease: V0.6.12-alpha", None),
        ("prerelease: v0.6.12", None),
        ("prerelease: v0.06.12-alpha", None),
        ("prerelease: v00.6.12-alpha", None),
        ("prerelease: v0.6.12-alpha -Force", None),
        ("prerelease: v0.6.12-alpha;calc", None),
        ("prerelease: v0.6.12-alpha\"", None),
        ("prerelease: v1234567.0.0-alpha", None),
        ("prerelease:v0.6.12-alpha", None),
        ("prerelease: ", None),
        ("update: current 0.6.0", None),
        ("prerelease: v0.6.12-alpha\nprerelease: nonsense", None),
        (
            "prerelease: nonsense\nprerelease: v0.6.12-beta",
            Some("0.6.12-beta"),
        ),
        ("prerelease: v0.6.11", None),
        ("prerelease: v0.6.11-alpha", Some("0.6.11-alpha")),
        ("prerelease: v0.6.11-beta", Some("0.6.11-beta")),
        ("prerelease: v10.20.30", None),
        ("prerelease: v0.0.0", None),
        ("prerelease: v0.6.11-alpha.2", Some("0.6.11-alpha.2")),
        ("prerelease: v0.6.11-beta.2", Some("0.6.11-beta.2")),
        ("prerelease: v0.6.11-beta.3", Some("0.6.11-beta.3")),
        ("prerelease: v0.6.11-beta.9", Some("0.6.11-beta.9")),
        ("prerelease: v0.6.11-beta.10", Some("0.6.11-beta.10")),
        ("prerelease: v0.6.11-alpha.99", Some("0.6.11-alpha.99")),
        ("prerelease: v0.6.11-beta.100", Some("0.6.11-beta.100")),
        ("prerelease: v0.6.11-beta.999", Some("0.6.11-beta.999")),
        ("prerelease: v10.20.30-beta.2", Some("10.20.30-beta.2")),
        ("prerelease: v0.6.11-gamma", None),
        ("prerelease: v0.6.11-rc", None),
        ("prerelease: v0.6.11-rc1", None),
        ("prerelease: v0.6.11-Beta", None),
        ("prerelease: v0.6.11-BETA", None),
        ("prerelease: v0.6.11-Alpha", None),
        ("prerelease: v0.6.11-beta1", None),
        ("prerelease: v0.6.11-alpha-beta", None),
        ("prerelease: v0.6.11-", None),
        ("prerelease: v0.6.11-betaa", None),
        ("prerelease: v0.6.11-beta.1", None),
        ("prerelease: v0.6.11-alpha.1", None),
        ("prerelease: v0.6.11-beta.0", None),
        ("prerelease: v0.6.11-beta.00", None),
        ("prerelease: v0.6.11-beta.01", None),
        ("prerelease: v0.6.11-beta.02", None),
        ("prerelease: v0.6.11-beta.010", None),
        ("prerelease: v0.6.11-beta.1000", None),
        ("prerelease: v0.6.11-beta.9999", None),
        ("prerelease: v0.6.11-beta.", None),
        ("prerelease: v0.6.11-beta..2", None),
        ("prerelease: v0.6.11-beta.2.1", None),
        ("prerelease: v0.6.11-beta.2.", None),
        ("prerelease: v0.6.11-beta.2-alpha", None),
        ("prerelease: v0.6.11-beta-2", None),
        ("prerelease: v0.6.11-beta2", None),
        ("prerelease: v0.6.11-beta.x", None),
        ("prerelease: v0.6.11-beta.+2", None),
        ("prerelease: v0.6.11-beta.-2", None),
        ("prerelease: v0.6.11-Beta.2", None),
        ("prerelease: v0.6.11-rc.2", None),
        ("prerelease: v0.6.11.2", None),
        ("prerelease: v0.6.11-.2", None),
        ("prerelease: v0.6.11-beta.2 ", Some("0.6.11-beta.2")),
        ("prerelease: v 0.6.11-beta.2", None),
        ("prerelease: v0.6.11-beta.２", None),
        ("prerelease: v0.6.11-beta.٢", None),
        ("prerelease: v0.6.11-beta.²", None),
        ("prerelease: v 0.6.11", None),
        ("prerelease: v0.6.11 ", None),
        ("prerelease: v0.6.11-beta ", Some("0.6.11-beta")),
        ("prerelease: v0.6.11\t", None),
        ("prerelease: v٠.٦.١١-beta", None),
        ("prerelease: v0.6.1１-beta", None),
        ("prerelease: v０.6.11", None),
        ("prerelease: v0.6.11‐beta", None),
        ("prerelease: v0.6", None),
        ("prerelease: v0.6.11.1", None),
        ("prerelease: vv0.6.11", None),
        ("prerelease: v", None),
        ("prerelease: v0.6.x", None),
    ] {
        assert_eq!(
            Update::parse(0, printed, "").preview.as_deref(),
            version,
            "{printed}"
        );
    }
}

#[test]
fn release_list_failures_say_exactly_what_was_checked() {
    let mut data = Data::new();
    data.now = 1800000000.;
    data.still_shift = Some(0.);
    let w = Words {
        locale: "en",
        data: &data,
    };
    for (printed, code, expected) in [
        (
            "releases: rate-limited 1760000000\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "This build is newer than the latest release, v0.6.0, but pre-releases could not be checked, so a newer pre-release may have been published.\r\n\r\nGitHub refused because this network has used up its limit of requests to GitHub for now (a VPN or a shared connection often does). The limit resets at 2025-10-09 08:53; try again after that.",
        ),
        (
            "releases: rate-limited unknown\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "This build is newer than the latest release, v0.6.0, but pre-releases could not be checked, so a newer pre-release may have been published.\r\n\r\nGitHub refused because this network has used up its limit of requests to GitHub for now (a VPN or a shared connection often does). The limit resets within an hour; try again after that.",
        ),
        (
            "releases: unread\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "This build is newer than the latest release, v0.6.0, but pre-releases could not be checked, so a newer pre-release may have been published.\r\n\r\nTry again later.",
        ),
        (
            "releases: unread\nupdate: current 0.6.0 0.6.0",
            0,
            "Version 0.6.0 is the newest published release, but pre-releases could not be checked, so a newer pre-release may have been published.\r\n\r\nTry again later.",
        ),
        (
            "\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "This build is ahead of the newest published release, so there is nothing to install.",
        ),
        (
            "\nupdate: current 0.6.0 0.6.0",
            0,
            "Version 0.6.0 is the newest published release.",
        ),
        (
            "releases: unread\nupdate: available 0.5.0 0.6.0",
            10,
            "Version 0.6.0 has been published.",
        ),
        (
            "releases: rate-limited 1800000060\nupdate: newer-local 0.7.0 0.6.0",
            11,
            "This build is newer than the latest release, v0.6.0, but pre-releases could not be checked, so a newer pre-release may have been published.\r\n\r\nGitHub refused because this network has used up its limit of requests to GitHub for now (a VPN or a shared connection often does). The limit resets at 08:01; try again after that.",
        ),
    ] {
        assert_eq!(
            Update::parse(code, printed, "").words(&w),
            expected,
            "{printed}"
        );
    }
}
