use app_antigravity::{
    listing::{Read as RowRead, Row},
    tokens::*,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn cases() -> Value {
    serde_json::from_str(include_str!("golden/adv013_tokens.json")).unwrap()
}

fn day(at: f64) -> Option<String> {
    assert!((1700000000.0..=1700000001.0).contains(&at));
    Some("2023-11-14".into())
}

fn file(size: u64) -> File {
    File {
        key: "file".into(),
        thread: "root".into(),
        project: None,
        size,
        changed_ns: 10,
        identity: [0; 24],
        twin: None,
    }
}

#[test]
fn subagents_and_age() {
    let a = cases();
    let rows: Vec<_> = a["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let RowRead::Row(row) = Row::read(r.clone(), Default::default(), true) else {
                panic!()
            };
            row
        })
        .collect();
    let roots = roots(&rows.iter().map(|r| r.as_ref()).collect::<Vec<_>>());
    for (row, want) in rows.iter().zip(a["roots"].as_array().unwrap()) {
        assert_eq!(
            json!(roots.get(&row.conversation).map(|r| &r.thread)),
            *want
        );
    }
    let mut f = file(1);
    f.changed_ns = 1_000_000_000;
    for c in a["recent"].as_array().unwrap() {
        assert_eq!(
            if f.recent(1. + c[0].as_f64().unwrap()) {
                roots.len()
            } else {
                0
            },
            c[1]
        );
    }
    assert_eq!(json!([FILES, 90, LINE, FILE, PASS]), a["limits"]);
}

#[test]
fn counts_only() {
    for c in cases()["events"].as_array().unwrap() {
        let got = event(c[0].as_str().unwrap().as_bytes(), &day, c[1].as_f64());
        assert_eq!(json!(got), c[2]);
    }
}

#[test]
fn resume_including_the_probe() {
    let a = cases();
    for c in a["reads"].as_array().unwrap() {
        let mut raw = vec![b' '; c[0].as_u64().unwrap() as usize];
        raw.extend(a["line"].as_str().unwrap().as_bytes());
        raw.extend(c[1].as_str().unwrap().as_bytes());
        let f = file(raw.len() as u64);
        let cursor = Cursor {
            file: file(c[3].as_u64().unwrap()),
            offset: c[2].as_u64().unwrap(),
        };
        let plan = f.plan(Some(&cursor), c[4].as_u64().unwrap());
        let got = plan
            .read(
                &f,
                &raw[plan.start as usize..(plan.start + plan.bytes) as usize],
                &day,
                None,
            )
            .unwrap();
        assert_eq!(got.cursor.offset, c[5], "{c}");
        assert_eq!(got.consumed, c[6]);
        assert_eq!(if got.capped { "capped" } else { "read" }, c[7]);
        assert_eq!(json!(got.days), c[8]);
    }
}

#[test]
fn unchanged_needs_the_same_file_and_root() {
    for c in cases()["unchanged"].as_array().unwrap() {
        let f = file(c[0].as_u64().unwrap());
        let mut old = file(c[1].as_u64().unwrap());
        old.changed_ns = c[3].as_i64().unwrap() as i128;
        if c[4] == 1 {
            old.thread = "other".into();
        }
        let mut cursor = Cursor {
            file: old,
            offset: c[2].as_u64().unwrap(),
        };
        assert_eq!(f.unchanged(Some(&cursor)), c[5]);
        cursor.file.identity = [1; 24];
        assert!(!f.unchanged(Some(&cursor)));
        assert_eq!(f.plan(Some(&cursor), PASS).start, 0);
    }
}

#[test]
fn a_fault_or_an_old_copy_shadows_only_its_twin() {
    let mut catalogue = Catalogue::default();
    let mut old = file(1);
    old.changed_ns = 100_000_000_000;
    assert!(!catalogue.include("old", Some(&old), 1e9));
    assert!(!catalogue.include("broken", None, 1e9));
    assert!(!catalogue.wants("old"));
    assert!(!catalogue.wants("broken"));
    assert!(catalogue.wants("other"));
    let mut new = file(2);
    new.changed_ns = 101_000_000_000;
    new.twin = Some(old.key.clone());
    let known = BTreeMap::from([(
        old.key.clone(),
        Cursor {
            file: old.clone(),
            offset: 1,
        },
    )]);
    assert_eq!(new.after(&known), Some(100.));
    let mut items = [old, new];
    newest_first(&mut items, |f| f);
    assert_eq!(items[0].size, 2);
}
