//! Replay golden/export_compat.py's compact cases without needing a Python installation.
use app_antigravity::{
    quota::usage_reason,
    readiness::{compat::*, reported},
};
use serde_json::{Value, json};
use std::sync::OnceLock;

fn cases() -> &'static Value {
    static CASES: OnceLock<Value> = OnceLock::new();
    CASES.get_or_init(|| serde_json::from_str(include_str!("golden/compat.json")).unwrap())
}
fn raw(seed: &str, spec: &Value, counts: bool) -> Vec<u8> {
    if let Some(text) = spec.as_str() {
        return text.as_bytes().to_vec();
    }
    let n = spec[1].as_u64().unwrap() as usize;
    let mut bytes = seed.as_bytes().to_vec();
    match spec[0].as_str().unwrap() {
        "digits" => return vec![b'7'; n],
        "depth" => {
            return format!(
                "{}{}{}",
                "[".repeat(n),
                spec[2].as_str().unwrap(),
                "]".repeat(n)
            )
            .into_bytes();
        }
        "objects" => return format!("{}1{}", "{\"k\":".repeat(n), "}".repeat(n)).into_bytes(),
        "size" => bytes.resize(n, b' '),
        "damage" => bytes[n] = spec[2].as_u64().unwrap() as u8,
        "entries" => {
            let mut doc: Value = serde_json::from_str(seed).unwrap();
            let mut entries = if counts { json!([]) } else { json!({}) };
            for i in 0..n {
                let version = format!("0.0.{i}");
                if counts {
                    let mut entry = doc["versions"][0].clone();
                    entry["version"] = json!(version);
                    entries.as_array_mut().unwrap().push(entry);
                } else {
                    entries[version] = json!("VERIFIED");
                }
            }
            doc["versions"] = entries;
            return serde_json::to_vec(&doc).unwrap();
        }
        _ => panic!(),
    }
    bytes
}

fn replay(counts: bool, damaged: bool) {
    let group = &cases()[if counts { "reports" } else { "data" }];
    let mut mismatches = vec![];
    for (i, row) in group[1].as_array().unwrap().iter().enumerate() {
        let spec = &row[0];
        if (spec.get(0) == Some(&json!("damage"))) != damaged {
            continue;
        }
        let bytes = raw(group[0].as_str().unwrap(), spec, counts);
        let answer = if counts {
            reported::parse(&bytes).map(|table| json!(table.len()))
        } else {
            parse_desktop_data(&bytes).map(|data| {
                let value = data.fields();
                json!([
                    data.sequence(),
                    value["published"],
                    value["default"],
                    value["versions"].as_object().unwrap().len(),
                    verdict_for(Some("1.2.3"), Some(value)).as_str()
                ])
            })
        }
        .unwrap_or_else(|e| json!(e.as_str()));
        if answer != row[1] {
            mismatches.push(format!(
                "case {i}: {spec} gave {answer}, expected {}",
                row[1]
            ));
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}
#[test]
fn desktop_documents() {
    replay(false, false);
}
#[test]
fn community_documents() {
    replay(true, false);
}
#[test]
fn damaged_documents() {
    replay(false, true);
    replay(true, true);
}

fn doc(sequence: &Value) -> Result<DesktopData, Refusal> {
    let mut value: Value = serde_json::from_str(cases()["data"][0].as_str().unwrap()).unwrap();
    value["sequence"] = sequence.clone();
    parse_desktop_data(&serde_json::to_vec(&value).unwrap())
}
fn select(row: &Value) -> Selected {
    desktop_data(
        doc(&row[0]).ok(),
        (!row[1].is_null()).then(|| doc(&row[1])).transpose(),
    )
}
#[test]
fn copy_in_force() {
    for row in cases()["decisions"].as_array().unwrap() {
        let found = select(row);
        let state = match found.refreshed {
            Refreshed::Ok => "ok",
            Refreshed::Absent => "absent",
            Refreshed::Superseded => "superseded",
            Refreshed::Refused(r) => r.as_str(),
        };
        assert_eq!(found.source.as_str(), row[2]);
        assert_eq!(json!(found.sequence()), row[3]);
        assert_eq!(state, row[4]);
    }
}
#[test]
fn imports() {
    for row in cases()["decisions"].as_array().unwrap() {
        let found = select(row);
        for import in row[5].as_array().unwrap() {
            let reason = import_desktop_data(&found, &doc(&import[0]).unwrap())
                .err()
                .map(Refusal::as_str);
            assert_eq!(json!(reason), import[1], "{row}");
        }
    }
}
#[test]
fn lookup() {
    let table = reported::parse(cases()["reports"][0].as_str().unwrap().as_bytes()).unwrap();
    for row in cases()["lookup"].as_array().unwrap() {
        let (state, c) = reported::lookup(row[0].as_str(), Ok(Some(&table)));
        assert_eq!(
            json!({"state":state.as_str(),"reports":c.reports,"worked":c.worked,
            "failed":c.failed,"both":c.both,"neither":c.neither}),
            row[1]
        );
    }
}
#[test]
fn bootstrap() {
    for row in cases()["refresh"].as_array().unwrap() {
        let result = refresh_from_main(row[0].as_str().unwrap(), row[1].as_i64().unwrap() as i32);
        let (answer, sequence, reason) = match result {
            Refresh::Refreshed(n) => ("refreshed", n, None),
            Refresh::Refused(r) => ("refused", None, r.map(Refusal::as_str)),
            Refresh::Unavailable => ("unavailable", None, None),
            Refresh::Failed => ("failed", None, None),
        };
        assert_eq!(
            json!({"answer":answer,"sequence":sequence,"reason":reason}),
            row[2],
            "{row}"
        );
    }
}
#[test]
fn bootstrap_integer_limit() {
    let line = format!("compatibility: refreshed {}", "9".repeat(4300));
    let Refresh::Refreshed(Some(n)) = refresh_from_main(&line, 0) else {
        panic!("the last readable integer was lost");
    };
    assert_eq!(n.to_string().len(), 4300);
    assert_eq!(refresh_from_main(&format!("{line}9"), 0), Refresh::Failed);
}

#[test]
fn usage() {
    for row in cases()["usage"].as_array().unwrap() {
        assert_eq!(usage_reason(row[0].as_str()), row[1]);
    }
}

#[test]
fn bundled_data_and_vocabulary_contract() {
    let raw =
        include_bytes!("../../../../src/antigravity_auto_resume/data/antigravity_compat.json");
    let doc = parse_desktop_data(raw).expect("bundled data valid");
    assert!(doc.sequence() >= 1);
    assert_eq!(doc.fields()["default"], json!("COMPATIBLE"));
    assert_eq!(doc.fields()["versions"], json!({}));

    let all = [
        (Verdict::Verified, "VERIFIED", "verified"),
        (Verdict::Checked, "CHECKED", "checked"),
        (Verdict::Compatible, "COMPATIBLE", "structurally_compatible"),
        (Verdict::FailedHere, "FAILED_HERE", "failed_here"),
        (Verdict::Incompatible, "INCOMPATIBLE", "incompatible"),
        (Verdict::Unknown, "UNKNOWN", "unknown"),
    ];
    for (verdict, word, gate) in all {
        assert_eq!(verdict.as_str(), word);
        assert_eq!(verdict.gate_word(), gate);
        assert_eq!(Verdict::named(word), Some(verdict));
    }
    // No readable data still accepts readable versions as compatible; unreadable versions stay unknown.
    assert_eq!(verdict_for(Some("2.38.0"), None), Verdict::Compatible);
    for v in ["2.38.0", "0.0.1", "65535.65535.65535.65535"] {
        assert_eq!(
            verdict_for(Some(v), Some(doc.fields())),
            Verdict::Compatible,
            "{v}"
        );
    }
    for bad in [
        None,
        Some(""),
        Some("2.38"),
        Some("v2.38.0"),
        Some("2.38.0 "),
    ] {
        assert_eq!(
            verdict_for(bad, Some(doc.fields())),
            Verdict::Unknown,
            "{bad:?}"
        );
        assert_eq!(verdict_for(bad, None), Verdict::Unknown, "{bad:?}");
    }
}

#[test]
fn bootstrap_constants_match_script() {
    let script = include_str!("../../../../scripts/bootstrap.ps1");
    assert!(script.contains("$ExitCompatibilityRefused = 13"));
    assert!(script.contains("$ExitUnavailable = 12"));
    assert!(script.contains(&format!("$CompatibilityMaxBytes = {MAX_BYTES}")));
    assert_eq!(
        refresh_from_main("compatibility: refused rollback\n", 13),
        Refresh::Refused(Some(Refusal::Rollback))
    );
    assert_eq!(
        refresh_from_main("compatibility: unavailable\n", 12),
        Refresh::Unavailable
    );
}
