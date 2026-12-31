//! Changes to presentation or local schema layout do not change what a declaration says.
use car_codex::{
    schema::{offered, properties, reference},
    transport::offers,
};
use car_machine::json::from_str;

#[test]
fn only_sgr_is_decoration() {
    for line in [
        "\x1b[1mUsage:\x1b[m codex queue [\x1b[32m--thread\x1b[0m=<ID>]",
        "  -t, \x1b[38;5;42m--thread\x1b[0m <ID>  text",
        "\x1b[38:2::1:2:3m--thr\x1b[mead",
    ] {
        assert!(offers(line, "--thread"), "{line:?}");
    }
    for line in [
        "text \x1b[32m--thread\x1b[0m",
        "\x1b[2K--thread",
        "--thr\x1b[?25mead",
        "\x1b]0;m--thread",
        "--thread\x1b[31",
        "--thread\x1b[m-extra",
        &format!("\x1b[{}m--thread", "1".repeat(256)),
    ] {
        assert!(!offers(line, "--thread"), "{line:?}");
    }
}

#[test]
fn a_pointer_names_its_whole_path() {
    let doc = from_str(
        r##"{"definitions":{"X":{"properties":{"wrong":{}}},
        "v2":{"X":{"$ref":"#/$defs/a~1b~0c"}}},
        "$defs":{"a/b~c":{"properties":{"input":{}}},
        "ClientRequest":{"oneOf":[{"$ref":"#/$defs/Request"}]},
        "Request":{"properties":{"method":{"enum":["test"]}}}}}"##,
    )
    .unwrap();
    let schema = from_str(r##"{"$ref":"#/definitions/v2/X"}"##).unwrap();
    assert_eq!(
        properties(&doc, Some(&schema), 0).unwrap(),
        Some(vec![b"input".to_vec()])
    );
    assert_eq!(
        offered(&doc, "ClientRequest").unwrap(),
        vec![(b"test".to_vec(), car_machine::json::Value::Null)]
    );
}

#[test]
fn no_remote_guesses_cycles_or_excess_depth() {
    let doc =
        from_str(r##"{"definitions":{"X":{},"Loop":{"$ref":"#/definitions/Loop"}}}"##).unwrap();
    for path in [
        "other.json#/definitions/X",
        "X",
        "#/missing/X",
        "#/definitions/Loop",
        "#/definitions/~2/X",
    ] {
        let schema = from_str(&format!(r#"{{"$ref":"{path}"}}"#)).unwrap();
        assert_eq!(reference(&doc, Some(&schema)), None, "{path}");
    }
    let chain = (0..20)
        .map(|n| format!(r##""{n}":{{"$ref":"#/definitions/{}"}}"##, n + 1))
        .collect::<Vec<_>>()
        .join(",");
    let doc = from_str(&format!(r#"{{"definitions":{{{chain},"20":{{}}}}}}"#)).unwrap();
    let schema = from_str(r##"{"$ref":"#/definitions/0"}"##).unwrap();
    assert_eq!(reference(&doc, Some(&schema)), None);
}

// The older compatibility corpus wraps the entire definitions table in v2,
// leaving flat references on its client. Its report still sees the inline fields.
#[test]
fn legacy_reports_keep_their_declared_fields() {
    use car_codex::schema::{Asks, Judged, judge_asks};
    let asks = Asks {
        params: &[
            ("turn/start", "input"),
            (car_codex::schema::QUEUE_ADD, "input"),
        ],
        ..Default::default()
    };
    for (wrapped, extra) in [
        (true, ""),
        (false, r#","$ref":"abc""#),
        (false, r#","$ref":5"#),
    ] {
        let table = r##"{"ClientRequest":{"oneOf":[{"properties":{"method":{"enum":["turn/start"]},
            "params":{"$ref":"#/definitions/Params"}}}]},"Params":{"properties":{"input":{}}EXTRA}}"##.replace("EXTRA",extra);
        let table = if wrapped {
            format!(r#"{{"v2":{table}}}"#)
        } else {
            table
        };
        let doc = from_str(&format!(r#"{{"definitions":{table}}}"#)).unwrap();
        let mut client = offered(&doc, "ClientRequest").unwrap();
        client.push((
            car_codex::schema::QUEUE_ADD.as_bytes().to_vec(),
            client[0].1.clone(),
        ));
        assert_eq!(
            judge_asks(&asks, &doc, &client, &[], None).unwrap().0,
            Judged::Pass
        );
    }
}

#[test]
fn only_a_valid_pointer_can_establish_the_queue_fields() {
    use car_codex::schema::{QUEUE_ADD, QUEUE_DELETE, queue_add_verdict};
    let mut names = vec!["initialize", "turn/start", "thread/resume", QUEUE_DELETE];
    let filler: Vec<_> = (0..50).map(|i| format!("extra/{i}")).collect();
    names.extend(filler.iter().map(String::as_str));
    let names = names.join("\",\"");
    for (pointer, verdict) in [
        ("#/definitions/Params", "UNAVAILABLE"),
        ("#/definitions/v2/Params", "PASS"),
    ] {
        let doc = from_str(&format!(r##"{{"definitions":{{"v2":{{
          "ClientRequest":{{"oneOf":[{{"properties":{{"method":{{"enum":["{names}"]}}}}}},
             {{"properties":{{"method":{{"enum":["{QUEUE_ADD}"]}},"params":{{"$ref":"{pointer}"}}}}}}]}},
          "Params":{{"properties":{{"input":{{}},"threadId":{{}}}}}}
        }}}}}}"##)).unwrap();
        assert_eq!(queue_add_verdict(&doc), verdict);
    }
}

#[test]
fn invalid_composition_cannot_lend_its_other_fields_to_a_send() {
    for target in ["#/definitions/X", "elsewhere.json#/definitions/X"] {
        let doc = from_str(&format!(
            r##"{{"definitions":{{"X":{{
              "properties":{{"input":{{}},"threadId":{{}}}},
              "allOf":[{{"$ref":"{target}"}}]
        }}}}}}"##
        ))
        .unwrap();
        let schema = from_str(r##"{"$ref":"#/definitions/X"}"##).unwrap();
        assert_eq!(
            properties(&doc, Some(&schema), 0).unwrap(),
            None,
            "{target}"
        );
    }
}
