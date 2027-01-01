//! Additional command-line formatting and doctor verdict parity tests.
use super::*;
use crate::fixture::Scratch;
use app_antigravity::relay::document::{Beat, Identity};

fn app(dir: &Scratch) -> CommandApp<'_> {
    let root = dir.0.to_str().unwrap();
    CommandApp {
        state_dir: &dir.0,
        project_root: root,
        chains_file: "",
        engine: None,
        home: root,
    }
}

fn write_compat(dir: &Scratch, verdict: &str) {
    let folder = compat::data(dir.0.to_str().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    let doc = serde_json::json!({
        "format": "antigravity-auto-resume-desktop-compat/1",
        "sequence": 1,
        "published": "2026-12-14",
        "default": verdict,
        "versions": {}
    });
    std::fs::write(folder.join(product_names::COMPAT_DATA), doc.to_string()).unwrap();
}

fn write_reported(dir: &Scratch, body: &str) {
    let folder = compat::data(dir.0.to_str().unwrap());
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(product_names::REPORTED), body).unwrap();
}

fn desktop(source: Executable, relay: Option<RelayStatus>, version: Option<&str>) -> Desktop {
    Desktop {
        home: None,
        relay,
        version: version.map(str::to_owned),
        source,
        unsure: false,
        agy: true,
    }
}

#[test]
fn doctor_verdicts_mark_only_blocked_versions_as_problems() {
    for (word, fails) in [
        ("INCOMPATIBLE", true),
        ("FAILED_HERE", true),
        ("UNKNOWN", false),
        ("COMPATIBLE", false),
    ] {
        let dir = Scratch::new(&format!("verdict-{word}"));
        write_compat(&dir, word);
        let beat = RelayStatus::On(Beat {
            identity: Identity {
                pid: 1234,
                started_at: 1_800_000_000.0,
            },
            version: None,
            takes_model: false,
            takes_records: false,
            drop_folder: "requests",
        });
        let found = desktop(Executable::Running, Some(beat), Some("2.38.0"));
        let out = lines(&app(&dir), &found);
        assert!(
            out[2].0.contains("relay identity   : pid 1234, started "),
            "{}",
            out[2].0
        );
        if fails {
            assert_eq!(
                out[2].1.as_deref(),
                Some(
                    format!("compatibility    : {word} (nothing is sent to this version)").as_str()
                )
            );
        } else {
            assert_eq!(out[2].1, None, "{word}");
        }
    }
}

#[test]
fn doctor_stale_relay_has_no_identity_and_closed_app_has_no_problem() {
    let dir = Scratch::new("stale-closed");
    write_compat(&dir, "COMPATIBLE");
    let found = desktop(Executable::NotFound, Some(RelayStatus::Stale), None);
    let out = lines(&app(&dir), &found);
    assert!(
        out[1]
            .0
            .starts_with("Desktop relay    : stale (not reachable; ")
    );
    assert_eq!(out[1].1, None, "closed app is no problem");
    assert!(
        out[2].0.contains("relay identity   : unavailable"),
        "{}",
        out[2].0
    );
}

#[test]
fn reported_lines_match_dashboard_wording_and_decide_nothing() {
    let dir = Scratch::new("reported-lines");
    write_compat(&dir, "COMPATIBLE");
    let beat = RelayStatus::On(Beat {
        identity: Identity {
            pid: 1234,
            started_at: 1_800_000_000.0,
        },
        version: None,
        takes_model: false,
        takes_records: false,
        drop_folder: "requests",
    });
    let with_version = desktop(Executable::Running, Some(beat.clone()), Some("2.38.0"));
    let reported_line = |found: &Desktop| {
        let out = lines(&app(&dir), found);
        let rep = out[2]
            .0
            .lines()
            .find(|l| l.starts_with("reported "))
            .unwrap()
            .to_owned();
        let rest: Vec<_> = out
            .into_iter()
            .map(|(text, problem)| {
                let kept: Vec<_> = text
                    .lines()
                    .filter(|l| !l.starts_with("reported "))
                    .map(str::to_owned)
                    .collect();
                (kept, problem)
            })
            .collect();
        (rep, rest)
    };

    let fmt = |versions: serde_json::Value| {
        serde_json::json!({
            "format": "antigravity-auto-resume-reported/1",
            "versions": versions
        })
        .to_string()
    };

    write_reported(&dir, &fmt(serde_json::json!([])));
    let (none_line, baseline) = reported_line(&with_version);
    assert_eq!(
        none_line,
        "reported         : none yet (others' reports; changes nothing)"
    );

    write_reported(
        &dir,
        &fmt(serde_json::json!([{
            "version": "2.38.0", "reports": 1000, "worked": 0, "failed": 1000, "neither": 0, "both": 0
        }])),
    );
    let (failed_line, failed_rest) = reported_line(&with_version);
    assert_eq!(
        failed_line,
        "reported         : worked 0, failed 1000, neither 0 (others' reports; changes nothing)"
    );
    assert_eq!(failed_rest, baseline);

    write_reported(
        &dir,
        &fmt(serde_json::json!([{
            "version": "2.38.0", "reports": 5, "worked": 3, "failed": 2, "neither": 1, "both": 1
        }])),
    );
    let (both_line, both_rest) = reported_line(&with_version);
    assert_eq!(
        both_line,
        "reported         : worked 3, failed 2, neither 1, counted in both 1 (others' reports; changes nothing)"
    );
    assert_eq!(both_rest, baseline);

    // No version -> "-", even when a valid table is filed.
    let no_version = desktop(Executable::NotFound, Some(beat), None);
    assert_eq!(reported_line(&no_version).0, "reported         : -");

    // Unreadable/rejected counts -> "could not be read", matching catalog strings.
    write_reported(&dir, "{}");
    assert_eq!(
        reported_line(&with_version).0,
        "reported         : could not be read (others' reports; changes nothing)"
    );
    assert_eq!(
        car_words::l10n::text("compat.reported.rejected", "en", &[]).as_deref(),
        Some("could not be read")
    );
    assert_eq!(
        car_words::l10n::text("compat.reported.none_yet", "en", &[]).as_deref(),
        Some("none yet")
    );
}
