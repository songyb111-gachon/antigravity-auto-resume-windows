//! Compatibility report from this PC. Localized headings and display line
//! breaks belong only to the well. Copy preserves every byte of result.text.
use crate::{
    bridge::Answer,
    display::{Words, number, object, text, yes},
    tools::{
        report::{Content, Report, Spec},
        result,
    },
};
use car_machine::json::{Map, Value};

pub(crate) fn open(locale: &str) -> Report {
    Report::new(
        locale,
        Spec {
            command: "own-report",
            prefix: "ownreport",
            height: 589.,
            again: true,
            content,
        },
    )
}
fn content(w: &Words<'_>, a: &Answer) -> Content {
    let m = result(a);
    Content {
        shown: render(w, m).unwrap_or_else(|| w.s("ownreport.unavailable")),
        copy: m.and_then(|m| text(m, "text")).map(str::to_owned),
    }
}
fn render(w: &Words<'_>, m: Option<&Map>) -> Option<String> {
    let m = m?;
    if let Some(reason) = text(m, "refusal") {
        let reason = match reason {
            "no_state" | "no_engine_version" => w.s(&format!("ownreport.refusal.{reason}")),
            _ => reason.into(),
        };
        return Some(w.s("ownreport.refused").replace("{reason}", &reason));
    }
    let raw = text(m, "text")?;
    let Value::Array(versions) = m.get("versions")? else {
        return None;
    };
    let count = |v: f64| w.embed(if v.is_finite() { v.max(0.) as i64 } else { 0 });
    let current = object(m, "engine")
        .and_then(|e| text(e, "current"))
        .unwrap_or("-");
    let mut lines = vec![w.field("ownreport.current", "version", current)];
    for row in versions {
        let Value::Object(row) = row else { continue };
        let version = text(
            row,
            car_brand::product_text!(report_version, "codex_version"),
        )
        .unwrap_or("-");
        if text(row, "refusal").is_some() {
            lines.push(w.field("ownreport.too_many", "version", version));
            continue;
        }
        let verdict = ["both", "worked", "failed"]
            .into_iter()
            .find(|k| yes(row, k))
            .unwrap_or("neither");
        lines.push(
            w.field("ownreport.row", "version", version)
                .replace("{counted}", &w.s(&format!("ownreport.{verdict}")))
                .replace("{records}", &count(number(row, "records")))
                .replace("{delivered}", &count(number(row, "delivered"))),
        );
    }
    let left = object(m, "left_out");
    let totals = |key| count(left.map_or(0., |l| number(l, key)));
    let unplaced = left.and_then(|l| object(l, "unplaced")).map_or(0., |u| {
        u.values()
            .map(|v| match v {
                Value::Int(n) => n.as_i64().unwrap_or_default() as f64,
                Value::Float(n) => *n,
                _ => 0.,
            })
            .sum()
    });
    lines.push(
        w.s("ownreport.left_out")
            .replace("{hidden}", &totals("hidden"))
            .replace("{routed}", &totals("another_route"))
            .replace("{unknown}", &totals("beyond_reach"))
            .replace("{unplaced}", &count(unplaced)),
    );
    lines.push(w.field("ownreport.sha", "sha", text(m, "sha256").unwrap_or("-")));
    lines.push(String::new());
    lines.push(raw.replace("\r\n", "\n").replace('\n', "\r\n"));
    Some(lines.join("\r\n"))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::Data,
        page::measure,
        tools::{
            Pane,
            tests::{checks, golden, matrix},
        },
    };
    use car_surface::wire::Reply;
    fn version_key() -> &'static str {
        car_brand::names::THIS
            .entries()
            .find(|(key, _)| *key == "report_version")
            .map_or("codex_version", |(_, name)| name)
    }

    #[test]
    fn product_report_view() {
        let data = Data::default();
        let w = Words {
            data: &data,
            locale: "en",
        };
        let row = Map::from([(version_key().into(), Value::from("1.2.3"))]);
        let engine = Map::from([("current".into(), Value::from("2.3.4"))]);
        let report = Map::from([
            ("text".into(), Value::from("raw")),
            ("engine".into(), Value::Object(engine)),
            ("versions".into(), Value::Array(vec![Value::Object(row)])),
        ]);
        let shown = render(&w, Some(&report)).unwrap();
        assert!(
            shown.contains("2.3.4") && shown.contains("1.2.3"),
            "{shown}"
        );
    }

    #[test]
    fn own_report_audit() {
        matrix(|locale, setter, r, skin| {
            let mut p = open(locale);
            let d = p.build(setter, measure(setter, r), r, skin).unwrap();
            checks(&d, setter, skin)
        });
    }
    #[test]
    fn refusals_counts_and_untouched_text() {
        let data = Data::default();
        let w = Words {
            data: &data,
            locale: "en",
        };
        let unavailable = w.s("ownreport.unavailable");
        assert_eq!(render(&w, None), None);
        for code in ["no_state", "no_engine_version", "state_busy"] {
            let m = Map::from([("refusal".into(), Value::from(code))]);
            let expected = if code == "state_busy" {
                code.into()
            } else {
                w.s(&format!("ownreport.refusal.{code}"))
            };
            assert!(render(&w, Some(&m)).unwrap().contains(&expected));
        }
        let (_, a) = golden("own-report", 1);
        let mut m = result(&a).unwrap().clone();
        let pasted = content(&w, &a).copy.unwrap();
        use car_machine::hash::{hex, sha256};
        assert_eq!(hex(&sha256(pasted.as_bytes())), text(&m, "sha256").unwrap());
        m.shift_remove("text");
        let absent = Ok(Reply::Ok(Map::from([("result".into(), m.clone().into())])));
        assert_eq!(content(&w, &absent).shown, unavailable);
        let raw = "one\ntwo\r\nthree\n";
        m.insert("text".into(), raw.into());
        let Some(Value::Array(rows)) = m.get_mut("versions") else {
            panic!()
        };
        for key in ["worked", "failed", "both", "refusal"] {
            rows.push(
                Map::from([(
                    key.into(),
                    if key == "refusal" {
                        "limit".into()
                    } else {
                        true.into()
                    },
                )])
                .into(),
            );
        }
        let reply = Ok(Reply::Ok(Map::from([("result".into(), m.into())])));
        let got = content(&w, &reply);
        assert_eq!(got.copy.as_deref(), Some(raw));
        let lines: Vec<_> = got.shown.split("\r\n").collect();
        assert!(lines[0].contains("codex-cli 0.153.4"));
        for (line, kind) in lines[1..5]
            .iter()
            .zip(["neither", "worked", "failed", "both"])
        {
            assert!(line.contains(&w.s(&format!("ownreport.{kind}"))));
        }
        assert!(lines[5].contains("more records"));
        assert!(lines[6].contains('9'));
        assert!(lines[7].starts_with("SHA-256: "));
        assert_eq!(&lines[8..], ["", "one", "two", "three", ""]);
    }

    #[test]
    fn the_complete_report_keeps_every_count_and_the_original_text() {
        let data = Data::default();
        let w = Words {
            data: &data,
            locale: "en",
        };
        let input = r#"{
          "sha256": "abababababababababababababababababababababababababababababababab",
          "bytes": 49,
          "text": "{\n  \"format\": \"codex-auto-resume-own-report/1\"\n}\n",
          "engine": {
            "current": "codex-cli 0.163.0",
            "from": "log"
          },
          "left_out": {
            "hidden": 1,
            "another_route": 2,
            "beyond_reach": 3,
            "unplaced": {
              "no_engine_line_before": 4,
              "engine_changed_during": 1
            }
          },
          "versions":[
            {"codex_version": "codex-cli 0.163.0", "refusal": null, "verdict": "PASS", "records": 3, "delivered": 2, "worked": true, "failed": false, "neither": false, "both": false},
            {"codex_version": "codex-cli 0.162.0", "refusal": null, "verdict": "PASS", "records": 3, "delivered": 2, "worked": true, "failed": true, "neither": false, "both": true},
            {"codex_version": "codex-cli 0.161.0", "refusal": null, "verdict": "PASS", "records": 3, "delivered": 2, "worked": false, "failed": true, "neither": false, "both": false},
            {"codex_version": "codex-cli 0.160.0", "refusal": null, "verdict": "PASS", "records": 3, "delivered": 2, "worked": false, "failed": false, "neither": true, "both": false},
            {"codex_version": "codex-cli 0.159.0", "refusal": "too_many_records", "verdict": null, "records": null, "delivered": null, "worked": null, "failed": null, "neither": null, "both": null}
          ]
        }"#;
        let input = input.replace("codex_version", version_key());
        let report = car_machine::json::from_str(&input).unwrap();
        let reply = Ok(Reply::Ok(Map::from([("result".into(), report)])));
        let result = content(&w, &reply);
        assert_eq!(
            result.copy.as_deref(),
            Some("{\n  \"format\": \"codex-auto-resume-own-report/1\"\n}\n")
        );
        assert_eq!(result.shown, [
            "Codex in use now: codex-cli 0.163.0",
            "codex-cli 0.163.0: worked - 3 records, 2 delivered",
            "codex-cli 0.162.0: worked and failed - 3 records, 2 delivered",
            "codex-cli 0.161.0: failed - 3 records, 2 delivered",
            "codex-cli 0.160.0: neither - 3 records, 2 delivered",
            "codex-cli 0.159.0: more records than a report holds",
            "Left out: 1 hidden with Clear history, 2 carried another way, 3 whose way cannot be told, 5 not placed on one version.",
            "SHA-256: abababababababababababababababababababababababababababababababab",
            "",
            "{",
            "  \"format\": \"codex-auto-resume-own-report/1\"",
            "}",
            "",
        ].join("\r\n"));
        for (reason, expected) in [
            (
                "no_state",
                "No report could be written: the watcher has written no records yet.",
            ),
            (
                "no_engine_version",
                "No report could be written: no Codex version is named in this product's log yet.",
            ),
            ("state_busy", "No report could be written: state_busy."),
        ] {
            let m = Map::from([("refusal".into(), Value::from(reason))]);
            assert_eq!(render(&w, Some(&m)).as_deref(), Some(expected));
        }
    }
}
